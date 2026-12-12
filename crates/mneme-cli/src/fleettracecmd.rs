//! `mneme eval fleet-trace`: analyze a content-free fleet MCP JSONL trace.

#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub(crate) enum FleetTraceOutput {
    Human,
    Json,
}

#[derive(PartialEq, Eq)]
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub(crate) enum BoundsGate {
    ReportOnly,
    FailOnViolation,
}

/// Analyze a content-free fleet MCP JSONL trace and optionally emit a `#17` workload profile.
pub(crate) fn fleet_trace(
    trace_path: &std::path::Path,
    report_path: Option<&std::path::Path>,
    sustained_config_path: Option<&std::path::Path>,
    storage_medium: &str,
    output: FleetTraceOutput,
    gate: BoundsGate,
) -> Result<std::process::ExitCode, crate::CliError> {
    let records =
        mneme_eval::fleettrace::read_jsonl_file(trace_path).map_err(crate::CliError::Message)?;
    let policy = mneme_eval::fleettrace::LatencyPolicy::default_fleet();
    let analyzed = mneme_eval::fleettrace::analyze(&records, &policy, storage_medium)
        .map_err(crate::CliError::Message)?;

    if let Some(path) = report_path {
        let bytes = serde_json::to_vec_pretty(&analyzed)
            .map_err(|error| crate::CliError::Message(error.to_string()))?;
        std::fs::write(path, bytes).map_err(|error| {
            crate::CliError::Message(format!("cannot write {}: {error}", path.display()))
        })?;
    }
    if let Some(path) = sustained_config_path {
        let bytes = serde_json::to_vec_pretty(&analyzed.workload_profile.sustained_parameters)
            .map_err(|error| crate::CliError::Message(error.to_string()))?;
        std::fs::write(path, bytes).map_err(|error| {
            crate::CliError::Message(format!("cannot write {}: {error}", path.display()))
        })?;
    }

    match output {
        FleetTraceOutput::Json => {
            let value = serde_json::to_value(&analyzed)
                .map_err(|error| crate::CliError::Message(error.to_string()))?;
            crate::print_json(&value)?;
        }
        FleetTraceOutput::Human => {
            crate::write_stdout(&analyzed.render_human())?;
        }
    }

    if gate == BoundsGate::FailOnViolation && !analyzed.all_bounds_satisfied {
        Ok(std::process::ExitCode::FAILURE)
    } else {
        Ok(std::process::ExitCode::SUCCESS)
    }
}
