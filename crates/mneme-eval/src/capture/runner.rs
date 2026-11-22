/// All paths are operator arguments. A private corpus is never copied into
/// the repository or handed to a worker as a directory.
pub struct RunOptions<'a> {
    pub corpus: &'a std::path::Path,
    pub truth: &'a std::path::Path,
    pub freeze: &'a std::path::Path,
    pub source: &'a std::path::Path,
    pub directory: &'a std::path::Path,
    /// Recover the same run without implicitly retrying uncertain inference.
    /// Import whose receipt was lost is not repeated: custody stays uncertain.
    pub resume: bool,
}

#[derive(serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
struct Captured {
    capture: String,
    document: String,
    admitted_sha256: String,
}

struct Space {
    directory: std::path::PathBuf,
    vault: mneme_desktop::notes::Vault,
    capture: mneme_core::SourcePin,
    document: mneme_core::RecordId,
    admitted_sha256: String,
}

impl Space {
    fn load(directory: std::path::PathBuf) -> Result<Self, String> {
        let captured: Captured = crate::capture::corpus::json(&directory.join("captured.json"))?;
        Ok(Self {
            vault: mneme_desktop::notes::Vault::open(
                directory.join("workspace"),
                crate::capture::product::ACTOR,
                crate::capture::product::scope()?,
            ),
            capture: crate::capture::product::parse_pin(&captured.capture)?,
            document: mneme_core::RecordId::from_hex(&captured.document)
                .map_err(crate::capture::err)?,
            admitted_sha256: captured.admitted_sha256,
            directory,
        })
    }
}

fn empty_attempt(
    asset: &crate::capture::Asset,
    id: String,
    phase: &str,
) -> crate::capture::Attempt {
    crate::capture::Attempt {
        id,
        asset: asset.id.clone(),
        phase: phase.to_owned(),
        settled: false,
        disposition: crate::capture::Disposition::Unavailable,
        detail: "reserved before effects; outcome unknown until this row settles".to_owned(),
        capture: None,
        job: None,
        recognizer: None,
        original_sha256: asset.sha256.clone(),
        admitted_sha256: None,
        output_sha256: None,
        transcript: String::new(),
        segments: Vec::new(),
        coverage_units: None,
        invocations: None,
        unit_attempts: None,
        progress: None,
        provider_telemetry: serde_json::Value::Null,
        runtime: crate::capture::Runtime {
            unknown: vec![
                "worker memory, CPU and GPU resources were not instrumented".to_owned(),
                "file transcription is not streaming time-to-stable text".to_owned(),
                "human correction time was not observed".to_owned(),
            ],
            ..crate::capture::Runtime::default()
        },
        quality: None,
        checks: Vec::new(),
    }
}

fn settle_error(
    attempt: &mut crate::capture::Attempt,
    disposition: crate::capture::Disposition,
    detail: String,
) {
    attempt.settled = true;
    attempt.disposition = disposition;
    attempt.detail = detail;
}

fn classify(error: mneme_desktop::model::UiError) -> (crate::capture::Disposition, String) {
    let disposition = match error {
        mneme_desktop::model::UiError::Denied | mneme_desktop::model::UiError::State(_) => {
            crate::capture::Disposition::Refused
        }
        _ => crate::capture::Disposition::Failed,
    };
    (disposition, error.to_string())
}

fn import(
    root: &std::path::Path,
    asset: &crate::capture::Asset,
    configuration: &std::path::Path,
    directory: std::path::PathBuf,
    title: &str,
) -> Result<Space, (crate::capture::Disposition, String)> {
    std::fs::create_dir(&directory)
        .map_err(|error| (crate::capture::Disposition::Failed, error.to_string()))?;
    let bytes = crate::capture::corpus::original(root, asset)
        .map_err(|reason| (crate::capture::Disposition::Failed, reason))?;
    let vault = mneme_desktop::notes::Vault::ensure(
        directory.join("workspace"),
        crate::capture::product::ACTOR,
        crate::capture::product::scope()
            .map_err(|reason| (crate::capture::Disposition::Failed, reason))?,
    )
    .map_err(classify)?;
    let (document, capture, expected) = import_steps(asset, configuration, title, bytes, &vault)?;
    let original = original(&vault, capture, asset.modality)
        .map_err(|reason| (crate::capture::Disposition::Failed, reason))?;
    if original != expected {
        return Err((
            crate::capture::Disposition::Failed,
            "admitted original differs from production-admitted bytes".to_owned(),
        ));
    }
    let captured = Captured {
        capture: crate::capture::product::pin_text(capture),
        document: document.to_hex(),
        admitted_sha256: crate::capture::corpus::digest(&original),
    };
    crate::capture::corpus::create_json(&directory.join("captured.json"), &captured)
        .map_err(|reason| (crate::capture::Disposition::Failed, reason))?;
    Ok(Space {
        directory,
        vault,
        capture,
        document,
        admitted_sha256: captured.admitted_sha256,
    })
}

fn import_steps(
    asset: &super::Asset,
    configuration: &std::path::Path,
    title: &str,
    bytes: Vec<u8>,
    vault: &mneme_desktop::notes::Vault,
) -> Result<(mneme_core::RecordId, mneme_core::SourcePin, Vec<u8>), (super::Disposition, String)> {
    let (document, capture, expected) = match asset.modality {
        crate::capture::Modality::Audio => {
            let imported = vault
                .import_audio(
                    &bytes,
                    title,
                    &mneme_desktop::model::media::intake::AudioOrigin::File {
                        name: "input.wav".to_owned(),
                    },
                )
                .map_err(classify)?;
            (imported.document, imported.capture, bytes)
        }
        crate::capture::Modality::Page | crate::capture::Modality::Pdf => {
            let renderer = if asset.modality == crate::capture::Modality::Pdf {
                Some(
                    mneme_desktop::model::media::pages::Renderer::load(Some(configuration))
                        .map_err(|reason| (crate::capture::Disposition::Unavailable, reason))?
                        .ok_or_else(|| {
                            (
                                crate::capture::Disposition::Unavailable,
                                "PDF capture needs the configured bounded Poppler renderer"
                                    .to_owned(),
                            )
                        })?,
                )
            } else {
                None
            };
            let name = if asset.modality == crate::capture::Modality::Pdf {
                "input.pdf"
            } else {
                "input.image"
            };
            let imported = vault
                .import_pages(&bytes, title, name, renderer.as_ref())
                .map_err(classify)?;
            (imported.document, imported.capture, bytes)
        }
        crate::capture::Modality::Ink => import_ink(title, bytes, vault)?,
    };
    Ok((document, capture, expected))
}

