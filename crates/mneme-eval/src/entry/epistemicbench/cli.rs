//! The `epistemic-benchmark` command.
//!
//! The example binary is the process boundary: it parses its command line
//! with [`Command`] and prints what [`execute`] returns. `run` checks the
//! tiers and the output destinations before it measures anything: the JSON
//! and Markdown destinations must be distinct, and an existing destination
//! (including a symbolic link) is refused unless `--overwrite` is given.
//! Each output is written to a new temporary file created exclusively, and
//! without following links, in the destination's directory, then published
//! under its name: linked so an existing name is never clobbered, or with
//! `--overwrite` renamed over the existing entry (a link is replaced, never
//! followed). `verify` checks the report's JSON shape, the roster and the
//! digests; `--expected-digest` also requires the report digest to equal one
//! obtained independently of the report file, which is what authenticates
//! it.

/// The `epistemic-benchmark` command line.
#[derive(Clone, Debug, PartialEq, Eq, clap::Parser)]
#[command(
    name = "epistemic-benchmark",
    about = "Mneme's self-contained epistemic microbenchmark and fast-tier scaling harness (#181)"
)]
pub struct Command {
    #[command(subcommand)]
    pub action: Action,
}

/// What the command does.
#[derive(Clone, Debug, PartialEq, Eq, clap::Subcommand)]
pub enum Action {
    /// Run the five integrity dimensions and the scaling tiers.
    Run(RunArgs),
    /// Verify a report read back from disk.
    Verify(VerifyArgs),
}

/// `run` arguments.
#[derive(Clone, Debug, PartialEq, Eq, clap::Args)]
pub struct RunArgs {
    /// Notes per scaling tier, comma-separated, each 1..=100000.
    #[arg(long, value_delimiter = ',', value_parser = parse_tier, default_values_t = super::scaling::FAST_TIERS)]
    pub tiers: Vec<u64>,
    /// The synthetic corpus seed.
    #[arg(long, default_value_t = super::scaling::DEFAULT_SEED)]
    pub seed: u64,
    /// Where to write the JSON report; standard output when absent.
    #[arg(long)]
    pub json: Option<std::path::PathBuf>,
    /// Where to write the Markdown summary; standard error when absent.
    #[arg(long)]
    pub markdown: Option<std::path::PathBuf>,
    /// Replace existing destinations (a symbolic link is replaced, not followed).
    #[arg(long)]
    pub overwrite: bool,
}

/// `verify` arguments.
#[derive(Clone, Debug, PartialEq, Eq, clap::Args)]
pub struct VerifyArgs {
    /// The report to verify.
    #[arg(long)]
    pub report: std::path::PathBuf,
    /// A `blake3:` report digest obtained independently of the report file,
    /// for example the one published with the run. Without it, verification
    /// shows the report is self-consistent, not that it is the published one.
    #[arg(long)]
    pub expected_digest: Option<String>,
}

/// Whether the run passed or the report verified.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Passed,
    Failed,
}

/// What the command produced: its outcome and the text for standard output
/// and standard error.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Execution {
    pub outcome: Outcome,
    pub stdout: String,
    pub stderr: String,
}

/// One tier size within the roster's supported range.
fn parse_tier(text: &str) -> Result<u64, String> {
    let notes = text
        .trim()
        .parse::<u64>()
        .map_err(|_error| format!("{text:?} is not an unsigned integer"))?;
    match super::roster::tier_defects(&[notes]).into_iter().next() {
        Some(defect) => Err(defect),
        None => Ok(notes),
    }
}

/// Run or verify, as `command` asks.
pub fn execute(command: Command) -> super::Result<Execution> {
    if let Action::Verify(arguments) = &command.action {
        return verify(arguments);
    }
    let Action::Run(arguments) = &command.action else {
        return Err("the command names no action".into());
    };
    run(arguments)
}

/// An output destination: its directory, resolved, and its name in it.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Destination {
    directory: std::path::PathBuf,
    name: std::ffi::OsString,
}

impl Destination {
    fn path(&self) -> std::path::PathBuf {
        self.directory.join(&self.name)
    }
}

/// Resolve a destination's directory and refuse an existing entry unless
/// `overwrite` is set; a directory is always refused.
fn destination(path: &std::path::Path, overwrite: bool) -> super::Result<Destination> {
    let name = path
        .file_name()
        .ok_or_else(|| format!("{} does not name a file", path.display()))?;
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| std::path::Path::new("."));
    let resolved = Destination {
        directory: std::fs::canonicalize(parent)?,
        name: name.to_owned(),
    };
    debug_assert!(resolved.directory.is_absolute(), "a resolved directory");
    debug_assert!(!resolved.name.is_empty(), "a destination names a file");
    match std::fs::symlink_metadata(resolved.path()) {
        Ok(metadata) if metadata.is_dir() => {
            Err(format!("{} is a directory", path.display()).into())
        }
        Ok(_existing) if !overwrite => {
            Err(format!("{} exists; pass --overwrite to replace it", path.display()).into())
        }
        Ok(_existing) => Ok(resolved),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(resolved),
        Err(error) => Err(error.into()),
    }
}

