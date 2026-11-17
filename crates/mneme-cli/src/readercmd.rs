//! Controlled model experiments; operator configuration is separate from fixtures.

use std::io::Write as _;

#[derive(clap::Args)]
struct Inputs {
    #[arg(long, default_value = "fixtures/evaluation")]
    fixtures: std::path::PathBuf,
    /// Development or held-out experiment fixture, relative to the fixture root.
    #[arg(long)]
    fixture: String,
    /// Operator-owned pinned worker/model profile, never read from a fixture.
    #[arg(long)]
    model_config: std::path::PathBuf,
    /// New output file; an earlier experiment report is never overwritten.
    #[arg(long)]
    report: std::path::PathBuf,
}

#[derive(clap::Args)]
pub(crate) struct ReaderArgs {
    #[command(flatten)]
    inputs: Inputs,
    #[arg(long)]
    semantic_config: Option<std::path::PathBuf>,
    #[arg(long, default_value_t = 8)]
    max_items: usize,
    #[arg(long, default_value_t = 4096)]
    max_context_bytes: usize,
    #[arg(long, default_value_t = 1024)]
    max_quote_bytes: usize,
    #[arg(long, default_value_t = 500)]
    recall_time_ms: u64,
}

#[derive(clap::Args)]
pub(crate) struct ExtractorArgs {
    #[command(flatten)]
    inputs: Inputs,
    #[arg(long, default_value_t = 128)]
    max_model_calls: usize,
}

#[derive(clap::Args)]
pub(crate) struct ConsolidationArgs {
    #[command(flatten)]
    inputs: Inputs,
    /// Frozen extractor configuration; omission reports an unavailable model arm.
    #[arg(long)]
    extractor_config: Option<std::path::PathBuf>,
    /// Total model calls available to the whole comparison.
    #[arg(long, default_value_t = 128)]
    max_model_calls: usize,
    /// Model calls available to one production consolidation job.
    #[arg(long, default_value_t = mneme_consolidation::runner::MAX_MODEL_CALLS_PER_JOB)]
    max_model_calls_per_job: u32,
    #[arg(long, default_value_t = 64)]
    max_inputs: usize,
    #[arg(long, default_value_t = 128)]
    max_proposals: usize,
    #[arg(long, default_value_t = 120_000)]
    job_time_ms: u64,
    #[arg(long, default_value_t = 8)]
    max_items: usize,
    #[arg(long, default_value_t = 4096)]
    max_context_bytes: usize,
    #[arg(long, default_value_t = 1024)]
    max_quote_bytes: usize,
    #[arg(long, default_value_t = 500)]
    recall_time_ms: u64,
}

#[derive(clap::Args)]
pub(crate) struct QualificationArgs {
    /// Device-free pinned profile input.
    #[arg(
        long,
        default_value = "fixtures/evaluation/evaluation/qwen38-profile.json"
    )]
    profile: std::path::PathBuf,
    /// New destination for the retained blocked-arm report.
    #[arg(long)]
    report: std::path::PathBuf,
}

pub(crate) fn qualify_qwen(
    args: QualificationArgs,
) -> Result<std::process::ExitCode, crate::CliError> {
    let report = mneme_eval::reader::experiment::qualification::retained_report(&args.profile)
        .map_err(crate::CliError::Message)?;
    emit(&args.report, &report)?;
    Ok(std::process::ExitCode::SUCCESS)
}

