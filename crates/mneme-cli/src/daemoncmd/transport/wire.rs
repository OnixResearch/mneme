//! Deadline-bounded socket I/O shared by the Unix socket and HTTP transports.
//!
//! An exchange is bounded three ways: every read and write syscall times out
//! after [`DEADLINE`]; a [`Watchdog`] marks its [`Deadline`] as passed once
//! [`WORK_BUDGET`] has elapsed since it was armed, so work that is still
//! waiting (on the write queue, its answer, or another observation) stops and
//! answers with a bounded refusal (a queued write registered with that
//! deadline is expired by the watchdog itself, on the job state its writer
//! starts it with); and the watchdog severs the connection once
//! [`DEADLINE`] has passed, however the time was spent. A peer that trickles
//! bytes therefore cannot hold a connection past one fixed overall deadline.
//! An engine call already running cannot be interrupted; it finishes and its
//! late answer is discarded with the severed connection. The watchdog waits on
//! a channel instead of reading a clock, so this shell needs no ambient clock,
//! and its thread is joined when the watchdog drops.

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

/// A queued job that has not started and has not expired.
const QUEUED: u8 = 0;
/// A queued job its executor started: it may take effect.
const STARTED: u8 = 1;
/// A queued job whose budget passed before it started: it never runs.
const EXPIRED: u8 = 2;

/// The one decision a queued job's start and its expiry compete for with a
/// single compare-and-swap: exactly one of them wins.
#[derive(Debug)]
pub(super) struct Job(std::sync::atomic::AtomicU8);

impl Job {
    /// A job waiting to start.
    pub(super) const fn queued() -> Self {
        Self(std::sync::atomic::AtomicU8::new(QUEUED))
    }

    /// The executor's side: start the job unless it expired first.
    pub(super) fn start(&self) -> bool {
        self.settle(STARTED)
    }

    /// The expiring side: expire the job unless it started first.
    pub(super) fn expire(&self) -> bool {
        self.settle(EXPIRED)
    }

    /// Whether the job was started (and so may have taken effect).
    pub(super) fn is_started(&self) -> bool {
        self.0.load(std::sync::atomic::Ordering::Acquire) == STARTED
    }

    /// Whether the job expired (by whichever side won): it never runs.
    pub(super) fn is_expired(&self) -> bool {
        self.0.load(std::sync::atomic::Ordering::Acquire) == EXPIRED
    }

    /// Move a queued job to `outcome`; whether this call decided it.
    fn settle(&self, outcome: u8) -> bool {
        debug_assert_ne!(outcome, QUEUED, "a job only leaves the queued state");
        let settled = self.0.compare_exchange(
            QUEUED,
            outcome,
            std::sync::atomic::Ordering::AcqRel,
            std::sync::atomic::Ordering::Acquire,
        );
        debug_assert_ne!(
            self.0.load(std::sync::atomic::Ordering::Acquire),
            QUEUED,
            "a decided job never returns to the queue"
        );
        settled.is_ok()
    }
}

/// The shared state behind one [`Deadline`].
#[derive(Default)]
struct Budget {
    passed: std::sync::atomic::AtomicBool,
    /// The queued job the expiry must withdraw, when one waits.
    job: std::sync::Mutex<Option<std::sync::Arc<Job>>>,
}

/// Whether one exchange's work budget has run out.
///
/// Expiring the budget also expires the queued [`Job`] registered with it, on
/// the same atomic the job's executor starts it with, so the expiry that
/// actually fires is one side of that job's single decision. The job is
/// settled, and the budget only then marked spent, under the registration
/// lock, so no observer sees the budget spent while its job is still queued.
#[derive(Clone, Default)]
pub(super) struct Deadline(std::sync::Arc<Budget>);

impl Deadline {
    /// Whether work must stop waiting and answer now.
    pub(super) fn passed(&self) -> bool {
        self.0.passed.load(std::sync::atomic::Ordering::Acquire)
    }

    /// Expire the registered job if still queued, then mark the budget spent,
    /// both under the registration lock.
    pub(super) fn expire(&self) {
        let registered = self.registered();
        if let Some(job) = registered.as_deref() {
            let _decided = job.expire();
        }
        self.0
            .passed
            .store(true, std::sync::atomic::Ordering::Release);
        drop(registered);
    }

