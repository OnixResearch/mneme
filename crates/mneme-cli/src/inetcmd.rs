use clap::Args;

/// Arguments for the synthetic, opt-in interaction-net benchmark.
#[derive(Args)]
pub(crate) struct InetArgs {
    /// Versioned synthetic request JSON.
    #[arg(long)]
    request: std::path::PathBuf,
    /// Exact Noble CLI executable whose digest is named in the request.
    #[arg(long)]
    noble_bin: std::path::PathBuf,
    /// Optional output path for the complete result report.
    #[arg(long)]
    report: Option<std::path::PathBuf>,
    /// Measure three frozen synthetic batch sizes against direct Rust and packed Noble.
    #[arg(long, required = true)]
    benchmark: bool,
    /// Repetitions per arm; one first-process and remaining fresh-process observations.
    #[arg(long, default_value_t = 5)]
    repetitions: usize,
}

pub(crate) fn run(args: InetArgs) -> Result<std::process::ExitCode, crate::CliError> {
    if !args.benchmark {
        return Err(crate::CliError::Message(
            "inet supports only the explicitly requested synthetic benchmark".to_owned(),
        ));
    }
    let request =
        mneme_eval::inet::load_request(&args.request).map_err(crate::CliError::Message)?;
    let directory = args
        .request
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| std::path::Path::new("."));
    let report = mneme_eval::inet::measure(&request, directory, &args.noble_bin, args.repetitions)
        .map_err(crate::CliError::Message)?;
    let successful = measurement_passes(&report);
    let encoded = serde_json::to_vec_pretty(&report).map_err(|error| {
        crate::CliError::Message(format!("cannot serialize inet measurement: {error}"))
    })?;
    if let Some(path) = args.report {
        std::fs::write(&path, &encoded).map_err(|error| {
            crate::CliError::Message(format!(
                "cannot write inet report {}: {error}",
                path.display()
            ))
        })?;
    } else {
        let mut output = String::from_utf8(encoded).map_err(|error| {
            crate::CliError::Message(format!("inet report is not UTF-8: {error}"))
        })?;
        output.push('\n');
        crate::write_stdout(&output)?;
    }
    Ok(if successful {
        std::process::ExitCode::SUCCESS
    } else {
        std::process::ExitCode::FAILURE
    })
}

fn measurement_passes(report: &mneme_eval::inet::MeasurementReport) -> bool {
    let outputs_match = report.workloads.iter().all(|workload| {
        workload.samples.iter().all(|sample| {
            sample.outcome == mneme_eval::inet::Outcome::Complete
                && sample.exact_match == Some(true)
        })
    });
    let controls_match = report.controls.iter().all(|control| {
        control.outcome == mneme_eval::inet::Outcome::Complete && control.exact_match == Some(true)
    });
    let outcomes_match = [
        (
            "unavailable-executable",
            mneme_eval::inet::Outcome::Unavailable,
        ),
        ("one-interaction-fuel", mneme_eval::inet::Outcome::Exhausted),
        (
            "one-millisecond-deadline",
            mneme_eval::inet::Outcome::Timeout,
        ),
        (
            "pre-cancelled-process",
            mneme_eval::inet::Outcome::Cancelled,
        ),
        ("output-cap", mneme_eval::inet::Outcome::Invalid),
        ("out-of-domain-feature", mneme_eval::inet::Outcome::Refused),
        (
            "unsupported-operation",
            mneme_eval::inet::Outcome::Unsupported,
        ),
    ]
    .into_iter()
    .all(|(probe, expected)| {
        report
            .failures
            .iter()
            .any(|failure| failure.probe == probe && failure.outcome == expected)
    });
    outputs_match && controls_match && outcomes_match
}
