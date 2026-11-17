//! The speech recognizer that transcribes audio captures: whisper.cpp, run by
//! the engine's durable recognition jobs through the `mneme audio whisper`
//! worker. Nothing runs until the operator configures `recognizer.json`; a
//! capture made without one waits, untranscribed, until a recognizer is
//! configured and it is transcribed.
//!
//! Every published run records exactly what produced it: the model file's
//! and `whisper-cli`'s SHA-256 digests, the worker's version and passage
//! rules, how audio was prepared, and the decoding configuration. A job's
//! identity covers all of them, so a different model or configuration is a
//! different job and never resumes another's progress.

const CONFIG_FILE: &str = "recognizer.json";
const CONFIG_LIMIT: u64 = 64 * 1024;
const HASH_BUFFER_BYTES: usize = 1024 * 1024;
const DEFAULT_CHUNK_SECONDS: u32 = 30;
const MIN_CHUNK_SECONDS: u32 = 5;
const MAX_CHUNK_SECONDS: u32 = 600;
const DEFAULT_THREADS: u32 = 4;
const MAX_THREADS: u32 = 64;
const MARGIN_MS: u64 = 1000;
const MAX_ATTEMPTS: u32 = 3;
/// The longest one unit's worker may run.
const UNIT_WALL_TIME: std::time::Duration = std::time::Duration::from_secs(900);
/// Most bytes a worker's answer for one unit may hold.
const ANSWER_BYTES: usize = 4 * 1024 * 1024;
const ADAPTER: &str = concat!(
    "mneme audio whisper ",
    env!("CARGO_PKG_VERSION"),
    "; words belong to the unit their middle falls in; passages end at a sentence, a pause over 1 s or 15 s"
);

