//! The speech recognizer that transcribes audio captures: whisper.cpp, run by
//! the engine's durable recognition jobs through the `mneme audio whisper`
//! worker. Nothing runs until the operator configures `recognizer.json`; a
//! capture made without one waits, untranscribed, until a recognizer is
//! configured and it is transcribed.
//!
//! A capture is planned as units that end in pauses: about every
//! `chunk-seconds`, each end moved to the nearest 150 ms pause up to half a
//! unit away, else to the quietest 150 ms within a second of it, so no unit
//! cuts a word another unit hears. Jobs run under one actor,
//! whichever front end starts them, so the CLI and the desktop name the same
//! job for the same capture.
//!
//! Every published run records exactly what produced it: the SHA-256 digests
//! of the model, of `whisper-cli` and `whisper-vad-speech-segments`, of the
//! Silero VAD model and of the worker, the worker's rules, how audio was
//! prepared, and the decoding configuration. A job's identity covers all of
//! them and its plan, so a different model, configuration or plan is a
//! different job and never resumes another's progress.

pub mod diarization;

const CONFIG_FILE: &str = "recognizer.json";
const CONFIG_LIMIT: u64 = 64 * 1024;
const HASH_BUFFER_BYTES: usize = 1024 * 1024;
const DEFAULT_CHUNK_SECONDS: u32 = 30;
const MIN_CHUNK_SECONDS: u32 = 5;
const MAX_CHUNK_SECONDS: u32 = 600;
const DEFAULT_THREADS: u32 = 4;
const MAX_THREADS: u32 = 64;
const MAX_ATTEMPTS: u32 = 3;
/// The actor every transcription job runs as, from the CLI or the desktop.
pub const RECOGNITION_ACTOR: &str = "mneme-voice-notes";
/// whisper.cpp's speech finder, expected beside `whisper-cli`.
const VAD_TOOL: &str = "whisper-vad-speech-segments";
/// The longest one unit's worker may run.
const UNIT_WALL_TIME: std::time::Duration = std::time::Duration::from_secs(900);
/// Most bytes a worker's answer for one unit may hold.
const ANSWER_BYTES: usize = 4 * 1024 * 1024;
const ADAPTER: &str = concat!(
    "mneme audio whisper ",
    env!("CARGO_PKG_VERSION"),
    "; each unit is transcribed by speech region, words located by whisper's word timestamps within their region; passages end at a sentence, a region's end or 15 s"
);

/// The operator's recognizer configuration.
#[derive(Clone, Debug, serde::Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct Settings {
    /// Absolute path of whisper.cpp's `whisper-cli`.
    whisper_cli: std::path::PathBuf,
    /// The ggml model file.
    model: std::path::PathBuf,
    /// The Silero VAD model (ggml) that finds speech; silence and noise
    /// never reach the recognizer.
    vad_model: std::path::PathBuf,
    /// The spoken language.
    #[serde(default = "default_language")]
    language: String,
    /// Words to expect, passed as whisper's initial prompt.
    prompt: Option<String>,
    #[serde(default = "default_threads")]
    threads: u32,
    /// Seconds of audio per unit.
    #[serde(default = "default_chunk_seconds")]
    chunk_seconds: u32,
    /// The `mneme` executable that runs the worker; by default the one beside
    /// this program.
    worker: Option<std::path::PathBuf>,
}

fn default_language() -> String {
    "en".to_owned()
}

const fn default_threads() -> u32 {
    DEFAULT_THREADS
}

const fn default_chunk_seconds() -> u32 {
    DEFAULT_CHUNK_SECONDS
}

