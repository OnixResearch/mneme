//! Deadline-bounded socket I/O shared by the Unix socket and HTTP transports.
//!
//! An exchange is bounded three ways: every read and write syscall times out
//! after [`DEADLINE`]; a [`Watchdog`] marks its [`Deadline`] as passed once
//! [`WORK_BUDGET`] has elapsed since it was armed, so work that is still
//! waiting (on the write queue, its answer, or another observation) stops and
//! answers with a bounded refusal; and the watchdog severs the connection once
//! [`DEADLINE`] has passed, however the time was spent. A peer that trickles
//! bytes therefore cannot hold a connection past one fixed overall deadline.
//! An engine call already running cannot be interrupted; it finishes and its
//! late answer is discarded with the severed connection. The watchdog waits on
//! a channel instead of reading a clock, so this shell needs no ambient clock.

/// Fixed overall deadline for one request and its response.
const DEADLINE: std::time::Duration = std::time::Duration::from_secs(30);

/// Time work may take before it must stop waiting and answer, leaving the
/// rest of [`DEADLINE`] to deliver that answer.
const WORK_BUDGET: std::time::Duration = std::time::Duration::from_secs(25);

/// A connection whose syscalls can be bounded and which can be severed.
pub(super) trait Timed: std::io::Read + std::io::Write + Send + Sized + 'static {
    /// Bound every later read and write syscall to [`DEADLINE`].
    fn bound(&self) -> std::io::Result<()>;
    /// Another handle on the same connection.
    fn duplicate(&self) -> std::io::Result<Self>;
    /// Shut the connection down in both directions.
    fn sever(&self) -> std::io::Result<()>;
}

impl Timed for std::os::unix::net::UnixStream {
    fn bound(&self) -> std::io::Result<()> {
        self.set_read_timeout(Some(DEADLINE))?;
        self.set_write_timeout(Some(DEADLINE))
    }

    fn duplicate(&self) -> std::io::Result<Self> {
        self.try_clone()
    }

    fn sever(&self) -> std::io::Result<()> {
        self.shutdown(std::net::Shutdown::Both)
    }
}

impl Timed for std::net::TcpStream {
    fn bound(&self) -> std::io::Result<()> {
        self.set_read_timeout(Some(DEADLINE))?;
        self.set_write_timeout(Some(DEADLINE))
    }

    fn duplicate(&self) -> std::io::Result<Self> {
        self.try_clone()
    }

    fn sever(&self) -> std::io::Result<()> {
        self.shutdown(std::net::Shutdown::Both)
    }
}

/// Whether one exchange's work budget has run out.
#[derive(Clone, Default)]
pub(super) struct Deadline(std::sync::Arc<std::sync::atomic::AtomicBool>);

impl Deadline {
    /// Whether work must stop waiting and answer now.
    pub(super) fn passed(&self) -> bool {
        self.0.load(std::sync::atomic::Ordering::Acquire)
    }

    /// Mark the budget spent.
    pub(super) fn expire(&self) {
        self.0.store(true, std::sync::atomic::Ordering::Release);
    }
}

/// Marks its [`Deadline`] passed once a budget elapses, unless dropped first.
pub(super) struct Timer {
    _finished: std::sync::mpsc::SyncSender<()>,
    deadline: Deadline,
}

impl Timer {
    /// Start counting `budget` down on a thread of its own.
    pub(super) fn start(budget: std::time::Duration) -> Result<Self, String> {
        let (finished, waiting) = std::sync::mpsc::sync_channel::<()>(0);
        let deadline = Deadline::default();
        let expiring = deadline.clone();
        std::thread::Builder::new()
            .name("mnemed-timer".to_owned())
            .spawn(move || {
                if let Err(std::sync::mpsc::RecvTimeoutError::Timeout) =
                    waiting.recv_timeout(budget)
                {
                    expiring.expire();
                }
            })
            .map_err(|error| format!("start timer: {error}"))?;
        Ok(Self {
            _finished: finished,
            deadline,
        })
    }

