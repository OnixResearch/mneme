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
//!
//! A reply that holds no erasure fence (every reply the daemon answered, and
//! every embedded reply without one) is written to stdout as usual, whatever
//! stdout is. An embedded answer's fence stays on the calling thread through
//! the last byte written or the abandonment, so its delivery must never
//! block: it is written only when stdout is a socket, with per-call
//! non-blocking sends (`MSG_DONTWAIT`) that wait for room in bounded polls
//! under one deadline. The shared file status flags of stdout are never
//! changed, so another process writing to the same open file description is
//! never affected. A reply stdout does not take in time is abandoned, the
//! fence released, and the proxy exits without writing another byte, so a
//! consumer that stops reading can never hold off a forget. On any other
//! descriptor (a pipe, a terminal, a file or a device), where a single write
//! cannot be made non-blocking without changing those shared flags, a fenced
//! reply is not written: the fence is released and then the proxy reports
//! the refusal and exits.

use std::io::{BufRead as _, Read as _, Write as _};
use std::os::fd::AsFd as _;

/// Largest stdin line the proxy buffers.
const MAX_LINE_BYTES: u64 = 4 * 1024 * 1024;

/// Connect attempts while the daemon's accept backlog is full.
const CONNECT_ATTEMPTS: u32 = 1000;

/// Pause between connect attempts.
const CONNECT_RETRY: std::time::Duration = std::time::Duration::from_millis(10);

/// Time stdout has to take one reply.
const STDOUT_DEADLINE: std::time::Duration = std::time::Duration::from_secs(30);

/// How long one readiness wait lasts before the deadline is looked at again.
const STDOUT_POLL: rustix::event::Timespec = rustix::event::Timespec {
    tv_sec: 0,
    tv_nsec: 100_000_000,
};

/// Why a message could not be exchanged with the daemon.
enum Exchange {
    /// Nothing listens on the socket.
    Unavailable,
    /// The daemon refused or the exchange failed.
    Failed(String),
}

/// One proxy session.
struct Session {
    socket: std::path::PathBuf,
    scope: String,
    fallback: Option<std::path::PathBuf>,
    embedded: Option<std::sync::Arc<super::coordinator::Daemon>>,
    /// Entropy for the embedded fallback's coordinator.
    entropy: super::Entropy,
    /// Clock for embedded fallback context compilation.
    now: super::Now,
    /// Permissive capability policy for embedded local fallback.
    policy: super::capability::Policy,
    /// The embedded fallback answers on stdio, which has no deadline.
    unbounded: super::wire::Deadline,
}

/// Print the running daemon's status.
pub(super) fn status(
    args: &super::StatusArgs,
    environment: super::Environment,
) -> Result<std::process::ExitCode, super::DaemonError> {
    let socket = super::socket_path(args.socket.as_deref(), environment)?;
    let frame = super::protocol::request_frame(super::protocol::Operation::Status, None, None);
    debug_assert!(frame.is_object(), "a request frame is a JSON object");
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
    debug_assert!(
        reply.get("status").is_some(),
        "the reply carries its status"
    );
    let mut stdout = std::io::stdout().lock();
    writeln!(stdout, "{status}")
        .and_then(|()| stdout.flush())
        .map_err(|error| super::DaemonError::new(format!("stdout: {error}")))?;
    Ok(std::process::ExitCode::SUCCESS)
}

