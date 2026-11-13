//! Explicit local image import and exact retained-byte reads.

#[derive(clap::Subcommand)]
pub(crate) enum Command {
    /// Retain a PNG/JPEG and print its pinned AsciiDoc image macro.
    Import {
        root: std::path::PathBuf,
        file: std::path::PathBuf,
        #[arg(long)]
        scope: String,
        #[arg(long)]
        actor: String,
        #[arg(long)]
        idempotency_key: String,
        #[arg(long, default_value = "")]
        caption: String,
    },
    /// Read an exact retained image as JSON with base64-encoded original bytes.
    Read {
        root: std::path::PathBuf,
        /// The mneme-image:SOURCE/REVISION target printed by import.
        target: String,
        #[arg(long)]
        scope: String,
        #[arg(long)]
        revision: Option<String>,
    },
}

pub(crate) fn run(command: Command) -> Result<std::process::ExitCode, crate::CliError> {
    match command {
        Command::Import {
            root,
            file,
            scope,
            actor,
            idempotency_key,
            caption,
        } => {
            let caption = mneme_doc::images::encode_caption(&caption).map_err(failure)?;
            let bytes = mneme_doc::images::read_file(&file).map_err(failure)?;
            let mut workspace = crate::open_workspace(&root)?;
            let request = mneme_doc::images::ImportRequest {
                actor,
                scope: crate::parse_scope_id(&scope)?,
                base: workspace
                    .current_revision()
                    .map_err(|error| crate::CliError::Message(error.to_string()))?,
                key: idempotency_key,
            };
            let imported =
                mneme_doc::images::import(&mut workspace, request, &bytes).map_err(failure)?;
            let target = mneme_doc::images::target(imported.pin);
            crate::print_json(&serde_json::json!({
                "source": imported.pin.source.to_hex(),
                "sourceRevision": imported.pin.revision.to_hex(),
                "workspaceRevision": imported.workspace_revision.to_hex(),
                "digest": imported.digest.to_hex(),
                "mediaType": imported.media_type,
                "width": imported.width,
                "height": imported.height,
                "target": target,
                "asciidoc": format!("image::{target}[{caption}]"),
            }))?;
        }
        Command::Read {
            root,
            target,
            scope,
            revision,
        } => {
            let pin = mneme_doc::images::parse_target(&target).map_err(failure)?;
            let revision = revision
                .as_deref()
                .map(mneme_core::WorkspaceRevisionId::from_hex)
                .transpose()
                .map_err(|error| crate::CliError::Message(error.to_owned()))?;
            let mut workspace = crate::open_workspace(&root)?;
            let loaded = mneme_doc::images::load(
                &mut workspace,
                &crate::parse_scope_id(&scope)?,
                pin,
                revision,
            )
            .map_err(failure)?;
            crate::print_json(&serde_json::json!({
                "source": loaded.pin.source.to_hex(),
                "sourceRevision": loaded.pin.revision.to_hex(),
                "workspaceRevision": loaded.workspace_revision.to_hex(),
                "eligibilityGeneration": loaded.generation,
                "digest": loaded.digest.to_hex(),
                "mediaType": loaded.media_type,
                "width": loaded.width,
                "height": loaded.height,
                "bytesBase64": mneme_core::base64::encode(&loaded.bytes),
            }))?;
        }
    }
    Ok(std::process::ExitCode::SUCCESS)
}

fn failure(error: mneme_doc::DocumentError) -> crate::CliError {
    crate::CliError::Message(error.to_string())
}
