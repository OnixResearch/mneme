//! The daemon's private Unix socket.
//!
//! The socket lives in a directory owned by the daemon user with no group or
//! world permissions, which the daemon holds open and treats as its own
//! namespace: every name it creates, inspects or removes there is resolved
//! relative to that directory descriptor, never through the path again; the
//! probe's `connect` and the `bind`, which take a path, reach the name through
//! the held descriptor's `/proc/self/fd` entry, and the socket's permissions
//! are set with `fchmodat` on that descriptor, so a renamed or replaced
//! ancestor can never redirect them to another directory.
//! Startup takes an exclusive advisory lock on `<socket>.lock`, held for the
//! daemon's lifetime; the lock file is only opened and locked, never
//! truncated or written, so an operator file at that name keeps its bytes. A
//! name that is absent (or vanishes while it is probed) goes straight to a
//! non-replacing `bind`, so a socket another service binds meanwhile is
//! never removed. An existing socket is removed only when that lock is held,
//! it is a socket owned by this user, a connection to it is refused (nothing
//! listens), and the name still refers to that same socket (device, inode)
//! after the probe; a socket that accepts or is still connecting belongs to
//! a live service and startup refuses with the address in use. Only the
//! daemon user can change names in the private directory, so the remaining
//! window between that final check and the removal is open to no other
//! user. The bound socket's device and inode are recorded, and shutdown
//! removes the name, through the directory, only while it still names that
//! socket.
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

/// Most bytes a Unix socket address path holds, before its terminating NUL.
const MAX_SOCKET_PATH_BYTES: u32 = 107;

/// A name this daemon created in a private directory it holds open,
/// removed at shutdown through that directory only while the name still
/// refers to the object that was created. A descriptor on the created object,
/// when one is kept, is held until then, so its inode cannot be reused by a
/// replacement while this daemon runs.
#[derive(Clone)]
pub(super) struct Owned {
    directory: std::sync::Arc<std::os::fd::OwnedFd>,
    name: std::ffi::OsString,
    path: std::path::PathBuf,
    device: u64,
    inode: u64,
    _held: Option<std::sync::Arc<std::fs::File>>,
}

impl Owned {
    /// `name` in `directory`, identified by the metadata of the object this
    /// daemon created there, holding `held` open until retirement.
    pub(super) fn new(
        directory: &Private,
        name: std::ffi::OsString,
        created: &std::fs::Metadata,
        held: Option<std::fs::File>,
    ) -> Self {
        Self {
            directory: std::sync::Arc::clone(&directory.descriptor),
            path: directory.path.join(&name),
            name,
            device: created.dev(),
            inode: created.ino(),
            _held: held.map(std::sync::Arc::new),
        }
    }

    /// The created path.
    pub(super) fn path(&self) -> &std::path::Path {
        &self.path
    }

    /// Remove the name unless something else now holds it.
    pub(super) fn withdraw(&self) {
        let is_same = identify(&self.directory, &self.name)
            .is_ok_and(|metadata| (metadata.dev(), metadata.ino()) == (self.device, self.inode));
        if !is_same {
            return;
        }
        let removed =
            rustix::fs::unlinkat(&*self.directory, &self.name, rustix::fs::AtFlags::empty());
        if let Err(error) = removed {
            eprintln!("mnemed: remove {}: {error}", self.path.display());
        }
    }
}

/// A daemon-owned `0700` directory, held open by descriptor.
pub(super) struct Private {
    descriptor: std::sync::Arc<std::os::fd::OwnedFd>,
    path: std::path::PathBuf,
}

impl Private {
    /// The open directory every name in it is resolved against.
    pub(super) fn descriptor(&self) -> std::os::fd::BorrowedFd<'_> {
        std::os::fd::AsFd::as_fd(&*self.descriptor)
    }

    /// The directory's path, for reports.
    pub(super) fn path(&self) -> &std::path::Path {
        &self.path
    }
}

