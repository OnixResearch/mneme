//! The daemon's private Unix socket.
//!
//! The socket lives in a directory owned by the daemon user with no group or
//! world permissions. Startup takes an exclusive advisory lock on
//! `<socket>.lock`, held for the daemon's lifetime; the lock file is only
//! opened and locked, never truncated or written, so an operator file at that
//! name keeps its bytes. A socket already at the path is replaced only when
//! that lock is held, it is a socket owned by this user, and a connection to
//! it is refused (nothing listens); a socket that accepts or is still
//! connecting belongs to a live service and startup refuses with the address
//! in use. The bound socket's device and inode are recorded, and shutdown
//! removes the path only while it still names that socket.
//!
//! Every connection must come from the daemon's own user (`SO_PEERCRED`),
//! carries one bounded request frame and one response frame (or an event
//! stream), and concurrent connections are capped. A subscription names one
//! scope; every frame is encoded and its write deadline armed first, and the
//! grant is then checked again immediately before the frame is written, so a
//! revoked subscription ends without one more event, and a peer
//! that left is found when a bounded event or keepalive write fails (a peer
//! that only closed its write half keeps receiving).

use std::os::unix::fs::{DirBuilderExt as _, FileTypeExt as _, MetadataExt as _};

/// Most Unix socket connections served at once.
const MAX_CONNECTIONS: u32 = 64;

/// A path this daemon created, removed at shutdown only while it still names
/// the object that was created.
#[derive(Clone)]
pub(super) struct Owned {
    path: std::path::PathBuf,
    device: u64,
    inode: u64,
}

impl Owned {
    /// `path`, identified by the metadata of the object this daemon created.
    pub(super) fn new(path: std::path::PathBuf, created: &std::fs::Metadata) -> Self {
        Self {
            path,
            device: created.dev(),
            inode: created.ino(),
        }
    }

    /// The created path.
    pub(super) fn path(&self) -> &std::path::Path {
        &self.path
    }

    /// Remove the path unless something else now holds its name.
    pub(super) fn withdraw(&self) {
        let is_same = std::fs::symlink_metadata(&self.path)
            .is_ok_and(|metadata| (metadata.dev(), metadata.ino()) == (self.device, self.inode));
        if is_same && let Err(error) = std::fs::remove_file(&self.path) {
            eprintln!("mnemed: remove {}: {error}", self.path.display());
        }
    }
}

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
    let (listener, _lock, bound) = bind(&socket)?;
    let coordinator =
        super::coordinator::Coordinator::start(&args.session).map_err(super::DaemonError::new)?;
    let endpoint = super::http::start(args, &coordinator, &socket)?;
    let token = endpoint
        .as_ref()
        .and_then(|endpoint| endpoint.generated.as_ref())
        .map(super::http::Generated::retirement);
    remove_on_signal(bound, token);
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

