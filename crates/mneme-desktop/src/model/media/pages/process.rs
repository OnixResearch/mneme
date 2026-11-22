//! Direct, finite external-tool calls. No shell, ambient environment or input path
//! supplied by the document. Children inherit the recognition supervisor's group.

pub(crate) const CONFIG_BYTES: u64 = 64 * 1024;
const LOG_BYTES: u64 = 2 * 1024 * 1024;
/// How much of a tool's diagnostic output a failure message quotes.
const DIAGNOSTIC_TAIL: u64 = 2048;
const POLL: std::time::Duration = std::time::Duration::from_millis(10);

pub(crate) fn bounded_file(path: &std::path::Path, limit: u64) -> Result<Vec<u8>, String> {
    let file = std::fs::File::open(path)
        .map_err(|error| format!("cannot read {}: {error}", path.display()))?;
    let metadata = file.metadata().map_err(|error| error.to_string())?;
    if !metadata.is_file() || metadata.len() > limit {
        return Err(format!(
            "{} is not a regular file within {limit} bytes",
            path.display()
        ));
    }
    let mut bytes = Vec::new();
    std::io::Read::read_to_end(&mut std::io::Read::take(file, limit + 1), &mut bytes)
        .map_err(|error| error.to_string())?;
    if bytes.len() as u64 > limit {
        return Err(format!("{} grew beyond {limit} bytes", path.display()));
    }
    Ok(bytes)
}

/// SHA-256 of actual file bytes, with finite input accounting.
pub(crate) fn file_digest(path: &std::path::Path) -> Result<String, String> {
    use sha2::Digest as _;
    let mut file = std::fs::File::open(path)
        .map_err(|error| format!("cannot hash {}: {error}", path.display()))?;
    let metadata = file.metadata().map_err(|error| error.to_string())?;
    if !metadata.is_file() || metadata.len() > 16 * 1024 * 1024 * 1024 {
        return Err(format!(
            "{} is not a bounded runtime artifact",
            path.display()
        ));
    }
    let mut hasher = sha2::Sha256::new();
    let mut buffer = vec![0; 1024 * 1024];
    let mut length = 0_u64;
    loop {
        let count =
            std::io::Read::read(&mut file, &mut buffer).map_err(|error| error.to_string())?;
        if count == 0 {
            break;
        }
        length = length
            .checked_add(count as u64)
            .ok_or("artifact length overflow")?;
        if length > metadata.len() {
            return Err("an artifact changed while it was hashed".to_owned());
        }
        hasher.update(buffer.get(..count).ok_or("invalid artifact read length")?);
    }
    let after = file.metadata().map_err(|error| error.to_string())?;
    if length != metadata.len()
        || after.len() != metadata.len()
        || after.modified().ok() != metadata.modified().ok()
    {
        return Err("an artifact changed while it was hashed".to_owned());
    }
    Ok(hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect())
}

pub(crate) fn scratch(prefix: &str) -> Result<tempfile::TempDir, String> {
    tempfile::Builder::new()
        .prefix(prefix)
        .tempdir()
        .map_err(|error| format!("cannot create private tool scratch: {error}"))
}

pub(crate) struct Child {
    child: std::process::Child,
    out: std::fs::File,
    err: std::fs::File,
    output_limit: u64,
}

impl Drop for Child {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

pub(crate) struct Budget {
    pub memory: u64,
    pub output: u64,
    pub seconds: u64,
}

/// One external program invocation: the executable, its arguments, and the
/// private directory and explicit environment it runs with.
pub(crate) struct Tool<'a> {
    pub path: &'a std::path::Path,
    pub args: &'a [std::ffi::OsString],
    pub directory: &'a std::path::Path,
    pub environment: &'a [(String, String)],
}

/// `prlimit` is configured and identity-bound just like the tool it limits.
pub(crate) fn spawn(
    limiter: &std::path::Path,
    tool: Tool<'_>,
    budget: Budget,
) -> Result<Child, String> {
    let Tool {
        path,
        args,
        directory,
        environment,
    } = tool;
    if !limiter.is_absolute() || !path.is_absolute() {
        return Err("tool and prlimit paths must be absolute".to_owned());
    }
    let out = tempfile::tempfile().map_err(|error| error.to_string())?;
    let err = tempfile::tempfile().map_err(|error| error.to_string())?;
    let mut command = std::process::Command::new(limiter);
    command
        .args([
            format!("--as={}", budget.memory),
            format!("--cpu={}", budget.seconds),
            format!("--fsize={}", budget.output),
            "--nofile=256".to_owned(),
            "--core=0".to_owned(),
            "--".to_owned(),
        ])
        .arg(path)
        .args(args)
        .env_clear()
        .envs(environment.iter().cloned())
        .env("HOME", directory)
        .env("TMPDIR", directory)
        .env("PYTHONDONTWRITEBYTECODE", "1")
        .env("LC_ALL", "C")
        .current_dir(directory)
        .stdin(std::process::Stdio::null())
        .stdout(out.try_clone().map_err(|error| error.to_string())?)
        .stderr(err.try_clone().map_err(|error| error.to_string())?);
    let child = command
        .spawn()
        .map_err(|error| format!("cannot start {}: {error}", path.display()))?;
    Ok(Child {
        child,
        out,
        err,
        output_limit: budget.output,
    })
}