impl Settings {
    /// Read the optional configuration from the user's config directory.
    pub fn load(directory: Option<&std::path::Path>) -> Result<Option<Settings>, String> {
        let Some(directory) = directory else {
            return Ok(None);
        };
        let path = directory.join(CONFIG_FILE);
        let file = match std::fs::File::open(&path) {
            Ok(file) => file,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(format!("cannot read {}: {error}", path.display())),
        };
        let mut bytes = Vec::new();
        std::io::Read::read_to_end(&mut std::io::Read::take(file, CONFIG_LIMIT + 1), &mut bytes)
            .map_err(|error| format!("cannot read {}: {error}", path.display()))?;
        if u64::try_from(bytes.len()).map_or(true, |length| length > CONFIG_LIMIT) {
            return Err(format!("{} exceeds {CONFIG_LIMIT} bytes", path.display()));
        }
        let settings: Settings = serde_json::from_slice(&bytes)
            .map_err(|error| format!("invalid {}: {error}", path.display()))?;
        settings.check()?;
        Ok(Some(settings))
    }

    /// Settings from JSON, checked as a loaded file is.
    pub fn from_json(json: &str) -> Result<Settings, String> {
        let settings: Settings =
            serde_json::from_str(json).map_err(|error| format!("invalid recognizer: {error}"))?;
        settings.check()?;
        Ok(settings)
    }

    fn check(&self) -> Result<(), String> {
        let paths = [
            Some(&self.whisper_cli),
            Some(&self.model),
            Some(&self.vad_model),
            self.worker.as_ref(),
        ];
        if paths.iter().flatten().any(|path| !path.is_absolute()) {
            return Err("recognizer paths must be absolute".to_owned());
        }
        if !(MIN_CHUNK_SECONDS..=MAX_CHUNK_SECONDS).contains(&self.chunk_seconds) {
            return Err(format!(
                "chunk-seconds must lie between {MIN_CHUNK_SECONDS} and {MAX_CHUNK_SECONDS}"
            ));
        }
        if !(1..=MAX_THREADS).contains(&self.threads) {
            return Err(format!("threads must lie between 1 and {MAX_THREADS}"));
        }
        let is_language = !self.language.is_empty()
            && self.language.len() <= 8
            && self
                .language
                .chars()
                .all(|character| character.is_ascii_alphabetic());
        if !is_language {
            return Err("language must be a short language code such as en".to_owned());
        }
        Ok(())
    }

    /// The recognizer a job runs, with the exact identities of its model,
    /// runtime, worker, preparation and configuration.
    pub fn recognizer(&self) -> Result<mneme_consolidation::recognition::Recognizer, String> {
        let worker = match &self.worker {
            Some(worker) => worker.clone(),
            None => sibling_executable("mneme")?,
        };
        let vad_tool = self.vad_tool()?;
        let model = format!(
            "whisper.cpp ggml model {} sha256:{}",
            file_name(&self.model),
            file_digest(&self.model)?
        );
        let runtime = format!(
            "whisper-cli sha256:{} at {}; {VAD_TOOL} sha256:{} at {}",
            file_digest(&self.whisper_cli)?,
            self.whisper_cli.display(),
            file_digest(&vad_tool)?,
            vad_tool.display()
        );
        Ok(mneme_consolidation::recognition::Recognizer {
            worker: mneme_recall::inference::WorkerCommand {
                args: self.worker_args(&vad_tool),
                executable: worker.clone(),
            },
            model,
            runtime,
            adapter: format!("{ADAPTER}; worker sha256:{}", file_digest(&worker)?),
            preprocessing: format!(
                "each unit decoded and mixed to 16-bit mono at its own rate; speech found by Silero VAD {} sha256:{} (threshold 0.5, speech of 250 ms, silences of 100 ms, 30 ms padding), merged across gaps under 1 s while a merged region stays within 28 s, and widened by 200 ms; whisper-cli resamples each region to 16 kHz",
                file_name(&self.vad_model),
                file_digest(&self.vad_model)?
            ),
            configuration: format!(
                "language={}; prompt={:?}; threads={}; units of about {} s ending in the nearest 150 ms pause up to half a unit away, else the quietest 150 ms within 1 s; word timestamps (max-len 1, split on word)",
                self.language, self.prompt, self.threads, self.chunk_seconds
            ),
        })
    }

    /// whisper.cpp's `whisper-vad-speech-segments`, beside `whisper-cli`.
    fn vad_tool(&self) -> Result<std::path::PathBuf, String> {
        let tool = self.whisper_cli.with_file_name(VAD_TOOL);
        if tool.is_file() {
            Ok(tool)
        } else {
            Err(format!(
                "{} was not found beside whisper-cli; whisper.cpp 1.8 installs it",
                tool.display()
            ))
        }
    }