/// The metadata of `name` in `directory` itself, never through a symlink.
fn identify(
    directory: &std::os::fd::OwnedFd,
    name: &std::ffi::OsStr,
) -> std::io::Result<std::fs::Metadata> {
    let descriptor = rustix::fs::openat(
        directory,
        name,
        rustix::fs::OFlags::PATH | rustix::fs::OFlags::NOFOLLOW | rustix::fs::OFlags::CLOEXEC,
        rustix::fs::Mode::empty(),
    )?;
    std::fs::File::from(descriptor).metadata()
}

/// A bounded pool of connection slots.
pub(super) struct Slots {
    active: std::sync::atomic::AtomicU32,
    maximum: u32,
}

/// One held connection slot, returned when dropped.
pub(super) struct Slot(std::sync::Arc<Slots>);

impl Slots {
    /// A pool of `maximum` slots.
    pub(super) fn new(maximum: u32) -> std::sync::Arc<Self> {
        std::sync::Arc::new(Self {
            active: std::sync::atomic::AtomicU32::new(0),
            maximum,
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
        (previous < self.maximum).then_some(slot)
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
pub(super) fn serve(
    args: &super::ServeArgs,
    ambient: super::Ambient,
) -> Result<std::process::ExitCode, super::DaemonError> {
    let policy = std::sync::Arc::new(super::capability::Policy::from_args(args, ambient.now)?);
    let socket = super::socket_path(args.socket.as_deref(), ambient.environment)?;
    let (listener, _lock, bound) = bind(&socket)?;
    debug_assert!(
        !bound.path().as_os_str().is_empty(),
        "the bound socket has a path"
    );
    debug_assert!(
        bound.path().ends_with(&socket),
        "the bound path names the socket"
    );
    let coordinator = super::coordinator::Daemon::start(&args.session, ambient.entropy)
        .map_err(super::DaemonError::new)?;
    let tracer = open_tracer(args, &socket, ambient.environment);
    let endpoint = super::http::start(
        args,
        &coordinator,
        &policy,
        tracer.as_ref(),
        (&socket, ambient),
    )?;
    let iroh_endpoint = super::iroh::start(args, &coordinator)?;
    let token = endpoint
        .as_ref()
        .and_then(|endpoint| endpoint.generated.as_ref())
        .map(super::http::Generated::retirement);
    remove_on_signal(bound, token);
    announce(&socket, endpoint.as_ref(), iroh_endpoint.as_ref())?;
    let slots = Slots::new(MAX_CONNECTIONS);
    for incoming in listener.incoming() {
        match incoming {
            Ok(stream) => admit(stream, &slots, &coordinator, &policy, tracer.as_ref()),
            Err(error) => {
                eprintln!("mnemed: accept: {error}");
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
        }
    }
    drop(iroh_endpoint);
    Ok(std::process::ExitCode::SUCCESS)
}

fn open_tracer(
    args: &super::ServeArgs,
    socket: &std::path::Path,
    environment: super::Environment,
) -> Option<std::sync::Arc<mneme_cli::mcptrace::TraceLogger>> {
    let seed = socket.display().to_string();
    let policy_override = args
        .trace_redact_scopes
        .then_some(mneme_cli::mcptrace::ScopeLabelPolicy::AlwaysHash);
    let config = mneme_cli::mcptrace::config_from_cli_and_env(
        args.trace_log.as_deref(),
        args.trace_harness.as_deref(),
        policy_override,
        mneme_eval::fleettrace::TraceTransport::Unix,
        &seed,
        environment,
    )?;
    match mneme_cli::mcptrace::TraceLogger::open(config) {
        Ok(logger) => Some(std::sync::Arc::new(logger)),
        Err(error) => {
            eprintln!("mnemed: trace logger disabled: {error}");
            None
        }
    }
}

/// Report readiness as one JSON line on stdout.
fn announce(
    socket: &std::path::Path,
    endpoint: Option<&super::http::Endpoint>,
    iroh_endpoint: Option<&super::iroh::Endpoint>,
) -> Result<(), super::DaemonError> {
    use std::io::Write as _;
    let line = serde_json::json!({
        "ready": true,
        "pid": std::process::id(),
        "socket": socket.display().to_string(),
        "http": endpoint.map(|endpoint| endpoint.address.to_string()),
        "tokenFile": endpoint.map(|endpoint| endpoint.token_file.display().to_string()),
        "iroh": iroh_endpoint.map(super::iroh::Endpoint::announcement),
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
    coordinator: &std::sync::Arc<super::coordinator::Daemon>,
    policy: &std::sync::Arc<super::capability::Policy>,
    tracer: Option<&std::sync::Arc<mneme_cli::mcptrace::TraceLogger>>,
) {
    let Some(slot) = slots.acquire() else {
        reply(
            &mut stream,
            &super::protocol::refusal("too many connections"),
        );
        return;
    };
    let coordinator = std::sync::Arc::clone(coordinator);
    let policy = std::sync::Arc::clone(policy);
    let tracer = tracer.map(std::sync::Arc::clone);
    let spawned = std::thread::Builder::new()
        .name("mnemed-connection".to_owned())
        .spawn(move || {
            let _slot = slot;
            connection(stream, &coordinator, &policy, tracer.as_deref());
        });
    if let Err(error) = spawned {
        eprintln!("mnemed: connection thread: {error}");
    }
}

fn connection(
    mut stream: std::os::unix::net::UnixStream,
    coordinator: &super::coordinator::Daemon,
    policy: &super::capability::Policy,
    tracer: Option<&mneme_cli::mcptrace::TraceLogger>,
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
            Ok(Some(text)) => {
                debug_assert!(!text.contains('\n'), "a frame line excludes its newline");
                super::protocol::parse_request(&text)
            }
            Ok(None) => return,
            Err(error) => Err(error),
        };
        match request {
            Ok(request) => answer(stream, coordinator, policy, tracer, &request, watchdog),
            Err(error) => {
                debug_assert!(!error.is_empty(), "a refused request states a reason");
                reply(&mut stream, &super::protocol::refusal(&error))
            }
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
    coordinator: &super::coordinator::Daemon,
    policy: &super::capability::Policy,
    tracer: Option<&mneme_cli::mcptrace::TraceLogger>,
    request: &super::protocol::Request,
    watchdog: super::wire::Watchdog,
) {
    match request.op {
        super::protocol::Operation::Status => reply(
            &mut stream,
            &super::protocol::accepted("status", coordinator.status()),
        ),
        super::protocol::Operation::Mcp => {
            let trace_start = tracer.map(|_| mneme_cli::mcptrace::monotonic_nanos());
            let (frame, fence) = mcp(coordinator, policy, request, &watchdog.deadline());
            let delivered = deliver(&mut stream, &frame);
            drop(fence);
            if let (Some(tracer), Some(start)) = (tracer, trace_start) {
                let elapsed = mneme_cli::mcptrace::elapsed_us(start);
                let inner_resp = frame.get("body").filter(|v| !v.is_null());
                tracer.record_exchange_on(
                    mneme_eval::fleettrace::TraceTransport::Unix,
                    request.body.as_ref(),
                    inner_resp,
                    request.scope.as_deref(),
                    elapsed,
                );
            }
            if let Err(error) = delivered {
                eprintln!("mnemed: reply: {error}");
            }
        }
        super::protocol::Operation::Subscribe => {
            // A subscription outlives one exchange; each event write is
            // bounded by its own watchdog instead.
            drop(watchdog);
            subscribe(stream, coordinator, policy, request);
        }
    }
}

/// Parse one Unix request's scope label.
fn request_scope(request: &super::protocol::Request) -> Result<mneme_core::ScopeId, &'static str> {
    let text = request
        .scope
        .as_deref()
        .ok_or("the request needs a scope")?;
    super::parse_scope(text).map_err(|_| "scope must be class:local")
}

/// Answer one MCP message inside the one scope the request was admitted for,
/// verifying any capability token BEFORE reading the session or workspace.
fn mcp(
    coordinator: &super::coordinator::Daemon,
    policy: &super::capability::Policy,
    request: &super::protocol::Request,
    deadline: &super::wire::Deadline,
) -> (serde_json::Value, super::coordinator::Fence) {
    let refused = |detail: &str| {
        (
            super::protocol::refusal(detail),
            super::coordinator::Fence::default(),
        )
    };
    let scope = match request_scope(request) {
        Ok(scope) => scope,
        Err(detail) => return refused(detail),
    };
    let capability = match super::capability::from_unix_request(request) {
        Ok(presented) => presented,
        Err(detail) => return refused(detail),
    };
    if let Err(detail) = policy.authorize(
        capability.as_ref(),
        &scope,
        mneme_sync::CapabilityAuthority::ReadOnly,
    ) {
        return refused(&detail);
    }
    let admission = match coordinator.admit(&scope) {
        Ok(admission) => admission,
        Err(_) => return refused("scope is not granted to this session"),
    };
    let Some(body) = request.body.as_ref() else {
        return refused("an MCP request needs a body");
    };
    let scopes = std::collections::BTreeSet::from([admission.scope().clone()]);
    debug_assert_eq!(scopes.len(), 1, "one scope is bound");
    debug_assert!(
        scopes.contains(admission.scope()),
        "the admission's scope is bound"
    );
    let clock = mneme_store::SystemClock;
    let binding = super::mcp::Binding {
        coordinator,
        scopes: &scopes,
        admitted: Some(&admission),
        deadline,
        access: super::mcp::Access::ReadWrite,
        clock: &clock,
        policy: Some(policy),
        capability: capability.as_ref(),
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
    coordinator: &super::coordinator::Daemon,
    policy: &super::capability::Policy,
    request: &super::protocol::Request,
) {
    let scope = match request_scope(request) {
        Ok(scope) => scope,
        Err(detail) => {
            reply(&mut stream, &super::protocol::refusal(detail));
            return;
        }
    };
    let capability = match super::capability::from_unix_request(request) {
        Ok(presented) => presented,
        Err(detail) => {
            reply(&mut stream, &super::protocol::refusal(detail));
            return;
        }
    };
    if let Err(detail) = policy.authorize(
        capability.as_ref(),
        &scope,
        mneme_sync::CapabilityAuthority::ReadOnly,
    ) {
        reply(&mut stream, &super::protocol::refusal(&detail));
        return;
    }
    if coordinator.admit(&scope).is_err() {
        reply(
            &mut stream,
            &super::protocol::refusal("scope is not granted to this session"),
        );
        return;
    }
    let Some((events, ready)) = coordinator.subscribe() else {
        reply(
            &mut stream,
            &super::protocol::refusal("too many subscribers"),
        );
        return;
    };
    let live = || {
        policy
            .authorize(
                capability.as_ref(),
                &scope,
                mneme_sync::CapabilityAuthority::ReadOnly,
            )
            .map_err(|_| "capability token is no longer valid")?;
        coordinator
            .admit(&scope)
            .map(drop)
            .map_err(|_| "scope is no longer granted to this session")
    };
    let mut frame = super::protocol::accepted("event", ready);
    debug_assert!(frame.is_object(), "a protocol frame is a JSON object");
    loop {
        let Ok(bytes) = super::protocol::encode_frame(&frame) else {
            return;
        };
        debug_assert!(!bytes.is_empty(), "an encoded frame is non-empty");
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
    let failure =
        |detail: String| super::DaemonError::new(format!("socket {}: {detail}", socket.display()));
    let parent = socket
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| std::path::Path::new("."));
    let name = socket
        .file_name()
        .ok_or_else(|| failure("names no file".to_owned()))?
        .to_owned();
    debug_assert!(!name.is_empty(), "the socket names a file");
    let directory = private_directory(parent).map_err(failure)?;
    let lock = lock_socket_name(&directory, &name).map_err(failure)?;
    let address = anchored(&directory, &name).map_err(failure)?;
    debug_assert!(
        address.ends_with(&name),
        "the anchored address names the socket"
    );
    remove_dead_socket(&directory, &name, &address).map_err(failure)?;
    // Never replaces: a name taken since the probe fails here instead.
    let listener = std::os::unix::net::UnixListener::bind(&address)
        .map_err(|error| failure(format!("bind: {error}")))?;
    let bound = identify(&directory.descriptor, &name)
        .map_err(|error| failure(format!("inspect bound socket: {error}")))?;
    if !bound.file_type().is_socket() {
        return Err(failure("the bound name is no longer a socket".to_owned()));
    }
    rustix::fs::chmodat(
        directory.descriptor(),
        &name,
        rustix::fs::Mode::from_raw_mode(0o600),
        rustix::fs::AtFlags::empty(),
    )
    .map_err(|error| failure(format!("restrict: {error}")))?;
    let owned = Owned::new(&directory, name, &bound, None);
    Ok((listener, lock, owned))
}

/// The path that reaches `name` through the held `directory` descriptor
/// itself, for the calls that take a socket address path; refused when it
/// does not fit a Unix socket address.
fn anchored(directory: &Private, name: &std::ffi::OsStr) -> Result<std::path::PathBuf, String> {
    let descriptor = std::os::fd::AsRawFd::as_raw_fd(&*directory.descriptor);
    let path = std::path::Path::new(&format!("/proc/self/fd/{descriptor}")).join(name);
    let is_within_limit =
        u32::try_from(path.as_os_str().len()).is_ok_and(|length| length <= MAX_SOCKET_PATH_BYTES);
    if !is_within_limit {
        return Err(format!(
            "the anchored address {} exceeds a Unix socket address",
            path.display()
        ));
    }
    Ok(path)
}

/// What one probe of an existing socket found.
#[derive(Clone, Copy, PartialEq, Eq)]
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
enum Probe {
    /// A listener accepts, or is still accepting, connections.
    Listening,
    /// A connection was refused: nothing listens.
    Refused,
    /// The name vanished.
    Vanished,
}

/// Remove a socket already named `name` in `directory` only when it is this
/// user's, nothing listens on it (probed at `anchored`, the same name reached
/// through the held descriptor), and the name still refers to it after the
/// probe; the caller holds the startup lock. An absent or vanished name is
/// left for the non-replacing `bind`.
fn remove_dead_socket(
    directory: &Private,
    name: &std::ffi::OsStr,
    anchored: &std::path::Path,
) -> Result<(), String> {
    let existing = match identify(&directory.descriptor, name) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(format!("inspect: {error}")),
        Ok(existing) => existing,
    };
    let is_owned = existing.uid() == rustix::process::getuid().as_raw();
    if !existing.file_type().is_socket() {
        return Err("exists and is not a socket".to_owned());
    }
    if !is_owned {
        return Err("exists and is not owned by this user".to_owned());
    }
    debug_assert!(
        existing.file_type().is_socket(),
        "a checked name is a socket"
    );
    debug_assert!(is_owned, "the checked socket belongs to this user");
    match probe(anchored)? {
        Probe::Vanished => return Ok(()),
        Probe::Listening => {
            return Err(format!(
                "a live service listens on it: {}",
                std::io::Error::from(std::io::ErrorKind::AddrInUse)
            ));
        }
        Probe::Refused => {}
    }
    let probed = identify(&directory.descriptor, name);
    let is_same = probed
        .as_ref()
        .is_ok_and(|now| (now.dev(), now.ino()) == (existing.dev(), existing.ino()));
    if !is_same {
        return match probed {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(_) | Ok(_) => Err("the socket changed while it was probed".to_owned()),
        };
    }
    match rustix::fs::unlinkat(directory.descriptor(), name, rustix::fs::AtFlags::empty()) {
        Ok(()) | Err(rustix::io::Errno::NOENT) => Ok(()),
        Err(error) => Err(format!("remove dead socket: {error}")),
    }
}

/// Probe `socket` with one non-blocking connect: only a refused connection
/// proves nothing listens, and a vanished name proves nothing about the
/// next one.
fn probe(socket: &std::path::Path) -> Result<Probe, String> {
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
        Ok(()) | Err(rustix::io::Errno::AGAIN | rustix::io::Errno::INPROGRESS) => {
            Ok(Probe::Listening)
        }
        Err(rustix::io::Errno::CONNREFUSED) => Ok(Probe::Refused),
        Err(rustix::io::Errno::NOENT) => Ok(Probe::Vanished),
        Err(error) => Err(failed(error)),
    }
}

/// Create `directory` (and its missing parents) `0700`, or require an
/// existing one to be a real directory of this user with no group or world
/// permissions; the checks are made on the opened directory itself, which
/// is returned.
pub(super) fn private_directory(directory: &std::path::Path) -> Result<Private, String> {
    if !directory.exists() {
        std::fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(directory)
            .map_err(|error| format!("create directory: {error}"))?;
    }
    let descriptor = rustix::fs::open(
        directory,
        rustix::fs::OFlags::RDONLY
            | rustix::fs::OFlags::DIRECTORY
            | rustix::fs::OFlags::NOFOLLOW
            | rustix::fs::OFlags::CLOEXEC,
        rustix::fs::Mode::empty(),
    )
    .map_err(|error| format!("open directory: {error}"))?;
    let stat =
        rustix::fs::fstat(&descriptor).map_err(|error| format!("inspect directory: {error}"))?;
    let is_directory =
        rustix::fs::FileType::from_raw_mode(stat.st_mode) == rustix::fs::FileType::Directory;
    let is_owned = stat.st_uid == rustix::process::getuid().as_raw();
    let is_private = stat.st_mode & 0o077 == 0;
    if is_directory && is_owned && is_private {
        debug_assert!(is_directory, "an admitted directory is a directory");
        debug_assert!(
            is_private,
            "an admitted directory has no group or world bits"
        );
        return Ok(Private {
            descriptor: std::sync::Arc::new(descriptor),
            path: directory.to_path_buf(),
        });
    }
    Err("the directory must be a real 0700 directory owned by the daemon user".to_owned())
}

/// Take the exclusive startup lock for the socket `name` in `directory`.
fn lock_socket_name(directory: &Private, name: &std::ffi::OsStr) -> Result<std::fs::File, String> {
    let mut lock_name = name.to_owned();
    lock_name.push(".lock");
    debug_assert!(
        lock_name.len() > name.len(),
        "the lock name extends the socket name"
    );
    let fd = rustix::fs::openat(
        directory.descriptor(),
        &lock_name,
        rustix::fs::OFlags::RDWR
            | rustix::fs::OFlags::CREATE
            | rustix::fs::OFlags::NOFOLLOW
            | rustix::fs::OFlags::NONBLOCK
            | rustix::fs::OFlags::CLOEXEC,
        rustix::fs::Mode::from_raw_mode(0o600),
    )
    .map_err(|error| format!("open startup lock: {error}"))?;
    let file = std::fs::File::from(fd);
    let is_regular = file
        .metadata()
        .map_err(|error| format!("inspect startup lock: {error}"))?
        .file_type()
        .is_file();
    if !is_regular {
        return Err("its startup lock is not a regular file".to_owned());
    }
    debug_assert!(is_regular, "the startup lock is a regular file");
    match file.try_lock() {
        Ok(()) => Ok(file),
        Err(std::fs::TryLockError::WouldBlock) => {
            Err("a live daemon already holds this socket name".to_owned())
        }
        Err(std::fs::TryLockError::Error(error)) => Err(format!("lock startup lock: {error}")),
    }
}
