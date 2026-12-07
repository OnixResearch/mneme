//! A bounded run of this same `mneme` binary for one relay operation.
//!
//! Datalog queries and curator dispatch reuse the exact CLI code paths
//! (`memory query`, `memory discover-relations`) in a child process, so the
//! relay enforces a hard wall-clock deadline by killing the child, caps the
//! bytes it accepts back, and never lets an engine failure take the relay down.
//!
//! The child starts from an empty environment plus [`ENVIRONMENT_ALLOWLIST`]:
//! it reads only its argv and the workspace, so nothing the relay inherited
//! (credentials, proxies, loader variables) reaches it. A failed child is
//! reported to the peer as a stable [`Diagnostic`] code; its stderr goes only
//! to the relay's own log.

use std::io::Read as _;

const POLL_INTERVAL: std::time::Duration = std::time::Duration::from_millis(10);
const MAX_STDERR_BYTES: usize = 4_096;
/// The only variables passed through: the temporary directory SQLite and the
/// engine may use, and the time zone. Nothing else is required.
const ENVIRONMENT_ALLOWLIST: [&str; 2] = ["TMPDIR", "TZ"];

/// Why a bounded child produced no answer, as reported to the peer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub(super) enum Diagnostic {
    SpawnFailed,
    DeadlineExceeded,
    Failed,
    OutputTooLarge,
    OutputInvalid,
}

impl Diagnostic {
    pub(super) fn code(self) -> &'static str {
        match self {
            Self::SpawnFailed => "child-spawn-failed",
            Self::DeadlineExceeded => "child-deadline-exceeded",
            Self::Failed => "child-failed",
            Self::OutputTooLarge => "child-output-too-large",
            Self::OutputInvalid => "child-output-invalid",
        }
    }
}

impl std::fmt::Display for Diagnostic {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "bounded child failed ({})", self.code())
    }
}

/// Bounds on one child run.
#[derive(Clone, Copy)]
pub(super) struct Bounds {
    pub(super) timeout: std::time::Duration,
    pub(super) max_stdout_bytes: usize,
}

/// Run `mneme <args>` under `bounds` and return its stdout as JSON.
pub(super) fn run_json(
    args: &[std::ffi::OsString],
    bounds: Bounds,
) -> Result<serde_json::Value, Diagnostic> {
    let stdout = run(args, bounds)?;
    serde_json::from_slice(&stdout).map_err(|error| {
        eprintln!("aspen relay: child output is not JSON: {error}");
        Diagnostic::OutputInvalid
    })
}

fn spawn(args: &[std::ffi::OsString]) -> Result<std::process::Child, Diagnostic> {
    let executable = std::env::current_exe().map_err(|error| {
        eprintln!("aspen relay: locate mneme binary: {error}");
        Diagnostic::SpawnFailed
    })?;
    let mut command = std::process::Command::new(executable);
    command.env_clear();
    command.envs(allowed_environment());
    command
        .args(args)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .map_err(|error| {
            eprintln!("aspen relay: spawn bounded child: {error}");
            Diagnostic::SpawnFailed
        })
}

#[allow(unknown_lints, ambient_env)] // the child environment is exactly this allowlist, read from the relay process
fn allowed_environment() -> impl Iterator<Item = (&'static str, std::ffi::OsString)> {
    ENVIRONMENT_ALLOWLIST
        .iter()
        .filter_map(|name| std::env::var_os(name).map(|value| (*name, value)))
}

fn run(args: &[std::ffi::OsString], bounds: Bounds) -> Result<Vec<u8>, Diagnostic> {
    let mut child = spawn(args)?;
    let (stdout, stderr) = take_pipes(&mut child)?;
    let max_stdout_bytes = bounds.max_stdout_bytes;
    let stdout_reader = std::thread::spawn(move || read_capped(stdout, max_stdout_bytes));
    let stderr_reader = std::thread::spawn(move || read_capped(stderr, MAX_STDERR_BYTES));
    let status = wait_until(&mut child, bounds.timeout);
    let stdout = join_reader(stdout_reader)?;
    let stderr = join_reader(stderr_reader)?;
    let status = status?;
    check_output(status, stdout, stderr, max_stdout_bytes)
}

