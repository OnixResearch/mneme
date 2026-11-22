pub(super) fn identity(
    recognizer: &mneme_consolidation::recognition::Recognizer,
) -> crate::capture::RecognizerIdentity {
    crate::capture::RecognizerIdentity {
        executable: recognizer.worker.executable.clone(),
        arguments: recognizer
            .worker
            .args
            .iter()
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect(),
        model: recognizer.model.clone(),
        runtime: recognizer.runtime.clone(),
        adapter: recognizer.adapter.clone(),
        preprocessing: recognizer.preprocessing.clone(),
        configuration: recognizer.configuration.clone(),
    }
}

pub(super) fn configuration(
    directory: &std::path::Path,
    allowed_vocabulary: &[String],
) -> Result<crate::capture::ConfigurationIdentity, String> {
    let mut result = crate::capture::ConfigurationIdentity {
        files: std::collections::BTreeMap::new(),
        speech: None,
        pages: None,
        unavailable: Vec::new(),
    };
    if directory.exists() {
        record_configuration_files(directory, allowed_vocabulary, &mut result.files)?;
    }
    result.speech = speech_identity(directory, &mut result.unavailable);
    result.pages = page_identity(directory, &mut result.unavailable);
    if let Err(reason) = mneme_desktop::model::media::pages::Renderer::load(Some(directory)) {
        result.unavailable.push(format!("PDF renderer: {reason}"));
    }
    Ok(result)
}

fn record_configuration_files(
    directory: &std::path::Path,
    allowed_vocabulary: &[String],
    files: &mut std::collections::BTreeMap<String, String>,
) -> Result<(), String> {
    let mut entries = std::fs::read_dir(directory)
        .map_err(crate::capture::err)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(crate::capture::err)?;
    entries.sort_by_key(std::fs::DirEntry::file_name);
    if entries.len() > 128 {
        return Err(
            "use a dedicated recognizer configuration directory with at most 128 entries"
                .to_owned(),
        );
    }
    for entry in entries {
        let path = entry.path();
        if path.extension().is_none_or(|extension| extension != "json") {
            continue;
        }
        let bytes = crate::capture::corpus::bytes(&path, 64 * 1024)?;
        files.insert(
            format!("config/{}", entry.file_name().to_string_lossy()),
            crate::capture::corpus::digest(&bytes),
        );
        let value: serde_json::Value =
            serde_json::from_slice(&bytes).map_err(crate::capture::err)?;
        record_artifacts(&value, files)?;
        if entry.file_name() == "recognizer.json" {
            let actual = value
                .get("prompt")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("");
            if actual != allowed_vocabulary.join(", ") {
                return Err("recognizer prompt must equal allowed-vocabulary joined with comma-space; evaluation labels are not prompts".to_owned());
            }
        }
    }
    Ok(())
}

fn speech_identity(
    directory: &std::path::Path,
    unavailable: &mut Vec<String>,
) -> Option<crate::capture::RecognizerIdentity> {
    match mneme_desktop::notes::workers::recognizer::Settings::load(Some(directory)) {
        Ok(Some(settings)) => match settings.recognizer() {
            Ok(recognizer) => Some(identity(&recognizer)),
            Err(reason) => {
                unavailable.push(format!("speech: {reason}"));
                None
            }
        },
        Ok(None) => {
            unavailable.push("speech: recognizer.json is absent".to_owned());
            None
        }
        Err(reason) => {
            unavailable.push(format!("speech: {reason}"));
            None
        }
    }
}

fn page_identity(
    directory: &std::path::Path,
    unavailable: &mut Vec<String>,
) -> Option<crate::capture::RecognizerIdentity> {
    match mneme_desktop::notes::workers::handwriting::Settings::load(Some(directory)) {
        Ok(Some(settings)) => match settings.recognizer() {
            Ok(recognizer) => Some(identity(&recognizer)),
            Err(reason) => {
                unavailable.push(format!("pages: {reason}"));
                None
            }
        },
        Ok(None) => {
            unavailable.push("pages: handwriting configuration is absent".to_owned());
            None
        }
        Err(reason) => {
            unavailable.push(format!("pages: {reason}"));
            None
        }
    }
}

/// A configuration file is read under a 64 KiB bound; more pending values than
/// that cannot describe it.
const ARTIFACT_WORKLIST_LIMIT: usize = 64 * 1024;