/// Forward stdin to the daemon until stdin closes.
pub(super) fn run(
    args: &super::ProxyArgs,
    ambient: super::Ambient,
) -> Result<std::process::ExitCode, super::DaemonError> {
    let scope = super::parse_scope(&args.scope)?;
    let mut proxy = Session {
        socket: super::socket_path(args.socket.as_deref(), ambient.environment)?,
        scope: scope.to_string(),
        fallback: args
            .fallback_embedded
            .then(|| args.session.clone())
            .flatten(),
        embedded: None,
        entropy: ambient.entropy,
        now: ambient.now,
        policy: super::capability::Policy::permissive(ambient.now),
        unbounded: super::wire::Deadline::default(),
    };
    let stdin = std::io::stdin();
    let mut input = stdin.lock();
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
        debug_assert!(read > 0, "a non-empty read returns bytes");
        debug_assert_eq!(read, line.len(), "the read line holds the bytes read");
        let is_oversized = u64::try_from(line.len())
            .ok()
            .is_none_or(|length| length > MAX_LINE_BYTES);
        let reply = if is_oversized {
            discard_line(&mut input, &line)?;
            super::mcp::Reply::from(Some(super::mcp::error_frame(
                &serde_json::Value::Null,
                super::mcp::INVALID_REQUEST,
                "request line exceeds the maximum length",
            )))
        } else {
            proxy.answer(&line)
        };
        // An embedded answer's fence is held until it has been handed to
        // stdout, and never past the handoff's deadline.
        let delivered = reply
            .frame
            .as_ref()
            .map_or(Ok(()), |frame| emit(frame, &reply.fence));
        drop(reply.fence);
        delivered.map_err(|error| super::DaemonError::new(format!("stdout: {error}")))?;
    }
}

/// Hand one reply line to stdout: as usual when `fence` holds nothing;
/// otherwise only to a socket, within [`STDOUT_DEADLINE`].
fn emit(frame: &serde_json::Value, fence: &super::coordinator::Fence) -> Result<(), String> {
    let mut bytes = serde_json::to_vec(frame).map_err(|error| format!("encode: {error}"))?;
    bytes.push(b'\n');
    debug_assert_eq!(
        bytes.last(),
        Some(&b'\n'),
        "the reply line ends with a newline"
    );
    let stdout = std::io::stdout();
    let descriptor = stdout.as_fd();
    if !fence.is_held() {
        return unbounded(descriptor, &bytes);
    }
    debug_assert!(fence.is_held(), "a bounded reply holds the erasure fence");
    let stat = rustix::fs::fstat(descriptor).map_err(|error| format!("inspect: {error}"))?;
    match rustix::fs::FileType::from_raw_mode(stat.st_mode) {
        rustix::fs::FileType::Socket => bounded(descriptor, &bytes),
        rustix::fs::FileType::Fifo
        | rustix::fs::FileType::CharacterDevice
        | rustix::fs::FileType::RegularFile
        | rustix::fs::FileType::BlockDevice
        | rustix::fs::FileType::Directory
        | rustix::fs::FileType::Symlink
        | rustix::fs::FileType::Unknown => Err(
            "a reply that holds the erasure fence needs a socket on stdout, where its \
             write can be bounded without changing shared descriptor flags; it was not written"
                .to_owned(),
        ),
    }
}

/// Send all of `bytes` to the socket `descriptor` with per-call non-blocking
/// sends, waiting for room in bounded polls, all within one
/// [`STDOUT_DEADLINE`].
fn bounded(descriptor: std::os::fd::BorrowedFd<'_>, bytes: &[u8]) -> Result<(), String> {
    let timer = super::wire::Timer::start(STDOUT_DEADLINE)?;
    let flags = rustix::net::SendFlags::DONTWAIT | rustix::net::SendFlags::NOSIGNAL;
    let mut rest = bytes;
    while !rest.is_empty() {
        if timer.passed() {
            return Err("the reader did not take the reply in time; it was abandoned".to_owned());
        }
        match rustix::net::send(descriptor, rest, flags) {
            Ok(0) => return Err("stdout closed".to_owned()),
            Ok(written) => rest = rest.get(written..).unwrap_or_default(),
            Err(rustix::io::Errno::INTR) => {}
            Err(rustix::io::Errno::AGAIN) => wait_for_room(descriptor)?,
            Err(error) => return Err(error.to_string()),
        }
    }
    Ok(())
}

/// Write all of `bytes` with ordinary writes.
fn unbounded(descriptor: std::os::fd::BorrowedFd<'_>, bytes: &[u8]) -> Result<(), String> {
    let mut rest = bytes;
    while !rest.is_empty() {
        match rustix::io::write(descriptor, rest) {
            Ok(0) => return Err("stdout closed".to_owned()),
            Ok(written) => rest = rest.get(written..).unwrap_or_default(),
            Err(rustix::io::Errno::INTR) => {}
            Err(error) => return Err(error.to_string()),
        }
    }
    Ok(())
}

