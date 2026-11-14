use clap::Subcommand;

mod profile;
mod projection;
mod source;
mod verify;

#[derive(Subcommand)]
pub(crate) enum Command {
    /// Project exact OpenSpec source identities and bounded implementation slices.
    Project {
        #[arg(long, default_value = ".")]
        root: std::path::PathBuf,
    },
    /// Print one reviewed verification profile derived from the admitted controller source.
    Profile {
        #[arg(long, default_value = ".")]
        root: std::path::PathBuf,
        #[arg(value_enum)]
        name: profile::VerificationMode,
    },
    /// Execute the exact caller-pinned profile against an externally captured candidate.
    Verify {
        #[arg(long)]
        candidate_root: std::path::PathBuf,
        #[arg(long)]
        candidate_inventory: std::path::PathBuf,
        #[arg(long)]
        candidate_inventory_sha256: String,
        #[arg(long)]
        profile_file: std::path::PathBuf,
        #[arg(long)]
        profile_sha256: String,
        #[arg(long)]
        work_projection: std::path::PathBuf,
        #[arg(long)]
        work_projection_sha256: String,
        #[arg(long)]
        slice_id: String,
        #[arg(long)]
        work_version: String,
        #[arg(long)]
        artifact_dir: std::path::PathBuf,
        #[arg(long)]
        report: std::path::PathBuf,
        #[arg(long)]
        cancel_file: Option<std::path::PathBuf>,
    },
    /// Recheck a prior local observation, its logs, and its current source binding.
    Check {
        #[arg(long)]
        candidate_root: std::path::PathBuf,
        #[arg(long)]
        candidate_inventory: std::path::PathBuf,
        #[arg(long)]
        candidate_inventory_sha256: String,
        #[arg(long)]
        profile_file: std::path::PathBuf,
        #[arg(long)]
        profile_sha256: String,
        #[arg(long)]
        work_projection: std::path::PathBuf,
        #[arg(long)]
        work_projection_sha256: String,
        #[arg(long)]
        slice_id: String,
        #[arg(long)]
        work_version: String,
        #[arg(long)]
        artifact_dir: std::path::PathBuf,
        #[arg(long)]
        report: std::path::PathBuf,
        #[arg(long)]
        report_sha256: String,
    },
}

pub(crate) fn run(command: Command) -> Result<std::process::ExitCode, crate::CliError> {
    match command {
        Command::Project { root } => run_project(root),
        Command::Profile { root, name } => run_profile(root, name),
        Command::Verify {
            candidate_root,
            candidate_inventory,
            candidate_inventory_sha256,
            profile_file,
            profile_sha256,
            work_projection,
            work_projection_sha256,
            slice_id,
            work_version,
            artifact_dir,
            report,
            cancel_file,
        } => run_verify(VerifyArgs {
            inputs: VerificationArgs {
                candidate_root,
                candidate_inventory,
                candidate_inventory_sha256,
                profile_file,
                profile_sha256,
                work_projection,
                work_projection_sha256,
                slice_id,
                work_version,
                artifact_dir,
                report,
            },
            cancel_file,
        }),
        Command::Check {
            candidate_root,
            candidate_inventory,
            candidate_inventory_sha256,
            profile_file,
            profile_sha256,
            work_projection,
            work_projection_sha256,
            slice_id,
            work_version,
            artifact_dir,
            report,
            report_sha256,
        } => run_check(CheckArgs {
            inputs: VerificationArgs {
                candidate_root,
                candidate_inventory,
                candidate_inventory_sha256,
                profile_file,
                profile_sha256,
                work_projection,
                work_projection_sha256,
                slice_id,
                work_version,
                artifact_dir,
                report,
            },
            report_sha256,
        }),
    }
}

fn run_project(root: std::path::PathBuf) -> Result<std::process::ExitCode, crate::CliError> {
    let (value, is_valid) = projection::project(&root);
    crate::print_json(&value)?;
    Ok(if is_valid {
        std::process::ExitCode::SUCCESS
    } else {
        std::process::ExitCode::from(2)
    })
}

fn run_profile(
    root: std::path::PathBuf,
    name: profile::VerificationMode,
) -> Result<std::process::ExitCode, crate::CliError> {
    let profile = profile::build(&root, name).map_err(crate::CliError::Message)?;
    let value = serde_json::to_value(profile)
        .map_err(|error| crate::CliError::Message(error.to_string()))?;
    crate::print_json(&value)?;
    Ok(std::process::ExitCode::SUCCESS)
}

struct VerificationArgs {
    candidate_root: std::path::PathBuf,
    candidate_inventory: std::path::PathBuf,
    candidate_inventory_sha256: String,
    profile_file: std::path::PathBuf,
    profile_sha256: String,
    work_projection: std::path::PathBuf,
    work_projection_sha256: String,
    slice_id: String,
    work_version: String,
    artifact_dir: std::path::PathBuf,
    report: std::path::PathBuf,
}

impl VerificationArgs {
    fn inputs(&self) -> verify::VerificationInputs<'_> {
        verify::VerificationInputs {
            candidate_root: &self.candidate_root,
            candidate_inventory_path: &self.candidate_inventory,
            candidate_inventory_sha256: &self.candidate_inventory_sha256,
            profile_path: &self.profile_file,
            profile_sha256: &self.profile_sha256,
            projection_path: &self.work_projection,
            projection_sha256: &self.work_projection_sha256,
            slice_id: &self.slice_id,
            work_version: &self.work_version,
            artifact_dir: &self.artifact_dir,
            report_path: &self.report,
        }
    }
}

struct VerifyArgs {
    inputs: VerificationArgs,
    cancel_file: Option<std::path::PathBuf>,
}

struct CheckArgs {
    inputs: VerificationArgs,
    report_sha256: String,
}

fn run_verify(args: VerifyArgs) -> Result<std::process::ExitCode, crate::CliError> {
    let output = verify::execute(args.inputs.inputs(), args.cancel_file.as_deref())
        .map_err(crate::CliError::Message)?;
    crate::print_json(&output.summary)?;
    Ok(if output.passed {
        std::process::ExitCode::SUCCESS
    } else {
        std::process::ExitCode::from(1)
    })
}

fn run_check(args: CheckArgs) -> Result<std::process::ExitCode, crate::CliError> {
    let output = verify::check(args.inputs.inputs(), &args.report_sha256)
        .map_err(crate::CliError::Message)?;
    crate::print_json(&output)?;
    Ok(if output["integrity"] == "valid" {
        std::process::ExitCode::SUCCESS
    } else {
        std::process::ExitCode::from(2)
    })
}
