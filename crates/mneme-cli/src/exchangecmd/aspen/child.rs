//! A bounded run of this same `mneme` binary for one relay operation.
//!
//! Datalog queries and curator dispatch reuse the exact CLI code paths
//! (`memory query`, `memory discover-relations`) in a child process, so the
//! relay enforces a hard wall-clock deadline by killing the child, caps the
//! bytes it accepts back, and never lets an engine failure take the relay down.

use std::io::Read as _;

const POLL_INTERVAL: std::time::Duration = std::time::Duration::from_millis(10);
const MAX_STDERR_BYTES: usize = 4_096;

/// Bounds on one child run.
#[derive(Clone, Copy)]
pub(super) struct ChildBounds {
    pub(super) timeout: std::time::Duration,
    pub(super) max_stdout_bytes: usize,
}

/// Run `mneme <args>` under `bounds` and return its stdout as JSON.
pub(super) fn run_json(
    args: &[std::ffi::OsString],
    bounds: ChildBounds,
) -> Result<serde_json::Value, String> {
    let stdout = run(args, bounds)?;
    serde_json::from_slice(&stdout).map_err(|error| format!("child output is not JSON: {error}"))
}

fn run(args: &[std::ffi::OsString], bounds: ChildBounds) -> Result<Vec<u8>, String> {
    let executable =
        std::env::current_exe().map_err(|error| format!("locate mneme binary: {error}"))?;
    let mut child = std::process::Command::new(executable)
        .args(args)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .map_err(|error| format!("spawn bounded child: {error}"))?;
    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    let (Some(stdout), Some(stderr)) = (stdout, stderr) else {
        stop(&mut child);
        return Err("bounded child has no output pipes".to_owned());
    };
    let max_stdout = bounds.max_stdout_bytes;
    let stdout_reader = std::thread::spawn(move || read_capped(stdout, max_stdout));
    let stderr_reader = std::thread::spawn(move || read_capped(stderr, MAX_STDERR_BYTES));
    let status = wait_until(&mut child, bounds.timeout);
    let stdout = join_reader(stdout_reader)?;
    let stderr = join_reader(stderr_reader)?;
    let status = status?;
    if !status.success() {
        return Err(format!(
            "child exited with {status}: {}",
            String::from_utf8_lossy(&stderr.bytes).trim()
        ));
    }
    if stdout.overflowed {
        return Err(format!(
            "child output exceeds {} bytes",
            bounds.max_stdout_bytes
        ));
    }
    Ok(stdout.bytes)
}

fn wait_until(
    child: &mut std::process::Child,
    timeout: std::time::Duration,
) -> Result<std::process::ExitStatus, String> {
    let deadline = std::time::Instant::now()
        .checked_add(timeout)
        .ok_or_else(|| "child deadline overflows".to_owned())?;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Ok(status),
            Ok(None) => {}
            Err(error) => {
                stop(child);
                return Err(format!("wait for child: {error}"));
            }
        }
        if std::time::Instant::now() >= deadline {
            stop(child);
            return Err(format!(
                "child exceeded its {} ms deadline and was killed",
                timeout.as_millis()
            ));
        }
        std::thread::sleep(POLL_INTERVAL);
    }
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
    overflowed: bool,
}

/// Keep at most `cap` bytes and drain the rest, so the child never blocks on
/// a full pipe while the relay waits for it.
fn read_capped(reader: impl std::io::Read, cap: usize) -> std::io::Result<Captured> {
    let limit = u64::try_from(cap).unwrap_or(u64::MAX).saturating_add(1);
    let mut limited = reader.take(limit);
    let mut bytes = Vec::new();
    limited.read_to_end(&mut bytes)?;
    let overflowed = bytes.len() > cap;
    bytes.truncate(cap);
    let mut rest = limited.into_inner();
    std::io::copy(&mut rest, &mut std::io::sink())?;
    Ok(Captured { bytes, overflowed })
}

fn join_reader(
    handle: std::thread::JoinHandle<std::io::Result<Captured>>,
) -> Result<Captured, String> {
    handle
        .join()
        .map_err(|_| "child output reader stopped unexpectedly".to_owned())?
        .map_err(|error| format!("read child output: {error}"))
}
