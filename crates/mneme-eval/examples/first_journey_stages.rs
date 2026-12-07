//! First-journey stage profiler and flat-curve scaling gate (#169).
//! See docs/benchmarks.md, section "Flat-curve scaling gate (#169)".
//!
//! This is the process boundary: it reads the command line and names the
//! running executable, and passes both into `mneme_eval::scaling_stages`.
#![forbid(unsafe_code)]

use mneme_eval::scaling_stages;

type Result<T, E = Box<dyn std::error::Error>> = std::result::Result<T, E>;
type Flags = std::collections::BTreeMap<String, std::ffi::OsString>;

const USAGE: &str = "usage:
  first-journey-stages seed --vault DIR --notes N [--seed U64] [--json PATH]
  first-journey-stages measure --vault DIR [--warmup K] [--samples M] [--json PATH]
  first-journey-stages gate --tier-1k JSON --tier-10k JSON --tier-100k JSON [--json PATH]";

const DEFAULT_SEED: u64 = 169;
const DEFAULT_WARMUP: u64 = 2;
const DEFAULT_SAMPLES: u64 = 10;

fn main() -> std::process::ExitCode {
    let arguments: Vec<std::ffi::OsString> = std::env::args_os().skip(1).collect();
    match execute(&arguments) {
        Ok(true) => std::process::ExitCode::SUCCESS,
        Ok(false) => {
            eprintln!("first-journey-stages: the scaling gate failed");
            std::process::ExitCode::FAILURE
        }
        Err(error) => {
            eprintln!("first-journey-stages: {error}");
            std::process::ExitCode::FAILURE
        }
    }
}

