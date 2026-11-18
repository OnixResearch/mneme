//! Engineering investigations and exact retained passage citations.

#[derive(clap::Args)]
pub(crate) struct Workspace {
    root: std::path::PathBuf,
    #[arg(long, default_value = "user:default")]
    scope: String,
    #[arg(long, default_value = "cli")]
    actor: String,
}

impl Workspace {
    fn vault(&self) -> Result<mneme_desktop::notes::Vault, crate::CliError> {
        Ok(mneme_desktop::notes::Vault::open(
            &self.root,
            &self.actor,
            crate::parse_scope_id(&self.scope)?,
        ))
    }
}

#[derive(clap::Subcommand)]
pub(crate) enum Command {
    /// Import a retained README regression report without running a benchmark.
    ManifestPilot {
        #[command(flatten)]
        workspace: Workspace,
        #[arg(long)]
        readme: std::path::PathBuf,
        #[arg(long)]
        result_artifact: Option<std::path::PathBuf>,
    },
    /// List a bounded page of currently accessible investigations.
    List {
        #[command(flatten)]
        workspace: Workspace,
        #[arg(long, default_value_t = 0)]
        offset: u32,
        #[arg(long, default_value_t = 20)]
        limit: u32,
    },
    /// Inspect one selected workflow revision with current evidence/access.
    Show {
        #[command(flatten)]
        workspace: Workspace,
        id: String,
        #[arg(long)]
        revision: Option<String>,
        #[arg(long, default_value_t = 32)]
        limit: u32,
    },
    /// Print an editable intent; save the JSON, edit proposal, then put it.
    Prepare {
        #[command(flatten)]
        workspace: Workspace,
        #[arg(long)]
        id: Option<String>,
        #[arg(long)]
        question: Option<String>,
    },
    /// Commit an Edit JSON file unchanged through engine CAS/idempotency.
    Put {
        #[command(flatten)]
        workspace: Workspace,
        file: std::path::PathBuf,
    },
    /// Select an exact half-open UTF-8 range using a revision-fenced Select JSON.
    Select {
        #[command(flatten)]
        workspace: Workspace,
        file: std::path::PathBuf,
    },
    /// Attach a selected passage to an investigation/item/native work reference.
    Attach(AttachArgs),
    /// Copy a current view's citation to stdout after revalidation.
    Copy {
        #[command(flatten)]
        workspace: Workspace,
        file: std::path::PathBuf,
        #[arg(long)]
        view: String,
        #[arg(long)]
        view_generation: u64,
    },
    /// Reopen a durable mneme-passage URI at its retained revision.
    Open {
        #[command(flatten)]
        workspace: Workspace,
        uri: String,
    },
    /// Capture actual read-only Cairn `adr status`; no acceptance or dispatch.
    ProjectAdr {
        #[command(flatten)]
        workspace: Workspace,
        #[arg(long)]
        investigation: Option<String>,
        #[arg(long)]
        executable: std::path::PathBuf,
        #[arg(long)]
        store: std::path::PathBuf,
        #[arg(long)]
        document: String,
    },
}

#[derive(clap::Args)]
pub(crate) struct AttachArgs {
    #[command(flatten)]
    workspace: Workspace,
    #[arg(long)]
    edit: std::path::PathBuf,
    #[arg(long)]
    selection: std::path::PathBuf,
    #[arg(long)]
    view: String,
    #[arg(long)]
    view_generation: u64,
    #[arg(long, default_value = "investigation")]
    target: String,
    #[arg(long, default_value = "")]
    interpretation: String,
    #[arg(long, value_enum, default_value = "organization")]
    relation: Relation,
}

#[derive(Clone, Copy, clap::ValueEnum)]
pub(crate) enum Relation {
    Organization,
    Support,
    Challenge,
}

fn message(error: impl std::fmt::Display) -> crate::CliError {
    crate::CliError::Message(error.to_string())
}

fn input<T: serde::de::DeserializeOwned>(path: &std::path::Path) -> Result<T, crate::CliError> {
    let file = std::fs::File::open(path).map_err(message)?;
    let mut bytes = Vec::new();
    std::io::Read::read_to_end(
        &mut std::io::Read::take(
            file,
            mneme_desktop::model::research::MAX_BYTES as u64 + 16385,
        ),
        &mut bytes,
    )
    .map_err(message)?;
    if bytes.len() > mneme_desktop::model::research::MAX_BYTES + 16384 {
        return Err(message("research command exceeds input bound"));
    }
    serde_json::from_slice(&bytes).map_err(message)
}

fn text_input(path: &std::path::Path) -> Result<String, crate::CliError> {
    let file = std::fs::File::open(path).map_err(message)?;
    let mut bytes = Vec::new();
    std::io::Read::read_to_end(
        &mut std::io::Read::take(
            file,
            mneme_desktop::model::research::passage::MAX_SOURCE as u64 + 1,
        ),
        &mut bytes,
    )
    .map_err(message)?;
    if bytes.len() > mneme_desktop::model::research::passage::MAX_SOURCE {
        return Err(message("retained report exceeds 4 MiB"));
    }
    String::from_utf8(bytes).map_err(message)
}

fn output(value: &impl serde::Serialize) -> Result<std::process::ExitCode, crate::CliError> {
    crate::print_json(&serde_json::to_value(value).map_err(message)?)?;
    Ok(std::process::ExitCode::SUCCESS)
}

