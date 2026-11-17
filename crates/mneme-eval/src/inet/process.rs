pub(crate) struct Invocation {
    pub(crate) outcome: super::Outcome,
    pub(crate) stdout: Vec<u8>,
    pub(crate) diagnostic_sha256: Option<String>,
    pub(crate) exit_code: Option<i32>,
}

struct Capture {
    bytes: Vec<u8>,
    overflowed: bool,
    read_failed: bool,
}

enum Stream {
    StandardOutput,
    StandardError,
}

pub(crate) fn invoke(
    executable: &std::path::Path,
    arguments: &[std::ffi::OsString],
    limits: &super::Limits,
    cancelled: Option<&std::sync::atomic::AtomicBool>,
) -> Invocation {
    let started = std::time::Instant::now();
    let mut command = std::process::Command::new(executable);
    command
        .args(arguments)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .env_clear()
        .env("HOME", std::env::temp_dir())
        .env("TMPDIR", std::env::temp_dir())
        .env("TMP", std::env::temp_dir())
        .env("LC_ALL", "C");
    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(_) => return finish(super::Outcome::Unavailable, Vec::new(), None, None),
    };
    let Some(stdout) = child.stdout.take() else {
        return terminate(child, super::Outcome::Unknown);
    };
    let Some(stderr) = child.stderr.take() else {
        return terminate(child, super::Outcome::Unknown);
    };
    let (sender, receiver) = std::sync::mpsc::sync_channel(2);
    let output_limit = limits.maximum_output_bytes;
    let stdout_sender = sender.clone();
    let stdout_worker = std::thread::spawn(move || {
        let _ = stdout_sender.send((Stream::StandardOutput, capture(stdout, output_limit)));
    });
    let stderr_worker = std::thread::spawn(move || {
        let _ = sender.send((Stream::StandardError, capture(stderr, output_limit)));
    });
    let deadline = started + std::time::Duration::from_millis(limits.timeout_millis);
    let mut termination = super::Outcome::Complete;
    let status = loop {
        if cancelled.is_some_and(|token| token.load(std::sync::atomic::Ordering::Acquire)) {
            termination = super::Outcome::Cancelled;
            break stop_child(&mut child);
        }
        if std::time::Instant::now() >= deadline {
            termination = super::Outcome::Timeout;
            break stop_child(&mut child);
        }
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) => std::thread::sleep(std::time::Duration::from_millis(2)),
            Err(_) => {
                termination = super::Outcome::Unknown;
                break stop_child(&mut child);
            }
        }
    };
    let (out, err, output_failed) = collect_captures(&receiver);
    let _ = stdout_worker.join();
    let _ = stderr_worker.join();
    if output_failed {
        termination = super::Outcome::Invalid;
    } else if termination == super::Outcome::Complete {
        termination = classify_status(status.as_ref());
    }
    if out.overflowed || err.overflowed || out.read_failed || err.read_failed {
        termination = super::Outcome::Invalid;
    }
    let diagnostic_sha256 = (!err.bytes.is_empty()).then(|| digest(&err.bytes));
    finish(
        termination,
        out.bytes,
        diagnostic_sha256,
        status.as_ref().and_then(std::process::ExitStatus::code),
    )
}

fn capture<R: std::io::Read>(mut reader: R, maximum: usize) -> Capture {
    let mut bytes = Vec::with_capacity(maximum.min(8192));
    let mut buffer = [0u8; 4096];
    let mut overflowed = false;
    let mut read_failed = false;
    loop {
        match reader.read(&mut buffer) {
            Ok(0) => break,
            Ok(count) => {
                let remaining = maximum.saturating_sub(bytes.len());
                let retained = remaining.min(count);
                bytes.extend_from_slice(&buffer[..retained]);
                overflowed |= retained != count;
            }
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
            Err(_) => {
                read_failed = true;
                break;
            }
        }
    }
    Capture {
        bytes,
        overflowed,
        read_failed,
    }
}

fn collect_captures(
    receiver: &std::sync::mpsc::Receiver<(Stream, Capture)>,
) -> (Capture, Capture, bool) {
    let mut stdout = Capture {
        bytes: Vec::new(),
        overflowed: false,
        read_failed: false,
    };
    let mut stderr = Capture {
        bytes: Vec::new(),
        overflowed: false,
        read_failed: false,
    };
    let mut seen_stdout = false;
    let mut seen_stderr = false;
    for _ in 0..2 {
        match receiver.recv_timeout(std::time::Duration::from_secs(1)) {
            Ok((Stream::StandardOutput, capture)) => {
                stdout = capture;
                seen_stdout = true;
            }
            Ok((Stream::StandardError, capture)) => {
                stderr = capture;
                seen_stderr = true;
            }
            Err(_) => break,
        }
    }
    (stdout, stderr, !(seen_stdout && seen_stderr))
}

fn stop_child(child: &mut std::process::Child) -> Option<std::process::ExitStatus> {
    let _ = child.kill();
    child.wait().ok()
}

fn terminate(mut child: std::process::Child, outcome: super::Outcome) -> Invocation {
    let status = stop_child(&mut child);
    finish(
        outcome,
        Vec::new(),
        None,
        status.as_ref().and_then(std::process::ExitStatus::code),
    )
}

fn classify_status(status: Option<&std::process::ExitStatus>) -> super::Outcome {
    classify_exit_code(status.and_then(std::process::ExitStatus::code))
}

fn classify_exit_code(code: Option<i32>) -> super::Outcome {
    match code {
        Some(0) => super::Outcome::Complete,
        Some(2) => super::Outcome::Refused,
        Some(4) => super::Outcome::Unsupported,
        Some(5) => super::Outcome::Exhausted,
        Some(1) => super::Outcome::Invalid,
        _ => super::Outcome::Unknown,
    }
}

fn finish(
    outcome: super::Outcome,
    stdout: Vec<u8>,
    diagnostic_sha256: Option<String>,
    exit_code: Option<i32>,
) -> Invocation {
    Invocation {
        outcome,
        stdout,
        diagnostic_sha256,
        exit_code,
    }
}

fn digest(bytes: &[u8]) -> String {
    format!(
        "sha256:{}",
        mneme_core::ContentDigest::of_source_bytes(bytes).to_hex()
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exit_classes_keep_refusal_and_execution_failures_distinct() {
        assert_eq!(classify_exit_code(Some(0)), super::super::Outcome::Complete);
        assert_eq!(classify_exit_code(Some(2)), super::super::Outcome::Refused);
        assert_eq!(
            classify_exit_code(Some(4)),
            super::super::Outcome::Unsupported
        );
        assert_eq!(
            classify_exit_code(Some(5)),
            super::super::Outcome::Exhausted
        );
        assert_eq!(classify_exit_code(Some(1)), super::super::Outcome::Invalid);
        assert_eq!(
            classify_exit_code(Some(127)),
            super::super::Outcome::Unknown
        );
        assert_eq!(classify_exit_code(None), super::super::Outcome::Unknown);
    }
}
