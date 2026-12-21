//! Bounded operator-owned configuration for explicit model workers.

use std::io::Read as _;

/// The signals the cancellation handler covers, by number and name.
const HANDLED_SIGNALS: [(u32, &str); 3] = [(1, "SIGHUP"), (2, "SIGINT"), (15, "SIGTERM")];

/// Keep the supervisor alive long enough to terminate and reap its worker on
/// Ctrl-C, termination, or hangup. This handler belongs to the CLI, not the engine.
///
/// A parent that ignores one of those signals (`nohup`, a script's background
/// job) meant this run to be immune to it, and the handler can only take all
/// three. The run then installs none and says so: a signal still at its
/// default ends it like a crash, and retrying resumes the uncertain unit.
pub(crate) fn interruptible_control()
-> Result<mneme_recall::inference::InvocationControl, crate::CliError> {
    let control = mneme_recall::inference::InvocationControl::new();
    let ignored = ignored_signals();
    if !ignored.is_empty() {
        eprintln!(
            "note: the parent ignores {}, so this run installs no cancellation handler; \
             a signal that ends it leaves its unit to resume on retry",
            ignored.join(", ")
        );
        return Ok(control);
    }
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

/// The handled signals this process inherited as ignored. Linux reports the
/// inherited mask in `/proc/self/status`; elsewhere none are known, and the
/// handler's own refusal reports an ignored signal.
fn ignored_signals() -> Vec<&'static str> {
    let mask = std::fs::read_to_string("/proc/self/status")
        .ok()
        .and_then(|status| {
            status
                .lines()
                .find_map(|line| line.strip_prefix("SigIgn:"))
                .and_then(|hex| u64::from_str_radix(hex.trim(), 16).ok())
        });
    let Some(mask) = mask else {
        return Vec::new();
    };
    HANDLED_SIGNALS
        .into_iter()
        .filter(|(number, _)| {
            number
                .checked_sub(1)
                .and_then(|bit| 1_u64.checked_shl(bit))
                .is_some_and(|flag| mask & flag != 0)
        })
        .map(|(_, name)| name)
        .collect()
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

#[cfg(all(test, target_os = "linux"))]
mod tests {
    // octet-allow: test module; allow expect_used in linux hangup-ignore child test
    #![allow(unknown_lints, no_expect, clippy::expect_used)]

    /// Set in the re-executed child that runs with hangup ignored.
    const CHILD: &str = "MNEME_TEST_IGNORED_HANGUP_CHILD";

    /// `nohup` and a script's background jobs start a command with a signal
    /// ignored. A model command must still start, not refuse because it cannot
    /// install its cancellation handler.
    #[test]
    #[allow(unknown_lints, ambient_env)] // the re-executed child marks itself
    fn an_ignored_hangup_does_not_refuse_the_run() {
        if std::env::var_os(CHILD).is_some() {
            assert!(super::interruptible_control().is_ok());
            return;
        }
        let test = std::env::current_exe().expect("test binary");
        let status = std::process::Command::new("sh")
            .arg("-c")
            .arg("trap '' HUP; exec \"$0\" --exact modelconfig::tests::an_ignored_hangup_does_not_refuse_the_run")
            .arg(&test)
            .env(CHILD, "1")
            .status()
            .expect("re-executed test");
        assert!(status.success());
    }
}