fn import_ink(
    title: &str,
    bytes: Vec<u8>,
    vault: &mneme_desktop::notes::Vault,
) -> Result<(mneme_core::RecordId, mneme_core::SourcePin, Vec<u8>), (super::Disposition, String)> {
    let drawing = mneme_desktop::model::media::ink::decode(&bytes)
        .map_err(|reason| (crate::capture::Disposition::Refused, reason))?;
    let expected = mneme_desktop::model::media::ink::encode(&drawing)
        .map_err(|reason| (crate::capture::Disposition::Refused, reason))?;
    let imported = vault.import_ink(&drawing, title).map_err(classify)?;
    Ok((imported.document, imported.capture, expected))
}

fn original(
    vault: &mneme_desktop::notes::Vault,
    capture: mneme_core::SourcePin,
    modality: crate::capture::Modality,
) -> Result<Vec<u8>, String> {
    match modality {
        crate::capture::Modality::Audio => vault.audio_bytes(capture),
        crate::capture::Modality::Page | crate::capture::Modality::Pdf => {
            vault.page_original(capture)
        }
        crate::capture::Modality::Ink => vault.ink_original(capture),
    }
    .map_err(crate::capture::err)
}

fn prepare(
    space: &Space,
    asset: &crate::capture::Asset,
    frozen: &crate::capture::Freeze,
    phase: usize,
) -> Result<mneme_consolidation::recognition::Job, (crate::capture::Disposition, String)> {
    if frozen.profile.lane == crate::capture::Lane::DeterministicLifecycle {
        return crate::capture::lifecycle::control_job(
            &space.vault,
            space.capture,
            crate::capture::lifecycle::ControlRun {
                modality: asset.modality,
                mode: "control",
                gate: None,
                arm: if phase == 0 { "initial" } else { "reprocess" },
            },
        )
        .map_err(|reason| (crate::capture::Disposition::Failed, reason));
    }
    production_job(space, asset, frozen, phase)
}

fn production_job(
    space: &Space,
    asset: &crate::capture::Asset,
    frozen: &crate::capture::Freeze,
    phase: usize,
) -> Result<mneme_consolidation::recognition::Job, (crate::capture::Disposition, String)> {
    let directory = if phase == 0 {
        &frozen.profile.configuration
    } else {
        &frozen.profile.reprocess_configuration
    };
    match asset.modality {
        crate::capture::Modality::Audio => audio_job(space, directory),
        crate::capture::Modality::Page | crate::capture::Modality::Pdf => {
            page_job(space, directory)
        }
        crate::capture::Modality::Ink => ink_job(space, directory),
    }
}

fn audio_job(
    space: &Space,
    directory: &std::path::Path,
) -> Result<mneme_consolidation::recognition::Job, (crate::capture::Disposition, String)> {
    let settings = mneme_desktop::notes::workers::recognizer::Settings::load(Some(directory))
        .map_err(|reason| (crate::capture::Disposition::Unavailable, reason))?
        .ok_or_else(|| {
            (
                crate::capture::Disposition::Unavailable,
                "whisper.cpp recognizer is not configured".to_owned(),
            )
        })?;
    space
        .vault
        .transcription_job(&settings, space.capture)
        .map_err(classify)
}

fn page_job(
    space: &Space,
    directory: &std::path::Path,
) -> Result<mneme_consolidation::recognition::Job, (crate::capture::Disposition, String)> {
    let settings = mneme_desktop::notes::workers::handwriting::Settings::load(Some(directory))
        .map_err(|reason| (crate::capture::Disposition::Unavailable, reason))?
        .ok_or_else(|| {
            (
                crate::capture::Disposition::Unavailable,
                "official PaddleOCR-VL recognizer is not configured".to_owned(),
            )
        })?;
    mneme_desktop::notes::workers::handwriting::job(&space.vault, space.capture, &settings)
        .map_err(|reason| (crate::capture::Disposition::Unavailable, reason))
}

fn ink_job(
    space: &Space,
    directory: &std::path::Path,
) -> Result<mneme_consolidation::recognition::Job, (crate::capture::Disposition, String)> {
    let drawing = space.vault.ink_document(space.capture).map_err(classify)?;
    // The current production seam fixes one layer/page selection.
    // Never report duplicated selected-page OCR as whole-document work.
    let [page] = drawing.pages.as_slice() else {
        return Err((crate::capture::Disposition::Refused,"production ink OCR selection plan cannot yet truthfully recognize a multi-page capture in one job".to_owned()));
    };
    let [layer] = page.layers.as_slice() else {
        return Err((
            crate::capture::Disposition::Refused,
            "production ink OCR requires an explicit single-layer evaluation selection".to_owned(),
        ));
    };
    let selection = mneme_desktop::model::media::ink::raster::Selection {
        page: 0,
        layer: layer.id.clone(),
        region: mneme_desktop::model::media::ink::raster::Rect {
            x: 0.0,
            y: 0.0,
            width: page.frame.width,
            height: page.frame.height,
        },
    };
    mneme_desktop::model::media::ink::recognition::job(
        &space.vault,
        space.capture,
        &selection,
        &directory.join("handwriting.json"),
    )
    .map_err(|reason| (crate::capture::Disposition::Unavailable, reason))
}

