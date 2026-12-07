//! Thin stdio MCP proxy and the status client.
//!
//! The proxy reads newline-delimited JSON-RPC from stdin and forwards each
//! message over the daemon's Unix socket inside the one scope it was started
//! with; the daemon, not the proxy, decides what that scope may reach. With
//! `--fallback-embedded` and no daemon listening, the same dispatch runs
//! in-process on a coordinator of its own.

use std::io::{BufRead as _, Read as _, Write as _};

/// Largest stdin line the proxy buffers.
const MAX_LINE_BYTES: u64 = 4 * 1024 * 1024;

/// Why a message could not be exchanged with the daemon.
enum Exchange {
    /// Nothing listens on the socket.
    Unavailable,
    /// The daemon refused or the exchange failed.
    Failed(String),
}

/// One proxy session.
struct Proxy {
    socket: std::path::PathBuf,
    scope: String,
    fallback: Option<std::path::PathBuf>,
    embedded: Option<std::sync::Arc<super::coordinator::Coordinator>>,
}

/// Print the running daemon's status.
pub(super) fn status(
    args: &super::StatusArgs,
) -> Result<std::process::ExitCode, super::DaemonError> {
    let socket = super::socket_path(args.socket.as_deref())?;
    let frame = super::protocol::request_frame(super::protocol::Operation::Status, None, None);
    let reply = match exchange(&socket, &frame) {
        Ok(reply) => reply,
        Err(Exchange::Unavailable) => {
            return Err(super::DaemonError::new(format!(
                "mnemed is not running at {}",
                socket.display()
            )));
        }
        Err(Exchange::Failed(detail)) => return Err(super::DaemonError::new(detail)),
    };
    let status = reply
        .get("status")
        .ok_or_else(|| super::DaemonError::new("the daemon sent no status"))?;
    let mut stdout = std::io::stdout().lock();
    writeln!(stdout, "{status}")
        .and_then(|()| stdout.flush())
        .map_err(|error| super::DaemonError::new(format!("stdout: {error}")))?;
    Ok(std::process::ExitCode::SUCCESS)
}

/// Forward stdin to the daemon until stdin closes.
pub(super) fn run(args: &super::ProxyArgs) -> Result<std::process::ExitCode, super::DaemonError> {
    let scope = super::parse_scope(&args.scope)?;
    let mut proxy = Proxy {
        socket: super::socket_path(args.socket.as_deref())?,
        scope: scope.to_string(),
        fallback: args
            .fallback_embedded
            .then(|| args.session.clone())
            .flatten(),
        embedded: None,
    };
    let stdin = std::io::stdin();
    let mut input = stdin.lock();
    let mut output = std::io::stdout().lock();
    let mut line = Vec::new();
    loop {
        line.clear();
        let read = (&mut input)
            .take(MAX_LINE_BYTES.saturating_add(1))
            .read_until(b'\n', &mut line)
            .map_err(|error| super::DaemonError::new(format!("stdin: {error}")))?;
        if read == 0 {
            return Ok(std::process::ExitCode::SUCCESS);
        }
        let answer = if line.len() as u64 > MAX_LINE_BYTES {
            discard_line(&mut input, &line)?;
            Some(super::mcp::error_frame(
                &serde_json::Value::Null,
                super::mcp::INVALID_REQUEST,
                "request line exceeds the maximum length",
            ))
        } else {
            proxy.answer(&line)
        };
        if let Some(frame) = answer {
            writeln!(output, "{frame}")
                .and_then(|()| output.flush())
                .map_err(|error| super::DaemonError::new(format!("stdout: {error}")))?;
        }
    }
}

/// Discard the rest of an over-long line up to its newline.
fn discard_line(input: &mut impl std::io::BufRead, line: &[u8]) -> Result<(), super::DaemonError> {
    if line.last() == Some(&b'\n') {
        return Ok(());
    }
    loop {
        let buffer = input
            .fill_buf()
            .map_err(|error| super::DaemonError::new(format!("stdin: {error}")))?;
        if buffer.is_empty() {
            return Ok(());
        }
        let (consumed, ended) = match buffer.iter().position(|byte| *byte == b'\n') {
            Some(index) => (index.saturating_add(1), true),
            None => (buffer.len(), false),
        };
        input.consume(consumed);
        if ended {
            return Ok(());
        }
    }
}

