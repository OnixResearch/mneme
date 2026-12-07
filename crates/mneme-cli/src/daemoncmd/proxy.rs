//! Thin stdio MCP proxy and the status client.
//!
//! The proxy reads newline-delimited JSON-RPC from stdin and forwards each
//! message over the daemon's Unix socket inside the one scope it was started
//! with; the daemon, not the proxy, decides what that scope may reach. With
//! `--fallback-embedded` and no daemon listening, the same dispatch runs
//! in-process on a coordinator of its own. The connect itself is bounded,
//! and no byte is written until the kernel reports the listening peer as this
//! user (`SO_PEERCRED`), so a socket path another user could replace never
//! receives a command.

use std::io::{BufRead as _, Read as _, Write as _};

/// Largest stdin line the proxy buffers.
const MAX_LINE_BYTES: u64 = 4 * 1024 * 1024;

/// Connect attempts while the daemon's accept backlog is full.
const CONNECT_ATTEMPTS: u32 = 1000;

/// Pause between connect attempts.
const CONNECT_RETRY: std::time::Duration = std::time::Duration::from_millis(10);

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
    /// The embedded fallback answers on stdio, which has no deadline.
    unbounded: super::wire::Deadline,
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
        unbounded: super::wire::Deadline::default(),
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
        let reply = if line.len() as u64 > MAX_LINE_BYTES {
            discard_line(&mut input, &line)?;
            super::mcp::Reply::from(Some(super::mcp::error_frame(
                &serde_json::Value::Null,
                super::mcp::INVALID_REQUEST,
                "request line exceeds the maximum length",
            )))
        } else {
            proxy.answer(&line)
        };
        // An embedded answer's fence is held until it has been written.
        if let Some(frame) = &reply.frame {
            writeln!(output, "{frame}")
                .and_then(|()| output.flush())
                .map_err(|error| super::DaemonError::new(format!("stdout: {error}")))?;
        }
        drop(reply.fence);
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
    fn answer(&mut self, line: &[u8]) -> super::mcp::Reply {
        let text = match std::str::from_utf8(line) {
            Ok(text) => text.trim_end_matches(['\n', '\r']),
            Err(_) => return Some(parse_error()).into(),
        };
        if text.trim().is_empty() {
            return None.into();
        }
        let Ok(message) = super::protocol::parse_unique(text) else {
            return Some(parse_error()).into();
        };
        let frame = super::protocol::request_frame(
            super::protocol::Operation::Mcp,
            Some(&self.scope),
            Some(&message),
        );
        match exchange(&self.socket, &frame) {
            Ok(reply) => forwarded(&message, &reply).into(),
            Err(Exchange::Unavailable) if self.fallback.is_some() => self.embedded(&message),
            Err(Exchange::Unavailable) => Some(failure(&message, "mnemed is not running")).into(),
            Err(Exchange::Failed(detail)) => Some(failure(&message, &detail)).into(),
        }
    }

    /// Answer in-process when no daemon is listening.
    fn embedded(&mut self, message: &serde_json::Value) -> super::mcp::Reply {
        if self.embedded.is_none()
            && let Some(session) = self.fallback.as_deref()
        {
            match super::coordinator::Coordinator::start(session) {
                Ok(coordinator) => self.embedded = Some(coordinator),
                Err(error) => eprintln!("mneme daemon proxy: embedded fallback: {error}"),
            }
        }
        let Some(coordinator) = self.embedded.as_deref() else {
            return Some(failure(message, "embedded fallback is unavailable")).into();
        };
        let Ok(scope) = super::parse_scope(&self.scope) else {
            return Some(failure(message, "scope must be class:local")).into();
        };
        if coordinator.admit(&scope).is_err() {
            return Some(failure(message, "scope is not granted to this session")).into();
        }
        let scopes = std::collections::BTreeSet::from([scope]);
        let binding = super::mcp::Binding {
            coordinator,
            scopes: &scopes,
            deadline: &self.unbounded,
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
    let mut stream = connect(socket)?;
    let _watchdog = super::wire::Watchdog::arm(&stream).map_err(Exchange::Failed)?;
    if !super::wire::peer_is_owner(&stream) {
        return Err(Exchange::Failed(
            "the socket's listener is not this user's daemon".to_owned(),
        ));
    }
    super::protocol::write_frame(&mut stream, frame).map_err(Exchange::Failed)?;
    let text = super::protocol::FrameReader::default()
        .next(&mut stream)
        .map_err(Exchange::Failed)?
        .ok_or_else(|| Exchange::Failed("the daemon closed the connection".to_owned()))?;
    super::protocol::parse_unique(&text).map_err(Exchange::Failed)
}

/// Connect without blocking on a full accept backlog, retrying a bounded
/// number of times, then return a blocking stream.
fn connect(socket: &std::path::Path) -> Result<std::os::unix::net::UnixStream, Exchange> {
    let failed = |error: rustix::io::Errno| Exchange::Failed(format!("connect: {error}"));
    let address = rustix::net::SocketAddrUnix::new(socket).map_err(failed)?;
    let descriptor = rustix::net::socket_with(
        rustix::net::AddressFamily::UNIX,
        rustix::net::SocketType::STREAM,
        rustix::net::SocketFlags::NONBLOCK | rustix::net::SocketFlags::CLOEXEC,
        None,
    )
    .map_err(failed)?;
    for _ in 0..CONNECT_ATTEMPTS {
        match rustix::net::connect(&descriptor, &address) {
            Ok(()) => {
                let stream = std::os::unix::net::UnixStream::from(descriptor);
                stream
                    .set_nonblocking(false)
                    .map_err(|error| Exchange::Failed(format!("connect: {error}")))?;
                return Ok(stream);
            }
            Err(rustix::io::Errno::NOENT | rustix::io::Errno::CONNREFUSED) => {
                return Err(Exchange::Unavailable);
            }
            Err(rustix::io::Errno::AGAIN | rustix::io::Errno::INTR) => {
                std::thread::sleep(CONNECT_RETRY);
            }
            Err(error) => return Err(failed(error)),
        }
    }
    Err(Exchange::Failed(
        "connect: the daemon's accept backlog stayed full".to_owned(),
    ))
}
