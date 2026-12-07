//! The `epistemic-benchmark` command.
//!
//! The example binary is the process boundary: it parses its command line
//! with [`Command`] and prints what [`execute`] returns. `run` checks the
//! tiers and the output destinations before it measures anything. The JSON
//! and Markdown destinations must be distinct directory entries, compared by
//! resolved directory path and by the directory's device and inode; and
//! neither may be an entry the other's path resolves through (a directory
//! link one output names and the other output sits under), because
//! publishing the first would replace that link and strand the second. An
//! existing destination (including a symbolic link) is refused unless
//! `--overwrite` is given.
//! Each output is written to a new temporary file created exclusively, and
//! without following links, in the destination's directory, then published
//! under its name: linked so an existing name is never clobbered, or with
//! `--overwrite` renamed over the existing entry (a link is replaced, never
//! followed). `verify` checks the report's JSON shape, the roster and the
//! digests; `--expected-digest` also requires the report digest to equal one
//! obtained independently of the report file, which is what authenticates
//! it. Every refusal is printed one defect per line, with control characters
//! from the input escaped.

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

/// One directory entry: its directory, resolved, that directory's device
/// and inode, and the entry's name in it.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Place {
    directory: std::path::PathBuf,
    identity: (u64, u64),
    name: std::ffi::OsString,
}

impl Place {
    /// The entry `path` names, with its parent resolved; `None` for a path
    /// whose last component names no entry (`/`, `..`).
    fn of(path: &std::path::Path) -> super::Result<Option<Place>> {
        let Some(name) = path.file_name() else {
            return Ok(None);
        };
        let parent = path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
            .unwrap_or_else(|| std::path::Path::new("."));
        Ok(Some(Place::at(&std::fs::canonicalize(parent)?, name)?))
    }

    /// The entry `name` in the directory `directory`.
    fn at(directory: &std::path::Path, name: &std::ffi::OsStr) -> super::Result<Place> {
        let metadata = std::fs::metadata(directory)?;
        Ok(Place {
            directory: directory.to_owned(),
            identity: (
                std::os::unix::fs::MetadataExt::dev(&metadata),
                std::os::unix::fs::MetadataExt::ino(&metadata),
            ),
            name: name.to_owned(),
        })
    }

    fn path(&self) -> std::path::PathBuf {
        self.directory.join(&self.name)
    }

    /// Whether `other` is the same entry: the same name in the same
    /// directory, by resolved path or by device and inode.
    fn is(&self, other: &Place) -> bool {
        let is_same_directory =
            self.directory == other.directory || self.identity == other.identity;
        is_same_directory && self.name == other.name
    }
}

/// An output destination: the path as given and the entry it publishes.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Destination {
    given: std::path::PathBuf,
    entry: Place,
}

impl Destination {
    fn path(&self) -> std::path::PathBuf {
        self.entry.path()
    }

    /// Every entry this destination's path resolves through, its own entry
    /// excluded.
    fn chain(&self) -> super::Result<Vec<Place>> {
        let mut entries = resolution(&self.given)?;
        entries.pop();
        Ok(entries)
    }

    /// Whether publishing `self` would replace `other`'s entry or an entry
    /// `other`'s path resolves through.
    fn disturbs(&self, other: &Destination) -> super::Result<bool> {
        Ok(other.chain()?.iter().any(|entry| self.entry.is(entry)))
    }
}

/// The most components one resolution visits, links expanded.
const MAX_RESOLUTION_STEPS: u32 = 4_096;

/// The most symbolic links one resolution follows.
const MAX_LINKS: u32 = 40;

/// Every directory entry resolving `path` visits, in order: each component
/// of the path and, for every symbolic link before the last component, each
/// component of the link's target. The last component is visited but not
/// followed, because publishing replaces it.
fn resolution(path: &std::path::Path) -> super::Result<Vec<Place>> {
    let mut directory = std::fs::canonicalize(".")?;
    let mut pending: Vec<std::path::PathBuf> = path
        .components()
        .rev()
        .map(|component| std::path::PathBuf::from(component.as_os_str()))
        .collect();
    let mut entries = Vec::with_capacity(pending.len());
    let mut links = 0_u32;
    debug_assert!(
        directory.is_absolute(),
        "resolution starts at a real directory"
    );
    for _step in 0..MAX_RESOLUTION_STEPS {
        let Some(component) = pending.pop() else {
            debug_assert!(links <= MAX_LINKS, "the link budget held");
            return Ok(entries);
        };
        if component.has_root() {
            directory = component;
            continue;
        }
        let Some(name) = component.file_name() else {
            if component.as_os_str() == ".." {
                directory.pop();
            }
            continue;
        };
        let entry = Place::at(&directory, name)?;
        let candidate = entry.path();
        entries.push(entry);
        if pending.is_empty() {
            continue;
        }
        if std::fs::symlink_metadata(&candidate)?
            .file_type()
            .is_symlink()
        {
            links = links.saturating_add(1);
            if links > MAX_LINKS {
                return Err(format!("{} follows too many links", one_line(path)).into());
            }
            let target = std::fs::read_link(&candidate)?;
            pending.extend(
                target
                    .components()
                    .rev()
                    .map(|component| std::path::PathBuf::from(component.as_os_str())),
            );
        } else {
            directory = candidate;
        }
    }
    Err(format!("{} takes too many steps to resolve", one_line(path)).into())
}