impl Proxy {
    /// The reply to one stdin line, `None` for a blank line or a notification.
    fn answer(&mut self, line: &[u8]) -> Option<serde_json::Value> {
        let text = match std::str::from_utf8(line) {
            Ok(text) => text.trim_end_matches(['\n', '\r']),
            Err(_) => return Some(parse_error()),
        };
        if text.trim().is_empty() {
            return None;
        }
        let Ok(message) = super::protocol::parse_unique(text) else {
            return Some(parse_error());
        };
        let frame = super::protocol::request_frame(
            super::protocol::Operation::Mcp,
            Some(&self.scope),
            Some(&message),
        );
        match exchange(&self.socket, &frame) {
            Ok(reply) => forwarded(&message, &reply),
            Err(Exchange::Unavailable) if self.fallback.is_some() => self.embedded(&message),
            Err(Exchange::Unavailable) => Some(failure(&message, "mnemed is not running")),
            Err(Exchange::Failed(detail)) => Some(failure(&message, &detail)),
        }
    }

    /// Answer in-process when no daemon is listening.
    fn embedded(&mut self, message: &serde_json::Value) -> Option<serde_json::Value> {
        if self.embedded.is_none()
            && let Some(session) = self.fallback.as_deref()
        {
            match super::coordinator::Coordinator::start(session) {
                Ok(coordinator) => self.embedded = Some(coordinator),
                Err(error) => eprintln!("mneme daemon proxy: embedded fallback: {error}"),
            }
        }
        let Some(coordinator) = self.embedded.as_deref() else {
            return Some(failure(message, "embedded fallback is unavailable"));
        };
        let Ok(scope) = super::parse_scope(&self.scope) else {
            return Some(failure(message, "scope must be class:local"));
        };
        if coordinator.admit(&scope).is_err() {
            return Some(failure(message, "scope is not granted to this session"));
        }
        let scopes = std::collections::BTreeSet::from([scope]);
        let binding = super::mcp::Binding {
            coordinator,
            scopes: &scopes,
        };
        super::mcp::handle(&binding, message)
    }
}

/// The daemon's answer to one forwarded message.
fn forwarded(message: &serde_json::Value, reply: &serde_json::Value) -> Option<serde_json::Value> {
    if reply.get("ok") == Some(&serde_json::Value::Bool(true)) {
        return match reply.get("body") {
            None | Some(serde_json::Value::Null) => None,
            Some(body) => Some(body.clone()),
        };
    }
    let detail = reply
        .get("error")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("the daemon refused the request");
    Some(failure(message, detail))
}

/// A JSON-RPC error answering `message` (id `null` when it carried none).
fn failure(message: &serde_json::Value, detail: &str) -> serde_json::Value {
    let id = message.get("id").unwrap_or(&serde_json::Value::Null);
    super::mcp::error_frame(id, super::mcp::INTERNAL_ERROR, detail)
}

fn parse_error() -> serde_json::Value {
    super::mcp::error_frame(
        &serde_json::Value::Null,
        super::mcp::PARSE_ERROR,
        "parse error",
    )
}

/// Send one request frame and read its one reply.
fn exchange(
    socket: &std::path::Path,
    frame: &serde_json::Value,
) -> Result<serde_json::Value, Exchange> {
    let mut stream =
        std::os::unix::net::UnixStream::connect(socket).map_err(|error| match error.kind() {
            std::io::ErrorKind::NotFound | std::io::ErrorKind::ConnectionRefused => {
                Exchange::Unavailable
            }
            _ => Exchange::Failed(format!("connect: {error}")),
        })?;
    let _watchdog = super::wire::Watchdog::arm(&stream).map_err(Exchange::Failed)?;
    super::protocol::write_frame(&mut stream, frame).map_err(Exchange::Failed)?;
    let text = super::protocol::FrameReader::default()
        .next(&mut stream)
        .map_err(Exchange::Failed)?
        .ok_or_else(|| Exchange::Failed("the daemon closed the connection".to_owned()))?;
    super::protocol::parse_unique(&text).map_err(Exchange::Failed)
}