/// The checked JSON and Markdown destinations; they must differ.
fn destinations(arguments: &RunArgs) -> super::Result<(Option<Destination>, Option<Destination>)> {
    let json = arguments
        .json
        .as_deref()
        .map(|path| destination(path, arguments.overwrite))
        .transpose()?;
    let markdown = arguments
        .markdown
        .as_deref()
        .map(|path| destination(path, arguments.overwrite))
        .transpose()?;
    if json.is_some() && json == markdown {
        return Err("--json and --markdown name the same file".into());
    }
    Ok((json, markdown))
}

/// The most temporary names tried before publishing gives up.
const TEMPORARY_ATTEMPTS: u32 = 64;

/// Create a new temporary file next to `destination`, exclusively and
/// without following a link, and write `text` to it.
fn temporary(destination: &Destination, text: &str) -> super::Result<std::path::PathBuf> {
    let flags = rustix::fs::OFlags::WRONLY
        | rustix::fs::OFlags::CREATE
        | rustix::fs::OFlags::EXCL
        | rustix::fs::OFlags::NOFOLLOW
        | rustix::fs::OFlags::CLOEXEC;
    let mode = rustix::fs::Mode::from_raw_mode(0o644);
    debug_assert!(!destination.name.is_empty(), "a destination names a file");
    debug_assert!(
        flags.contains(rustix::fs::OFlags::NOFOLLOW),
        "a link is never followed"
    );
    for attempt in 0..TEMPORARY_ATTEMPTS {
        let mut name = std::ffi::OsString::from(".");
        name.push(&destination.name);
        name.push(format!(".{attempt}.tmp"));
        let path = destination.directory.join(name);
        match rustix::fs::open(&path, flags, mode) {
            Ok(descriptor) => {
                let mut file = std::fs::File::from(descriptor);
                let written = std::io::Write::write_all(&mut file, text.as_bytes())
                    .and_then(|()| file.sync_all());
                if let Err(error) = written {
                    std::fs::remove_file(&path)?;
                    return Err(error.into());
                }
                return Ok(path);
            }
            Err(rustix::io::Errno::EXIST) => {}
            Err(error) => return Err(error.into()),
        }
    }
    Err(format!(
        "no free temporary name next to {}",
        destination.path().display()
    )
    .into())
}

/// Publish `text` at `destination`: never clobbering an existing entry, or
/// atomically replacing it with `overwrite`.
fn publish(destination: &Destination, text: &str, overwrite: bool) -> super::Result<()> {
    let temporary = temporary(destination, text)?;
    let published = if overwrite {
        std::fs::rename(&temporary, destination.path())
    } else {
        std::fs::hard_link(&temporary, destination.path())
            .and_then(|()| std::fs::remove_file(&temporary))
    };
    if let Err(error) = published {
        std::fs::remove_file(&temporary).ok();
        return Err(format!("{}: {error}", destination.path().display()).into());
    }
    Ok(())
}

fn run(arguments: &RunArgs) -> super::Result<Execution> {
    let defects = super::roster::tier_defects(&arguments.tiers);
    if !defects.is_empty() {
        return Err(defects.join("; ").into());
    }
    let (json_destination, markdown_destination) = destinations(arguments)?;
    debug_assert!(
        json_destination.is_none() || json_destination != markdown_destination,
        "two distinct destinations"
    );
    let options = super::runner::RunOptions {
        tiers: arguments.tiers.clone(),
        seed: arguments.seed,
    };
    let report = super::runner::run(&options)?;
    debug_assert_eq!(
        report.spec.tiers, arguments.tiers,
        "the report ran the asked tiers"
    );
    let json = format!("{}\n", serde_json::to_string_pretty(&report)?);
    let markdown = super::summary::markdown(&report);
    let mut execution = Execution {
        outcome: if report.passed {
            Outcome::Passed
        } else {
            Outcome::Failed
        },
        stdout: String::new(),
        stderr: String::new(),
    };
    match json_destination {
        Some(destination) => publish(&destination, &json, arguments.overwrite)?,
        None => execution.stdout = json,
    }
    match markdown_destination {
        Some(destination) => publish(&destination, &markdown, arguments.overwrite)?,
        None => execution.stderr = markdown,
    }
    Ok(execution)
}

fn verify(arguments: &VerifyArgs) -> super::Result<Execution> {
    let input = &arguments.report;
    let bytes = std::fs::read(input)?;
    let (defects, digest) = match super::shape::read_report(&bytes) {
        Ok(report) => {
            let defects = arguments.expected_digest.as_deref().map_or_else(
                || super::runner::verify(&report),
                |trusted| super::runner::verify_against(&report, trusted),
            );
            (defects, report.report_digest)
        }
        Err(defects) => (defects, String::new()),
    };
    let stderr: String = defects
        .iter()
        .map(|defect| format!("epistemic-benchmark: {}: {defect}\n", input.display()))
        .collect();
    debug_assert_eq!(stderr.lines().count(), defects.len(), "one line per defect");
    debug_assert!(
        defects.is_empty() || stderr.contains("epistemic-benchmark"),
        "defects are reported"
    );
    if !defects.is_empty() {
        return Ok(Execution {
            outcome: Outcome::Failed,
            stdout: String::new(),
            stderr,
        });
    }
    let authenticity = if arguments.expected_digest.is_some() {
        "matches the trusted digest"
    } else {
        "is self-consistent; pass --expected-digest to authenticate it"
    };
    Ok(Execution {
        outcome: Outcome::Passed,
        stdout: format!(
            "{}: verified {digest}; the report {authenticity}\n",
            input.display()
        ),
        stderr,
    })
}