fn record_artifacts(
    value: &serde_json::Value,
    files: &mut std::collections::BTreeMap<String, String>,
) -> Result<(), String> {
    let mut worklist: Vec<&serde_json::Value> = std::iter::once(value).collect();
    while let Some(value) = worklist.pop() {
        match value {
            serde_json::Value::String(text) => {
                let path = std::path::Path::new(text);
                if path.is_absolute() && path.is_file() {
                    let key = format!("artifact/{text}");
                    if let std::collections::btree_map::Entry::Vacant(e) = files.entry(key) {
                        e.insert(crate::capture::corpus::file_digest(path)?);
                    }
                }
            }
            serde_json::Value::Object(values) => {
                worklist.extend(values.values().rev());
            }
            serde_json::Value::Array(values) => {
                worklist.extend(values.iter().rev());
            }
            _ => {}
        }
        if worklist.len() > ARTIFACT_WORKLIST_LIMIT {
            return Err("recognizer configuration is too deeply nested to scan".to_owned());
        }
    }
    Ok(())
}

pub(super) fn build(source: &std::path::Path) -> Result<crate::capture::BuildIdentity, String> {
    let lock = crate::capture::corpus::bytes(&source.join("Cargo.lock"), 8 * 1024 * 1024)?;
    let lock_text = std::str::from_utf8(&lock).map_err(crate::capture::err)?;
    let core = lock_text
        .split("[[package]]")
        .find(|section| section.lines().any(|line| line == "name = \"mneme-core\""))
        .ok_or("Cargo.lock does not name mneme-core")?;
    let engine_source = core
        .lines()
        .find_map(|line| {
            line.strip_prefix("source = \"")
                .and_then(|line| line.strip_suffix('"'))
        })
        .ok_or("mneme-core must be consumed from one locked Git source")?;
    let revision = engine_source
        .rsplit_once('#')
        .map(|(_, revision)| revision)
        .ok_or("locked engine has no exact commit")?;
    if revision.len() != 40 || !mneme_kernel::text::is_lower_hex(revision.as_bytes()) {
        return Err("locked engine commit is not an exact lowercase SHA-1".to_owned());
    }
    Ok(crate::capture::BuildIdentity {
        executable_sha256: crate::capture::corpus::file_digest(
            &std::env::current_exe().map_err(crate::capture::err)?,
        )?,
        cargo_lock_sha256: crate::capture::corpus::digest(&lock),
        engine_source: engine_source.to_owned(),
        rust_toolchain_sha256: crate::capture::corpus::file_digest(
            &source.join("rust-toolchain.toml"),
        )?,
    })
}

/// Create, never overwrite, a preregistration binding exact corpus/truth,
/// thresholds, executed adapter artifacts and the application's selected engine.
pub fn freeze(
    corpus_path: &std::path::Path,
    truth_path: &std::path::Path,
    profile_path: &std::path::Path,
    source: &std::path::Path,
    destination: &std::path::Path,
) -> Result<crate::capture::Freeze, String> {
    let manifest: crate::capture::Corpus = crate::capture::corpus::json(corpus_path)?;
    crate::capture::corpus::validate(&manifest)?;
    let truth: crate::capture::Truth = crate::capture::corpus::json(truth_path)?;
    crate::capture::corpus::validate_truth(&truth, &manifest)?;
    let profile: crate::capture::Profile = crate::capture::corpus::json(profile_path)?;
    crate::capture::corpus::validate_profile(&profile)?;
    if !manifest
        .assets
        .iter()
        .any(|asset| asset.split == profile.split)
    {
        return Err("selected split has no originals".to_owned());
    }
    let root = corpus_path
        .parent()
        .ok_or("corpus manifest has no parent")?;
    // Verify development and held-out populations at registration, not just
    // whichever files the recognizer happens to finish.
    let assets = manifest
        .assets
        .iter()
        .map(|asset| {
            crate::capture::corpus::verify_original(root, asset)?;
            Ok((asset.id.clone(), asset.sha256.clone()))
        })
        .collect::<Result<std::collections::BTreeMap<_, _>, String>>()?;
    let configurations = vec![
        configuration(&profile.configuration, &profile.allowed_vocabulary)?,
        configuration(
            &profile.reprocess_configuration,
            &profile.allowed_vocabulary,
        )?,
    ];
    let selected_assets = manifest
        .assets
        .iter()
        .filter(|asset| asset.split == profile.split)
        .cloned()
        .collect();
    let frozen = crate::capture::Freeze {
        version: super::VERSION,
        corpus_sha256: crate::capture::corpus::file_digest(corpus_path)?,
        truth_sha256: crate::capture::corpus::file_digest(truth_path)?,
        profile,
        scorer: super::SCORER.to_owned(),
        configurations,
        build: build(source)?,
        asset_sha256: assets,
        selected_assets,
    };
    crate::capture::corpus::create_json(destination, &frozen)?;
    Ok(frozen)
}