/// Remove the socket this daemon bound, and the token it generated, on SIGINT
/// or SIGTERM before exiting, each only while its path still names it.
fn remove_on_signal(socket: Owned, token: Option<Owned>) {
    let installed = ctrlc::set_handler(move || {
        socket.withdraw();
        if let Some(token) = &token {
            token.withdraw();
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
    if super::wire::peer_is_owner(&stream) {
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
///
/// An MCP answer's fence is released only after its frame has been written,
/// and before anything is logged, so a blocked log pipe can never extend it.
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
        super::protocol::Operation::Mcp => {
            let (frame, fence) = mcp(coordinator, request, &watchdog.deadline());
            let delivered = deliver(&mut stream, &frame);
            drop(fence);
            if let Err(error) = delivered {
                eprintln!("mnemed: reply: {error}");
            }
        }
        super::protocol::Operation::Subscribe => {
            // A subscription outlives one exchange; each event write is
            // bounded by its own watchdog instead.
            drop(watchdog);
            subscribe(stream, coordinator, request);
        }
    }
}

/// The one scope a request names, admitted by one read of the session now.
fn granted_scope(
    coordinator: &super::coordinator::Coordinator,
    request: &super::protocol::Request,
) -> Result<super::coordinator::Admission, &'static str> {
    let text = request
        .scope
        .as_deref()
        .ok_or("the request needs a scope")?;
    let scope = super::parse_scope(text).map_err(|_| "scope must be class:local")?;
    coordinator
        .admit(&scope)
        .map_err(|_| "scope is not granted to this session")
}

/// Answer one MCP message inside the one scope the request was admitted for,
/// under that admission.
fn mcp(
    coordinator: &super::coordinator::Coordinator,
    request: &super::protocol::Request,
    deadline: &super::wire::Deadline,
) -> (serde_json::Value, super::coordinator::Fence) {
    let refused = |detail| {
        (
            super::protocol::refusal(detail),
            super::coordinator::Fence::default(),
        )
    };
    let admission = match granted_scope(coordinator, request) {
        Ok(admission) => admission,
        Err(detail) => return refused(detail),
    };
    let Some(body) = request.body.as_ref() else {
        return refused("an MCP request needs a body");
    };
    let scopes = std::collections::BTreeSet::from([admission.scope().clone()]);
    let binding = super::mcp::Binding {
        coordinator,
        scopes: &scopes,
        admitted: Some(&admission),
        deadline,
    };
    let reply = super::mcp::handle(&binding, body);
    let answer = reply.frame.unwrap_or(serde_json::Value::Null);
    (super::protocol::accepted("body", answer), reply.fence)
}

/// Stream invalidation events until the peer leaves, falls behind, or loses
/// its grant; every frame, the first included, is encoded and its watchdog
/// armed before the grant is checked again, immediately before the write.
fn subscribe(
    mut stream: std::os::unix::net::UnixStream,
    coordinator: &super::coordinator::Coordinator,
    request: &super::protocol::Request,
) {
    let scope = match granted_scope(coordinator, request) {
        Ok(admission) => admission.scope().clone(),
        Err(detail) => {
            reply(&mut stream, &super::protocol::refusal(detail));
            return;
        }
    };
    let Some((events, ready)) = coordinator.subscribe() else {
        reply(
            &mut stream,
            &super::protocol::refusal("too many subscribers"),
        );
        return;
    };
    let live = || {
        coordinator
            .admit(&scope)
            .map(drop)
            .map_err(|_| "scope is no longer granted to this session")
    };
    let mut frame = super::protocol::accepted("event", ready);
    loop {
        let Ok(bytes) = super::protocol::encode_frame(&frame) else {
            return;
        };
        let Ok(watchdog) = super::wire::Watchdog::arm(&stream) else {
            return;
        };
        if let Err(reason) = live() {
            drop(watchdog);
            drop(events);
            reply(&mut stream, &super::protocol::refusal(reason));
            return;
        }
        if super::wire::write_all(&mut stream, &bytes).is_err() {
            return;
        }
        drop(watchdog);
        frame = match events.next(live) {
            super::events::Next::Event(event) => super::protocol::accepted("event", event),
            super::events::Next::Keepalive => {
                super::protocol::accepted("keepalive", serde_json::Value::Bool(true))
            }
            super::events::Next::End(reason) => {
                drop(events);
                reply(&mut stream, &super::protocol::refusal(reason));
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

/// Bind in a private directory, replacing only a dead socket this user owns
/// while holding the startup lock; the bound socket's identity is returned
/// for shutdown.
fn bind(
    socket: &std::path::Path,
) -> Result<(std::os::unix::net::UnixListener, std::fs::File, Owned), super::DaemonError> {
    use std::os::unix::fs::PermissionsExt as _;
    let failure =
        |detail: String| super::DaemonError::new(format!("socket {}: {detail}", socket.display()));
    let parent = socket
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| std::path::Path::new("."));
    private_directory(parent).map_err(failure)?;
    let lock = lock_socket_name(socket).map_err(failure)?;
    remove_dead_socket(socket).map_err(failure)?;
    let listener = std::os::unix::net::UnixListener::bind(socket)
        .map_err(|error| failure(format!("bind: {error}")))?;
    let bound = std::fs::symlink_metadata(socket)
        .map_err(|error| failure(format!("inspect bound socket: {error}")))?;
    std::fs::set_permissions(socket, std::fs::Permissions::from_mode(0o600))
        .map_err(|error| failure(format!("restrict: {error}")))?;
    Ok((listener, lock, Owned::new(socket.to_path_buf(), &bound)))
}

/// Remove a socket already at `socket` only when it is this user's and
/// nothing listens on it; the caller holds the startup lock.
fn remove_dead_socket(socket: &std::path::Path) -> Result<(), String> {
    let existing = match std::fs::symlink_metadata(socket) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(format!("inspect: {error}")),
        Ok(existing) => existing,
    };
    let owned = existing.uid() == rustix::process::getuid().as_raw();
    if !(existing.file_type().is_socket() && owned) {
        return Err("exists and is not a socket owned by this user".to_owned());
    }
    if listening(socket)? {
        return Err(format!(
            "a live service listens on it: {}",
            std::io::Error::from(std::io::ErrorKind::AddrInUse)
        ));
    }
    match std::fs::remove_file(socket) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(format!("remove dead socket: {error}")),
    }
}

/// Whether a listener accepts (or is still accepting) connections on
/// `socket`, probed with one non-blocking connect; only a refused connection
/// (or a name that vanished) proves nothing listens.
fn listening(socket: &std::path::Path) -> Result<bool, String> {
    let failed = |error: rustix::io::Errno| format!("probe: {error}");
    let address = rustix::net::SocketAddrUnix::new(socket).map_err(failed)?;
    let descriptor = rustix::net::socket_with(
        rustix::net::AddressFamily::UNIX,
        rustix::net::SocketType::STREAM,
        rustix::net::SocketFlags::NONBLOCK | rustix::net::SocketFlags::CLOEXEC,
        None,
    )
    .map_err(failed)?;
    match rustix::net::connect(&descriptor, &address) {
        Ok(()) | Err(rustix::io::Errno::AGAIN | rustix::io::Errno::INPROGRESS) => Ok(true),
        Err(rustix::io::Errno::CONNREFUSED | rustix::io::Errno::NOENT) => Ok(false),
        Err(error) => Err(failed(error)),
    }
}

/// Create `directory` (and its missing parents) `0700`, or require an
/// existing one to be a real directory of this user with no group or world
/// permissions.
pub(super) fn private_directory(directory: &std::path::Path) -> Result<(), String> {
    if !directory.exists() {
        std::fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(directory)
            .map_err(|error| format!("create directory: {error}"))?;
    }
    let metadata = std::fs::symlink_metadata(directory)
        .map_err(|error| format!("inspect directory: {error}"))?;
    let owned = metadata.uid() == rustix::process::getuid().as_raw();
    if metadata.file_type().is_dir() && owned && metadata.mode() & 0o077 == 0 {
        return Ok(());
    }
    Err("the directory must be a real 0700 directory owned by the daemon user".to_owned())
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
