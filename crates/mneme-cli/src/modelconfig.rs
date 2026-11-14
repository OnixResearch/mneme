//! Bounded operator-owned configuration for explicit model workers.

use std::io::Read as _;

/// Keep the supervisor alive long enough to terminate and reap its worker on
/// Ctrl-C, termination, or hangup. This handler belongs to the CLI, not the engine.
pub(crate) fn interruptible_control()
-> Result<mneme_recall::inference::InvocationControl, crate::CliError> {
    let control = mneme_recall::inference::InvocationControl::new();
    let cancelled = control.shared_flag();
    ctrlc::try_set_handler(move || {
        cancelled.store(true, std::sync::atomic::Ordering::Relaxed);
    })
    .map_err(|error| {
        crate::CliError::Message(format!(
            "cannot install model cancellation handler: {error}"
        ))
    })?;
    Ok(control)
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Configuration {
    model: Model,
    worker: Worker,
    limits: Limits,
    settings: String,
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Model {
    adapter_id: String,
    adapter_version: String,
    model_id: String,
    model_revision: String,
    artifact_digest: String,
    tokenizer_id: String,
    tokenizer_digest: String,
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Worker {
    executable: std::path::PathBuf,
    args: Vec<String>,
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Limits {
    max_input_bytes: usize,
    max_output_bytes: usize,
    max_wall_time_ms: u64,
}

impl Worker {
    fn command(self) -> mneme_recall::inference::WorkerCommand {
        mneme_recall::inference::WorkerCommand {
            executable: self.executable,
            args: self
                .args
                .into_iter()
                .map(std::ffi::OsString::from)
                .collect(),
        }
    }
}

impl Limits {
    fn invocation(self) -> mneme_recall::inference::InvocationLimits {
        mneme_recall::inference::InvocationLimits {
            max_input_bytes: self.max_input_bytes,
            max_output_bytes: self.max_output_bytes,
            max_wall_time: std::time::Duration::from_millis(self.max_wall_time_ms),
        }
    }
}

fn read_configuration(path: &std::path::Path) -> Result<Configuration, crate::CliError> {
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .and_then(|file| file.take(1_048_577).read_to_end(&mut bytes))
        .map_err(|error| {
            crate::CliError::Message(format!(
                "cannot read model configuration {}: {error}",
                path.display()
            ))
        })?;
    if bytes.len() > 1_048_576 {
        return Err(crate::CliError::Message(
            "model configuration exceeds one MiB".to_owned(),
        ));
    }
    serde_json::from_slice(&bytes)
        .map_err(|error| crate::CliError::Message(format!("invalid model configuration: {error}")))
}

/// Load an embedding profile only from an explicit host option, never from an
/// API request or fixture. The profile is immutable for the server lifetime.
pub(crate) fn load(
    path: &std::path::Path,
) -> Result<mneme_recall::semantic::SemanticRequest, crate::CliError> {
    let configuration = read_configuration(path)?;
    if configuration.settings != "nomic-embed-text-v1.5" {
        return Err(crate::CliError::Message(
            "unsupported semantic settings profile".to_owned(),
        ));
    }
    let model = configuration.model;
    let request = mneme_recall::semantic::SemanticRequest::from_model(
        mneme_recall::semantic::SemanticModelIdentity {
            adapter_id: model.adapter_id,
            adapter_version: model.adapter_version,
            model_id: model.model_id,
            model_revision: model.model_revision,
            artifact_digest: model.artifact_digest,
            tokenizer_id: model.tokenizer_id,
            tokenizer_digest: model.tokenizer_digest,
        },
        configuration.worker.command(),
        configuration.limits.invocation(),
        mneme_recall::semantic::EmbeddingSettings::nomic_embed_text_v1_5(),
    );
    request.validate().map_err(crate::CliError::Message)?;
    Ok(request)
}

/// The two independently bound generative contracts; neither grants acceptance.
#[derive(Clone, Copy)]
pub(crate) enum GenerativeRole {
    Reader,
    Extractor,
}

/// Derive request/schema/settings identities from production adapters rather
/// than accepting an operator's claim about the bytes the adapter will send.
pub(crate) fn generative(
    path: &std::path::Path,
    role: GenerativeRole,
) -> Result<
    (
        mneme_recall::inference::InvocationConfig,
        mneme_recall::inference::InvocationLimits,
    ),
    crate::CliError,
> {
    let configuration = read_configuration(path)?;
    let (profile, prompt_template_digest, output_schema_digest, settings_digest) = match role {
        GenerativeRole::Reader => (
            "mneme-reader-v1",
            mneme_eval::reader::experiment::adapter::prompt_template_digest(),
            mneme_eval::reader::experiment::adapter::output_schema_digest(),
            mneme_eval::reader::experiment::adapter::settings_digest(),
        ),
        GenerativeRole::Extractor => (
            "mneme-extractor-v1",
            mneme_consolidation::model_extractor::ModelExtractor::prompt_template_digest(),
            mneme_consolidation::model_extractor::ModelExtractor::output_schema_digest(),
            mneme_consolidation::model_extractor::ModelExtractor::settings_digest(),
        ),
    };
    if configuration.settings != profile {
        return Err(crate::CliError::Message(format!(
            "model configuration requires settings profile {profile}"
        )));
    }
    let model = configuration.model;
    let invocation = mneme_recall::inference::InvocationConfig {
        descriptor: mneme_recall::inference::ModelDescriptor {
            adapter_id: model.adapter_id,
            adapter_version: model.adapter_version,
            model_id: model.model_id,
            model_revision: model.model_revision,
            artifact_digest: model.artifact_digest,
            tokenizer_id: model.tokenizer_id,
            tokenizer_digest: model.tokenizer_digest,
            prompt_template_digest,
            output_schema_digest,
            settings_digest,
        },
        worker: configuration.worker.command(),
    };
    let limits = configuration.limits.invocation();
    invocation.validate().map_err(crate::CliError::Message)?;
    limits.validate().map_err(crate::CliError::Message)?;
    Ok((invocation, limits))
}
