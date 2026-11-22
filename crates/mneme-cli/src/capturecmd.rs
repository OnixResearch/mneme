//! Operator-owned capture protocol, production runs and deterministic probes.

#[derive(clap::Subcommand)]
pub(crate) enum Command {
    /// Generate redistributable controls, not natural speech/handwriting evidence.
    Generate {
        #[arg(long)]
        directory: std::path::PathBuf,
    },
    /// Freeze exact originals, withheld truth, settings and thresholds before inference.
    Freeze {
        #[arg(long)]
        corpus: std::path::PathBuf,
        #[arg(long)]
        truth: std::path::PathBuf,
        #[arg(long)]
        profile: std::path::PathBuf,
        #[arg(long)]
        source: std::path::PathBuf,
        #[arg(long)]
        destination: std::path::PathBuf,
    },
    /// Execute production capture, recognition, search, correction and reprocessing.
    Run {
        #[arg(long)]
        corpus: std::path::PathBuf,
        #[arg(long)]
        truth: std::path::PathBuf,
        #[arg(long)]
        freeze: std::path::PathBuf,
        #[arg(long)]
        source: std::path::PathBuf,
        #[arg(long)]
        directory: std::path::PathBuf,
        /// Recover this same interrupted run; never implicitly retry uncertain inference.
        #[arg(long)]
        resume: bool,
    },
    /// Exercise real jobs, storage, access and signed large-asset folder exchange.
    Lifecycle {
        #[arg(long, default_value = "fixtures/evaluation")]
        fixtures: std::path::PathBuf,
        #[arg(long)]
        source: std::path::PathBuf,
        #[arg(long)]
        directory: std::path::PathBuf,
    },
    /// Retain a scoped, attributed operator decision; never change a product setting.
    Decide {
        #[arg(long, required = true)]
        report: Vec<std::path::PathBuf>,
        #[arg(long)]
        lifecycle_report: std::path::PathBuf,
        #[arg(long, value_parser = ["continue", "change-default", "defer"])]
        decision: String,
        #[arg(long)]
        reason: String,
        #[arg(long)]
        actor: String,
        #[arg(long)]
        destination: std::path::PathBuf,
    },
    /// Internal deterministic lifecycle worker; not an inference backend.
    #[command(hide = true)]
    Worker {
        #[arg(long)]
        mode: String,
        #[arg(long)]
        gate: Option<std::path::PathBuf>,
    },
    /// Internal process-death lifecycle runner.
    #[command(hide = true)]
    LifecycleChild {
        #[arg(long)]
        workspace: std::path::PathBuf,
        #[arg(long)]
        capture: String,
        #[arg(long)]
        gate: std::path::PathBuf,
        #[arg(long)]
        report: std::path::PathBuf,
    },
}

/// What a capture command leaves for the shell to print.
enum Outcome {
    Report {
        value: serde_json::Value,
        is_passed: bool,
    },
    Written,
}

pub(crate) fn run(command: Command) -> Result<std::process::ExitCode, crate::CliError> {
    match execute(command)? {
        Outcome::Report { value, is_passed } => {
            crate::print_json(&value)?;
            Ok(if is_passed {
                std::process::ExitCode::SUCCESS
            } else {
                std::process::ExitCode::FAILURE
            })
        }
        Outcome::Written => Ok(std::process::ExitCode::SUCCESS),
    }
}

fn execute(command: Command) -> Result<Outcome, crate::CliError> {
    match command {
        Command::Generate { directory } => {
            encoded(mneme_eval::capture::write_controls(&directory), true)
        }
        Command::Freeze {
            corpus,
            truth,
            profile,
            source,
            destination,
        } => encoded(
            mneme_eval::capture::freeze(&corpus, &truth, &profile, &source, &destination),
            true,
        ),
        Command::Run {
            corpus,
            truth,
            freeze,
            source,
            directory,
            resume,
        } => run_capture(mneme_eval::capture::RunOptions {
            corpus: &corpus,
            truth: &truth,
            freeze: &freeze,
            source: &source,
            directory: &directory,
            resume,
        }),
        Command::Lifecycle {
            fixtures,
            source,
            directory,
        } => lifecycle(&fixtures, &source, &directory),
        Command::Decide {
            report,
            lifecycle_report,
            decision,
            reason,
            actor,
            destination,
        } => encoded(
            mneme_eval::capture::decide(mneme_eval::capture::Decision {
                reports: &report,
                lifecycle_report: &lifecycle_report,
                decision: &decision,
                reason: &reason,
                actor: &actor,
                destination: &destination,
            }),
            true,
        ),
        Command::Worker { mode, gate } => worker(&mode, gate.as_deref()),
        Command::LifecycleChild {
            workspace,
            capture: pin,
            gate,
            report,
        } => {
            mneme_eval::capture::run_child(&workspace, &pin, &gate, &report)
                .map_err(crate::CliError::Message)?;
            Ok(Outcome::Written)
        }
    }
}

fn lifecycle(
    fixtures: &std::path::Path,
    source: &std::path::Path,
    directory: &std::path::Path,
) -> Result<Outcome, crate::CliError> {
    let report = mneme_eval::capture::run_suites(fixtures, source, directory)
        .map_err(crate::CliError::Message)?;
    let is_passed = report["complete"].as_bool() == Some(true);
    reported(report, is_passed)
}

fn run_capture(options: mneme_eval::capture::RunOptions<'_>) -> Result<Outcome, crate::CliError> {
    let report = mneme_eval::capture::run(options).map_err(crate::CliError::Message)?;
    let is_passed = report.completed && report.qualification == "thresholds-met";
    let value = serde_json::to_value(report)
        .map_err(|error| crate::CliError::Message(error.to_string()))?;
    reported(value, is_passed)
}

fn encoded<T: serde::Serialize>(
    result: Result<T, String>,
    is_passed: bool,
) -> Result<Outcome, crate::CliError> {
    let value = serde_json::to_value(result.map_err(crate::CliError::Message)?)
        .map_err(|error| crate::CliError::Message(error.to_string()))?;
    reported(value, is_passed)
}

fn reported(value: serde_json::Value, is_passed: bool) -> Result<Outcome, crate::CliError> {
    Ok(Outcome::Report { value, is_passed })
}

fn worker(mode: &str, gate: Option<&std::path::Path>) -> Result<Outcome, crate::CliError> {
    let bytes = mneme_eval::capture::worker(mode, gate).map_err(crate::CliError::Message)?;
    std::io::Write::write_all(&mut std::io::stdout().lock(), &bytes)
        .map_err(|error| crate::CliError::Message(error.to_string()))?;
    Ok(Outcome::Written)
}