fn infer(
    space: &Space,
    asset: &crate::capture::Asset,
    frozen: &crate::capture::Freeze,
    phase: usize,
    attempt: &mut crate::capture::Attempt,
) -> Result<(), (crate::capture::Disposition, String)> {
    attempt.capture = Some(crate::capture::product::pin_text(space.capture));
    attempt.admitted_sha256 = Some(space.admitted_sha256.clone());
    let mut job = prepare(space, asset, frozen, phase)?;
    if phase == 1 {
        job.job_id.push_str("-capture-eval-reprocess");
    }
    attempt.job = Some(job.job_id.clone());
    attempt.recognizer = Some(crate::capture::protocol::identity(&job.recognizer));
    let mut workspace = space.vault.open_workspace_handle().map_err(classify)?;
    let prior = mneme_consolidation::recognition::queue(&mut workspace, &job)
        .map_err(|reason| (crate::capture::Disposition::Failed, reason.to_string()))?;
    let started = start();
    let result = mneme_consolidation::recognition::run(
        &mut workspace,
        &job,
        &mneme_recall::inference::InvocationControl::new(),
    );
    if prior.units.iter().all(|unit| unit.attempts == 0) {
        attempt.runtime.processing_ms = Some(elapsed_ms(started));
    } else {
        attempt.runtime.unknown.push(
            "recovered job has earlier attempts whose full processing wall time was not witnessed"
                .to_owned(),
        );
    }
    let report =
        result.map_err(|reason| (crate::capture::Disposition::Failed, reason.to_string()))?;
    attempt.invocations = Some(report.charged.invocations);
    infer_steps(space, attempt, report)?;
    if asset.modality == crate::capture::Modality::Audio {
        let original = space.vault.audio_bytes(space.capture).map_err(classify)?;
        let probe = mneme_desktop::model::audio::probe(&original)
            .map_err(|reason| (crate::capture::Disposition::Failed, reason))?;
        if probe.duration_ms > 0 {
            attempt.runtime.real_time_factor = attempt
                .runtime
                .processing_ms
                .map(|ms| ms / probe.duration_ms as f64);
        }
    }
    let directory = if phase == 0 {
        &frozen.profile.configuration
    } else {
        &frozen.profile.reprocess_configuration
    };
    let actual =
        crate::capture::protocol::configuration(directory, &frozen.profile.allowed_vocabulary)
            .map_err(|reason| (crate::capture::Disposition::Failed, reason))?;
    if frozen.configurations.get(phase) != Some(&actual) {
        return Err((
            crate::capture::Disposition::Failed,
            "recognizer artifacts changed during execution; raw outcome retained but not qualified"
                .to_owned(),
        ));
    }
    attempt.settled = true;
    Ok(())
}

fn infer_steps(
    space: &Space,
    attempt: &mut super::Attempt,
    report: mneme_consolidation::recognition::Report,
) -> Result<(), (super::Disposition, String)> {
    attempt.unit_attempts = Some(
        report
            .units
            .iter()
            .map(|unit| u64::from(unit.attempts))
            .sum(),
    );
    attempt.coverage_units = Some((report.published as u64, report.total as u64));
    attempt.progress = Some(format!("{report:?}"));
    let observed = crate::capture::product::observe_job(&space.vault, space.capture, &report)
        .map_err(|reason| (crate::capture::Disposition::Failed, reason))?;
    attempt.output_sha256 = Some(crate::capture::corpus::digest(observed.text.as_bytes()));
    attempt.transcript = observed.text;
    attempt.segments = observed.segments;
    attempt.provider_telemetry = observed.telemetry;
    attempt.disposition = if observed.partial {
        crate::capture::Disposition::Partial
    } else {
        match report.state {
            mneme_consolidation::recognition::JobState::Complete => {
                crate::capture::Disposition::Complete
            }
            mneme_consolidation::recognition::JobState::Partial
            | mneme_consolidation::recognition::JobState::Queued
            | mneme_consolidation::recognition::JobState::Cancelled => {
                crate::capture::Disposition::Partial
            }
            mneme_consolidation::recognition::JobState::Failed
                if report.units.iter().all(|unit| {
                    matches!(
                        unit.state,
                        mneme_consolidation::recognition::UnitState::Unsupported
                            | mneme_consolidation::recognition::UnitState::Suppressed
                    )
                }) =>
            {
                crate::capture::Disposition::Refused
            }
            mneme_consolidation::recognition::JobState::Failed => {
                crate::capture::Disposition::Failed
            }
        }
    };
    attempt.detail = format!(
        "engine state {:?}; every published, rejected, suppressed, unsupported and failed unit remains in progress",
        report.state
    );
    Ok(())
}

#[allow(unknown_lints, ambient_clock)] // actual processing wall-time boundary
fn start() -> std::time::Instant {
    std::time::Instant::now()
}

#[allow(unknown_lints, ambient_clock)] // actual processing wall-time boundary
fn elapsed_ms(started: std::time::Instant) -> f64 {
    started.elapsed().as_secs_f64() * 1000.0
}

fn recount(report: &mut crate::capture::Report) {
    report.denominator = report.attempts.len() as u64;
    report.unit_attempt_denominator = report
        .attempts
        .iter()
        .filter_map(|attempt| attempt.unit_attempts)
        .sum();
    report.unknown_unit_attempts = report
        .attempts
        .iter()
        .filter(|attempt| attempt.unit_attempts.is_none())
        .count() as u64;
    report.dispositions = std::collections::BTreeMap::from([
        (crate::capture::Disposition::Complete, 0),
        (crate::capture::Disposition::Partial, 0),
        (crate::capture::Disposition::Refused, 0),
        (crate::capture::Disposition::Unavailable, 0),
        (crate::capture::Disposition::Failed, 0),
    ]);
    for attempt in &report.attempts {
        *report.dispositions.entry(attempt.disposition).or_default() += 1;
    }
}