impl Child {
    pub(crate) fn poll(&mut self) -> Result<Option<std::process::ExitStatus>, String> {
        if self
            .out
            .metadata()
            .map_err(|error| error.to_string())?
            .len()
            > self.output_limit
            || self
                .err
                .metadata()
                .map_err(|error| error.to_string())?
                .len()
                > LOG_BYTES
        {
            return Err("external tool exceeded its output/diagnostic bound".to_owned());
        }
        self.child.try_wait().map_err(|error| error.to_string())
    }

    pub(crate) fn diagnostic(&mut self) -> String {
        self.diagnostic_tail()
            .unwrap_or_else(|error| format!("diagnostic unavailable: {error}"))
    }

    /// The last diagnostic bytes the tool wrote.
    fn diagnostic_tail(&mut self) -> std::io::Result<String> {
        use std::io::{Read as _, Seek as _};
        let length = self.err.metadata()?.len();
        self.err.seek(std::io::SeekFrom::Start(
            length.saturating_sub(DIAGNOSTIC_TAIL),
        ))?;
        let mut bytes = Vec::new();
        self.err
            .by_ref()
            .take(DIAGNOSTIC_TAIL)
            .read_to_end(&mut bytes)?;
        Ok(String::from_utf8_lossy(&bytes).trim().to_owned())
    }

    pub(crate) fn wait(
        &mut self,
        seconds: u64,
        scratch: Option<&std::path::Path>,
    ) -> Result<Vec<u8>, String> {
        use std::io::{Read as _, Seek as _};
        self.wait_status(seconds, scratch)?;
        self.out.rewind().map_err(|error| error.to_string())?;
        let mut bytes = Vec::new();
        self.out
            .by_ref()
            .take(self.output_limit + 1)
            .read_to_end(&mut bytes)
            .map_err(|error| error.to_string())?;
        if bytes.len() as u64 > self.output_limit {
            return Err("external output exceeded its bound".to_owned());
        }
        Ok(bytes)
    }

    #[allow(unknown_lints, ambient_clock)]
    pub(crate) fn wait_status(
        &mut self,
        seconds: u64,
        scratch: Option<&std::path::Path>,
    ) -> Result<(), String> {
        let started = std::time::Instant::now();
        loop {
            if started.elapsed() >= std::time::Duration::from_secs(seconds) {
                return Err(format!("external tool exceeded {seconds} seconds"));
            }
            if let Some(directory) = scratch {
                check_scratch(directory)?;
            }
            if let Some(exit) = self.poll()? {
                if !exit.success() {
                    return Err(format!(
                        "external tool failed ({exit}): {}",
                        self.diagnostic()
                    ));
                }
                return Ok(());
            }
            std::thread::sleep(POLL);
        }
    }
}

/// A page's temporary derivatives are bounded together, not just per file.
pub(crate) fn check_scratch(root: &std::path::Path) -> Result<(), String> {
    let mut directories = vec![root.to_owned()];
    let mut entries = 0_u32;
    let mut bytes = 0_u64;
    while let Some(directory) = directories.pop() {
        for entry in std::fs::read_dir(directory).map_err(|error| error.to_string())? {
            let entry = entry.map_err(|error| error.to_string())?;
            let metadata = entry.metadata().map_err(|error| error.to_string())?;
            entries += 1;
            bytes = bytes
                .checked_add(metadata.len())
                .ok_or("scratch size overflow")?;
            if entries > 4096 || bytes > 512 * 1024 * 1024 {
                return Err("page derivatives exceeded 4096 entries or 512 MiB".to_owned());
            }
            if entry
                .file_type()
                .map_err(|error| error.to_string())?
                .is_symlink()
            {
                return Err("page tool created an unexpected symbolic link".to_owned());
            }
            if metadata.is_dir() {
                directories.push(entry.path());
            }
        }
    }
    Ok(())
}