pub(crate) fn run(command: Command) -> Result<std::process::ExitCode, crate::CliError> {
    match command {
        Command::ManifestPilot {
            workspace,
            readme,
            result_artifact,
        } => run_manifest_pilot(workspace, readme, result_artifact),
        Command::List {
            workspace,
            offset,
            limit,
        } => output(
            &workspace
                .vault()?
                .research_list(offset, limit)
                .map_err(message)?,
        ),
        Command::Show {
            workspace,
            id,
            revision,
            limit,
        } => run_show(workspace, id, revision, limit),
        Command::Prepare {
            workspace,
            id,
            question,
        } => run_prepare(workspace, id, question),
        Command::Put { workspace, file } => run_put(workspace, file),
        Command::Select { workspace, file } => output(
            &workspace
                .vault()?
                .select_passage(&input(&file)?)
                .map_err(message)?,
        ),
        Command::Attach(args) => run_attach(args),
        Command::Copy {
            workspace,
            file,
            view,
            view_generation,
        } => run_copy(workspace, file, view, view_generation),
        Command::Open { workspace, uri } => run_open(workspace, uri),
        Command::ProjectAdr {
            workspace,
            investigation,
            executable,
            store,
            document,
        } => run_project_adr(workspace, investigation, executable, store, document),
    }
}

fn run_prepare(
    workspace: Workspace,
    id: Option<String>,
    question: Option<String>,
) -> Result<std::process::ExitCode, crate::CliError> {
    let vault = workspace.vault()?;
    let edit = vault
        .prepare_research(id.as_deref(), question.as_deref())
        .map_err(message)?;
    output(&edit)
}

fn run_copy(
    workspace: Workspace,
    file: std::path::PathBuf,
    view: String,
    view_generation: u64,
) -> Result<std::process::ExitCode, crate::CliError> {
    let text = workspace
        .vault()?
        .copy_passage(&input(&file)?, &view, view_generation)
        .map_err(message)?;
    crate::write_stdout(&format!("{text}\n"))?;
    Ok(std::process::ExitCode::SUCCESS)
}

fn run_open(workspace: Workspace, uri: String) -> Result<std::process::ExitCode, crate::CliError> {
    let citation =
        mneme_desktop::model::research::passage::Citation::from_uri(&uri).map_err(message)?;
    output(
        &workspace
            .vault()?
            .open_passage(&citation)
            .map_err(message)?,
    )
}

fn run_put(
    workspace: Workspace,
    file: std::path::PathBuf,
) -> Result<std::process::ExitCode, crate::CliError> {
    let edit: mneme_desktop::model::research::Edit = input(&file)?;
    let saved = workspace.vault()?.save_research(&edit).map_err(|error| {
        message(format!(
            "{error}; proposed edit remains in {}",
            file.display()
        ))
    })?;
    output(&saved)
}

fn run_manifest_pilot(
    workspace: Workspace,
    readme: std::path::PathBuf,
    result_artifact: Option<std::path::PathBuf>,
) -> Result<std::process::ExitCode, crate::CliError> {
    let readme = text_input(&readme)?;
    let artifact = result_artifact.as_deref().map(text_input).transpose()?;
    output(
        &workspace
            .vault()?
            .manifest_reuse_pilot(&readme, artifact.as_deref())
            .map_err(message)?,
    )
}

fn run_show(
    workspace: Workspace,
    id: String,
    revision: Option<String>,
    limit: u32,
) -> Result<std::process::ExitCode, crate::CliError> {
    let id = mneme_core::RecordId::from_hex(&id).map_err(message)?;
    let revision = revision
        .as_deref()
        .map(mneme_core::WorkspaceRevisionId::from_hex)
        .transpose()
        .map_err(message)?;
    output(
        &workspace
            .vault()?
            .research_projection(id, revision, limit)
            .map_err(message)?,
    )
}

fn run_project_adr(
    workspace: Workspace,
    investigation: Option<String>,
    executable: std::path::PathBuf,
    store: std::path::PathBuf,
    document: String,
) -> Result<std::process::ExitCode, crate::CliError> {
    let vault = workspace.vault()?;
    match investigation {
        Some(id) => output(
            &vault
                .project_research_adr(&id, &executable, &store, &document)
                .map_err(message)?,
        ),
        None => output(
            &vault
                .capture_adr(&executable, &store, &document)
                .map_err(message)?,
        ),
    }
}

fn run_attach(args: AttachArgs) -> Result<std::process::ExitCode, crate::CliError> {
    let AttachArgs {
        workspace,
        edit,
        selection,
        view,
        view_generation,
        target,
        interpretation,
        relation,
    } = args;
    let relation = match relation {
        Relation::Organization => mneme_desktop::model::research::Relation::Organization,
        Relation::Support => mneme_desktop::model::research::Relation::Support,
        Relation::Challenge => mneme_desktop::model::research::Relation::Challenge,
    };
    let passage_use = mneme_desktop::model::research::PassageUse {
        target: &target,
        interpretation: &interpretation,
        relation,
    };
    output(
        &workspace
            .vault()?
            .attach_passage(
                &input(&edit)?,
                &input(&selection)?,
                (&view, view_generation),
                passage_use,
            )
            .map_err(message)?,
    )
}