    /// Register `job` as the one this budget's expiry withdraws; a budget
    /// that already passed expires it now.
    pub(super) fn register(&self, job: &std::sync::Arc<Job>) {
        let mut registered = self.registered();
        *registered = Some(std::sync::Arc::clone(job));
        // The flag is only ever set under this lock, so either the expiry
        // already ran (and this sees the flag) or it will see this job.
        if self.passed() {
            let _decided = job.expire();
        }
        drop(registered);
    }

    fn registered(&self) -> std::sync::MutexGuard<'_, Option<std::sync::Arc<Job>>> {
        self.0
            .job
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

/// A thread that ends once its `finished` sender drops, joined when this
/// drops so no timer outlives the exchange it bounds.
struct Countdown {
    finished: Option<std::sync::mpsc::SyncSender<()>>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Countdown {
    /// Run `wait` on a thread named `name` until it returns or `finished`
    /// drops.
    fn spawn(
        name: &str,
        wait: impl FnOnce(&std::sync::mpsc::Receiver<()>) + Send + 'static,
    ) -> Result<Self, String> {
        let (finished, waiting) = std::sync::mpsc::sync_channel::<()>(0);
        let thread = std::thread::Builder::new()
            .name(name.to_owned())
            .spawn(move || wait(&waiting))
            .map_err(|error| format!("start {name}: {error}"))?;
        Ok(Self {
            finished: Some(finished),
            thread: Some(thread),
        })
    }
}

impl Drop for Countdown {
    fn drop(&mut self) {
        // Disconnecting first wakes the thread, so the join is immediate.
        drop(self.finished.take());
        if let Some(thread) = self.thread.take()
            && thread.join().is_err()
        {
            eprintln!("mnemed: a deadline thread stopped abnormally");
        }
    }
}

/// Marks its [`Deadline`] passed once a budget elapses, unless dropped first.
pub(super) struct Timer {
    _countdown: Countdown,
    deadline: Deadline,
}

impl Timer {
    /// Start counting `budget` down on a thread of its own.
    pub(super) fn start(budget: std::time::Duration) -> Result<Self, String> {
        let deadline = Deadline::default();
        let expiring = deadline.clone();
        let countdown = Countdown::spawn("mnemed-timer", move |waiting| {
            if let Err(std::sync::mpsc::RecvTimeoutError::Timeout) = waiting.recv_timeout(budget) {
                expiring.expire();
            }
        })?;
        Ok(Self {
            _countdown: countdown,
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
    _countdown: Countdown,
    deadline: Deadline,
}

impl Watchdog {
    /// Bound everything done on `stream` until the returned watchdog drops.
    pub(super) fn arm<S: Timed>(stream: &S) -> Result<Self, String> {
        Self::arm_within(stream, WORK_BUDGET, DEADLINE)
    }

    /// Arm with `work` before the budget passes and `total` before severing.
    fn arm_within<S: Timed>(
        stream: &S,
        work: std::time::Duration,
        total: std::time::Duration,
    ) -> Result<Self, String> {
        debug_assert!(work <= total, "work ends before the connection is severed");
        debug_assert!(
            total.saturating_sub(work) <= total,
            "the delivery wait fits the total budget"
        );
        stream
            .bound()
            .map_err(|error| format!("bound connection: {error}"))?;
        let handle = stream
            .duplicate()
            .map_err(|error| format!("watch connection: {error}"))?;
        let deadline = Deadline::default();
        let expiring = deadline.clone();
        let countdown = Countdown::spawn("mnemed-deadline", move |waiting| {
            expire(
                waiting,
                &expiring,
                &handle,
                (work, total.saturating_sub(work)),
            );
        })?;
        Ok(Self {
            _countdown: countdown,
            deadline,
        })
    }

    /// The work budget this watchdog enforces.
    pub(super) fn deadline(&self) -> Deadline {
        self.deadline.clone()
    }
}

/// Mark the work budget spent (expiring a queued job registered with it),
/// then sever `handle` after the delivery allowance, unless the exchange
/// finishes (its sender drops) first.
fn expire<S: Timed>(
    waiting: &std::sync::mpsc::Receiver<()>,
    deadline: &Deadline,
    handle: &S,
    (work, delivery): (std::time::Duration, std::time::Duration),
) {
    let timed_out = |wait| {
        matches!(
            waiting.recv_timeout(wait),
            Err(std::sync::mpsc::RecvTimeoutError::Timeout)
        )
    };
    if !timed_out(work) {
        return;
    }
    deadline.expire();
    if timed_out(delivery)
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

#[cfg(test)]
#[path = "wire/tests.rs"]
mod tests;