fn take_pipes(
    child: &mut std::process::Child,
) -> Result<(std::process::ChildStdout, std::process::ChildStderr), Diagnostic> {
    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    let (Some(stdout), Some(stderr)) = (stdout, stderr) else {
        stop(child);
        eprintln!("aspen relay: bounded child has no output pipes");
        return Err(Diagnostic::SpawnFailed);
    };
    Ok((stdout, stderr))
}

fn check_output(
    status: std::process::ExitStatus,
    stdout: Captured,
    stderr: Captured,
    max_stdout_bytes: usize,
) -> Result<Vec<u8>, Diagnostic> {
    if !status.success() {
        eprintln!(
            "aspen relay: child exited with {status}: {}",
            String::from_utf8_lossy(&stderr.bytes).trim()
        );
        return Err(Diagnostic::Failed);
    }
    if stdout.has_overflowed {
        eprintln!(
            "aspen relay: child output exceeds {} bytes",
            max_stdout_bytes
        );
        return Err(Diagnostic::OutputTooLarge);
    }
    Ok(stdout.bytes)
}

fn wait_until(
    child: &mut std::process::Child,
    timeout: std::time::Duration,
) -> Result<std::process::ExitStatus, Diagnostic> {
    let Some(deadline) = crate::clock::monotonic_now().checked_add(timeout) else {
        stop(child);
        return Err(Diagnostic::DeadlineExceeded);
    };
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Ok(status),
            Ok(None) => {}
            Err(error) => return Err(wait_failed(child, error)),
        }
        if crate::clock::monotonic_now() >= deadline {
            return Err(deadline_exceeded(child, timeout));
        }
        std::thread::sleep(POLL_INTERVAL);
    }
}

fn wait_failed(child: &mut std::process::Child, error: std::io::Error) -> Diagnostic {
    stop(child);
    eprintln!("aspen relay: wait for child: {error}");
    Diagnostic::Failed
}

fn deadline_exceeded(child: &mut std::process::Child, timeout: std::time::Duration) -> Diagnostic {
    stop(child);
    eprintln!(
        "aspen relay: child exceeded its {} ms deadline and was killed",
        timeout.as_millis()
    );
    Diagnostic::DeadlineExceeded
}

/// Kill and reap a child; a child that already exited is not an error.
fn stop(child: &mut std::process::Child) {
    if let Err(error) = child.kill() {
        eprintln!("aspen relay: kill bounded child: {error}");
    }
    if let Err(error) = child.wait() {
        eprintln!("aspen relay: reap bounded child: {error}");
    }
}

struct Captured {
    bytes: Vec<u8>,
    has_overflowed: bool,
}

/// Keep at most `cap` bytes and drain the rest, so the child never blocks on
/// a full pipe while the relay waits for it.
fn read_capped(reader: impl std::io::Read, cap: usize) -> std::io::Result<Captured> {
    let max_read_bytes = u64::try_from(cap)
        .map_err(std::io::Error::other)?
        .saturating_add(1);
    let mut limited = reader.take(max_read_bytes);
    let mut bytes = Vec::new();
    limited.read_to_end(&mut bytes)?;
    let has_overflowed = bytes.len() > cap;
    bytes.truncate(cap);
    let mut rest = limited.into_inner();
    std::io::copy(&mut rest, &mut std::io::sink())?;
    Ok(Captured {
        bytes,
        has_overflowed,
    })
}

fn join_reader(
    handle: std::thread::JoinHandle<std::io::Result<Captured>>,
) -> Result<Captured, Diagnostic> {
    handle
        .join()
        .map_err(|_| {
            eprintln!("aspen relay: child output reader stopped unexpectedly");
            Diagnostic::Failed
        })?
        .map_err(|error| {
            eprintln!("aspen relay: read child output: {error}");
            Diagnostic::Failed
        })
}