/// Wait at most [`STDOUT_POLL`] for `descriptor` to report room; a closed or
/// failed descriptor is an error.
fn wait_for_room(descriptor: std::os::fd::BorrowedFd<'_>) -> Result<(), String> {
    let mut ready = [rustix::event::PollFd::new(
        &descriptor,
        rustix::event::PollFlags::OUT,
    )];
    debug_assert_eq!(ready.len(), 1, "one descriptor is polled");
    match rustix::event::poll(&mut ready, Some(&STDOUT_POLL)) {
        Ok(0) | Err(rustix::io::Errno::INTR) => Ok(()),
        Ok(_) => {
            let events = ready.first().map_or(
                rustix::event::PollFlags::empty(),
                rustix::event::PollFd::revents,
            );
            if events.intersects(rustix::event::PollFlags::ERR | rustix::event::PollFlags::HUP) {
                return Err("stdout closed".to_owned());
            }
            debug_assert!(
                !events.intersects(rustix::event::PollFlags::ERR),
                "no error reported"
            );
            Ok(())
        }
        Err(error) => Err(error.to_string()),
    }
}

/// Discard the rest of an over-long line up to its newline.
fn discard_line(input: &mut impl std::io::BufRead, line: &[u8]) -> Result<(), super::DaemonError> {
    if line.last() == Some(&b'\n') {
        return Ok(());
    }
    debug_assert!(
        line.last() != Some(&b'\n'),
        "the rest of the line is unread"
    );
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
        debug_assert!(
            consumed <= buffer.len(),
            "consumed bytes stay in the buffer"
        );
        input.consume(consumed);
        if ended {
            return Ok(());
        }
    }
}

impl Session {
    /// The reply to one stdin line, `None` for a blank line or a notification.
    fn answer(&mut self, line: &[u8]) -> super::mcp::Reply {
        let text = match std::str::from_utf8(line) {
            Ok(text) => text.trim_end_matches(['\n', '\r']),
            Err(_) => return Some(parse_error()).into(),
        };
        debug_assert!(
            text.len() <= line.len(),
            "a trimmed line is no longer than its bytes"
        );
        if text.trim().is_empty() {
            return None.into();
        }
        debug_assert!(!text.trim().is_empty(), "a non-blank line has content");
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
            match super::coordinator::Daemon::start(session, self.entropy) {
                Ok(coordinator) => self.embedded = Some(coordinator),
                Err(error) => eprintln!("mneme daemon proxy: embedded fallback: {error}"),
            }
        }
        let Some(coordinator) = self.embedded.as_deref() else {
            return Some(failure(message, "embedded fallback is unavailable")).into();
        };
        debug_assert!(
            self.embedded.is_some(),
            "the embedded coordinator is present"
        );
        let Ok(scope) = super::parse_scope(&self.scope) else {
            return Some(failure(message, "scope must be class:local")).into();
        };
        let Ok(admission) = coordinator.admit(&scope) else {
            return Some(failure(message, "scope is not granted to this session")).into();
        };
        debug_assert_eq!(
            admission.scope(),
            &scope,
            "the admission serves the session scope"
        );
        let scopes = std::collections::BTreeSet::from([scope]);
        let binding = super::mcp::Binding {
            coordinator,
            scopes: &scopes,
            admitted: Some(&admission),
            deadline: &self.unbounded,
            policy: &self.policy,
            capability: None,
            now: self.now,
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
    debug_assert!(
        std::os::fd::AsRawFd::as_raw_fd(&descriptor) >= 0,
        "the socket descriptor is open"
    );
    for attempt in 0..CONNECT_ATTEMPTS {
        debug_assert!(
            attempt < CONNECT_ATTEMPTS,
            "a connect attempt is within the retry budget"
        );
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
