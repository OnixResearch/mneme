//! Official PaddleOCR-VL v1.6, behind an optional, byte-identified local adapter.
//! Intake and originals work without this configuration. Inference never falls
//! back to a prompt, another model or an online service.

mod identity;
mod paddle;
mod result;

pub const RECOGNITION_ACTOR: &str = "mneme-handwriting";
const CONFIG_FILE: &str = "handwriting.json";
const ANSWER_BYTES: usize = 4 * 1024 * 1024;
const ADAPTER: &str = concat!(
    "mneme pages paddle ",
    env!("CARGO_PKG_VERSION"),
    "; official doc_parser v1.6; original-normalized regions; detected-block coverage/2; private CPU llama.cpp ctx8192/image-tokens2048; seed42/temp0/top-p1/min-p0"
);

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct Settings {
    paddleocr: std::path::PathBuf,
    llama_server: std::path::PathBuf,
    model: std::path::PathBuf,
    mmproj: std::path::PathBuf,
    layout_model: std::path::PathBuf,
    orientation_model: std::path::PathBuf,
    /// Official CLI visualization font, copied to private cache to avoid a
    /// font download from save_all. It is not part of the original image.
    font: std::path::PathBuf,
    /// Interpreter, installed packages and native-library closures used by the
    /// configured CLI. Each file/directory's actual bytes enter the identity.
    runtime_artifacts: Vec<std::path::PathBuf>,
    /// Operator-recorded package/build versions, alongside actual byte digests.
    runtime_version: String,
    prlimit: std::path::PathBuf,
    #[serde(default = "threads")]
    threads: u32,
    #[serde(default = "unit_seconds")]
    unit_seconds: u64,
    #[serde(default = "max_tokens")]
    max_tokens: u32,
    renderer: Option<crate::model::media::pages::Renderer>,
    worker: Option<std::path::PathBuf>,
    /// Explicit native-loader search path when the pinned external runtime
    /// needs it. Each directory must also be among runtime-artifacts.
    #[serde(default = "no_library_path")]
    library_path: Vec<std::path::PathBuf>,
}

const fn threads() -> u32 {
    6
}
const fn unit_seconds() -> u64 {
    1200
}
const fn max_tokens() -> u32 {
    4096
}
const fn no_library_path() -> Vec<std::path::PathBuf> {
    Vec::new()
}

impl Settings {
    pub fn load(directory: Option<&std::path::Path>) -> Result<Option<Self>, String> {
        let Some(directory) = directory else {
            return Ok(None);
        };
        let path = directory.join(CONFIG_FILE);
        if !path.try_exists().map_err(|error| error.to_string())? {
            return Ok(None);
        }
        let bytes = crate::model::media::pages::process::bounded_file(&path, 32 * 1024)?;
        Self::from_json(std::str::from_utf8(&bytes).map_err(|error| error.to_string())?).map(Some)
    }

    pub fn from_json(json: &str) -> Result<Self, String> {
        if json.len() > 32 * 1024 {
            return Err("handwriting configuration exceeds 32 KiB".to_owned());
        }
        let settings: Self = serde_json::from_str(json)
            .map_err(|error| format!("invalid handwriting configuration: {error}"))?;
        settings.check()?;
        Ok(settings)
    }

    fn check(&self) -> Result<(), String> {
        let paths = [
            &self.paddleocr,
            &self.llama_server,
            &self.model,
            &self.mmproj,
            &self.layout_model,
            &self.orientation_model,
            &self.font,
            &self.prlimit,
        ];
        if paths
            .into_iter()
            .chain(self.runtime_artifacts.iter())
            .chain(self.library_path.iter())
            .chain(self.worker.iter())
            .any(|path| !path.is_absolute())
        {
            return Err("handwriting artifact paths must be absolute".to_owned());
        }
        if self.runtime_artifacts.is_empty() || self.runtime_artifacts.len() > 16 {
            return Err("runtime-artifacts must name 1 through 16 pinned interpreter/package/library artifacts".to_owned());
        }
        if self.runtime_version.trim().is_empty() || self.runtime_version.len() > 1024 {
            return Err("runtime-version must record bounded PaddleOCR, PaddleX and llama.cpp build versions".to_owned());
        }
        if !(1..=32).contains(&self.threads)
            || !(120..=1800).contains(&self.unit_seconds)
            || !(1..=4096).contains(&self.max_tokens)
        {
            return Err(
                "handwriting requires 1..32 threads, 120..1800 unit-seconds and 1..4096 max-tokens"
                    .to_owned(),
            );
        }
        if self
            .library_path
            .iter()
            .any(|path| !self.runtime_artifacts.contains(path))
        {
            return Err(
                "every library-path directory must also be identity-bound in runtime-artifacts"
                    .to_owned(),
            );
        }
        if let Some(renderer) = &self.renderer {
            renderer.check()?;
        }
        Ok(())
    }