/// Resolve a destination's directory and refuse an existing entry unless
/// `overwrite` is set; a directory is always refused.
fn destination(path: &std::path::Path, overwrite: bool) -> super::Result<Destination> {
    let entry =
        Place::of(path)?.ok_or_else(|| format!("{} does not name a file", one_line(path)))?;
    let resolved = Destination {
        given: path.to_owned(),
        entry,
    };
    debug_assert!(
        resolved.entry.directory.is_absolute(),
        "a resolved directory"
    );
    debug_assert!(
        !resolved.entry.name.is_empty(),
        "a destination names a file"
    );
    match std::fs::symlink_metadata(resolved.path()) {
        Ok(metadata) if metadata.is_dir() => {
            Err(format!("{} is a directory", one_line(path)).into())
        }
        Ok(_existing) if !overwrite => {
            Err(format!("{} exists; pass --overwrite to replace it", one_line(path)).into())
        }
        Ok(_existing) => Ok(resolved),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(resolved),
        Err(error) => Err(error.into()),
    }
}

/// The checked JSON and Markdown destinations: distinct entries, neither
/// on the other's resolution chain.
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
    debug_assert!(
        json.is_some() == arguments.json.is_some(),
        "a JSON path is checked when given"
    );
    debug_assert!(
        markdown.is_some() == arguments.markdown.is_some(),
        "a Markdown path is checked when given"
    );
    if let (Some(json), Some(markdown)) = (&json, &markdown) {
        if json.entry.is(&markdown.entry) {
            return Err("--json and --markdown name the same file".into());
        }
        if json.disturbs(markdown)? || markdown.disturbs(json)? {
            return Err(
                "--json and --markdown collide: publishing one would replace an entry \
                 the other's path resolves through"
                    .into(),
            );
        }
    }
    Ok((json, markdown))
}

/// `path` as one line of text, control characters escaped.
fn one_line(path: &std::path::Path) -> String {
    escaped(&path.display().to_string())
}

/// `text` with every control character escaped, so it prints as one line.
fn escaped(text: &str) -> String {
    text.chars()
        .map(|character| {
            if character.is_control() {
                character.escape_default().to_string()
            } else {
                character.to_string()
            }
        })
        .collect()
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
    debug_assert!(
        !destination.entry.name.is_empty(),
        "a destination names a file"
    );
    debug_assert!(
        flags.contains(rustix::fs::OFlags::NOFOLLOW),
        "a link is never followed"
    );
    for attempt in 0..TEMPORARY_ATTEMPTS {
        let mut name = std::ffi::OsString::from(".");
        name.push(&destination.entry.name);
        name.push(format!(".{attempt}.tmp"));
        let path = destination.entry.directory.join(name);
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
    if json_destination.is_some() {
        debug_assert_ne!(
            json_destination, markdown_destination,
            "two distinct destinations"
        );
    }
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

/// The largest report the verifier reads: 16 MiB.
const MAX_REPORT_BYTES: u64 = 16 * 1024 * 1024;

/// The bytes of the report at `input`, or `None` when it holds more than
/// [`MAX_REPORT_BYTES`]. At most one byte past the limit is read, so an
/// oversized file or stream is refused without being read whole.
fn report_bytes(input: &std::path::Path) -> super::Result<Option<Vec<u8>>> {
    let file = std::fs::File::open(input)?;
    let mut bounded = std::io::Read::take(file, MAX_REPORT_BYTES.saturating_add(1));
    let mut bytes = Vec::with_capacity(64 * 1024);
    let read = std::io::Read::read_to_end(&mut bounded, &mut bytes)?;
    let is_within = u64::try_from(read).is_ok_and(|read| read <= MAX_REPORT_BYTES);
    debug_assert_eq!(read, bytes.len(), "every byte read was kept");
    debug_assert!(
        u64::try_from(read).is_ok_and(|read| read <= MAX_REPORT_BYTES.saturating_add(1)),
        "the read stopped one byte past the limit"
    );
    Ok(is_within.then_some(bytes))
}

fn verify(arguments: &VerifyArgs) -> super::Result<Execution> {
    let input = &arguments.report;
    let bytes = report_bytes(input)?;
    // Every stage reports into one budget, so the defects and the stderr
    // they become stay bounded whatever the report holds.
    let mut diagnostics = super::shape::Diagnostics::new();
    let report = match bytes.as_deref() {
        Some(bytes) => super::shape::read_report_into(bytes, &mut diagnostics),
        None => {
            diagnostics.push(format_args!(
                "the report is larger than {MAX_REPORT_BYTES} bytes and was not read"
            ));
            None
        }
    };
    let digest = report.map_or_else(String::new, |report| {
        let verified = arguments.expected_digest.as_deref().map_or_else(
            || super::runner::verify(&report),
            |trusted| super::runner::verify_against(&report, trusted),
        );
        for defect in verified {
            if !diagnostics.push(format_args!("{defect}")) {
                break;
            }
        }
        report.report_digest
    });
    let defects = diagnostics.into_defects();
    let shown = one_line(input);
    let stderr: String = defects
        .iter()
        .map(|defect| format!("epistemic-benchmark: {shown}: {defect}\n"))
        .collect();
    debug_assert!(!shown.contains('\n'), "the report path prints as one line");
    if !defects.is_empty() {
        debug_assert!(
            stderr.starts_with("epistemic-benchmark: "),
            "every defect is reported"
        );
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
        stdout: format!("{shown}: verified {digest}; the report {authenticity}\n"),
        stderr,
    })
}
