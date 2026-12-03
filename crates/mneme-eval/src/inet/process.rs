//! Bounded execution of the pinned Noble executable as a separate process.
//!
//! Each call starts a fresh process in its own process group with a cleared
//! environment whose HOME and TMPDIR are a private directory the caller owns.
//! A deadline, a cancellation or an output cap stops the whole group. Output
//! readers are never joined while they may still block, so a stopped call
//! always returns. Standard error is drained and bounded but not retained.

/// How long to wait for both output streams after the process has ended.
const STREAM_WAIT: std::time::Duration = std::time::Duration::from_secs(1);
/// How long to sleep between checks of a running process.
const POLL_INTERVAL: std::time::Duration = std::time::Duration::from_millis(2);
/// Bytes read from a stream at a time.
const READ_CHUNK_BYTES: usize = 4096;

/// A finished or stopped Noble call.
pub(super) struct Invocation {
    pub(super) outcome: super::Outcome,
    pub(super) stdout: Vec<u8>,
    pub(super) exit_code: Option<i32>,
}

/// One Noble command: the executable, its arguments, the private directory
/// used as HOME and TMPDIR, its limits and an optional cancellation flag.
pub(super) struct Call<'a> {
    pub(super) executable: &'a std::path::Path,
    pub(super) arguments: &'a [std::ffi::OsString],
    pub(super) home: &'a std::path::Path,
    pub(super) limits: &'a super::protocol::Limits,
    pub(super) cancelled: Option<&'a std::sync::atomic::AtomicBool>,
}

struct Capture {
    bytes: Vec<u8>,
    is_overflowed: bool,
    has_read_failed: bool,
}

enum Stream {
    Output,
    Diagnostic,
}

/// Run one Noble call to completion, deadline, cancellation or output cap.
pub(super) fn invoke(call: &Call<'_>) -> Invocation {
    let started = super::clock::start();
    let mut command = std::process::Command::new(call.executable);
    command
        .args(call.arguments)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .env_clear()
        .env("HOME", call.home)
        .env("TMPDIR", call.home)
        .env("LC_ALL", "C");
    std::os::unix::process::CommandExt::process_group(&mut command, 0);
    let Ok(mut child) = command.spawn() else {
        return stopped(super::Outcome::Unavailable, None);
    };
    let Some(receiver) = start_readers(&mut child, call.limits.maximum_output_bytes) else {
        let status = stop_group(&mut child);
        return stopped(super::Outcome::Unknown, status);
    };
    let deadline = started + std::time::Duration::from_millis(call.limits.timeout_millis);
    let (status, stop) = wait_for_exit(&mut child, call.cancelled, deadline);
    let (output, diagnostic) = collect_streams(&receiver, &mut child);
    let outcome = if output.is_overflowed
        || diagnostic.is_overflowed
        || output.has_read_failed
        || diagnostic.has_read_failed
    {
        super::Outcome::Invalid
    } else {
        stop.unwrap_or_else(|| classify_exit_code(status.and_then(|status| status.code())))
    };
    Invocation {
        outcome,
        stdout: output.bytes,
        exit_code: status.and_then(|status| status.code()),
    }
}

fn stopped(outcome: super::Outcome, status: Option<std::process::ExitStatus>) -> Invocation {
    Invocation {
        outcome,
        stdout: Vec::new(),
        exit_code: status.and_then(|status| status.code()),
    }
}

/// Start one reader thread per output stream; `None` when either cannot start.
fn start_readers(
    child: &mut std::process::Child,
    maximum: usize,
) -> Option<std::sync::mpsc::Receiver<(Stream, Capture)>> {
    let output = child.stdout.take()?;
    let diagnostic = child.stderr.take()?;
    let (sender, receiver) = std::sync::mpsc::sync_channel(2);
    let diagnostic_sender = sender.clone();
    spawn_reader("mneme-inet-stdout", Stream::Output, output, maximum, sender)?;
    spawn_reader(
        "mneme-inet-stderr",
        Stream::Diagnostic,
        diagnostic,
        maximum,
        diagnostic_sender,
    )?;
    Some(receiver)
}