    fn worker(&self) -> Result<std::path::PathBuf, String> {
        if let Some(worker) = &self.worker {
            return Ok(worker.clone());
        }
        let current = std::env::current_exe().map_err(|error| error.to_string())?;
        let worker = current
            .parent()
            .ok_or("the running executable has no directory")?
            .join("mneme");
        if !worker.is_file() {
            return Err(
                "mneme worker not found beside the running program; set worker in handwriting.json"
                    .to_owned(),
            );
        }
        Ok(worker)
    }

    /// Exact configuration digest. The worker recomputes it before dispatch,
    /// so a mutable model/runtime replaced since queueing fails closed.
    pub fn definition(&self) -> Result<String, String> {
        self.profile().map(|(_, definition)| definition)
    }

    /// Build the definition and recognizer together without hashing large model
    /// and runtime files twice when the caller needs both.
    pub fn profile(
        &self,
    ) -> Result<(mneme_consolidation::recognition::Recognizer, String), String> {
        self.check()?;
        let worker = self.worker()?;
        let model = format!(
            "PaddlePaddle/PaddleOCR-VL-1.6-GGUF sha256:{}; mmproj sha256:{}; layout tree sha256:{}; orientation tree sha256:{}; visualization font sha256:{}",
            identity::file(&self.model)?,
            identity::file(&self.mmproj)?,
            identity::tree(&self.layout_model)?,
            identity::tree(&self.orientation_model)?,
            identity::file(&self.font)?
        );
        let runtime = format!(
            "operator versions={}; paddleocr sha256:{}; llama-server sha256:{}; prlimit sha256:{}; runtime closure sha256:{}",
            self.runtime_version,
            identity::file(&self.paddleocr)?,
            identity::file(&self.llama_server)?,
            identity::file(&self.prlimit)?,
            identity::artifacts(&self.runtime_artifacts)?
        );
        let adapter = format!("{ADAPTER}; worker sha256:{}", identity::file(&worker)?);
        let preprocessing = format!(
            "decode original images within 8MiB/8192-side/16777216-pixel bounds and apply EXIF orientation once; PDF renders longest side <=4096: {}; official quarter-turn orientation only; nonlinear unwarping OFF; rect layout/no merge; per-block crop/resize stays in pipeline page frame; llama.cpp image tokens <=2048 (backend pixel settings unsupported); inverse CCW mapping to original normalized coordinates; coverage counts detected readable blocks, NOT exhaustive page coverage",
            self.renderer.as_ref().map_or(
                Ok("unavailable".to_owned()),
                crate::model::media::pages::Renderer::identity
            )?
        );
        let configuration = serde_json::to_string(self).map_err(|error| error.to_string())?;
        let fields =
            serde_json::to_vec(&(&model, &runtime, &adapter, &preprocessing, &configuration))
                .map_err(|error| error.to_string())?;
        let definition = mneme_recall::inference::input_digest(&fields);
        let recognizer = mneme_consolidation::recognition::Recognizer {
            worker: mneme_recall::inference::WorkerCommand {
                executable: worker,
                args: vec![
                    "pages".into(),
                    "paddle".into(),
                    "--settings-json".into(),
                    configuration.clone().into(),
                    "--expected-definition".into(),
                    definition.clone().into(),
                ],
            },
            model,
            runtime,
            adapter,
            preprocessing,
            configuration,
        };
        Ok((recognizer, definition))
    }

    pub fn recognizer(&self) -> Result<mneme_consolidation::recognition::Recognizer, String> {
        self.profile().map(|(recognizer, _)| recognizer)
    }
}

/// A recognizer and its exact definition digest, from [`Settings::profile`].
pub type Profile = (mneme_consolidation::recognition::Recognizer, String);

/// Build the same exact per-page job for CLI and UI; authorization precedes
/// expensive artifact hashing and the durable engine rechecks before publish.
pub fn job(
    vault: &crate::notes::Vault,
    capture: mneme_core::SourcePin,
    settings: &Settings,
) -> Result<mneme_consolidation::recognition::Job, String> {
    let page_count = authorize(vault, capture, settings)?;
    build(vault, capture, settings, page_count, settings.profile()?)
}