    /// Where a unit should end, in milliseconds: the configured unit length.
    pub fn chunk_ms(&self) -> u64 {
        u64::from(self.chunk_seconds).saturating_mul(1000)
    }

    fn worker_args(&self, vad_tool: &std::path::Path) -> Vec<std::ffi::OsString> {
        let mut args: Vec<std::ffi::OsString> = vec![
            "audio".into(),
            "whisper".into(),
            "--whisper-cli".into(),
            self.whisper_cli.clone().into_os_string(),
            "--whisper-vad".into(),
            vad_tool.as_os_str().to_owned(),
            "--model".into(),
            self.model.clone().into_os_string(),
            "--vad-model".into(),
            self.vad_model.clone().into_os_string(),
            "--language".into(),
            self.language.clone().into(),
            "--threads".into(),
            self.threads.to_string().into(),
        ];
        if let Some(prompt) = &self.prompt {
            args.push("--prompt".into());
            args.push(prompt.clone().into());
        }
        args
    }
}

/// An executable beside the running program.
fn sibling_executable(name: &str) -> Result<std::path::PathBuf, String> {
    let current = std::env::current_exe()
        .map_err(|error| format!("cannot locate the running program: {error}"))?;
    let sibling = current
        .parent()
        .ok_or("the running program has no directory")?
        .join(name);
    if sibling.is_file() {
        Ok(sibling)
    } else {
        Err(format!(
            "{} was not found; set worker in {CONFIG_FILE}",
            sibling.display()
        ))
    }
}

fn file_name(path: &std::path::Path) -> String {
    path.file_name().map_or_else(
        || path.display().to_string(),
        |name| name.to_string_lossy().into_owned(),
    )
}

/// A file's SHA-256 digest in hex, read in bounded pieces.
fn file_digest(path: &std::path::Path) -> Result<String, String> {
    let mut file = std::fs::File::open(path)
        .map_err(|error| format!("cannot read {}: {error}", path.display()))?;
    let mut hasher = <sha2::Sha256 as sha2::Digest>::new();
    let mut buffer = vec![0_u8; HASH_BUFFER_BYTES];
    loop {
        let read = std::io::Read::read(&mut file, &mut buffer)
            .map_err(|error| format!("cannot read {}: {error}", path.display()))?;
        let Some(piece) = buffer.get(..read).filter(|piece| !piece.is_empty()) else {
            break;
        };
        sha2::Digest::update(&mut hasher, piece);
    }
    let digest = sha2::Digest::finalize(hasher);
    Ok(digest.iter().map(|byte| format!("{byte:02x}")).collect())
}

/// What a transcription job transcribes and where its units end.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TranscriptionPlan {
    pub capture: mneme_core::SourcePin,
    /// Each unit's end in the capture's ticks; the last is its duration.
    pub ends: Vec<u64>,
}

/// Plan the transcription of an audio original: its units end in pauses
/// about every `chunk-seconds`.
pub fn plan(
    settings: &Settings,
    capture: mneme_core::SourcePin,
    original: Vec<u8>,
    (duration_ticks, time_base): (u64, mneme_core::TimeBase),
) -> Result<TranscriptionPlan, String> {
    let ends =
        crate::model::audio::unit_ends(original, (duration_ticks, time_base), settings.chunk_ms())?;
    Ok(TranscriptionPlan { capture, ends })
}

