//! The daemon's private Unix socket.
//!
//! The socket lives in a directory owned by the daemon user with no group or
//! world permissions. Startup takes an exclusive lock on `<socket>.lock` that
//! is held for the daemon's lifetime, so a socket file found while holding it
//! is stale by construction and is replaced without a racy liveness probe.
//! Every connection must come from the daemon's own user (`SO_PEERCRED`),
//! carries one bounded request frame and one response frame (or an event
//! stream), and concurrent connections are capped.

use std::os::unix::fs::{DirBuilderExt as _, FileTypeExt as _, MetadataExt as _};

/// Most Unix socket connections served at once.
const MAX_CONNECTIONS: u32 = 64;

/// Interval between keepalive frames on an idle subscription.
pub(super) const KEEPALIVE: std::time::Duration = std::time::Duration::from_secs(15);

/// A bounded pool of connection slots.
pub(super) struct Slots {
    active: std::sync::atomic::AtomicU32,
    limit: u32,
}

/// One held connection slot, returned when dropped.
pub(super) struct Slot(std::sync::Arc<Slots>);

impl Slots {
    /// A pool of `limit` slots.
    pub(super) fn new(limit: u32) -> std::sync::Arc<Self> {
        std::sync::Arc::new(Self {
            active: std::sync::atomic::AtomicU32::new(0),
            limit,
        })
    }

    /// Take a slot, or `None` when every slot is in use.
    pub(super) fn acquire(self: &std::sync::Arc<Self>) -> Option<Slot> {
        // Taken first and handed back when over the limit, so the count
        // never undercounts a slot in use.
        let slot = Slot(std::sync::Arc::clone(self));
        let previous = self
            .active
            .fetch_add(1, std::sync::atomic::Ordering::AcqRel);
        (previous < self.limit).then_some(slot)
    }
}

impl Drop for Slot {
    fn drop(&mut self) {
        self.0
            .active
            .fetch_sub(1, std::sync::atomic::Ordering::AcqRel);
    }
}

