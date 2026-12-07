//! Deadline-bounded socket I/O shared by the Unix socket and HTTP transports.
//!
//! An exchange is bounded twice: every read and write syscall times out after
//! [`DEADLINE`], and a [`Watchdog`] severs the connection once [`DEADLINE`]
//! has passed since it was armed, however the time was spent. A peer that
//! trickles bytes therefore cannot hold a connection past one fixed overall
//! deadline. The watchdog waits on a channel instead of reading a clock, so
//! this shell needs no ambient clock of its own.

/// Fixed overall deadline for one request and its response.
const DEADLINE: std::time::Duration = std::time::Duration::from_secs(30);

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

/// Severs its connection when [`DEADLINE`] passes before it is dropped.
pub(super) struct Watchdog {
    _finished: std::sync::mpsc::SyncSender<()>,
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
        std::thread::Builder::new()
            .name("mnemed-deadline".to_owned())
            .spawn(move || expire(&waiting, &handle))
            .map_err(|error| format!("start deadline: {error}"))?;
        Ok(Self {
            _finished: finished,
        })
    }
}

/// Sever `handle` unless the exchange finishes (its sender drops) in time.
fn expire<S: Timed>(waiting: &std::sync::mpsc::Receiver<()>, handle: &S) {
    if let Err(std::sync::mpsc::RecvTimeoutError::Timeout) = waiting.recv_timeout(DEADLINE)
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

/// Read whatever arrives; `Ok(0)` means the peer closed or the deadline cut it.
pub(super) fn read_some<S: Timed>(stream: &mut S, chunk: &mut [u8]) -> Result<usize, String> {
    loop {
        match stream.read(chunk) {
            Ok(read) => return Ok(read),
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
