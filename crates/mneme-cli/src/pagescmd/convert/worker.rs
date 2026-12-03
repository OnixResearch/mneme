//! Bounded external tool effects: discovery, version probes, and capped capture.

const MAX_TOOL_SECONDS: u64 = 60;
const MAX_TEXT_BYTES: usize = 16 * 1024 * 1024;
const MAX_INFO_BYTES: usize = 256 * 1024;
const MAX_HTML_BYTES: usize = 16 * 1024 * 1024;
const POLL_INTERVAL: std::time::Duration = std::time::Duration::from_millis(10);

/// Captured `pdftotext` output and the metadata probed alongside it.
pub(super) struct TextMaterials {
    pub(super) raw_bytes: Vec<u8>,
    pub(super) version: String,
    pub(super) meta_title: Option<String>,
    pub(super) authors: Vec<String>,
}

pub(super) fn pdftotext_materials(pdf_bytes: &[u8]) -> Result<TextMaterials, crate::CliError> {
    let pdftotext = find_executable("pdftotext").ok_or_else(|| {
        crate::CliError::Message(
            "pdftotext executable not found in PATH; cannot extract local PDF text".to_owned(),
        )
    })?;
    let scratch = scratch_dir("mneme-pages-convert-")?;
    let input_path = scratch.path().join("input.pdf");
    std::fs::write(&input_path, pdf_bytes).map_err(crate::pagescmd::failure)?;
    let version = tool_version(&pdftotext, scratch.path()).unwrap_or_else(|| "unknown".to_owned());
    let (meta_title, authors) = pdf_metadata(
        find_executable("pdfinfo").as_deref(),
        &input_path,
        scratch.path(),
    );
    let raw_bytes = run_pdftotext(&pdftotext, &input_path, scratch.path())?;
    Ok(TextMaterials {
        raw_bytes,
        version,
        meta_title,
        authors,
    })
}

fn scratch_dir(prefix: &str) -> Result<tempfile::TempDir, crate::CliError> {
    tempfile::Builder::new()
        .prefix(prefix)
        .tempdir()
        .map_err(crate::pagescmd::failure)
}

fn pdf_metadata(
    pdfinfo: Option<&std::path::Path>,
    input_path: &std::path::Path,
    dir: &std::path::Path,
) -> (Option<String>, Vec<String>) {
    let Some(pdfinfo_path) = pdfinfo else {
        return (None, Vec::new());
    };
    let args = [
        std::ffi::OsString::from("-isodates"),
        input_path.as_os_str().to_os_string(),
    ];
    match run_bounded_tool(pdfinfo_path, &args, dir, MAX_INFO_BYTES) {
        Ok(out) => super::pdf::parse_metadata(&String::from_utf8_lossy(&out)),
        Err(_) => (None, Vec::new()),
    }
}

fn run_pdftotext(
    pdftotext: &std::path::Path,
    input_path: &std::path::Path,
    dir: &std::path::Path,
) -> Result<Vec<u8>, crate::CliError> {
    let args = [
        std::ffi::OsString::from("-enc"),
        std::ffi::OsString::from("UTF-8"),
        input_path.as_os_str().to_os_string(),
        std::ffi::OsString::from("-"),
    ];
    run_bounded_tool(pdftotext, &args, dir, MAX_TEXT_BYTES).map_err(crate::CliError::Message)
}

pub(super) fn fetch_arxiv_html(url: &str) -> Result<Vec<u8>, crate::CliError> {
    let curl = find_executable("curl").ok_or_else(|| {
        crate::CliError::Message("curl executable not found in PATH for arxiv-html".to_owned())
    })?;
    let scratch = scratch_dir("mneme-arxiv-html-")?;
    let args = curl_args(url);
    run_bounded_tool(&curl, &args, scratch.path(), MAX_HTML_BYTES).map_err(crate::CliError::Message)
}

fn curl_args(url: &str) -> [std::ffi::OsString; 9] {
    [
        std::ffi::OsString::from("--fail"),
        std::ffi::OsString::from("--location"),
        std::ffi::OsString::from("--silent"),
        std::ffi::OsString::from("--show-error"),
        std::ffi::OsString::from("--max-time"),
        std::ffi::OsString::from("30"),
        std::ffi::OsString::from("--max-filesize"),
        std::ffi::OsString::from(MAX_HTML_BYTES.to_string()),
        std::ffi::OsString::from(url),
    ]
}

fn find_executable(name: &str) -> Option<std::path::PathBuf> {
    let path_var = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path_var) {
        let candidate = dir.join(name);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

fn tool_version(exe: &std::path::Path, dir: &std::path::Path) -> Option<String> {
    let args = [std::ffi::OsString::from("-v")];
    let mut cmd = std::process::Command::new(exe);
    cmd.args(&args)
        .current_dir(dir)
        .env_clear()
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());
    let output = cmd.output().ok()?;
    first_version_token(&output.stdout, &output.stderr)
}

fn first_version_token(stdout: &[u8], stderr: &[u8]) -> Option<String> {
    let combined = format!(
        "{}\n{}",
        String::from_utf8_lossy(stdout),
        String::from_utf8_lossy(stderr)
    );
    combined.lines().find_map(version_token_in_line)
}