/// Serve until terminated.
pub(super) fn serve(args: &super::ServeArgs) -> Result<std::process::ExitCode, super::DaemonError> {
    let socket = super::socket_path(args.socket.as_deref())?;
    let (listener, _lock) = bind(&socket)?;
    let coordinator =
        super::coordinator::Coordinator::start(&args.session).map_err(super::DaemonError::new)?;
    let endpoint = super::http::start(args, &coordinator, &socket)?;
    remove_on_signal(&socket);
    announce(&socket, endpoint.as_ref())?;
    let slots = Slots::new(MAX_CONNECTIONS);
    for incoming in listener.incoming() {
        match incoming {
            Ok(stream) => admit(stream, &slots, &coordinator),
            Err(error) => {
                eprintln!("mnemed: accept: {error}");
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
        }
    }
    Ok(std::process::ExitCode::SUCCESS)
}

/// Report readiness as one JSON line on stdout.
fn announce(
    socket: &std::path::Path,
    endpoint: Option<&super::http::Endpoint>,
) -> Result<(), super::DaemonError> {
    use std::io::Write as _;
    let line = serde_json::json!({
        "ready": true,
        "pid": std::process::id(),
        "socket": socket.display().to_string(),
        "http": endpoint.map(|endpoint| endpoint.address.to_string()),
        "tokenFile": endpoint.map(|endpoint| endpoint.token_file.display().to_string()),
    });
    let mut stdout = std::io::stdout().lock();
    writeln!(stdout, "{line}")
        .and_then(|()| stdout.flush())
        .map_err(|error| super::DaemonError::new(format!("announce readiness: {error}")))
}

/// Remove the socket file on SIGINT or SIGTERM before exiting.
fn remove_on_signal(socket: &std::path::Path) {
    let socket = socket.to_path_buf();
    let installed = ctrlc::set_handler(move || {
        if let Err(error) = std::fs::remove_file(&socket) {
            eprintln!("mnemed: remove socket: {error}");
        }
        std::process::exit(0);
    });
    if let Err(error) = installed {
        eprintln!("mnemed: signal handler unavailable: {error}");
    }
}

fn admit(
    mut stream: std::os::unix::net::UnixStream,
    slots: &std::sync::Arc<Slots>,
    coordinator: &std::sync::Arc<super::coordinator::Coordinator>,
) {
    let Some(slot) = slots.acquire() else {
        reply(
            &mut stream,
            &super::protocol::refusal("too many connections"),
        );
        return;
    };
    let coordinator = std::sync::Arc::clone(coordinator);
    let spawned = std::thread::Builder::new()
        .name("mnemed-connection".to_owned())
        .spawn(move || {
            let _slot = slot;
            connection(stream, &coordinator);
        });
    if let Err(error) = spawned {
        eprintln!("mnemed: connection thread: {error}");
    }
}

fn connection(
    mut stream: std::os::unix::net::UnixStream,
    coordinator: &super::coordinator::Coordinator,
) {
    let watchdog = match super::wire::Watchdog::arm(&stream) {
        Ok(watchdog) => watchdog,
        Err(error) => {
            eprintln!("mnemed: {error}");
            return;
        }
    };
    if peer_is_owner(&stream) {
        let request = match super::protocol::FrameReader::default().next(&mut stream) {
            Ok(Some(text)) => super::protocol::parse_request(&text),
            Ok(None) => return,
            Err(error) => Err(error),
        };
        match request {
            Ok(request) => answer(stream, coordinator, &request, watchdog),
            Err(error) => reply(&mut stream, &super::protocol::refusal(&error)),
        }
    } else {
        reply(
            &mut stream,
            &super::protocol::refusal("peer is not the daemon's user"),
        );
    }
}

/// Answer one admitted request; the watchdog bounds it unless it subscribes.
fn answer(
    mut stream: std::os::unix::net::UnixStream,
    coordinator: &super::coordinator::Coordinator,
    request: &super::protocol::Request,
    watchdog: super::wire::Watchdog,
) {
    match request.op {
        super::protocol::Operation::Status => reply(
            &mut stream,
            &super::protocol::accepted("status", coordinator.status()),
        ),
        super::protocol::Operation::Mcp => reply(&mut stream, &mcp(coordinator, request)),
        super::protocol::Operation::Subscribe => {
            // A subscription outlives one exchange; each event write is
            // bounded by its own watchdog instead.
            drop(watchdog);
            subscribe(stream, coordinator);
        }
    }
}

/// Answer one MCP message inside the one scope the request was admitted for.
fn mcp(
    coordinator: &super::coordinator::Coordinator,
    request: &super::protocol::Request,
) -> serde_json::Value {
    let Some(scope) = request.scope.as_deref() else {
        return super::protocol::refusal("an MCP request needs a scope");
    };
    let Ok(scope) = super::parse_scope(scope) else {
        return super::protocol::refusal("scope must be class:local");
    };
    if coordinator.admit(&scope).is_err() {
        return super::protocol::refusal("scope is not granted to this session");
    }
    let Some(body) = request.body.as_ref() else {
        return super::protocol::refusal("an MCP request needs a body");
    };
    let scopes = std::collections::BTreeSet::from([scope]);
    let binding = super::mcp::Binding {
        coordinator,
        scopes: &scopes,
    };
    let answer = super::mcp::handle(&binding, body).unwrap_or(serde_json::Value::Null);
    super::protocol::accepted("body", answer)
}

/// Stream invalidation events until the peer leaves or falls behind.
fn subscribe(
    mut stream: std::os::unix::net::UnixStream,
    coordinator: &super::coordinator::Coordinator,
) {
    let Some((events, ready)) = coordinator.subscribe() else {
        reply(
            &mut stream,
            &super::protocol::refusal("too many subscribers"),
        );
        return;
    };
    let mut frame = super::protocol::accepted("event", ready);
    loop {
        if deliver(&mut stream, &frame).is_err() {
            return;
        }
        frame = match events.recv_timeout(KEEPALIVE) {
            Ok(event) => super::protocol::accepted("event", event),
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                super::protocol::accepted("keepalive", serde_json::Value::Bool(true))
            }
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
                reply(
                    &mut stream,
                    &super::protocol::refusal("subscriber fell behind and was dropped"),
                );
                return;
            }
        };
    }
}