pub(super) fn check(
    name: impl Into<String>,
    passed: Option<bool>,
    detail: impl Into<String>,
) -> crate::capture::Check {
    crate::capture::Check {
        name: name.into(),
        passed,
        detail: detail.into(),
    }
}

/// Threshold checks accumulated for one attempt against the frozen limits.
struct Bounds<'a> {
    checks: Vec<crate::capture::Check>,
    thresholds: &'a super::Thresholds,
}

impl Bounds<'_> {
    fn maximum(&mut self, name: &str, value: Option<f64>, limit: f64) {
        self.checks.push(check(
            name,
            value.map(|value| value <= limit),
            format!("observed {value:?}; preregistered maximum {limit}"),
        ));
    }
}

pub(super) fn quality_checks(
    attempt: &super::Attempt,
    modality: super::Modality,
    thresholds: &super::Thresholds,
) -> Vec<crate::capture::Check> {
    let Some(quality) = &attempt.quality else {
        return vec![check("quality-scored", None, "no scored observed output")];
    };
    let mut bounds = Bounds {
        checks: Vec::new(),
        thresholds,
    };
    record_error_rates(&mut bounds, quality, modality);
    record_accuracy(&mut bounds, quality, modality);
    visit_runtime_limits(&attempt.runtime, thresholds, |name, passed, detail| {
        bounds.checks.push(check(name, passed, detail.to_string()));
    });
    if let Some(words) = quality.silence_words {
        bounds.checks.push(check(
            "silence-hallucinations",
            Some(words <= thresholds.max_silence_words),
            format!(
                "{words} observed words; maximum {}",
                thresholds.max_silence_words
            ),
        ));
        // WER on an empty reference is undefined; silence has its own gate.
        bounds
            .checks
            .retain(|check| check.name != "speech-word-error");
    }
    bounds.checks
}

fn record_error_rates(
    bounds: &mut Bounds<'_>,
    quality: &crate::capture::Quality,
    modality: super::Modality,
) {
    let thresholds = bounds.thresholds;
    match modality {
        super::Modality::Audio => bounds.maximum(
            "speech-word-error",
            quality.word_error.rate,
            thresholds.max_audio_wer,
        ),
        super::Modality::Page | super::Modality::Pdf | super::Modality::Ink => {
            bounds.maximum(
                "page-character-error",
                quality.character_error.rate,
                thresholds.max_page_cer,
            );
            bounds.maximum(
                "page-word-error",
                quality.word_error.rate,
                thresholds.max_page_wer,
            );
        }
    }
    if quality.technical_error.reference > 0 {
        bounds.maximum(
            "technical-name-error",
            quality.technical_error.rate,
            thresholds.max_technical_error,
        );
    }
    if quality.number_error.reference > 0 {
        bounds.maximum(
            "number-error",
            quality.number_error.rate,
            thresholds.max_number_error,
        );
    }
    if quality.formula_error.reference > 0 {
        bounds.maximum(
            "formula-character-error",
            quality.formula_error.rate,
            thresholds.max_formula_cer,
        );
    }
}

fn record_accuracy(
    bounds: &mut Bounds<'_>,
    quality: &crate::capture::Quality,
    modality: super::Modality,
) {
    let thresholds = bounds.thresholds;
    if quality.expected_regions > 0 {
        bounds.maximum(
            "source-location-miss-rate",
            quality.source_accuracy.map(|value| 1.0 - value),
            1.0 - thresholds.min_coverage,
        );
        bounds.maximum(
            "coverage-miss-rate",
            quality.coverage.map(|value| 1.0 - value),
            1.0 - thresholds.min_coverage,
        );
        if modality == super::Modality::Audio {
            bounds.maximum(
                "seek-boundary-error-ms",
                quality.max_seek_error_ms,
                thresholds.max_seek_error_ms,
            );
        }
    }
    if quality.reading_order_error.is_some() {
        bounds.maximum(
            "reading-order-error",
            quality.reading_order_error,
            thresholds.max_reading_order_error,
        );
    }
}