fn persist(
    directory: &std::path::Path,
    report: &mut crate::capture::Report,
    event: &str,
    attempt: usize,
) -> Result<(), String> {
    recount(report);
    let row = serde_json::json!({"event":event,"freeze-sha256":report.freeze_sha256,"attempt":report.attempts.get(attempt)});
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(directory.join("attempts.jsonl"))
        .map_err(crate::capture::err)?;
    let bytes = serde_json::to_vec(&row).map_err(crate::capture::err)?;
    std::io::Write::write_all(&mut file, &bytes).map_err(crate::capture::err)?;
    std::io::Write::write_all(&mut file, b"\n").map_err(crate::capture::err)?;
    file.sync_all().map_err(crate::capture::err)?;
    crate::capture::corpus::atomic_json(&directory.join("report.json"), report)
}

fn hardware(note: &str) -> serde_json::Value {
    let cpu = std::fs::read_to_string("/proc/cpuinfo").ok();
    serde_json::json!({"os":std::env::consts::OS,"architecture":std::env::consts::ARCH,
        "logical-threads":std::thread::available_parallelism().ok().map(usize::from),
        "cpu-model":cpu.as_ref().and_then(|text|text.lines().find_map(|line|line.strip_prefix("model name").and_then(|line|line.split_once(':')).map(|(_,name)|name.trim()))),
        "cpuinfo-sha256":cpu.as_ref().map(|text|crate::capture::corpus::digest(text.as_bytes())),"operator-note":note,
        "accelerator-inventory":null,"meaning":"observed local host facts; external runtime acceleration must be recorded by the operator, never inferred from a model filename"})
}

fn preflight(
    options: &RunOptions<'_>,
) -> Result<(crate::capture::Freeze, crate::capture::Corpus, String), String> {
    let frozen: crate::capture::Freeze = crate::capture::corpus::json(options.freeze)?;
    if frozen.version != super::VERSION
        || frozen.scorer != super::SCORER
        || frozen.configurations.len() != 2
    {
        return Err("unsupported capture freeze/scorer".to_owned());
    }
    crate::capture::corpus::validate_profile(&frozen.profile)?;
    if crate::capture::corpus::file_digest(options.corpus)? != frozen.corpus_sha256
        || crate::capture::corpus::file_digest(options.truth)? != frozen.truth_sha256
    {
        return Err("corpus or withheld truth differs from preregistration".to_owned());
    }
    if crate::capture::protocol::build(options.source)? != frozen.build {
        return Err(
            "executed binary, Cargo.lock engine or Rust toolchain differs from preregistration"
                .to_owned(),
        );
    }
    for (index, directory) in [
        &frozen.profile.configuration,
        &frozen.profile.reprocess_configuration,
    ]
    .into_iter()
    .enumerate()
    {
        if crate::capture::protocol::configuration(directory, &frozen.profile.allowed_vocabulary)?
            != frozen.configurations[index]
        {
            return Err("configured model/runtime/preprocessing/decoding artifacts differ from preregistration".to_owned());
        }
    }
    let corpus: crate::capture::Corpus = crate::capture::corpus::json(options.corpus)?;
    crate::capture::corpus::validate(&corpus)?;
    let selected: Vec<_> = corpus
        .assets
        .iter()
        .filter(|asset| asset.split == frozen.profile.split)
        .collect();
    if serde_json::to_vec(&selected).map_err(crate::capture::err)?
        != serde_json::to_vec(&frozen.selected_assets).map_err(crate::capture::err)?
    {
        return Err("selected asset population differs from preregistration".to_owned());
    }
    verify_originals(options.corpus, &corpus, &frozen)?;
    Ok((
        frozen,
        corpus,
        crate::capture::corpus::file_digest(options.freeze)?,
    ))
}

fn verify_originals(
    manifest: &std::path::Path,
    corpus: &crate::capture::Corpus,
    frozen: &crate::capture::Freeze,
) -> Result<(), String> {
    let root = manifest.parent().ok_or("corpus has no parent")?;
    // The freeze binds both splits; a run never starts against a changed corpus.
    for asset in &corpus.assets {
        if frozen.asset_sha256.get(&asset.id) != Some(&asset.sha256) {
            return Err("asset population differs from preregistration".to_owned());
        }
        crate::capture::corpus::verify_original(root, asset)?;
    }
    Ok(())
}

fn fresh_report(frozen: &crate::capture::Freeze, freeze_sha256: String) -> crate::capture::Report {
    crate::capture::Report {
        version: super::VERSION,
        freeze_sha256,
        lane: frozen.profile.lane,
        arm: frozen.profile.arm.clone(),
        split: frozen.profile.split,
        scorer: super::SCORER.to_owned(),
        engine_source: frozen.build.engine_source.clone(),
        hardware: hardware(&frozen.profile.hardware_note),
        attempts: Vec::new(),
        dispositions: std::collections::BTreeMap::new(),
        denominator: 0,
        unit_attempt_denominator: 0,
        unknown_unit_attempts: 0,
        checks: Vec::new(),
        qualification: "inconclusive; run has not completed".to_owned(),
        completed: false,
    }
}

/// Execute capture, durable jobs, selected vault/agent reads, exact source
/// access, correction and a separately configured reprocess arm. Every attempt
/// is reserved durably before effects and settled even when unavailable/refused.
pub fn run(options: RunOptions<'_>) -> Result<crate::capture::Report, String> {
    let (frozen, manifest, freeze_digest) = preflight(&options)?;
    prepare_directory(&options)?;
    let _lock = acquire_lock(&options)?;
    let mut report = open_report(&options, &frozen, &manifest, freeze_digest)?;
    let root = options.corpus.parent().ok_or("corpus has no parent")?;
    // No truth deserialization occurs while these initial model jobs run.
    initial_attempts(&options, &frozen, &manifest, root, &mut report)?;
    // Expected transcripts/regions, queries, labels and correction tasks are
    // joined only after initial inference. They are never worker arguments.
    let truth: crate::capture::Truth = crate::capture::corpus::json(options.truth)?;
    crate::capture::corpus::validate_truth(&truth, &manifest)?;
    reprocess_attempts(&options, &frozen, &manifest, &truth, &mut report)?;
    finish(&mut report, &manifest, &truth, &frozen);
    crate::capture::corpus::atomic_json(&options.directory.join("report.json"), &report)?;
    Ok(report)
}

