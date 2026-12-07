//! First-journey stage profiler and flat-curve scaling gate (#169).
//! See docs/benchmarks.md, section "Flat-curve scaling gate (#169)".
#![forbid(unsafe_code)]

type Result<T, E = Box<dyn std::error::Error>> = std::result::Result<T, E>;

const USAGE: &str = "usage:
  first-journey-stages seed --vault DIR --notes N [--seed U64] [--json PATH]
  first-journey-stages measure --vault DIR [--warmup K] [--samples M] [--json PATH] \
[--enforce-thresholds BASELINE_JSON]";

const DEFAULT_SEED: u64 = 169;
const DEFAULT_WARMUP: u64 = 2;
const DEFAULT_SAMPLES: u64 = 10;

fn main() -> std::process::ExitCode {
    match execute() {
        Ok(true) => std::process::ExitCode::SUCCESS,
        Ok(false) => {
            eprintln!("first-journey-stages: the scaling rule failed");
            std::process::ExitCode::FAILURE
        }
        Err(error) => {
            eprintln!("first-journey-stages: {error}");
            std::process::ExitCode::FAILURE
        }
    }
}

#[allow(unknown_lints, ambient_env)] // the standalone benchmark reads its command-line inputs
fn arguments() -> Vec<std::ffi::OsString> {
    std::env::args_os().skip(1).collect()
}

/// `--flag value` pairs after the subcommand, each flag at most once.
fn flags(
    arguments: &[std::ffi::OsString],
    allowed: &[&str],
) -> Result<std::collections::BTreeMap<String, std::ffi::OsString>> {
    let mut parsed = std::collections::BTreeMap::new();
    let mut rest = arguments.iter();
    while let Some(flag) = rest.next() {
        let flag = flag.to_str().ok_or(USAGE)?;
        if !allowed.contains(&flag) {
            return Err(format!("unknown argument {flag}\n{USAGE}").into());
        }
        let value = rest.next().ok_or_else(|| format!("{flag} needs a value"))?;
        if parsed.insert(flag.to_owned(), value.clone()).is_some() {
            return Err(format!("{flag} given twice").into());
        }
    }
    Ok(parsed)
}

fn number(
    flags: &std::collections::BTreeMap<String, std::ffi::OsString>,
    flag: &str,
    default: Option<u64>,
) -> Result<u64> {
    match flags.get(flag) {
        Some(value) => Ok(value
            .to_str()
            .and_then(|value| value.parse().ok())
            .ok_or_else(|| format!("{flag} must be an unsigned integer"))?),
        None => default.ok_or_else(|| format!("{flag} is required\n{USAGE}").into()),
    }
}

fn path(
    flags: &std::collections::BTreeMap<String, std::ffi::OsString>,
    flag: &str,
) -> Option<std::path::PathBuf> {
    flags.get(flag).map(std::path::PathBuf::from)
}

fn write_json(path: Option<&std::path::Path>, value: &impl serde::Serialize) -> Result<()> {
    let text = serde_json::to_string_pretty(value)?;
    match path {
        Some(path) => std::fs::write(path, format!("{text}\n"))?,
        None => println!("{text}"),
    }
    Ok(())
}

fn execute() -> Result<bool> {
    let arguments = arguments();
    let (command, rest) = arguments.split_first().ok_or(USAGE)?;
    match command.to_str() {
        Some("seed") => seed(rest),
        Some("measure") => measure(rest),
        _ => Err(USAGE.into()),
    }
}

fn seed(arguments: &[std::ffi::OsString]) -> Result<bool> {
    let flags = flags(arguments, &["--vault", "--notes", "--seed", "--json"])?;
    let options = mneme_eval::scaling_stages::SeedOptions {
        vault: path(&flags, "--vault").ok_or("--vault is required")?,
        notes: number(&flags, "--notes", None)?,
        seed: number(&flags, "--seed", Some(DEFAULT_SEED))?,
    };
    let receipt = mneme_eval::scaling_stages::seed_vault(&options)?;
    write_json(path(&flags, "--json").as_deref(), &receipt)?;
    Ok(true)
}

fn measure(arguments: &[std::ffi::OsString]) -> Result<bool> {
    let flags = flags(
        arguments,
        &[
            "--vault",
            "--warmup",
            "--samples",
            "--json",
            "--enforce-thresholds",
        ],
    )?;
    let baseline = match path(&flags, "--enforce-thresholds") {
        Some(baseline) => Some(serde_json::from_slice::<
            mneme_eval::scaling_stages::MeasureReport,
        >(&std::fs::read(baseline)?)?),
        None => None,
    };
    let options = mneme_eval::scaling_stages::MeasureOptions {
        vault: path(&flags, "--vault").ok_or("--vault is required")?,
        warmup: number(&flags, "--warmup", Some(DEFAULT_WARMUP))?,
        samples: number(&flags, "--samples", Some(DEFAULT_SAMPLES))?,
    };
    let mut report = mneme_eval::scaling_stages::measure_vault(&options)?;
    if let Some(baseline) = &baseline {
        report.scaling = Some(mneme_eval::scaling_stages::FROZEN_RULE.evaluate(baseline, &report)?);
    }
    let output = path(&flags, "--json");
    if output.is_some() {
        write_json(output.as_deref(), &report)?;
    }
    print_summary(&report, output.is_none())?;
    Ok(report.scaling.as_ref().is_none_or(|verdict| verdict.passed))
}

fn print_summary(
    report: &mneme_eval::scaling_stages::MeasureReport,
    json_on_stdout: bool,
) -> Result<()> {
    if json_on_stdout {
        return write_json(None, report);
    }
    let milliseconds = |value: Option<f64>| value.map_or("-".to_owned(), |ms| format!("{ms:.1}"));
    println!(
        "notes {} | load1 start {} end {} | admitted {} | app {}{} engine {} | fs {}",
        report.notes,
        milliseconds(report.host.load1),
        milliseconds(report.load1_end),
        report.admitted,
        report.host.app_rev,
        if report.host.app_dirty == Some(true) {
            "+dirty"
        } else {
            ""
        },
        report.host.engine_rev,
        report.host.filesystem.as_deref().unwrap_or("unknown"),
    );
    for operation in &report.operations {
        println!(
            "{:<17} p50 {:>9} ms  p95 {:>9} ms  admitted {}/{}",
            operation.operation,
            milliseconds(operation.p50_ms),
            milliseconds(operation.p95_ms),
            operation.admitted_calls,
            operation.calls.len(),
        );
        if let Some(median) = &operation.median_call {
            let snapshots = median
                .snapshot_builds
                .map_or("unobserved".to_owned(), |builds| builds.to_string());
            let stages: Vec<String> = median
                .stages
                .iter()
                .map(|stage| format!("{}×{} {:.1}", stage.stage, stage.calls, stage.ms))
                .collect();
            println!(
                "    median call: snapshots {snapshots}; {}",
                stages.join(", ")
            );
        }
    }
    if let Some(verdict) = &report.scaling {
        for outcome in &verdict.outcomes {
            println!(
                "rule {:<12} {:<17} notes {:>6} observed {:>9} limit {:>6} {:?}",
                outcome.rule,
                outcome.operation.as_deref().unwrap_or("-"),
                outcome.notes,
                outcome
                    .observed
                    .map_or("-".to_owned(), |value| format!("{value:.3}")),
                outcome.limit,
                outcome.status,
            );
        }
        println!("scaling rule passed: {}", verdict.passed);
    }
    Ok(())
}