/// Apply the same frozen runtime policy when scoring and when admitting a decision.
fn visit_runtime_limits(
    runtime: &super::Runtime,
    thresholds: &super::Thresholds,
    mut check_limit: impl FnMut(&'static str, Option<bool>, std::fmt::Arguments<'_>),
) {
    let limits = [
        (
            "real-time-factor",
            runtime.real_time_factor,
            thresholds.max_real_time_factor,
        ),
        (
            "stable-text-ms",
            runtime.stable_text_ms,
            thresholds.max_stable_text_ms,
        ),
        (
            "human-correction-ms",
            runtime.human_correction_ms,
            thresholds.max_human_correction_ms,
        ),
    ];
    for (name, observed, limit) in limits {
        if let Some(limit) = limit {
            check_limit(
                name,
                observed.map(|actual| actual <= limit),
                format_args!("observed {observed:?}; preregistered maximum {limit}"),
            );
        }
    }
    if let Some(limit) = thresholds.max_peak_worker_bytes {
        check_limit(
            "peak-worker-bytes",
            runtime.peak_worker_bytes.map(|actual| actual <= limit),
            format_args!("observed {:?}; maximum {limit}", runtime.peak_worker_bytes),
        );
    }
}

/// One attributed operator decision over completed run reports.
pub struct Decision<'a> {
    pub reports: &'a [std::path::PathBuf],
    pub lifecycle_report: &'a std::path::Path,
    pub decision: &'a str,
    pub reason: &'a str,
    pub actor: &'a str,
    pub destination: &'a std::path::Path,
}

/// Retain an attributed operator decision; this never changes a product default.
/// Positive decisions require real, complete held-out audio and page evidence
/// plus a separately completed deterministic lifecycle report.
pub fn decide(answer: Decision<'_>) -> Result<serde_json::Value, String> {
    if !["continue", "change-default", "defer"].contains(&answer.decision)
        || answer.reason.trim().is_empty()
        || answer.actor.trim().is_empty()
    {
        return Err(
            "decision is continue/change-default/defer and needs an actor and explicit reason"
                .to_owned(),
        );
    }
    let lifecycle: serde_json::Value =
        crate::capture::corpus::report_json(answer.lifecycle_report)?;
    let has_lifecycle_passed = lifecycle_passed(&lifecycle);
    let build = lifecycle_build(&lifecycle)?;
    let (observations, is_qualified) = decision_observations(answer.reports, &build)?;
    if answer.decision != "defer" && (!is_qualified || !has_lifecycle_passed) {
        return Err("positive/default decision needs an eligible real held-out arm and every lifecycle check passed; retain negative or missing evidence with defer".to_owned());
    }
    let value = serde_json::json!({"version":super::VERSION,"decision":answer.decision,"actor":answer.actor,"reason":answer.reason,
        "reports":observations,"lifecycle-sha256":crate::capture::corpus::file_digest(answer.lifecycle_report)?,"lifecycle-passed":has_lifecycle_passed,
        "scope":"named corpus, split and arms only; no universal handwriting default; no product setting changed"});
    crate::capture::corpus::create_json(answer.destination, &value)?;
    Ok(value)
}

fn lifecycle_passed(lifecycle: &serde_json::Value) -> bool {
    lifecycle.get("version").and_then(serde_json::Value::as_u64) == Some(u64::from(super::VERSION))
        && lifecycle.get("lane").and_then(serde_json::Value::as_str)
            == Some("deterministic-lifecycle")
        && lifecycle
            .get("complete")
            .and_then(serde_json::Value::as_bool)
            == Some(true)
        && lifecycle
            .get("checks")
            .and_then(serde_json::Value::as_array)
            .is_some_and(|checks| {
                !checks.is_empty()
                    && checks.iter().all(|check| {
                        check.get("passed").and_then(serde_json::Value::as_bool) == Some(true)
                    })
            })
}

fn lifecycle_build(lifecycle: &serde_json::Value) -> Result<crate::capture::BuildIdentity, String> {
    serde_json::from_value(
        lifecycle
            .get("build")
            .cloned()
            .ok_or("lifecycle build identity is absent")?,
    )
    .map_err(crate::capture::err)
}