fn prepare_directory(options: &RunOptions<'_>) -> Result<(), String> {
    if options.resume {
        return Ok(());
    }
    std::fs::create_dir(options.directory).map_err(crate::capture::err)?;
    std::fs::create_dir(options.directory.join("workspaces")).map_err(crate::capture::err)?;
    Ok(())
}

fn acquire_lock(options: &RunOptions<'_>) -> Result<std::fs::File, String> {
    let lock = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(options.directory.join("run.lock"))
        .map_err(crate::capture::err)?;
    lock.try_lock()
        .map_err(|reason| format!("another capture runner owns this output directory: {reason}"))?;
    Ok(lock)
}

fn open_report(
    options: &RunOptions<'_>,
    frozen: &crate::capture::Freeze,
    manifest: &crate::capture::Corpus,
    freeze_digest: String,
) -> Result<crate::capture::Report, String> {
    if options.resume {
        return resume_report(options, frozen, freeze_digest);
    }
    begin_report(options, frozen, manifest, freeze_digest)
}

fn resume_report(
    options: &RunOptions<'_>,
    frozen: &crate::capture::Freeze,
    freeze_digest: String,
) -> Result<crate::capture::Report, String> {
    let report: crate::capture::Report =
        crate::capture::corpus::report_json(&options.directory.join("report.json"))?;
    if report.freeze_sha256 != freeze_digest || report.completed {
        return Err("only an incomplete report of this exact freeze can resume".to_owned());
    }
    if frozen.profile.split == super::Split::HeldOut {
        verify_resume_claim(options, &freeze_digest)?;
    }
    Ok(report)
}

fn verify_resume_claim(options: &RunOptions<'_>, freeze_digest: &str) -> Result<(), String> {
    let claim: serde_json::Value =
        crate::capture::corpus::json(&options.freeze.with_extension("run-claim.json"))?;
    if claim
        .get("freeze-sha256")
        .and_then(serde_json::Value::as_str)
        != Some(freeze_digest)
        || claim.get("directory")
            != Some(&serde_json::json!(
                options
                    .directory
                    .canonicalize()
                    .map_err(crate::capture::err)?
            ))
    {
        return Err(
            "held-out recovery must use the originally claimed output directory".to_owned(),
        );
    }
    Ok(())
}

fn begin_report(
    options: &RunOptions<'_>,
    frozen: &crate::capture::Freeze,
    manifest: &crate::capture::Corpus,
    freeze_digest: String,
) -> Result<crate::capture::Report, String> {
    // A held-out freeze is single-use, except explicit recovery of this
    // same output directory. A new arm requires a separately named freeze.
    if frozen.profile.split == super::Split::HeldOut {
        let claim = options.freeze.with_extension("run-claim.json");
        crate::capture::corpus::create_json(
            &claim,
            &serde_json::json!({"freeze-sha256":freeze_digest,"directory":options.directory.canonicalize().map_err(crate::capture::err)?}),
        )?;
    }
    let bytes = crate::capture::corpus::bytes(options.freeze, crate::capture::corpus::JSON_LIMIT)?;
    let mut file = std::fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(options.directory.join("freeze.json"))
        .map_err(crate::capture::err)?;
    std::io::Write::write_all(&mut file, &bytes).map_err(crate::capture::err)?;
    file.sync_all().map_err(crate::capture::err)?;
    let mut report = fresh_report(frozen, freeze_digest);
    reserve_planned_attempts(&mut report, frozen, manifest);
    recount(&mut report);
    crate::capture::corpus::atomic_json(&options.directory.join("report.json"), &report)?;
    Ok(report)
}

fn reserve_planned_attempts(
    report: &mut crate::capture::Report,
    frozen: &crate::capture::Freeze,
    manifest: &crate::capture::Corpus,
) {
    // Interruption cannot shrink the planned attempt denominator.
    for repetition in 0..frozen.profile.repetitions {
        for asset in manifest
            .assets
            .iter()
            .filter(|asset| asset.split == frozen.profile.split)
        {
            for phase in ["initial", "reprocess"] {
                report.attempts.push(empty_attempt(
                    asset,
                    format!("{}:{repetition}:{phase}", asset.id),
                    phase,
                ));
            }
        }
    }
}

/// One planned attempt of a frozen run.
struct Planned<'a> {
    asset: &'a crate::capture::Asset,
    repetition: u32,
}

fn initial_attempts(
    options: &RunOptions<'_>,
    frozen: &crate::capture::Freeze,
    manifest: &crate::capture::Corpus,
    root: &std::path::Path,
    report: &mut crate::capture::Report,
) -> Result<(), String> {
    for repetition in 0..frozen.profile.repetitions {
        for asset in manifest
            .assets
            .iter()
            .filter(|asset| asset.split == frozen.profile.split)
        {
            initial_attempt(options, frozen, root, report, Planned { asset, repetition })?;
        }
    }
    Ok(())
}

fn initial_attempt(
    options: &RunOptions<'_>,
    frozen: &crate::capture::Freeze,
    root: &std::path::Path,
    report: &mut crate::capture::Report,
    planned: Planned<'_>,
) -> Result<(), String> {
    let asset = planned.asset;
    let repetition = planned.repetition;
    let id = format!("{}:{repetition}:initial", asset.id);
    let space_directory = options
        .directory
        .join("workspaces")
        .join(format!("{}-{repetition}", asset.id));
    let existing = report.attempts.iter().position(|attempt| attempt.id == id);
    if existing.is_some_and(|index| report.attempts[index].settled) {
        return Ok(());
    }
    let index = existing.unwrap_or_else(|| {
        report.attempts.push(empty_attempt(asset, id, "initial"));
        report.attempts.len() - 1
    });
    persist(options.directory, report, "reserved", index)?;
    let space = if space_directory.join("captured.json").exists() {
        Space::load(space_directory).map_err(|reason| (crate::capture::Disposition::Failed, reason))
    } else if space_directory.exists() {
        Err((crate::capture::Disposition::Failed,"interrupted intake has no durable capture receipt; inspect retained workspace instead of importing a duplicate".to_owned()))
    } else {
        import(
            root,
            asset,
            &frozen.profile.configuration,
            space_directory,
            &format!("Capture {} {repetition}", asset.id),
        )
    };
    match space {
        Ok(space) => run_ok(frozen, report, asset, index, space),
        Err((disposition, reason)) => {
            settle_error(&mut report.attempts[index], disposition, reason)
        }
    }
    persist(options.directory, report, "settled", index)?;
    Ok(())
}