/// The operator's recognizer configuration.
#[derive(Clone, Debug, serde::Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct Settings {
    /// Absolute path of whisper.cpp's `whisper-cli`.
    whisper_cli: std::path::PathBuf,
    /// The ggml model file.
    model: std::path::PathBuf,
    /// A Silero VAD model (ggml); without it every unit is transcribed whole.
    #[serde(default)]
    vad_model: Option<std::path::PathBuf>,
    /// The spoken language.
    #[serde(default = "default_language")]
    language: String,
    /// Words to expect, passed as whisper's initial prompt.
    #[serde(default)]
    prompt: Option<String>,
    #[serde(default = "default_threads")]
    threads: u32,
    /// Seconds of audio per unit.
    #[serde(default = "default_chunk_seconds")]
    chunk_seconds: u32,
    /// The `mneme` executable that runs the worker; by default the one beside
    /// this program.
    #[serde(default)]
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
            self.vad_model.as_ref(),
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
        let model = format!(
            "whisper.cpp ggml model {} sha256:{}",
            file_name(&self.model),
            file_digest(&self.model)?
        );
        let runtime = format!(
            "whisper-cli sha256:{} at {}",
            file_digest(&self.whisper_cli)?,
            self.whisper_cli.display()
        );
        let vad = match &self.vad_model {
            Some(path) => format!(
                "speech kept by Silero VAD {} sha256:{}",
                file_name(path),
                file_digest(path)?
            ),
            None => "no voice activity detection".to_owned(),
        };
        Ok(mneme_consolidation::recognition::Recognizer {
            worker: mneme_recall::inference::WorkerCommand {
                executable: worker,
                args: self.worker_args(),
            },
            model,
            runtime,
            adapter: ADAPTER.to_owned(),
            preprocessing: format!(
                "the original decoded and cut to each unit with {MARGIN_MS} ms margins as 16-bit PCM WAV at its own rate; whisper-cli resamples it to 16 kHz mono; {vad}"
            ),
            configuration: format!(
                "language={}; prompt={:?}; threads={}; chunk={} s; word timestamps (max-len 1, split on word)",
                self.language, self.prompt, self.threads, self.chunk_seconds
            ),
        })
    }

    fn worker_args(&self) -> Vec<std::ffi::OsString> {
        let mut args: Vec<std::ffi::OsString> = vec![
            "audio".into(),
            "whisper".into(),
            "--whisper-cli".into(),
            self.whisper_cli.clone().into_os_string(),
            "--model".into(),
            self.model.clone().into_os_string(),
            "--language".into(),
            self.language.clone().into(),
            "--threads".into(),
            self.threads.to_string().into(),
            "--margin-ms".into(),
            MARGIN_MS.to_string().into(),
        ];
        if let Some(vad) = &self.vad_model {
            args.push("--vad-model".into());
            args.push(vad.clone().into_os_string());
        }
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

/// The job that transcribes `capture`, whose audio uses `time_base`, with
/// `recognizer`: one unit per chunk of the configured length.
pub fn job(
    settings: &Settings,
    recognizer: mneme_consolidation::recognition::Recognizer,
    (capture, time_base): (mneme_core::SourcePin, mneme_core::TimeBase),
    (actor, scope): (&str, &mneme_core::ScopeId),
) -> Result<mneme_consolidation::recognition::Job, String> {
    let ticks = u128::from(settings.chunk_seconds)
        .checked_mul(u128::from(time_base.denominator()))
        .and_then(|scaled| scaled.checked_div(u128::from(time_base.numerator())))
        .and_then(|ticks| u64::try_from(ticks).ok())
        .filter(|ticks| *ticks > 0)
        .ok_or("the capture's time base cannot be divided into chunks")?;
    let identity = [
        recognizer.worker.executable.display().to_string(),
        format!("{:?}", recognizer.worker.args),
        recognizer.model.clone(),
        recognizer.runtime.clone(),
        recognizer.adapter.clone(),
        recognizer.preprocessing.clone(),
        recognizer.configuration.clone(),
    ]
    .join("\n");
    let definition = mneme_core::ContentDigest::of_source_bytes(identity.as_bytes()).to_hex();
    Ok(mneme_consolidation::recognition::Job {
        job_id: format!(
            "whisper:{}:{}:{}",
            capture.source().to_hex(),
            capture.revision().to_hex(),
            definition.get(..16).unwrap_or(&definition)
        ),
        actor: actor.to_owned(),
        scope: scope.clone(),
        access: mneme_memory::Access::Operator,
        media: capture,
        recognizer,
        plan: mneme_consolidation::recognition::UnitPlan::AudioChunks { ticks },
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
    })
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
    /// The transcription job of `capture` under `settings`.
    pub fn transcription_job(
        &self,
        settings: &Settings,
        capture: mneme_core::SourcePin,
    ) -> Result<mneme_consolidation::recognition::Job, crate::model::UiError> {
        let mut workspace = self.open_workspace_handle()?;
        let view =
            mneme_memory::Engine::new(&mut workspace, mneme_memory::Access::Operator).view()?;
        let source = view.source_at(capture.source(), capture.revision())?;
        if source.record.scope != *self.scope() {
            return Err(crate::model::UiError::Denied);
        }
        let Some(mneme_core::MediaExtent::Audio { time_base, .. }) = source.media_extent else {
            return Err(crate::model::UiError::State(
                "only an audio capture can be transcribed".to_owned(),
            ));
        };
        let recognizer = settings
            .recognizer()
            .map_err(crate::model::UiError::State)?;
        job(
            settings,
            recognizer,
            (capture, time_base),
            (self.actor(), self.scope()),
        )
        .map_err(crate::model::UiError::State)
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

    /// Run a transcription job: queue it when new, make units that ended
    /// retryably pending again, and run until every unit is settled, the run
    /// is cancelled or its time runs out.
    pub fn run_job(
        &self,
        job: &mneme_consolidation::recognition::Job,
        control: &mneme_recall::inference::InvocationControl,
    ) -> Result<mneme_consolidation::recognition::Report, crate::model::UiError> {
        let mut workspace = self.open_workspace_handle()?;
        let queued =
            mneme_consolidation::recognition::queue(&mut workspace, job).map_err(job_failure)?;
        if !matches!(
            queued.state,
            mneme_consolidation::recognition::JobState::Queued
                | mneme_consolidation::recognition::JobState::Complete
        ) {
            mneme_consolidation::recognition::retry(&mut workspace, job).map_err(job_failure)?;
        }
        mneme_consolidation::recognition::run(&mut workspace, job, control).map_err(job_failure)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_configuration_needs_absolute_paths_and_bounded_settings() {
        let base = r#""whisper-cli":"/w/whisper-cli","model":"/m/ggml-base.en.bin""#;
        assert!(Settings::from_json(&format!("{{{base}}}")).is_ok());
        for refused in [
            r#"{"whisper-cli":"whisper-cli","model":"/m/model.bin"}"#.to_owned(),
            format!(r#"{{{base},"chunk-seconds":1}}"#),
            format!(r#"{{{base},"threads":0}}"#),
            format!(r#"{{{base},"language":"en; rm"}}"#),
            format!(r#"{{{base},"unknown":true}}"#),
        ] {
            assert!(Settings::from_json(&refused).is_err(), "{refused}");
        }
    }

    #[test]
    fn units_are_chunks_in_the_captures_time_base() {
        let settings = Settings::from_json(
            r#"{"whisper-cli":"/w/whisper-cli","model":"/m/model.bin","chunk-seconds":30}"#,
        )
        .expect("settings");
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
        let samples = mneme_core::TimeBase::new(1, 48_000).expect("time base");
        let job = job(
            &settings,
            recognizer.clone(),
            (capture, samples),
            ("me", &scope),
        )
        .expect("job");
        assert_eq!(
            job.plan,
            mneme_consolidation::recognition::UnitPlan::AudioChunks { ticks: 1_440_000 }
        );
        let mut other = recognizer;
        other.model = "another model".to_owned();
        let other_job =
            super::job(&settings, other, (capture, samples), ("me", &scope)).expect("job");
        assert_ne!(
            job.job_id, other_job.job_id,
            "a different model is a different job"
        );
    }
}