fn decision_observations(
    reports: &[std::path::PathBuf],
    build: &crate::capture::BuildIdentity,
) -> Result<(Vec<serde_json::Value>, bool), String> {
    let mut observations = Vec::with_capacity(reports.len());
    let mut is_qualified = false;
    for path in reports {
        let report: crate::capture::Report = crate::capture::corpus::report_json(path)?;
        let frozen_path = path
            .parent()
            .ok_or("report has no parent")?
            .join("freeze.json");
        let frozen: crate::capture::Freeze = crate::capture::corpus::json(&frozen_path)?;
        if crate::capture::corpus::file_digest(&frozen_path)? != report.freeze_sha256 {
            return Err("report freeze binding differs".to_owned());
        }
        let is_eligible = is_eligible(&report, &frozen, build);
        is_qualified |= is_eligible;
        observations.push(serde_json::json!({"report-sha256":crate::capture::corpus::file_digest(path)?,"freeze-sha256":report.freeze_sha256,"arm":report.arm,"eligible":is_eligible,"qualification":report.qualification}));
    }
    Ok((observations, is_qualified))
}

fn is_eligible(
    report: &crate::capture::Report,
    frozen: &crate::capture::Freeze,
    build: &crate::capture::BuildIdentity,
) -> bool {
    report.version == super::VERSION
        && frozen.version == super::VERSION
        && report.lane == crate::capture::Lane::RealInference
        && frozen.profile.lane == report.lane
        && report.split == super::Split::HeldOut
        && frozen.profile.split == report.split
        && report.arm == frozen.profile.arm
        && report.scorer == super::SCORER
        && frozen.scorer == report.scorer
        && report.completed
        && report.qualification == "thresholds-met"
        && report.engine_source == frozen.build.engine_source
        && &frozen.build == build
        && !report.checks.is_empty()
        && report.checks.iter().all(|check| check.passed == Some(true))
        && has_initial_modalities(&frozen.selected_assets)
        && report_population(report, frozen)
        && report.attempts.iter().all(|attempt| {
            attempt
                .checks
                .iter()
                .all(|check| check.passed == Some(true))
                && satisfies_runtime_limits(&attempt.runtime, &frozen.profile.thresholds)
        })
}

fn has_initial_modalities(assets: &[super::Asset]) -> bool {
    let mut has_audio = false;
    let mut has_page = false;
    for asset in assets {
        if asset.split != super::Split::HeldOut {
            return false;
        }
        match asset.modality {
            super::Modality::Audio => has_audio = true,
            super::Modality::Page | super::Modality::Pdf => has_page = true,
            super::Modality::Ink => {}
        }
    }
    has_audio && has_page
}

fn satisfies_runtime_limits(runtime: &super::Runtime, thresholds: &super::Thresholds) -> bool {
    let mut is_within_limits = true;
    visit_runtime_limits(runtime, thresholds, |_, passed, _| {
        is_within_limits &= passed == Some(true);
    });
    is_within_limits
}

fn report_population(report: &crate::capture::Report, frozen: &crate::capture::Freeze) -> bool {
    if frozen.selected_assets.is_empty() || frozen.profile.repetitions == 0 {
        return false;
    }
    let expected = frozen.selected_assets.len() as u64 * u64::from(frozen.profile.repetitions) * 2;
    if report.denominator != expected || report.attempts.len() as u64 != expected {
        return false;
    }
    let mut ids = std::collections::BTreeSet::new();
    for asset in &frozen.selected_assets {
        for repetition in 0..frozen.profile.repetitions {
            for phase in ["initial", "reprocess"] {
                let id = format!("{}:{repetition}:{phase}", asset.id);
                let Some(attempt) = report.attempts.iter().find(|attempt| attempt.id == id) else {
                    return false;
                };
                if !ids.insert(id)
                    || attempt.asset != asset.id
                    || attempt.phase != phase
                    || !attempt.settled
                    || attempt.original_sha256 != asset.sha256
                    || attempt.disposition != super::Disposition::Complete
                    || attempt.output_sha256.as_deref()
                        != Some(
                            crate::capture::corpus::digest(attempt.transcript.as_bytes()).as_str(),
                        )
                    || attempt.unit_attempts.is_none()
                    || attempt.recognizer.is_none()
                    || attempt.job.is_none()
                    || attempt.quality.is_none()
                {
                    return false;
                }
            }
        }
    }
    let mut counts = std::collections::BTreeMap::from([
        (super::Disposition::Complete, expected),
        (super::Disposition::Partial, 0),
        (super::Disposition::Refused, 0),
        (super::Disposition::Unavailable, 0),
        (super::Disposition::Failed, 0),
    ]);
    counts.retain(|_, count| *count > 0);
    let mut actual = report.dispositions.clone();
    actual.retain(|_, count| *count > 0);
    actual == counts
        && report.unknown_unit_attempts == 0
        && report.unit_attempt_denominator
            == report
                .attempts
                .iter()
                .filter_map(|attempt| attempt.unit_attempts)
                .sum::<u64>()
}