/// The job [`job`] builds, from a profile hashed earlier. Reading a job's
/// durable status needs only its identity; a run must use [`job`], which hashes
/// the artifacts it is about to launch.
pub fn job_for_profile(
    vault: &crate::notes::Vault,
    capture: mneme_core::SourcePin,
    settings: &Settings,
    profile: &Profile,
) -> Result<mneme_consolidation::recognition::Job, String> {
    let page_count = authorize(vault, capture, settings)?;
    build(vault, capture, settings, page_count, profile.clone())
}

/// A page original this scope may recognize, and its page count.
fn authorize(
    vault: &crate::notes::Vault,
    capture: mneme_core::SourcePin,
    settings: &Settings,
) -> Result<u32, String> {
    let mut workspace = vault
        .open_workspace_handle()
        .map_err(|error| error.to_string())?;
    let view = mneme_memory::Engine::new(&mut workspace, mneme_memory::Access::Operator)
        .view()
        .map_err(|error| error.to_string())?;
    let source = view
        .source_at(capture.source(), capture.revision())
        .map_err(|error| error.to_string())?;
    if source.record.scope != *vault.scope() {
        return Err("the page original is outside this scope".to_owned());
    }
    let Some(mneme_core::MediaExtent::Pages { page_count }) = source.media_extent else {
        return Err("handwriting recognition needs a page original".to_owned());
    };
    if !(1..=crate::model::media::pages::MAX_PAGE_COUNT).contains(&page_count) {
        return Err("the original exceeds the 32-page job bound".to_owned());
    }
    let (media_type, media_bound) = admit_original(capture, view, &source)?;
    if source
        .byte_length()
        .is_none_or(|length| length > media_bound as u64)
    {
        return Err("the original exceeds this media type's bounded admission".to_owned());
    }
    if media_type == Some("application/pdf") && settings.renderer.is_none() {
        return Err("PDF recognition needs renderer in handwriting.json".to_owned());
    }
    Ok(page_count)
}

/// The per-page job for an authorized original under one profile.
fn build(
    vault: &crate::notes::Vault,
    capture: mneme_core::SourcePin,
    settings: &Settings,
    page_count: u32,
    (recognizer, definition): Profile,
) -> Result<mneme_consolidation::recognition::Job, String> {
    let identity = serde_json::to_vec(&(
        capture.source().to_hex(),
        capture.revision().to_hex(),
        &definition,
        page_count,
        "pages",
        settings.unit_seconds,
        ANSWER_BYTES,
    ))
    .map_err(|error| error.to_string())?;
    let digest = mneme_core::ContentDigest::of_source_bytes(&identity).to_hex();
    Ok(mneme_consolidation::recognition::Job {
        job_id: format!("paddle:{}:{digest}", capture.source().to_hex()),
        actor: RECOGNITION_ACTOR.to_owned(),
        scope: vault.scope().clone(),
        access: mneme_memory::Access::Operator,
        media: capture,
        recognizer,
        plan: mneme_consolidation::recognition::UnitPlan::Pages,
        limits: mneme_consolidation::recognition::Limits {
            max_units: crate::model::media::pages::MAX_PAGE_COUNT,
            max_attempts_per_unit: 3,
            unit: mneme_recall::inference::MediaInvocationLimits {
                max_media_bytes: crate::model::media::pages::MAX_PAGES_ORIGINAL_BYTES,
                max_output_bytes: ANSWER_BYTES,
                max_wall_time: std::time::Duration::from_secs(settings.unit_seconds),
            },
            max_run_time: mneme_consolidation::recognition::MAX_RUN_TIME,
        },
    })
}