pub(crate) fn consolidation(
    args: ConsolidationArgs,
) -> Result<std::process::ExitCode, crate::CliError> {
    let control = crate::modelconfig::interruptible_control()?;
    let (reader, invocation) = crate::modelconfig::generative(
        &args.inputs.model_config,
        crate::modelconfig::GenerativeRole::Reader,
    )?;
    let extractor = args
        .extractor_config
        .as_deref()
        .map(|path| {
            crate::modelconfig::generative(path, crate::modelconfig::GenerativeRole::Extractor)
        })
        .transpose()?;
    let options = mneme_eval::reader::experiment::consolidation::Options {
        reader_limits: mneme_eval::reader::experiment::runner::Limits {
            max_items: args.max_items,
            max_context_bytes: args.max_context_bytes,
            max_quote_bytes: args.max_quote_bytes,
            max_input_bytes: invocation.max_input_bytes,
            max_output_bytes: invocation.max_output_bytes,
            max_wall_time: invocation.max_wall_time,
            recall_max_time_ms: u128::from(args.recall_time_ms),
        },
        extractor: extractor.as_ref().map(|(model, _)| model),
        extractor_limits: extractor.as_ref().map(|(_, limits)| {
            mneme_eval::reader::experiment::extractor::Limits {
                invocation: *limits,
                max_model_calls: args.max_model_calls,
            }
        }),
        job_limits: mneme_consolidation::JobLimits {
            max_inputs: args.max_inputs,
            max_proposals: args.max_proposals,
            max_time_ms: args.job_time_ms,
            max_model_calls: args.max_model_calls_per_job,
        },
    };
    let report = mneme_eval::reader::experiment::consolidation::run(
        &args.inputs.fixtures,
        &args.inputs.fixture,
        &reader,
        &options,
        &control,
    )
    .map_err(crate::CliError::Message)?;
    emit(&args.inputs.report, &report)?;
    Ok(std::process::ExitCode::SUCCESS)
}

pub(crate) fn reader(args: ReaderArgs) -> Result<std::process::ExitCode, crate::CliError> {
    let control = crate::modelconfig::interruptible_control()?;
    let (model, invocation) = crate::modelconfig::generative(
        &args.inputs.model_config,
        crate::modelconfig::GenerativeRole::Reader,
    )?;
    let semantic = args
        .semantic_config
        .as_deref()
        .map(crate::modelconfig::load)
        .transpose()?;
    let limits = mneme_eval::reader::experiment::runner::Limits {
        max_items: args.max_items,
        max_context_bytes: args.max_context_bytes,
        max_quote_bytes: args.max_quote_bytes,
        max_input_bytes: invocation.max_input_bytes,
        max_output_bytes: invocation.max_output_bytes,
        max_wall_time: invocation.max_wall_time,
        recall_max_time_ms: u128::from(args.recall_time_ms),
    };
    let report = mneme_eval::reader::experiment::runner::run(
        &args.inputs.fixtures,
        &args.inputs.fixture,
        &model,
        &mneme_eval::reader::experiment::runner::Options {
            limits,
            semantic: semantic.as_ref(),
        },
        &control,
    )
    .map_err(crate::CliError::Message)?;
    emit(&args.inputs.report, &report)?;
    Ok(std::process::ExitCode::SUCCESS)
}

pub(crate) fn extractor(args: ExtractorArgs) -> Result<std::process::ExitCode, crate::CliError> {
    let control = crate::modelconfig::interruptible_control()?;
    let (model, invocation) = crate::modelconfig::generative(
        &args.inputs.model_config,
        crate::modelconfig::GenerativeRole::Extractor,
    )?;
    let report = mneme_eval::reader::experiment::extractor::run(
        &args.inputs.fixtures,
        &args.inputs.fixture,
        &mneme_eval::reader::experiment::extractor::Options {
            model: Some(&model),
            limits: Some(mneme_eval::reader::experiment::extractor::Limits {
                invocation,
                max_model_calls: args.max_model_calls,
            }),
        },
        &control,
    )
    .map_err(crate::CliError::Message)?;
    emit(&args.inputs.report, &report)?;
    Ok(std::process::ExitCode::SUCCESS)
}

// A valid report may contain negative or unavailable outcomes. Exit success
// means the observation was written, not that a model or capability qualified.
fn emit(path: &std::path::Path, report: &impl serde::Serialize) -> Result<(), crate::CliError> {
    let rendered = serde_json::to_string_pretty(report)
        .map_err(|error| crate::CliError::Message(error.to_string()))?;
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|error| {
            crate::CliError::Message(format!(
                "cannot create experiment report {}: {error}",
                path.display()
            ))
        })?;
    file.write_all(rendered.as_bytes())
        .and_then(|()| file.write_all(b"\n"))
        .and_then(|()| file.sync_all())
        .map_err(|error| {
            crate::CliError::Message(format!("cannot persist experiment report: {error}"))
        })?;
    crate::write_stdout(&rendered)?;
    crate::write_stdout("\n")
}