fn reprocess_attempts(
    options: &RunOptions<'_>,
    frozen: &crate::capture::Freeze,
    manifest: &crate::capture::Corpus,
    truth: &crate::capture::Truth,
    report: &mut crate::capture::Report,
) -> Result<(), String> {
    for repetition in 0..frozen.profile.repetitions {
        for asset in manifest
            .assets
            .iter()
            .filter(|asset| asset.split == frozen.profile.split)
        {
            reprocess_attempt(
                options,
                frozen,
                truth,
                report,
                Planned { asset, repetition },
            )?;
        }
    }
    Ok(())
}

fn reprocess_attempt(
    options: &RunOptions<'_>,
    frozen: &crate::capture::Freeze,
    truth: &crate::capture::Truth,
    report: &mut crate::capture::Report,
    planned: Planned<'_>,
) -> Result<(), String> {
    let asset = planned.asset;
    let repetition = planned.repetition;
    let truth = truth
        .cases
        .iter()
        .find(|case| case.asset == asset.id)
        .ok_or("frozen truth case missing")?;
    let initial = format!("{}:{repetition}:initial", asset.id);
    let index = report
        .attempts
        .iter()
        .position(|attempt| attempt.id == initial)
        .ok_or("initial attempt missing")?;
    score_initial(report, index, truth, frozen);
    let directory = options
        .directory
        .join("workspaces")
        .join(format!("{}-{repetition}", asset.id));
    let reprocess_id = format!("{}:{repetition}:reprocess", asset.id);
    if report
        .attempts
        .iter()
        .any(|attempt| attempt.id == reprocess_id && attempt.settled)
    {
        return Ok(());
    }
    let reprocess = report
        .attempts
        .iter()
        .position(|attempt| attempt.id == reprocess_id)
        .unwrap_or_else(|| {
            report
                .attempts
                .push(empty_attempt(asset, reprocess_id, "reprocess"));
            report.attempts.len() - 1
        });
    persist(options.directory, report, "reserved", reprocess)?;
    match Space::load(directory) {
        Ok(space) => reprocess_space(
            frozen,
            truth,
            &space,
            report,
            Reprocess {
                initial: index,
                reprocess,
                asset,
            },
        )?,
        Err(reason) => settle_error(
            &mut report.attempts[reprocess],
            crate::capture::Disposition::Refused,
            format!("no admitted original available for reprocessing: {reason}"),
        ),
    }
    persist(options.directory, report, "settled", reprocess)?;
    Ok(())
}

/// The rows and original one corrected reprocess pass reports against.
struct Reprocess<'a> {
    initial: usize,
    reprocess: usize,
    asset: &'a crate::capture::Asset,
}

fn score_initial(
    report: &mut crate::capture::Report,
    index: usize,
    truth: &crate::capture::TruthCase,
    frozen: &crate::capture::Freeze,
) {
    let quality = crate::capture::scoring::score(
        truth,
        &report.attempts[index].transcript,
        &report.attempts[index].segments,
        frozen.profile.thresholds.min_region_iou,
    );
    match quality {
        Ok(quality) => report.attempts[index].quality = Some(quality),
        Err(reason) => report.attempts[index]
            .checks
            .push(crate::capture::protocol::check(
                "quality-scoring",
                None,
                reason,
            )),
    }
}

fn reprocess_space(
    frozen: &crate::capture::Freeze,
    truth: &crate::capture::TruthCase,
    space: &Space,
    report: &mut crate::capture::Report,
    pass: Reprocess<'_>,
) -> Result<(), String> {
    record_selection_pass(frozen, truth, space, report, &pass);
    if let Err((disposition, reason)) = infer(
        space,
        pass.asset,
        frozen,
        1,
        &mut report.attempts[pass.reprocess],
    ) {
        settle_error(&mut report.attempts[pass.reprocess], disposition, reason);
    }
    record_corrected_pass(frozen, truth, space, report, &pass)
}

fn record_selection_pass(
    frozen: &crate::capture::Freeze,
    truth: &crate::capture::TruthCase,
    space: &Space,
    report: &mut crate::capture::Report,
    pass: &Reprocess<'_>,
) {
    let session = space.directory.join("agent-session.json");
    for query in &truth.queries {
        let checked = crate::capture::product::search_checks(
            &space.vault,
            space.document,
            space.capture,
            query,
            &session,
        );
        record_product(&mut report.attempts[pass.initial], checked);
    }
    let corrected = crate::capture::product::correct(
        &space.vault,
        crate::capture::product::Correction {
            document: space.document,
            capture: space.capture,
            truth,
            min_iou: frozen.profile.thresholds.min_region_iou,
            session_path: &session,
        },
    );
    record_product(&mut report.attempts[pass.reprocess], corrected);
}