#[cfg(test)]
mod tests {
    fn seeded_frozen(directory: &std::path::Path) -> crate::capture::Freeze {
        let build = serde_json::json!({"executable-sha256":"binary","cargo-lock-sha256":"lock","engine-source":"engine","rust-toolchain-sha256":"rust"});
        let asset = serde_json::json!({"id":"a1","path":"a.wav","sha256":"0".repeat(64),"modality":"audio","split":"held-out"});
        let thresholds = serde_json::json!({"max-audio-wer":0.2,"max-page-cer":0.1,"max-page-wer":0.2,"max-technical-error":0.1,"max-number-error":0.1,
            "max-silence-words":0,"min-coverage":0.9,"min-region-iou":0.5,"max-seek-error-ms":200.0,"max-reading-order-error":0.1,"max-formula-cer":0.1,
            "min-product-success":1.0,"max-real-time-factor":null,"max-stable-text-ms":null,"max-peak-worker-bytes":null,"max-human-correction-ms":null});
        let profile = serde_json::json!({"version":1,"arm":"real-arm","lane":"real-inference","split":"held-out","repetitions":1,
            "configuration":directory,"reprocess-configuration":directory,"allowed-vocabulary":[],"hardware-note":"test","thresholds":thresholds});
        serde_json::from_value(serde_json::json!({"version":1,"corpus-sha256":"corpus","truth-sha256":"truth","profile":profile,
            "scorer":super::super::SCORER,"configurations":[],"build":build,"asset-sha256":{"a1":"0".repeat(64)},"selected-assets":[asset]})).unwrap()
    }

    fn seeded_report() -> crate::capture::Report {
        let phases = ["initial", "reprocess"];
        let mut attempts = Vec::with_capacity(phases.len());
        for phase in phases {
            attempts.push(super::super::Attempt {
                id: format!("a1:0:{phase}"),
                asset: "a1".to_owned(),
                phase: phase.to_owned(),
                settled: true,
                disposition: super::super::Disposition::Complete,
                detail: "observed".to_owned(),
                capture: Some("pin".to_owned()),
                job: Some(phase.to_owned()),
                recognizer: Some(crate::capture::RecognizerIdentity {
                    executable: "/worker".into(),
                    arguments: vec![],
                    model: "model".to_owned(),
                    runtime: "runtime".to_owned(),
                    adapter: "adapter".to_owned(),
                    preprocessing: "original".to_owned(),
                    configuration: "config".to_owned(),
                }),
                original_sha256: "0".repeat(64),
                admitted_sha256: Some("0".repeat(64)),
                output_sha256: Some(crate::capture::corpus::digest(b"observed")),
                transcript: "observed".to_owned(),
                segments: vec![],
                coverage_units: Some((1, 1)),
                invocations: Some(1),
                unit_attempts: Some(1),
                progress: Some("published".to_owned()),
                provider_telemetry: serde_json::Value::Null,
                runtime: super::super::Runtime::default(),
                quality: Some(super::super::Quality::default()),
                checks: vec![],
            });
        }
        crate::capture::Report {
            version: 1,
            freeze_sha256: "freeze".to_owned(),
            lane: crate::capture::Lane::RealInference,
            arm: "real-arm".to_owned(),
            split: super::super::Split::HeldOut,
            scorer: super::super::SCORER.to_owned(),
            engine_source: "engine".to_owned(),
            hardware: serde_json::Value::Null,
            attempts,
            dispositions: std::collections::BTreeMap::from([(
                super::super::Disposition::Complete,
                2,
            )]),
            denominator: 2,
            unit_attempt_denominator: 2,
            unknown_unit_attempts: 0,
            checks: vec![],
            qualification: "thresholds-met".to_owned(),
            completed: true,
        }
    }