fn spawn_reader<R: std::io::Read + Send + 'static>(
    name: &str,
    stream: Stream,
    reader: R,
    maximum: usize,
    sender: std::sync::mpsc::SyncSender<(Stream, Capture)>,
) -> Option<()> {
    std::thread::Builder::new()
        .name(name.to_owned())
        .spawn(move || {
            // Whether the invoker was still listening; it stops once it has
            // given up on this stream.
            sender.send((stream, capture(reader, maximum))).is_ok()
        })
        .ok()
        .map(|_handle| ())
}

fn capture<R: std::io::Read>(mut reader: R, maximum: usize) -> Capture {
    let mut bytes = Vec::with_capacity(maximum.min(READ_CHUNK_BYTES));
    let mut buffer = [0_u8; READ_CHUNK_BYTES];
    let mut is_overflowed = false;
    loop {
        match reader.read(&mut buffer) {
            Ok(0) => break,
            Ok(count) => {
                let retained = maximum.saturating_sub(bytes.len()).min(count);
                bytes.extend_from_slice(&buffer[..retained]);
                is_overflowed |= retained != count;
            }
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
            Err(_) => {
                return Capture {
                    bytes,
                    is_overflowed,
                    has_read_failed: true,
                };
            }
        }
    }
    Capture {
        bytes,
        is_overflowed,
        has_read_failed: false,
    }
}

/// Wait for the process to exit, or stop its group at the deadline or on
/// cancellation; the second value names why the call was stopped.
fn wait_for_exit(
    child: &mut std::process::Child,
    cancelled: Option<&std::sync::atomic::AtomicBool>,
    deadline: std::time::Instant,
) -> (Option<std::process::ExitStatus>, Option<super::Outcome>) {
    loop {
        if cancelled.is_some_and(|flag| flag.load(std::sync::atomic::Ordering::Acquire)) {
            return (stop_group(child), Some(super::Outcome::Cancelled));
        }
        if super::clock::has_passed(deadline) {
            return (stop_group(child), Some(super::Outcome::Timeout));
        }
        match child.try_wait() {
            Ok(Some(status)) => return (Some(status), None),
            Ok(None) => std::thread::sleep(POLL_INTERVAL),
            Err(_) => return (stop_group(child), Some(super::Outcome::Unknown)),
        }
    }
}

/// Collect both streams, stopping the group if they stay open after the
/// process ended; an uncollected stream counts as a failed read.
fn collect_streams(
    receiver: &std::sync::mpsc::Receiver<(Stream, Capture)>,
    child: &mut std::process::Child,
) -> (Capture, Capture) {
    let mut output = None;
    let mut diagnostic = None;
    while output.is_none() || diagnostic.is_none() {
        match receiver.recv_timeout(STREAM_WAIT) {
            Ok((Stream::Output, capture)) => output = Some(capture),
            Ok((Stream::Diagnostic, capture)) => diagnostic = Some(capture),
            Err(_) => {
                // A process outliving its streams' wait is stopped; its exit
                // status was already taken, so this one is not needed.
                let _late_status = stop_group(child);
                break;
            }
        }
    }
    let unread = || Capture {
        bytes: Vec::new(),
        is_overflowed: false,
        has_read_failed: true,
    };
    (
        output.unwrap_or_else(unread),
        diagnostic.unwrap_or_else(unread),
    )
}

/// Kill the child's whole process group, then reap the child.
fn stop_group(child: &mut std::process::Child) -> Option<std::process::ExitStatus> {
    let group = i32::try_from(child.id())
        .ok()
        .and_then(rustix::process::Pid::from_raw);
    let is_group_killed = group.is_some_and(|group| {
        rustix::process::kill_process_group(group, rustix::process::Signal::KILL).is_ok()
    });
    if !is_group_killed && child.kill().is_err() {
        return child.try_wait().ok().flatten();
    }
    child.wait().ok()
}

/// Noble's exit codes: 0 normal, 1 invalid, 2 refused, 4 unsupported,
/// 5 exhausted. Exit 2 is refined from Noble's failure line by the caller.
pub(super) fn classify_exit_code(code: Option<i32>) -> super::Outcome {
    match code {
        Some(0) => super::Outcome::Complete,
        Some(1) => super::Outcome::Invalid,
        Some(2) => super::Outcome::Refused,
        Some(4) => super::Outcome::Unsupported,
        Some(5) => super::Outcome::Exhausted,
        Some(_) | None => super::Outcome::Unknown,
    }
}