/// `--flag value` pairs after the subcommand, each flag at most once.
fn flags(arguments: &[std::ffi::OsString], allowed: &[&str]) -> Result<Flags> {
    let mut parsed = Flags::new();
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

fn number(flags: &Flags, flag: &str, default: Option<u64>) -> Result<u64> {
    match flags.get(flag) {
        Some(value) => Ok(value
            .to_str()
            .and_then(|value| value.parse().ok())
            .ok_or_else(|| format!("{flag} must be an unsigned integer"))?),
        None => default.ok_or_else(|| format!("{flag} is required\n{USAGE}").into()),
    }
}

fn path(flags: &Flags, flag: &str) -> Option<std::path::PathBuf> {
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

fn execute(arguments: &[std::ffi::OsString]) -> Result<bool> {
    let (command, rest) = arguments.split_first().ok_or(USAGE)?;
    match command.to_str() {
        Some("seed") => seed(rest),
        Some("measure") => measure(rest),
        Some("gate") => gate(rest),
        _ => Err(USAGE.into()),
    }
}

fn seed(arguments: &[std::ffi::OsString]) -> Result<bool> {
    let flags = flags(arguments, &["--vault", "--notes", "--seed", "--json"])?;
    let options = scaling_stages::SeedOptions {
        vault: path(&flags, "--vault").ok_or("--vault is required")?,
        notes: number(&flags, "--notes", None)?,
        seed: number(&flags, "--seed", Some(DEFAULT_SEED))?,
        executable: std::env::current_exe()?,
    };
    let receipt = scaling_stages::seed_vault(&options)?;
    write_json(path(&flags, "--json").as_deref(), &receipt)?;
    Ok(true)
}

/// Measure one tier. The exit status reports only whether the measurement
/// ran; the tier's threshold checks are printed as diagnostics, and only
/// `gate` decides the rule.
fn measure(arguments: &[std::ffi::OsString]) -> Result<bool> {
    let flags = flags(arguments, &["--vault", "--warmup", "--samples", "--json"])?;
    let options = scaling_stages::MeasureOptions {
        vault: path(&flags, "--vault").ok_or("--vault is required")?,
        warmup: number(&flags, "--warmup", Some(DEFAULT_WARMUP))?,
        samples: number(&flags, "--samples", Some(DEFAULT_SAMPLES))?,
        executable: std::env::current_exe()?,
    };
    let report = scaling_stages::measure_vault(&options)?;
    let output = path(&flags, "--json");
    match output.as_deref() {
        Some(output) => {
            write_json(Some(output), &report)?;
            print_summary(&report);
        }
        None => write_json(None, &report)?,
    }
    Ok(true)
}

/// Read one tier's report; a missing flag or an unreadable file is part of
/// the verdict, not an early exit.
fn tier_report(flags: &Flags, flag: &str) -> Option<Result<scaling_stages::MeasureReport, String>> {
    let path = path(flags, flag)?;
    Some(
        std::fs::read(&path)
            .map_err(|error| format!("{}: {error}", path.display()))
            .and_then(|bytes| {
                serde_json::from_slice(&bytes)
                    .map_err(|error| format!("{}: {error}", path.display()))
            }),
    )
}

fn input(
    report: Option<&Result<scaling_stages::MeasureReport, String>>,
) -> scaling_stages::TierInput<'_> {
    match report {
        None => scaling_stages::TierInput::Missing,
        Some(Err(error)) => scaling_stages::TierInput::Unreadable(error),
        Some(Ok(report)) => scaling_stages::TierInput::Report(report),
    }
}

/// Score the three tiers together and exit with the one combined verdict.
fn gate(arguments: &[std::ffi::OsString]) -> Result<bool> {
    let flags = flags(
        arguments,
        &["--tier-1k", "--tier-10k", "--tier-100k", "--json"],
    )?;
    let reports = [
        tier_report(&flags, "--tier-1k"),
        tier_report(&flags, "--tier-10k"),
        tier_report(&flags, "--tier-100k"),
    ];
    let [baseline, middle, scaled] = &reports;
    let verdict = scaling_stages::FROZEN_RULE.evaluate([
        input(baseline.as_ref()),
        input(middle.as_ref()),
        input(scaled.as_ref()),
    ]);
    if let Some(output) = path(&flags, "--json") {
        write_json(Some(&output), &verdict)?;
    }
    for outcome in &verdict.outcomes {
        print_outcome("gate", outcome);
    }
    println!("scaling gate passed: {}", verdict.passed);
    Ok(verdict.passed)
}

fn print_outcome(label: &str, outcome: &scaling_stages::RuleOutcome) {
    let value = |value: Option<u64>| value.map_or("-".to_owned(), |value| value.to_string());
    println!(
        "{label} {:<12} {:<17} notes {:>6} observed {:>12} limit {:>12} {:?}: {}",
        outcome.rule,
        outcome.operation.as_deref().unwrap_or("-"),
        value(outcome.notes),
        value(outcome.observed),
        value(outcome.limit),
        outcome.status,
        outcome.detail,
    );
}

fn print_summary(report: &scaling_stages::MeasureReport) {
    let load = |centis: Option<u64>| {
        centis.map_or("-".to_owned(), |centis| {
            format!("{}.{:02}", centis / 100, centis % 100)
        })
    };
    let build = &report.host.build;
    println!(
        "notes {} | load1 start {} end {} | admitted {} | build {}{} engine {} | exe sha256 {} | \
         fs {}",
        report.notes,
        load(report.host.load1_centis),
        load(report.load1_end_centis),
        report.admitted,
        build.build_source_rev,
        match build.build_source_dirty {
            Some(false) => "",
            Some(true) => "+dirty",
            None => "+unknown",
        },
        build.compiled_engine_rev,
        build.executable_sha256,
        report.host.filesystem.as_deref().unwrap_or("unknown"),
    );
    for operation in &report.operations {
        let admitted = operation.admitted_calls;
        println!(
            "{:<17} p50 {:>11} ms  p95 {:>11} ms  admitted {admitted}/{}",
            operation.operation,
            scaling_stages::display_ms(operation.p50_ns),
            scaling_stages::display_ms(operation.p95_ns),
            operation.calls.len(),
        );
        if let Some(diagnostic) = &operation.diagnostic {
            let reads = diagnostic
                .replayed_snapshot_reads
                .map_or("uncounted".to_owned(), |reads| reads.to_string());
            let parts: Vec<String> = diagnostic
                .stages
                .iter()
                .map(|stage| {
                    format!(
                        "{}×{} {}",
                        stage.stage,
                        stage.calls,
                        scaling_stages::display_ms(stage.elapsed_ns)
                    )
                })
                .collect();
            println!(
                "    diagnostic ({:?}, sample {}): replayed snapshot reads {reads}; {}",
                diagnostic.method,
                diagnostic.sample,
                parts.join(", ")
            );
        }
    }
    for outcome in scaling_stages::FROZEN_RULE.tier_checks(report) {
        print_outcome("tier diagnostic", &outcome);
    }
    println!("the gate needs all three tiers: run `first-journey-stages gate`");
}
