use clap::Args;

/// Arguments for the opt-in interaction-net measurement.
#[derive(Args)]
pub(crate) struct InetArgs {
    /// Versioned measurement request JSON.
    #[arg(long)]
    request: std::path::PathBuf,
    /// Noble executable whose path and digest the request binds.
    #[arg(long)]
    noble_bin: std::path::PathBuf,
    /// Output path for the complete measurement report.
    #[arg(long)]
    report: Option<std::path::PathBuf>,
    /// Repetitions per arm: one first attempt and the rest repeated.
    #[arg(long, default_value_t = 5)]
    repetitions: u32,
}

/// The outcome each failure probe must report, and the boundary it tests.
const EXPECTED_PROBES: [(&str, &str, mneme_eval::inet::Outcome); 7] = [
    (
        "unavailable-executable",
        "noble-process",
        mneme_eval::inet::Outcome::Unavailable,
    ),
    (
        "one-interaction-fuel",
        "noble-process",
        mneme_eval::inet::Outcome::Exhausted,
    ),
    (
        "one-millisecond-deadline",
        "noble-process",
        mneme_eval::inet::Outcome::Timeout,
    ),
    (
        "pre-cancelled-process",
        "noble-process",
        mneme_eval::inet::Outcome::Cancelled,
    ),
    (
        "output-cap",
        "noble-process",
        mneme_eval::inet::Outcome::Invalid,
    ),
    (
        "out-of-domain-feature",
        "host-admission",
        mneme_eval::inet::Outcome::Refused,
    ),
    (
        "unsupported-operation",
        "host-admission",
        mneme_eval::inet::Outcome::Unsupported,
    ),
];

pub(crate) fn run(args: InetArgs) -> Result<std::process::ExitCode, crate::CliError> {
    let request =
        mneme_eval::inet::load_request(&args.request).map_err(crate::CliError::Message)?;
    let directory = args
        .request
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| std::path::Path::new("."));
    let report = mneme_eval::inet::measure(&request, directory, &args.noble_bin, args.repetitions)
        .map_err(crate::CliError::Message)?;
    let is_successful = has_passed(&report);
    let mut encoded = serde_json::to_string_pretty(&report).map_err(|error| {
        crate::CliError::Message(format!("cannot serialize the inet measurement: {error}"))
    })?;
    encoded.push('\n');
    match args.report {
        Some(path) => std::fs::write(&path, &encoded).map_err(|error| {
            crate::CliError::Message(format!(
                "cannot write the inet report {}: {error}",
                path.display()
            ))
        })?,
        None => crate::write_stdout(&encoded)?,
    }
    Ok(if is_successful {
        std::process::ExitCode::SUCCESS
    } else {
        std::process::ExitCode::FAILURE
    })
}

/// A measurement passes when the harness was optimized, every attempt and
/// control was complete and exact, and every probe reported its own outcome.
fn has_passed(report: &mneme_eval::inet::MeasurementReport) -> bool {
    let is_release = report.harness_build == "release";
    let has_exact_attempts = report.workloads.iter().all(|workload| {
        workload.samples.iter().all(|sample| {
            sample.outcome == mneme_eval::inet::Outcome::Complete
                && sample.exact_match == Some(true)
        })
    });
    let has_exact_controls = !report.controls.is_empty()
        && report.controls.iter().all(|control| {
            control.outcome == mneme_eval::inet::Outcome::Complete
                && control.exact_match == Some(true)
        });
    let has_expected_probes = report.failures.len() == EXPECTED_PROBES.len()
        && EXPECTED_PROBES.iter().all(|(probe, boundary, outcome)| {
            report.failures.iter().any(|failure| {
                failure.probe == *probe
                    && failure.boundary == *boundary
                    && failure.outcome == *outcome
            })
        });
    is_release && has_exact_attempts && has_exact_controls && has_expected_probes
}