    /// Whether the budget has elapsed.
    pub(super) fn passed(&self) -> bool {
        self.deadline.passed()
    }
}

/// Severs its connection when [`DEADLINE`] passes before it is dropped.
pub(super) struct Watchdog {
    _finished: std::sync::mpsc::SyncSender<()>,
    deadline: Deadline,
}

impl Watchdog {
    /// Bound everything done on `stream` until the returned watchdog drops.
    pub(super) fn arm<S: Timed>(stream: &S) -> Result<Self, String> {
        stream
            .bound()
            .map_err(|error| format!("bound connection: {error}"))?;
        let handle = stream
            .duplicate()
            .map_err(|error| format!("watch connection: {error}"))?;
        let (finished, waiting) = std::sync::mpsc::sync_channel::<()>(0);
        let deadline = Deadline::default();
        let expiring = deadline.clone();
        std::thread::Builder::new()
            .name("mnemed-deadline".to_owned())
            .spawn(move || expire(&waiting, &expiring, &handle))
            .map_err(|error| format!("start deadline: {error}"))?;
        Ok(Self {
            _finished: finished,
            deadline,
        })
    }

    /// The work budget this watchdog enforces.
    pub(super) fn deadline(&self) -> Deadline {
        self.deadline.clone()
    }
}

/// Mark the work budget spent, then sever `handle`, unless the exchange
/// finishes (its sender drops) first.
fn expire<S: Timed>(waiting: &std::sync::mpsc::Receiver<()>, deadline: &Deadline, handle: &S) {
    let timed_out = |wait| {
        matches!(
            waiting.recv_timeout(wait),
            Err(std::sync::mpsc::RecvTimeoutError::Timeout)
        )
    };
    if !timed_out(WORK_BUDGET) {
        return;
    }
    deadline.expire();
    if timed_out(DEADLINE.saturating_sub(WORK_BUDGET))
        && let Err(error) = handle.sever()
        && error.kind() != std::io::ErrorKind::NotConnected
    {
        eprintln!("mnemed: sever expired connection: {error}");
    }
}

fn expired(error: &std::io::Error) -> bool {
    matches!(
        error.kind(),
        std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
    )
}

/// Read whatever arrives into `chunk`; the bytes read, empty when the peer
/// closed or the deadline cut it.
pub(super) fn read_some<'chunk, S: Timed>(
    stream: &mut S,
    chunk: &'chunk mut [u8],
) -> Result<&'chunk [u8], String> {
    loop {
        match stream.read(chunk) {
            Ok(read) => return Ok(chunk.get(..read).unwrap_or_default()),
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
            Err(error) if expired(&error) => return Err("deadline expired".to_owned()),
            Err(error) => return Err(format!("read: {error}")),
        }
    }
}

/// Write all of `bytes`.
pub(super) fn write_all<S: Timed>(stream: &mut S, bytes: &[u8]) -> Result<(), String> {
    let mut written = 0;
    while written < bytes.len() {
        match stream.write(&bytes[written..]) {
            Ok(0) => return Err("peer closed the connection".to_owned()),
            Ok(count) => written = written.saturating_add(count),
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
            Err(error) if expired(&error) => return Err("deadline expired".to_owned()),
            Err(error) => return Err(format!("write: {error}")),
        }
    }
    stream.flush().map_err(|error| format!("flush: {error}"))
}

/// Whether the kernel reports the peer as this process's own user.
#[cfg(any(target_os = "linux", target_os = "android"))]
pub(super) fn peer_is_owner(stream: &std::os::unix::net::UnixStream) -> bool {
    rustix::net::sockopt::socket_peercred(stream)
        .is_ok_and(|credentials| credentials.uid == rustix::process::getuid())
}

/// No kernel peer credentials on this platform: every peer is refused.
#[cfg(not(any(target_os = "linux", target_os = "android")))]
pub(super) fn peer_is_owner(_stream: &std::os::unix::net::UnixStream) -> bool {
    false
}