fn version_token_in_line(line: &str) -> Option<String> {
    line.split_whitespace()
        .find(|word| word.chars().next().is_some_and(|c| c.is_ascii_digit()) && word.contains('.'))
        .map(|word| word.trim_end_matches(',').to_owned())
}

#[allow(unknown_lints, ambient_clock)] // subprocess execution enforces a wall-clock timeout boundary
fn monotonic_now() -> std::time::Instant {
    std::time::Instant::now()
}

fn run_bounded_tool(
    exe: &std::path::Path,
    args: &[std::ffi::OsString],
    dir: &std::path::Path,
    max_bytes: usize,
) -> Result<Vec<u8>, String> {
    let mut child = spawn_tool(exe, args, dir)?;
    let (stdout, stderr) = take_pipes(&mut child)?;
    let out_reader = std::thread::spawn(move || read_bounded(stdout, max_bytes));
    let err_reader = std::thread::spawn(move || read_bounded(stderr, 64 * 1024));
    let status = wait_for_exit(&mut child, exe)?;
    let out_bytes = join_reader(out_reader, "stdout")?;
    let err_bytes = join_reader(err_reader, "stderr")?;
    enforce_success(status, exe, &err_bytes)?;
    Ok(out_bytes)
}

fn spawn_tool(
    exe: &std::path::Path,
    args: &[std::ffi::OsString],
    dir: &std::path::Path,
) -> Result<std::process::Child, String> {
    std::process::Command::new(exe)
        .args(args)
        .current_dir(dir)
        .env_clear()
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .map_err(|error| format!("failed to spawn {}: {error}", exe.display()))
}

fn take_pipes(
    child: &mut std::process::Child,
) -> Result<(std::process::ChildStdout, std::process::ChildStderr), String> {
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| "missing stdout pipe".to_owned())?;
    let stderr = child
        .stderr
        .take()
        .ok_or_else(|| "missing stderr pipe".to_owned())?;
    Ok((stdout, stderr))
}

fn wait_for_exit(
    child: &mut std::process::Child,
    exe: &std::path::Path,
) -> Result<std::process::ExitStatus, String> {
    let deadline = monotonic_now() + std::time::Duration::from_secs(MAX_TOOL_SECONDS);
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Ok(status),
            Ok(None) if monotonic_now() >= deadline => {
                kill_and_reap(child);
                return Err(format!(
                    "{} exceeded {MAX_TOOL_SECONDS}s timeout",
                    exe.display()
                ));
            }
            Ok(None) => std::thread::sleep(POLL_INTERVAL),
            Err(error) => {
                kill_and_reap(child);
                return Err(format!("wait error for {}: {error}", exe.display()));
            }
        }
    }
}

fn kill_and_reap(child: &mut std::process::Child) {
    let _ = child.kill();
    let _ = child.wait();
}

fn join_reader(
    handle: std::thread::JoinHandle<Result<Vec<u8>, String>>,
    stream: &str,
) -> Result<Vec<u8>, String> {
    handle
        .join()
        .map_err(|_| format!("{stream} reader thread panicked"))?
}

fn enforce_success(
    status: std::process::ExitStatus,
    exe: &std::path::Path,
    err_bytes: &[u8],
) -> Result<(), String> {
    if status.success() {
        return Ok(());
    }
    let diag = String::from_utf8_lossy(err_bytes);
    Err(format!(
        "{} exited with {}: {}",
        exe.display(),
        status,
        diag.trim()
    ))
}

fn read_bounded<R: std::io::Read>(mut reader: R, max_bytes: usize) -> Result<Vec<u8>, String> {
    let mut buf = Vec::new();
    std::io::Read::read_to_end(
        &mut std::io::Read::take(&mut reader, max_bytes.saturating_add(1) as u64),
        &mut buf,
    )
    .map_err(|error| error.to_string())?;
    if buf.len() > max_bytes {
        return Err(format!("tool output exceeded {max_bytes} bytes"));
    }
    Ok(buf)
}

fn run_pdfinfo(pdf_bytes: &[u8]) -> Option<String> {
    let pdfinfo_path = find_executable("pdfinfo")?;
    let scratch = tempfile::Builder::new()
        .prefix("mneme-pdf-info-")
        .tempdir()
        .ok()?;
    let input_path = scratch.path().join("input.pdf");
    if std::fs::write(&input_path, pdf_bytes).is_err() {
        return None;
    }
    let args = [
        std::ffi::OsString::from("-isodates"),
        input_path.as_os_str().to_os_string(),
    ];
    let out = run_bounded_tool(&pdfinfo_path, &args, scratch.path(), MAX_INFO_BYTES).ok()?;
    Some(String::from_utf8_lossy(&out).into_owned())
}

pub(super) fn probe_page_count(pdf_bytes: &[u8]) -> Result<Option<u32>, String> {
    let Some(info) = run_pdfinfo(pdf_bytes) else {
        return Ok(None);
    };
    super::pdf::parse_page_count(&info)
}

pub(super) fn write_export_file(
    path: &std::path::Path,
    bytes: &[u8],
) -> Result<(), crate::CliError> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(crate::pagescmd::failure)?;
    }
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, bytes).map_err(crate::pagescmd::failure)?;
    std::fs::rename(&tmp, path).map_err(crate::pagescmd::failure)
}