fn record_corrected_pass(
    frozen: &crate::capture::Freeze,
    truth: &crate::capture::TruthCase,
    space: &Space,
    report: &mut crate::capture::Report,
    pass: &Reprocess<'_>,
) -> Result<(), String> {
    let session = space.directory.join("agent-session.json");
    let restarted = mneme_desktop::notes::Vault::open(
        space.vault.root(),
        crate::capture::product::ACTOR,
        crate::capture::product::scope()?,
    );
    for correction in &truth.corrections {
        record_product(
            &mut report.attempts[pass.reprocess],
            crate::capture::product::search_checks(
                &restarted,
                space.document,
                space.capture,
                &correction.query,
                &session,
            ),
        );
    }
    record_product(
        &mut report.attempts[pass.reprocess],
        crate::capture::product::correction_checks(
            &restarted,
            space.capture,
            truth,
            frozen.profile.thresholds.min_region_iou,
        ),
    );
    match crate::capture::scoring::score(
        truth,
        &report.attempts[pass.reprocess].transcript,
        &report.attempts[pass.reprocess].segments,
        frozen.profile.thresholds.min_region_iou,
    ) {
        Ok(quality) => report.attempts[pass.reprocess].quality = Some(quality),
        Err(reason) => run_err(&mut report.attempts[pass.reprocess], reason),
    }
    report.attempts[pass.reprocess]
        .checks
        .push(crate::capture::protocol::check(
            "original-retained-after-reprocess",
            Some(
                original(&restarted, space.capture, pass.asset.modality).is_ok_and(|bytes| {
                    crate::capture::corpus::digest(&bytes) == space.admitted_sha256
                }),
            ),
            "same original bytes after corrected reprocessing and a new session",
        ));
    Ok(())
}

fn run_ok(
    frozen: &super::Freeze,
    report: &mut super::Report,
    asset: &super::Asset,
    index: usize,
    space: Space,
) {
    report.attempts[index].checks.push(crate::capture::protocol::check("original-retained-before-recognition",Some(original(&space.vault,space.capture,asset.modality).is_ok_and(|bytes|crate::capture::corpus::digest(&bytes)==space.admitted_sha256)),"production source read; raw corpus digest and canonical ink admitted digest recorded separately"));
    if let Err((disposition, reason)) = infer(&space, asset, frozen, 0, &mut report.attempts[index])
    {
        settle_error(&mut report.attempts[index], disposition, reason);
    }
}

fn run_err(attempt: &mut crate::capture::Attempt, reason: String) {
    attempt.checks.push(crate::capture::protocol::check(
        "quality-scoring",
        None,
        reason,
    ))
}

fn record_product(
    attempt: &mut crate::capture::Attempt,
    result: Result<Vec<crate::capture::Check>, String>,
) {
    match result {
        Ok(checks) => attempt.checks.extend(checks),
        Err(reason) => attempt.checks.push(crate::capture::protocol::check(
            "product-path",
            Some(false),
            reason,
        )),
    }
}

fn finish(
    report: &mut crate::capture::Report,
    manifest: &crate::capture::Corpus,
    truth: &crate::capture::Truth,
    frozen: &crate::capture::Freeze,
) {
    report.checks.clear();
    record_attempt_checks(report, manifest, frozen);
    record_product_checks(report, frozen);
    record_population_checks(report, manifest, truth);
    record_coverage_checks(report, manifest, truth);
    report.qualification = qualification(report).to_owned();
    report.completed = true;
    recount(report);
}

fn record_attempt_checks(
    report: &mut crate::capture::Report,
    manifest: &crate::capture::Corpus,
    frozen: &crate::capture::Freeze,
) {
    for attempt in &report.attempts {
        if let Some(asset) = manifest
            .assets
            .iter()
            .find(|asset| asset.id == attempt.asset)
        {
            for mut check in crate::capture::protocol::quality_checks(
                attempt,
                asset.modality,
                &frozen.profile.thresholds,
            ) {
                check.name = format!("{}:{}", attempt.id, check.name);
                report.checks.push(check);
            }
        }
    }
}

fn record_product_checks(report: &mut crate::capture::Report, frozen: &crate::capture::Freeze) {
    let product: Vec<_> = report
        .attempts
        .iter()
        .flat_map(|attempt| &attempt.checks)
        .collect();
    let successes = product
        .iter()
        .filter(|check| check.passed == Some(true))
        .count();
    let success_rate = (!product.is_empty()).then(|| successes as f64 / product.len() as f64);
    report.checks.push(crate::capture::protocol::check(
        "product-success-rate",
        success_rate.map(|rate| rate >= frozen.profile.thresholds.min_product_success),
        format!(
            "{successes}/{} checks; preregistered minimum {}",
            product.len(),
            frozen.profile.thresholds.min_product_success
        ),
    ));
    // Recognition quality cannot waive a wrong revision or lost correction.
    report.checks.push(crate::capture::protocol::check(
        "product-correctness",
        Some(!product.is_empty() && product.iter().all(|check| check.passed == Some(true))),
        "every observed production invariant must pass independently of quality",
    ));
}

fn record_population_checks(
    report: &mut crate::capture::Report,
    manifest: &crate::capture::Corpus,
    truth: &crate::capture::Truth,
) {
    let is_genuine_audio = manifest.assets.iter().any(|asset| {
        asset.split == report.split
            && asset.modality == crate::capture::Modality::Audio
            && truth
                .cases
                .iter()
                .any(|case| case.asset == asset.id && !case.transcript.trim().is_empty())
    });
    let is_page = manifest.assets.iter().any(|asset| {
        asset.split == report.split
            && matches!(
                asset.modality,
                crate::capture::Modality::Page | crate::capture::Modality::Pdf
            )
    });
    report.checks.push(crate::capture::protocol::check("initial-modality-population",Some(is_genuine_audio && is_page),"real qualification requires nonempty independently transcribed speech and a page; silence/tone controls cannot replace speech"));
    for modality in [
        crate::capture::Modality::Audio,
        crate::capture::Modality::Page,
    ] {
        let is_witnessed = manifest
            .assets
            .iter()
            .filter(|asset| {
                asset.split == report.split
                    && if modality == crate::capture::Modality::Page {
                        matches!(
                            asset.modality,
                            crate::capture::Modality::Page | crate::capture::Modality::Pdf
                        )
                    } else {
                        asset.modality == modality
                    }
            })
            .any(|asset| {
                truth.cases.iter().any(|case| {
                    case.asset == asset.id
                        && !case.queries.is_empty()
                        && !case.corrections.is_empty()
                        && !case.segments.is_empty()
                })
            });
        report.checks.push(crate::capture::protocol::check(
            format!("{modality:?}-product-population"),
            Some(is_witnessed),
            "each initial modality needs independently located truth, search and a correction task",
        ));
    }
}