/// A queueable page original: retained, unforgotten, at its current revision
/// and of a supported type. Returns its media type and encoded-size bound.
fn admit_original(
    capture: mneme_core::SourcePin,
    view: mneme_memory::View,
    source: &mneme_memory::SourceView,
) -> Result<(Option<&str>, usize), String> {
    if source.availability != mneme_memory::SourceAvailability::Retained
        || view.suppression_for(&source.record).is_some()
    {
        return Err("the page original is not retained or was forgotten".to_owned());
    }
    if view
        .record(capture.source())
        .map_err(|error| error.to_string())?
        .revision_id
        != capture.revision()
    {
        return Err(
            "the page original was revised; only its current revision can be queued".to_owned(),
        );
    }
    let media_type = source.media_type.as_ref().map(mneme_core::Symbol::as_str);
    if !matches!(
        media_type,
        Some("application/pdf" | "image/png" | "image/jpeg")
    ) {
        return Err("unsupported handwriting original type".to_owned());
    }
    let media_bound = if media_type == Some("application/pdf") {
        crate::model::media::pages::MAX_PAGES_ORIGINAL_BYTES
    } else {
        mneme_doc::images::MAX_ENCODED_BYTES
    };
    Ok((media_type, media_bound))
}

/// Run the same official pipeline for an ink adapter's declared raster. It
/// returns normalized regions; the ink owner maps them to retained stroke IDs.
pub fn recognize_png(settings: &Settings, png: &[u8]) -> Result<serde_json::Value, String> {
    let _definition = settings.definition()?;
    let decoded = crate::model::media::pages::poppler::decode_render(png)?;
    paddle::recognize(settings, decoded, 0)
}

/// Answer one page unit. PDFs remain the original and rendering is disposable.
pub fn recognize_page(
    settings: &Settings,
    bytes: &[u8],
    page: u32,
    expected_definition: &str,
) -> Result<serde_json::Value, String> {
    if settings.definition()? != expected_definition {
        return Err("the configured handwriting artifacts changed since this job was defined; requeue under their new identity".to_owned());
    }
    let decoded = if bytes.starts_with(b"%PDF-") {
        let (_rendered, decoded) = settings
            .renderer
            .as_ref()
            .ok_or("PDF worker has no renderer")?
            .render_decoded(bytes, page)?;
        decoded
    } else {
        if page != 0 {
            return Err("an image has only page zero".to_owned());
        }
        mneme_doc::images::decode(bytes).map_err(|error| error.to_string())?
    };
    paddle::recognize(settings, decoded, page)
}

#[cfg(test)]
mod tests {
    fn config() -> serde_json::Value {
        serde_json::json!({"paddleocr":"/rt/bin/paddleocr","llama-server":"/rt/bin/llama-server","model":"/models/vl.gguf","mmproj":"/models/mmproj.gguf","layout-model":"/models/layout","orientation-model":"/models/orientation","font":"/models/PingFang-SC-Regular.ttf","runtime-artifacts":["/rt"],"runtime-version":"PaddleOCR, PaddleX and llama.cpp fixture versions","prlimit":"/rt/bin/prlimit"})
    }

    #[test]
    fn unbounded_settings_and_ambient_runtime_paths_are_refused() {
        assert!(super::Settings::from_json(&config().to_string()).is_ok());
        for (key, value) in [
            ("threads", serde_json::json!(0)),
            ("unit-seconds", serde_json::json!(1801)),
            ("max-tokens", serde_json::json!(4097)),
            ("model", serde_json::json!("relative.gguf")),
            ("runtime-artifacts", serde_json::json!([])),
            ("library-path", serde_json::json!(["/unbound"])),
        ] {
            let mut changed = config();
            changed[key] = value;
            assert!(
                super::Settings::from_json(&changed.to_string()).is_err(),
                "{key}"
            );
        }
    }

    #[test]
    fn replaced_artifacts_cannot_run_under_the_queued_definition() {
        let directory = tempfile::tempdir().expect("artifact directory");
        let artifact = directory.path().join("artifact");
        std::fs::write(&artifact, b"first synthetic artifact").expect("artifact");
        let mut json = config();
        for field in [
            "paddleocr",
            "llama-server",
            "model",
            "mmproj",
            "layout-model",
            "orientation-model",
            "font",
            "prlimit",
            "worker",
        ] {
            json[field] = serde_json::json!(artifact);
        }
        json["runtime-artifacts"] = serde_json::json!([directory.path()]);
        let settings = super::Settings::from_json(&json.to_string()).expect("synthetic settings");
        let definition = settings.definition().expect("actual first digest");
        std::fs::write(&artifact, b"replaced synthetic artifact").expect("replacement");
        assert_ne!(
            definition,
            settings.definition().expect("replacement digest")
        );
        let refusal =
            super::recognize_page(&settings, b"not decoded or sent to a model", 0, &definition)
                .expect_err("changed artifact must refuse before decode or launch");
        assert!(refusal.contains("changed since this job was defined"));
    }
}