/// The job that transcribes a planned capture with `recognizer`.
pub fn job(
    recognizer: mneme_consolidation::recognition::Recognizer,
    plan: &TranscriptionPlan,
    scope: &mneme_core::ScopeId,
) -> mneme_consolidation::recognition::Job {
    let identity = [
        recognizer.worker.executable.display().to_string(),
        format!("{:?}", recognizer.worker.args),
        recognizer.model.clone(),
        recognizer.runtime.clone(),
        recognizer.adapter.clone(),
        recognizer.preprocessing.clone(),
        recognizer.configuration.clone(),
        format!("{:?}", plan.ends),
    ]
    .join("\n");
    let definition = mneme_core::ContentDigest::of_source_bytes(identity.as_bytes()).to_hex();
    mneme_consolidation::recognition::Job {
        job_id: format!(
            "whisper:{}:{}:{}",
            plan.capture.source().to_hex(),
            plan.capture.revision().to_hex(),
            definition.get(..16).unwrap_or(&definition)
        ),
        actor: RECOGNITION_ACTOR.to_owned(),
        scope: scope.clone(),
        access: mneme_memory::Access::Operator,
        media: plan.capture,
        recognizer,
        plan: mneme_consolidation::recognition::UnitPlan::AudioSpans {
            ends: plan.ends.clone(),
        },
        limits: mneme_consolidation::recognition::Limits {
            max_units: mneme_consolidation::recognition::MAX_RECOGNITION_UNITS,
            max_attempts_per_unit: MAX_ATTEMPTS,
            unit: mneme_recall::inference::MediaInvocationLimits {
                max_media_bytes: crate::model::audio::MAX_AUDIO_BYTES,
                max_output_bytes: ANSWER_BYTES,
                max_wall_time: UNIT_WALL_TIME,
            },
            max_run_time: mneme_consolidation::recognition::MAX_RUN_TIME,
        },
    }
}

/// A job failure for the reader.
fn job_failure(failure: mneme_consolidation::recognition::Failure) -> crate::model::UiError {
    match failure {
        mneme_consolidation::recognition::Failure::Invalid(reason)
        | mneme_consolidation::recognition::Failure::Store(reason) => {
            crate::model::UiError::State(reason)
        }
        mneme_consolidation::recognition::Failure::Busy(reason) => crate::model::UiError::State(
            format!("the capture is being transcribed elsewhere: {reason}"),
        ),
    }
}

impl crate::notes::Vault {
    /// Plan the transcription of `capture` under `settings`, reading the
    /// original to place its units' ends in pauses.
    pub fn transcription_plan(
        &self,
        settings: &Settings,
        capture: mneme_core::SourcePin,
    ) -> Result<TranscriptionPlan, crate::model::UiError> {
        let mut workspace = self.open_workspace_handle()?;
        let view =
            mneme_memory::Engine::new(&mut workspace, mneme_memory::Access::Operator).view()?;
        let source = view.source_at(capture.source(), capture.revision())?;
        if source.record.scope != *self.scope() {
            return Err(crate::model::UiError::Denied);
        }
        let Some(mneme_core::MediaExtent::Audio {
            duration_ticks,
            time_base,
            ..
        }) = source.media_extent
        else {
            return Err(crate::model::UiError::State(
                "only an audio capture can be transcribed".to_owned(),
            ));
        };
        let original = self.audio_bytes(capture)?;
        plan(settings, capture, original, (duration_ticks, time_base))
            .map_err(crate::model::UiError::State)
    }

    /// The transcription job of `capture` under `settings`.
    pub fn transcription_job(
        &self,
        settings: &Settings,
        capture: mneme_core::SourcePin,
    ) -> Result<mneme_consolidation::recognition::Job, crate::model::UiError> {
        let plan = self.transcription_plan(settings, capture)?;
        let recognizer = settings
            .recognizer()
            .map_err(crate::model::UiError::State)?;
        Ok(job(recognizer, &plan, self.scope()))
    }

    /// Where the transcription of `capture` under `settings` stands, when it
    /// was ever queued.
    pub fn transcription_status(
        &self,
        settings: &Settings,
        capture: mneme_core::SourcePin,
    ) -> Result<Option<mneme_consolidation::recognition::Report>, crate::model::UiError> {
        let job = self.transcription_job(settings, capture)?;
        self.job_status(&job)
    }

    /// Where a transcription job stands, when it was ever queued.
    pub fn job_status(
        &self,
        job: &mneme_consolidation::recognition::Job,
    ) -> Result<Option<mneme_consolidation::recognition::Report>, crate::model::UiError> {
        let workspace = self.open_workspace_handle()?;
        mneme_consolidation::recognition::status(&workspace, job).map_err(job_failure)
    }