/// Write one frame under a watchdog of its own.
fn deliver(
    stream: &mut std::os::unix::net::UnixStream,
    frame: &serde_json::Value,
) -> Result<(), String> {
    let _watchdog = super::wire::Watchdog::arm(stream)?;
    super::protocol::write_frame(stream, frame)
}

/// Write one frame under its own watchdog, reporting a failure.
fn reply(stream: &mut std::os::unix::net::UnixStream, frame: &serde_json::Value) {
    if let Err(error) = deliver(stream, frame) {
        eprintln!("mnemed: reply: {error}");
    }
}

/// Whether the kernel reports the peer as the daemon's own user.
#[cfg(any(target_os = "linux", target_os = "android"))]
fn peer_is_owner(stream: &std::os::unix::net::UnixStream) -> bool {
    rustix::net::sockopt::socket_peercred(stream)
        .is_ok_and(|credentials| credentials.uid == rustix::process::getuid())
}

/// No kernel peer credentials on this platform: every peer is refused.
#[cfg(not(any(target_os = "linux", target_os = "android")))]
fn peer_is_owner(_stream: &std::os::unix::net::UnixStream) -> bool {
    false
}

/// Bind in a private directory, replacing only a stale socket this user owns.
fn bind(
    socket: &std::path::Path,
) -> Result<(std::os::unix::net::UnixListener, std::fs::File), super::DaemonError> {
    use std::os::unix::fs::PermissionsExt as _;
    let failure =
        |detail: String| super::DaemonError::new(format!("socket {}: {detail}", socket.display()));
    private_directory(socket).map_err(failure)?;
    let lock = lock_socket_name(socket).map_err(failure)?;
    match std::fs::symlink_metadata(socket) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(failure(format!("inspect: {error}"))),
        Ok(existing) => {
            let owned = existing.uid() == rustix::process::getuid().as_raw();
            if !(existing.file_type().is_socket() && owned) {
                return Err(failure(
                    "exists and is not a socket owned by this user".to_owned(),
                ));
            }
            // The startup lock is held by every live daemon for its
            // lifetime, so this socket's daemon is gone.
            std::fs::remove_file(socket)
                .map_err(|error| failure(format!("remove stale socket: {error}")))?;
        }
    }
    let listener = std::os::unix::net::UnixListener::bind(socket)
        .map_err(|error| failure(format!("bind: {error}")))?;
    std::fs::set_permissions(socket, std::fs::Permissions::from_mode(0o600))
        .map_err(|error| failure(format!("restrict: {error}")))?;
    Ok((listener, lock))
}

/// Create the socket directory `0700`, or require an existing one to be private.
fn private_directory(socket: &std::path::Path) -> Result<(), String> {
    let parent = socket
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| std::path::Path::new("."));
    if !parent.exists() {
        std::fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(parent)
            .map_err(|error| format!("create directory: {error}"))?;
    }
    let directory =
        std::fs::symlink_metadata(parent).map_err(|error| format!("inspect directory: {error}"))?;
    let owned = directory.uid() == rustix::process::getuid().as_raw();
    if directory.file_type().is_dir() && owned && directory.mode() & 0o077 == 0 {
        return Ok(());
    }
    Err("its directory must be a real 0700 directory owned by the daemon user".to_owned())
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
    let regular = file
        .metadata()
        .map_err(|error| format!("inspect startup lock: {error}"))?
        .file_type()
        .is_file();
    if !regular {
        return Err("its startup lock is not a regular file".to_owned());
    }
    match file.try_lock() {
        Ok(()) => Ok(file),
        Err(std::fs::TryLockError::WouldBlock) => {
            Err("a live daemon already holds this socket name".to_owned())
        }
        Err(std::fs::TryLockError::Error(error)) => Err(format!("lock startup lock: {error}")),
    }
}