    #[test]
    fn a_positive_label_cannot_hide_missing_attempts_or_changed_output() {
        let directory = tempfile::tempdir().unwrap();
        let frozen = seeded_frozen(directory.path());
        let mut report = seeded_report();
        assert!(super::report_population(&report, &frozen));
        let removed = report.attempts.pop().unwrap();
        assert!(!super::report_population(&report, &frozen));
        report.attempts.push(removed);
        report.attempts[0].transcript =
            "a human correction substituted for model output".to_owned();
        assert!(!super::report_population(&report, &frozen));
    }

    fn reviewed_oracle() -> (crate::capture::Report, crate::capture::Freeze) {
        let directory = tempfile::tempdir().unwrap();
        let mut frozen = seeded_frozen(directory.path());
        let page = crate::capture::Asset {
            id: "p1".to_owned(),
            path: "p1.jpg".to_owned(),
            sha256: "1".repeat(64),
            modality: super::super::Modality::Page,
            split: super::super::Split::HeldOut,
        };
        let mut report = seeded_report();
        report.attempts.reserve_exact(2);
        for index in 0..2 {
            let mut attempt = report.attempts[index].clone();
            attempt.id = format!("{}:0:{}", page.id, attempt.phase);
            attempt.asset.clone_from(&page.id);
            attempt.original_sha256.clone_from(&page.sha256);
            attempt.admitted_sha256 = Some(page.sha256.clone());
            report.attempts.push(attempt);
        }
        frozen
            .asset_sha256
            .insert(page.id.clone(), page.sha256.clone());
        frozen.selected_assets.push(page);
        report.denominator = 4;
        report.unit_attempt_denominator = 4;
        report
            .dispositions
            .insert(super::super::Disposition::Complete, 4);
        report
            .checks
            .push(super::check("observed", Some(true), "unit fixture"));
        (report, frozen)
    }

    #[test]
    fn decision_requires_both_initial_modalities() {
        let (mut report, mut frozen) = reviewed_oracle();
        assert!(super::is_eligible(&report, &frozen, &frozen.build));
        assert_eq!(frozen.selected_assets.pop().unwrap().id, "p1");
        assert!(frozen.asset_sha256.remove("p1").is_some());
        report.attempts.truncate(2);
        report.denominator = 2;
        report.unit_attempt_denominator = 2;
        report
            .dispositions
            .insert(super::super::Disposition::Complete, 2);
        assert!(super::report_population(&report, &frozen));
        assert!(!super::is_eligible(&report, &frozen, &frozen.build));
    }

    #[test]
    fn decision_rechecks_required_runtime_measurements() {
        let (mut report, mut frozen) = reviewed_oracle();
        let budget_ms = 120.0;
        frozen.profile.thresholds.max_stable_text_ms = Some(budget_ms);
        for attempt in &mut report.attempts {
            attempt.runtime.stable_text_ms = Some(budget_ms);
        }
        assert!(super::is_eligible(&report, &frozen, &frozen.build));
        for measurement in [None, Some(budget_ms + 1.0)] {
            report.attempts[0].runtime.stable_text_ms = measurement;
            assert!(!super::is_eligible(&report, &frozen, &frozen.build));
        }
    }

    #[test]
    fn decision_refuses_missing_or_over_budget_worker_memory() {
        let (mut report, mut frozen) = reviewed_oracle();
        let max_bytes = 8_192;
        frozen.profile.thresholds.max_peak_worker_bytes = Some(max_bytes);
        for attempt in &mut report.attempts {
            attempt.runtime.peak_worker_bytes = Some(max_bytes);
        }
        assert!(super::is_eligible(&report, &frozen, &frozen.build));
        for measurement in [None, Some(max_bytes + 1)] {
            report.attempts[0].runtime.peak_worker_bytes = measurement;
            assert!(!super::is_eligible(&report, &frozen, &frozen.build));
        }
    }

    #[test]
    fn decision_refuses_a_different_build_or_engine() {
        let (report, frozen) = reviewed_oracle();
        assert!(super::is_eligible(&report, &frozen, &frozen.build));
        let mut lifecycle_build = frozen.build.clone();
        lifecycle_build.executable_sha256 = "different executable".to_owned();
        assert!(!super::is_eligible(&report, &frozen, &lifecycle_build));
        lifecycle_build
            .executable_sha256
            .clone_from(&frozen.build.executable_sha256);
        lifecycle_build.engine_source = "different engine".to_owned();
        assert!(!super::is_eligible(&report, &frozen, &lifecycle_build));
    }
}