    /// Transcribe `capture`: queue it when new, make units that ended
    /// retryably pending again, and run until every unit is settled, the run
    /// is cancelled or its time runs out.
    pub fn transcribe(
        &self,
        settings: &Settings,
        capture: mneme_core::SourcePin,
        control: &mneme_recall::inference::InvocationControl,
    ) -> Result<mneme_consolidation::recognition::Report, crate::model::UiError> {
        let job = self.transcription_job(settings, capture)?;
        self.run_job(&job, control)
    }

    /// Run a transcription job: queue it when new, make every unit that
    /// ended retryably, including one a stopped run left, pending again,
    /// and run until every unit is settled, the run is cancelled or its time
    /// runs out.
    pub fn run_job(
        &self,
        job: &mneme_consolidation::recognition::Job,
        control: &mneme_recall::inference::InvocationControl,
    ) -> Result<mneme_consolidation::recognition::Report, crate::model::UiError> {
        let mut workspace = self.open_workspace_handle()?;
        mneme_consolidation::recognition::queue(&mut workspace, job).map_err(job_failure)?;
        mneme_consolidation::recognition::retry(&mut workspace, job).map_err(job_failure)?;
        mneme_consolidation::recognition::run(&mut workspace, job, control).map_err(job_failure)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_configuration_needs_absolute_paths_a_vad_model_and_bounded_settings() {
        let base = r#""whisper-cli":"/w/whisper-cli","model":"/m/ggml-base.en.bin","vad-model":"/m/silero.bin""#;
        assert!(Settings::from_json(&format!("{{{base}}}")).is_ok());
        for refused in [
            r#"{"whisper-cli":"/w/whisper-cli","model":"/m/model.bin"}"#.to_owned(),
            r#"{"whisper-cli":"whisper-cli","model":"/m/model.bin","vad-model":"/m/silero.bin"}"#
                .to_owned(),
            format!(r#"{{{base},"chunk-seconds":1}}"#),
            format!(r#"{{{base},"threads":0}}"#),
            format!(r#"{{{base},"language":"en; rm"}}"#),
            format!(r#"{{{base},"unknown":true}}"#),
        ] {
            assert!(Settings::from_json(&refused).is_err(), "{refused}");
        }
    }

    #[test]
    fn a_job_runs_its_planned_spans_as_one_actor_and_names_its_definition() {
        let recognizer = mneme_consolidation::recognition::Recognizer {
            worker: mneme_recall::inference::WorkerCommand {
                executable: "/bin/true".into(),
                args: Vec::new(),
            },
            model: "m".to_owned(),
            runtime: "r".to_owned(),
            adapter: "a".to_owned(),
            preprocessing: "p".to_owned(),
            configuration: "c".to_owned(),
        };
        let capture = mneme_core::SourcePin::new(
            mneme_core::RecordId::from_bytes([1; 16]),
            mneme_core::RevisionId::from_bytes([2; 16]),
        );
        let scope =
            mneme_core::ScopeId::new(mneme_core::ScopeClass::User, "default").expect("scope");
        let plan = TranscriptionPlan {
            capture,
            ends: vec![29_400, 60_000],
        };
        let planned = job(recognizer.clone(), &plan, &scope);
        assert_eq!(planned.actor, RECOGNITION_ACTOR);
        assert_eq!(
            planned.plan,
            mneme_consolidation::recognition::UnitPlan::AudioSpans {
                ends: vec![29_400, 60_000]
            }
        );
        let mut other = recognizer.clone();
        other.model = "another model".to_owned();
        assert_ne!(
            planned.job_id,
            job(other, &plan, &scope).job_id,
            "a different model is a different job"
        );
        let replanned = TranscriptionPlan {
            capture,
            ends: vec![30_200, 60_000],
        };
        assert_ne!(
            planned.job_id,
            job(recognizer, &replanned, &scope).job_id,
            "a different plan is a different job"
        );
    }
}
