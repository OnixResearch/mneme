//! Public epistemic memory and scaling benchmark (#181).
//! See docs/epistemic-benchmarks.md.
//!
//! This is the process boundary: it reads the command line, runs or verifies
//! a report through `mneme_eval::entry::epistemicbench`, and writes the JSON
//! report and the Markdown summary where asked.
#![forbid(unsafe_code)]

type Result<T, E = Box<dyn std::error::Error>> = std::result::Result<T, E>;
type Flags = std::collections::BTreeMap<&'static str, std::ffi::OsString>;

const USAGE: &str = "usage:
  epistemic-benchmark run [--tiers N,N,...] [--seed U64] [--json PATH] [--markdown PATH]
  epistemic-benchmark verify --report PATH";

fn main() -> std::process::ExitCode {
    let arguments: Vec<std::ffi::OsString> = std::env::args_os().skip(1).collect();
    match execute(&arguments) {
        Ok(Outcome::Passed) => std::process::ExitCode::SUCCESS,
        Ok(Outcome::Failed) => std::process::ExitCode::FAILURE,
        Err(error) => {
            eprintln!("epistemic-benchmark: {error}");
            std::process::ExitCode::FAILURE
        }
    }
}

/// Whether the run passed or the report verified.
enum Outcome {
    Passed,
    Failed,
}

/// `--flag value` pairs after the subcommand, each flag at most once.
fn flags(arguments: &[std::ffi::OsString], allowed: &[&'static str]) -> Result<Flags> {
    let mut parsed = Flags::new();
    let mut rest = arguments.iter();
    while let Some(flag) = rest.next() {
        let flag = flag.to_str().ok_or(USAGE)?;
        let known = allowed
            .iter()
            .find(|allowed| **allowed == flag)
            .ok_or_else(|| format!("unknown argument {flag}\n{USAGE}"))?;
        let value = rest.next().ok_or_else(|| format!("{flag} needs a value"))?;
        if parsed.insert(*known, value.clone()).is_some() {
            return Err(format!("{flag} given twice").into());
        }
    }
    Ok(parsed)
}

fn path(flags: &Flags, flag: &str) -> Option<std::path::PathBuf> {
    flags.get(flag).map(std::path::PathBuf::from)
}

/// The comma-separated tier sizes, or the fast tiers.
fn tiers(flags: &Flags) -> Result<Vec<u64>> {
    let Some(value) = flags.get("--tiers") else {
        return Ok(mneme_eval::entry::epistemicbench::scaling::FAST_TIERS.to_vec());
    };
    let text = value.to_str().ok_or("--tiers must be text")?;
    text.split(',')
        .map(|tier| {
            tier.trim()
                .parse::<u64>()
                .map_err(|_| format!("--tiers holds {tier:?}, not an unsigned integer").into())
        })
        .collect()
}

fn seed(flags: &Flags) -> Result<u64> {
    match flags.get("--seed") {
        Some(value) => Ok(value
            .to_str()
            .and_then(|value| value.parse().ok())
            .ok_or("--seed must be an unsigned integer")?),
        None => Ok(mneme_eval::entry::epistemicbench::scaling::DEFAULT_SEED),
    }
}

fn execute(arguments: &[std::ffi::OsString]) -> Result<Outcome> {
    let (command, rest) = arguments.split_first().ok_or(USAGE)?;
    match command.to_str() {
        Some("run") => run(rest),
        Some("verify") => verify(rest),
        Some(_) | None => Err(USAGE.into()),
    }
}

fn run(arguments: &[std::ffi::OsString]) -> Result<Outcome> {
    let flags = flags(arguments, &["--tiers", "--seed", "--json", "--markdown"])?;
    let options = mneme_eval::entry::epistemicbench::runner::RunOptions {
        tiers: tiers(&flags)?,
        seed: seed(&flags)?,
    };
    let report = mneme_eval::entry::epistemicbench::runner::run(&options)?;
    emit(&flags, &report)?;
    Ok(if report.passed {
        Outcome::Passed
    } else {
        Outcome::Failed
    })
}

/// Write the JSON report and the Markdown summary where asked: the report to
/// standard output and the summary to standard error when no path is given.
fn emit(flags: &Flags, report: &mneme_eval::entry::epistemicbench::schema::Report) -> Result<()> {
    let json = format!("{}\n", serde_json::to_string_pretty(report)?);
    let markdown = mneme_eval::entry::epistemicbench::runner::markdown(report);
    match path(flags, "--json") {
        Some(output) => std::fs::write(output, &json)?,
        None => print!("{json}"),
    }
    match path(flags, "--markdown") {
        Some(output) => std::fs::write(output, &markdown)?,
        None => eprint!("{markdown}"),
    }
    Ok(())
}

fn verify(arguments: &[std::ffi::OsString]) -> Result<Outcome> {
    let flags = flags(arguments, &["--report"])?;
    let input = path(&flags, "--report").ok_or("--report is required")?;
    let bytes = std::fs::read(&input)?;
    let report: mneme_eval::entry::epistemicbench::schema::Report = serde_json::from_slice(&bytes)?;
    let defects = mneme_eval::entry::epistemicbench::runner::verify(&report);
    for defect in &defects {
        eprintln!("epistemic-benchmark: {}: {defect}", input.display());
    }
    if defects.is_empty() {
        println!("{}: verified {}", input.display(), report.report_digest);
        Ok(Outcome::Passed)
    } else {
        Ok(Outcome::Failed)
    }
}
