//! CLI/UI share one job definition and one engine-owned state machine.

#[derive(clap::Args)]
pub(crate) struct Args {
    root: std::path::PathBuf,
    capture: String,
    #[arg(long)]
    scope: String,
    /// handwriting.json; otherwise Mneme's configuration directory.
    #[arg(long)]
    handwriting: Option<std::path::PathBuf>,
    /// Zero selects the shared initial job. 1..128 selects a distinct,
    /// durable reprocess request, using the native surface's request IDs.
    #[arg(long, default_value_t = 0, value_parser = clap::value_parser!(u32).range(0..=128))]
    request: u32,
}

pub(super) enum Action {
    Recognize,
    Retry,
    Status,
}

pub(super) fn settings(
    file: Option<&std::path::Path>,
) -> Result<mneme_desktop::notes::workers::handwriting::Settings, crate::CliError> {
    if let Some(file) = file {
        let json = super::read_file(file, 32 * 1024)?;
        return mneme_desktop::notes::workers::handwriting::Settings::from_json(
            std::str::from_utf8(&json).map_err(super::failure)?,
        )
        .map_err(crate::CliError::Message);
    }
    let directory = mneme_desktop::notes::prefs::Store::directory();
    mneme_desktop::notes::workers::handwriting::Settings::load(directory.as_deref()).map_err(crate::CliError::Message)?
        .ok_or_else(|| crate::CliError::Message("handwriting recognition is not configured; write handwriting.json or pass --handwriting. Originals remain usable without it".to_owned()))
}

pub(super) fn run(args: &Args, action: Action) -> Result<std::process::ExitCode, crate::CliError> {
    let settings = settings(args.handwriting.as_deref())?;
    let vault = mneme_desktop::notes::Vault::open(
        &args.root,
        mneme_desktop::notes::workers::handwriting::RECOGNITION_ACTOR,
        crate::parse_scope_id(&args.scope)?,
    );
    let mut job = mneme_desktop::notes::workers::handwriting::job(
        &vault,
        super::pin(&args.capture)?,
        &settings,
    )
    .map_err(crate::CliError::Message)?;
    if args.request != 0 {
        job.job_id = format!("{}-reprocess-{}", job.job_id, args.request);
    }
    let mut workspace = crate::open_workspace(vault.root())?;
    if matches!(action, Action::Status) {
        let report =
            mneme_consolidation::recognition::status(&workspace, &job).map_err(super::failure)?;
        crate::print_json(&report.map_or_else(
            || serde_json::json!({"job":job.job_id,"state":"not-queued"}),
            |report| report_json(&job.job_id, &report),
        ))?;
        return Ok(std::process::ExitCode::SUCCESS);
    }
    let control = crate::modelconfig::interruptible_control()?;
    mneme_consolidation::recognition::queue(&mut workspace, &job).map_err(super::failure)?;
    if matches!(action, Action::Retry) {
        mneme_consolidation::recognition::retry(&mut workspace, &job).map_err(super::failure)?;
    }
    let report = mneme_consolidation::recognition::run(&mut workspace, &job, &control)
        .map_err(super::failure)?;
    crate::print_json(&report_json(&job.job_id, &report))?;
    if control.is_cancelled() {
        return Ok(std::process::ExitCode::from(130));
    }
    Ok(
        if report.state == mneme_consolidation::recognition::JobState::Complete {
            std::process::ExitCode::SUCCESS
        } else {
            std::process::ExitCode::FAILURE
        },
    )
}

fn report_json(id: &str, report: &mneme_consolidation::recognition::Report) -> serde_json::Value {
    let units: Vec<_> = report.units.iter().map(|unit| {
        let page = match unit.selector {
            mneme_consolidation::recognition::UnitSelector::Page { page }
            | mneme_consolidation::recognition::UnitSelector::Region { page, .. } => Some(page),
            mneme_consolidation::recognition::UnitSelector::Whole
            | mneme_consolidation::recognition::UnitSelector::Audio { .. } => None,
        };
        serde_json::json!({"page":page,"state":unit.state,"attempts":unit.attempts,"run":unit.run.map(|run| run.to_hex()),"detail":unit.detail})
    }).collect();
    serde_json::json!({"job":id,"state":format!("{:?}",report.state).to_lowercase(),"published":report.published,"total":report.total,"charged":report.charged,"pages":units,"coverage-note":"A published page may have unread regions; inspect its recognition coverage and page map. No-detection/empty output is not proof of a blank page."})
}