fn record_coverage_checks(
    report: &mut crate::capture::Report,
    manifest: &crate::capture::Corpus,
    truth: &crate::capture::Truth,
) {
    for (family, labels, audio) in [
        (
            "speech",
            &[
                "technical",
                "numbers",
                "fragmented-speech",
                "silence",
                "noise",
                "overlapping-speech-limit",
            ][..],
            true,
        ),
        (
            "pages",
            &[
                "cursive",
                "print",
                "code",
                "equation",
                "strikeout",
                "margin",
                "page-order",
                "rotated",
                "poor-photo",
            ][..],
            false,
        ),
    ] {
        let missing: Vec<_> = labels
            .iter()
            .filter(|label| {
                !truth.cases.iter().any(|case| {
                    case.labels.iter().any(|actual| actual == **label)
                        && manifest.assets.iter().any(|asset| {
                            asset.id == case.asset
                                && asset.split == report.split
                                && if audio {
                                    asset.modality == crate::capture::Modality::Audio
                                } else {
                                    matches!(
                                        asset.modality,
                                        crate::capture::Modality::Page
                                            | crate::capture::Modality::Pdf
                                    )
                                }
                        })
                })
            })
            .collect();
        report.checks.push(crate::capture::protocol::check(format!("{family}-corpus-coverage"),Some(missing.is_empty()),format!("missing independently authored labels: {missing:?}; generated connected print and mixed tones are not human cursive or overlapping speech")));
    }
}

fn qualification(report: &crate::capture::Report) -> &'static str {
    let has_every_attempt = report.attempts.iter().all(|attempt| {
        attempt.settled && attempt.disposition == crate::capture::Disposition::Complete
    });
    let has_quality = report.checks.iter().all(|check| check.passed == Some(true));
    if report.lane == crate::capture::Lane::DeterministicLifecycle {
        "deterministic-control; no model-quality decision"
    } else if !has_every_attempt || report.checks.iter().any(|check| check.passed.is_none()) {
        "inconclusive"
    } else if has_quality {
        "thresholds-met"
    } else {
        "thresholds-not-met"
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn changed_bytes_in_either_split_refuse_before_creating_a_run() {
        let directory = tempfile::tempdir().unwrap();
        let controls = directory.path().join("controls");
        let manifest = crate::capture::write_controls(&controls).unwrap();
        let corpus = controls.join("corpus.json");
        let truth = controls.join("truth.private.json");
        let profile = controls.join("profile.control.json");
        let mut held_out: crate::capture::Profile = crate::capture::corpus::json(&profile).unwrap();
        held_out.split = crate::capture::Split::HeldOut;
        let profile = directory.path().join("held-out.json");
        crate::capture::corpus::create_json(&profile, &held_out).unwrap();
        let source = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let freeze = directory.path().join("frozen.json");
        crate::capture::freeze(&corpus, &truth, &profile, &source, &freeze).unwrap();
        let output = directory.path().join("run");
        let claim = freeze.with_extension("run-claim.json");
        let options = || super::RunOptions {
            corpus: &corpus,
            truth: &truth,
            freeze: &freeze,
            source: &source,
            directory: &output,
            resume: false,
        };
        super::preflight(&options()).unwrap();
        for split in [
            crate::capture::Split::Development,
            crate::capture::Split::HeldOut,
        ] {
            let asset = manifest
                .assets
                .iter()
                .find(|asset| asset.split == split)
                .unwrap();
            let path = controls.join(&asset.path);
            let mut bytes = std::fs::read(&path).unwrap();
            // Make a same-length change; matching path and size are not identity.
            bytes[0] ^= 1;
            std::fs::write(&path, &bytes).unwrap();
            let result = super::run(options());
            assert!(!output.exists(), "run output appeared before admission");
            assert!(!claim.exists(), "run consumed the freeze before admission");
            assert_eq!(
                result.err(),
                Some(format!("asset {} digest differs", asset.id))
            );
            bytes[0] ^= 1;
            std::fs::write(&path, &bytes).unwrap();
        }
    }

    #[test]
    fn every_disposition_and_unknown_attempt_remains_in_denominators() {
        let mut report:crate::capture::Report=serde_json::from_value(serde_json::json!({"version":1,"freeze-sha256":"x","lane":"real-inference","arm":"a","split":"held-out","scorer":"x","engine-source":"x","hardware":null,"attempts":[],"dispositions":{},"denominator":0,"unit-attempt-denominator":0,"unknown-unit-attempts":0,"checks":[],"qualification":"inconclusive","completed":false})).unwrap();
        let asset = crate::capture::Asset {
            id: "a0".to_owned(),
            path: "original.wav".to_owned(),
            sha256: "0".repeat(64),
            modality: crate::capture::Modality::Audio,
            split: super::super::Split::HeldOut,
        };
        for (i, disposition) in [
            crate::capture::Disposition::Complete,
            crate::capture::Disposition::Partial,
            crate::capture::Disposition::Refused,
            crate::capture::Disposition::Unavailable,
            crate::capture::Disposition::Failed,
        ]
        .into_iter()
        .enumerate()
        {
            let mut attempt = super::empty_attempt(&asset, i.to_string(), "initial");
            attempt.disposition = disposition;
            if disposition != crate::capture::Disposition::Unavailable {
                attempt.unit_attempts = Some(2);
            }
            report.attempts.push(attempt);
        }
        super::recount(&mut report);
        assert_eq!(report.denominator, 5);
        assert_eq!(report.unit_attempt_denominator, 8);
        assert_eq!(report.unknown_unit_attempts, 1);
        assert!(report.dispositions.values().all(|count| *count == 1));
    }
}
