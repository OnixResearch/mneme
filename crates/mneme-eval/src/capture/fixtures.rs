//! Independent scorer vectors and actual vault workflows. No model claim.

/// The acceptance suite these cases belong to.
const SUITE: &str = "evaluation/capture";

// Decoded once per fixture case and matched immediately; boxing the scored
// variant would only add an indirection.
#[allow(clippy::large_enum_variant)]
#[derive(serde::Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "kebab-case",
    rename_all_fields = "kebab-case",
    deny_unknown_fields
)]
enum Vector {
    Score {
        truth: crate::capture::TruthCase,
        transcript: String,
        observed: Vec<crate::capture::ObservedSegment>,
        min_iou: f64,
        expected: Expected,
    },
    Product {
        modality: crate::capture::Modality,
    },
    InkEdits,
    Jobs,
    Transfer {
        seconds: u32,
    },
}

impl Vector {
    /// The expectation a case of this kind must declare.
    const fn expectation(&self) -> &'static str {
        match self {
            Vector::Score { .. } => "independent-scorer-vector",
            Vector::Product { .. } => "production-protocol-control",
            Vector::InkEdits => "production-edit-history",
            Vector::Jobs => "production-jobs",
            Vector::Transfer { .. } => "production-large-exchange",
        }
    }
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
struct Expected {
    word_errors: u64,
    character_errors: u64,
    technical_errors: u64,
    number_errors: u64,
    missed_regions: u64,
    source_accuracy: Option<f64>,
    coverage: Option<f64>,
    reading_order_error: Option<f64>,
    formula_errors: u64,
    silence_words: Option<u64>,
    seek_error_ms: Option<f64>,
}

fn passed(checks: Vec<crate::capture::Check>) -> Result<(), String> {
    let failures: Vec<_> = checks
        .iter()
        .filter(|check| check.passed != Some(true))
        .collect();
    if checks.is_empty() || !failures.is_empty() {
        return Err(format!("capture production checks: {failures:?}"));
    }
    Ok(())
}

fn run_case(case: &crate::cases::Case) -> Result<(), String> {
    let vector: Vector = crate::suites::ui::decode(case)?;
    crate::suites::declared_expectation(case, vector.expectation())?;
    match vector {
        Vector::Score {
            truth,
            transcript,
            observed,
            min_iou,
            expected,
        } => {
            let actual = crate::capture::scoring::score(&truth, &transcript, &observed, min_iou)?;
            let is_same = actual.word_error.errors == expected.word_errors
                && actual.character_error.errors == expected.character_errors
                && actual.technical_error.errors == expected.technical_errors
                && actual.number_error.errors == expected.number_errors
                && actual.missed_regions == expected.missed_regions
                && actual.source_accuracy == expected.source_accuracy
                && actual.coverage == expected.coverage
                && actual.reading_order_error == expected.reading_order_error
                && actual.formula_error.errors == expected.formula_errors
                && actual.silence_words == expected.silence_words
                && actual.max_seek_error_ms == expected.seek_error_ms;
            if is_same {
                Ok(())
            } else {
                Err(format!("independent scoring vector differs: {actual:?}"))
            }
        }
        Vector::Product { modality } => product_case(modality),
        Vector::InkEdits => ink_edits(),
        Vector::Jobs => {
            let directory = tempfile::tempdir().map_err(crate::capture::err)?;
            let mut checks = super::lifecycle::fault_cases(directory.path())?;
            checks.extend(super::lifecycle::suppression_cases(directory.path())?);
            checks.extend(super::lifecycle::restart_case(directory.path())?);
            passed(checks)
        }
        Vector::Transfer { seconds } => run_case_transfer(seconds),
    }
}

fn run_case_transfer(seconds: u32) -> Result<(), String> {
    if !(90..=120).contains(&seconds) {
        return Err("large exchange control must be 90..120 seconds, exceeding both old source and bundle bounds".to_owned());
    }
    let directory = tempfile::tempdir().map_err(crate::capture::err)?;
    let fixture = transfer_fixture(directory.path(), seconds)?;
    let outcome = crate::suites::mediaexchange::execute(directory.path(), &[fixture])
        .map_err(crate::capture::err)?;
    require_transfer_passed(&outcome)
}

/// Write the large-original fixture for the requested exchange bound.
fn transfer_fixture(
    root: &std::path::Path,
    seconds: u32,
) -> Result<crate::cases::ResolvedFixture, String> {
    let path = root.join("transfer.json");
    let cases:Vec<_>=["a-recording-larger-than-a-bundle-arrives-and-its-passages-play",
        "an-interrupted-transfer-resumes-and-a-corrupt-chunk-is-reported",
        "forgetting-during-a-transfer-keeps-the-recording-and-its-text-away",
        "a-newer-bundle-arrives-before-an-older-partial-bundle"].into_iter().map(|id|serde_json::json!({"id":id,"expect":id,"value":{"title":"Capture large original","seconds":seconds}})).collect();
    crate::capture::corpus::create_json(
        &path,
        &serde_json::json!({"format":"mneme.fixture-file","version":1,"suite":"ui/media-exchange","cases":cases}),
    )?;
    Ok(transfer_entry(path))
}

/// The manifest entry the transfer fixture is registered under.
fn transfer_entry(path: std::path::PathBuf) -> crate::cases::ResolvedFixture {
    crate::cases::ResolvedFixture {
        path,
        entry: crate::cases::FixtureEntry {
            id: "large-capture-transfer".to_owned(),
            suite: "ui/media-exchange".to_owned(),
            path: "transfer.json".to_owned(),
            description: "production signed-folder lifecycle on originals larger than 2 MiB"
                .to_owned(),
        },
    }
}

/// Refuse a transfer lifecycle that lost or failed one of its four cases.
fn require_transfer_passed(outcome: &crate::summary::SuiteOutcome) -> Result<(), String> {
    let is_failed = outcome
        .cases
        .iter()
        .any(|case| case.status != crate::summary::Status::Passed);
    if outcome.cases.len() != 4 || is_failed {
        return Err(format!(
            "large transfer lifecycle failed: {:?}",
            outcome.cases
        ));
    }
    Ok(())
}

/// Registered deterministic acceptance; real model results remain opt-in.
/// A case declares the kind of check it runs; several cases share a kind.
pub fn acceptance(
    _root: &std::path::Path,
    fixtures: &[crate::cases::ResolvedFixture],
) -> Result<crate::summary::SuiteOutcome, crate::HarnessError> {
    let mut outcomes = Vec::new();
    for fixture in fixtures {
        let cases = crate::suites::load_cases(&fixture.path, SUITE)?;
        outcomes.reserve(cases.len());
        for case in cases {
            let result = run_case(&case);
            outcomes.push(crate::suites::finish(&case, result));
        }
    }
    Ok(crate::summary::SuiteOutcome::from_cases(
        SUITE,
        "capture-evaluation",
        outcomes,
    ))
}

fn product_case(modality: crate::capture::Modality) -> Result<(), String> {
    ensure_product_modality(modality)?;
    let directory = tempfile::tempdir().map_err(crate::capture::err)?;
    let vault = ensure_product_vault(directory.path())?;
    let (document, capture, bytes) = import_product_control(directory.path(), &vault, modality)?;
    if read_original(&vault, modality, capture)? != bytes
        || !crate::capture::product::observe(&vault, capture)?
            .text
            .is_empty()
    {
        return Err("intake lost original or recognized implicitly".to_owned());
    }
    let job = super::lifecycle::control_job(
        &vault,
        capture,
        super::lifecycle::ControlRun {
            modality,
            mode: "control",
            gate: None,
            arm: "initial",
        },
    )?;
    vault
        .run_job(&job, &mneme_recall::inference::InvocationControl::new())
        .map_err(crate::capture::err)?;
    let truth = control_truth_case(modality);
    let session = directory.path().join("session.json");
    let mut checks =
        crate::capture::product::held_search_checks(&vault, document, capture, "signal", &session)?;
    checks.extend(crate::capture::product::correct(
        &vault,
        crate::capture::product::Correction {
            document,
            capture,
            truth: &truth,
            min_iou: 0.5,
            session_path: &session,
        },
    )?);
    checks.extend(product_reprocess_checks(&vault, capture, modality)?);
    checks.extend(product_revision_checks(
        &vault, document, capture, &truth, &session,
    )?);
    checks.push(crate::capture::protocol::check(
        "original-unchanged",
        Some(read_original(&vault, modality, capture)? == bytes),
        "same retained original after reprocess and correction",
    ));
    passed(checks)
}

fn ensure_product_modality(modality: crate::capture::Modality) -> Result<(), String> {
    if matches!(
        modality,
        crate::capture::Modality::Audio | crate::capture::Modality::Page
    ) {
        return Ok(());
    }
    Err("product control must be audio or page".to_owned())
}

fn ensure_product_vault(
    directory: &std::path::Path,
) -> Result<mneme_desktop::notes::Vault, String> {
    mneme_desktop::notes::Vault::ensure(
        directory.join("workspace"),
        crate::capture::product::ACTOR,
        crate::capture::product::scope()?,
    )
    .map_err(crate::capture::err)
}

fn import_product_control(
    directory: &std::path::Path,
    vault: &mneme_desktop::notes::Vault,
    modality: crate::capture::Modality,
) -> Result<(mneme_core::RecordId, mneme_core::SourcePin, Vec<u8>), String> {
    if modality == crate::capture::Modality::Audio {
        let bytes = super::generate::wav(2, "fragmented-tones")?;
        let imported = vault
            .import_audio(
                &bytes,
                "Capture control",
                &mneme_desktop::model::media::intake::AudioOrigin::File {
                    name: "control.wav".to_owned(),
                },
            )
            .map_err(crate::capture::err)?;
        return Ok((imported.document, imported.capture, bytes));
    }
    let controls = directory.join("controls");
    let manifest = super::write_controls(&controls)?;
    let asset = manifest
        .assets
        .iter()
        .find(|asset| asset.modality == crate::capture::Modality::Page)
        .ok_or("page control absent")?;
    let bytes = crate::capture::corpus::original(&controls, asset)?;
    let imported = vault
        .import_pages(&bytes, "Page control", "control.png", None)
        .map_err(crate::capture::err)?;
    Ok((imported.document, imported.capture, bytes))
}

fn read_original(
    vault: &mneme_desktop::notes::Vault,
    modality: crate::capture::Modality,
    capture: mneme_core::SourcePin,
) -> Result<Vec<u8>, String> {
    let retained = if modality == crate::capture::Modality::Audio {
        vault.audio_bytes(capture)
    } else {
        vault.page_original(capture)
    };
    retained.map_err(crate::capture::err)
}

fn control_truth_case(modality: crate::capture::Modality) -> crate::capture::TruthCase {
    let count = if modality == crate::capture::Modality::Audio {
        2
    } else {
        1
    };
    let segments = (0..count)
        .map(|order| crate::capture::ExpectedSegment {
            id: format!("segment-{order}"),
            text: "control signal".to_owned(),
            order: Some(order),
            formula: false,
            location: if modality == crate::capture::Modality::Audio {
                crate::capture::Location::Audio {
                    start_ms: f64::from(order) * 1000.0,
                    end_ms: f64::from(order + 1) * 1000.0,
                    channel: 0,
                }
            } else {
                crate::capture::Location::Region {
                    page: 0,
                    x: 0.1,
                    y: 0.1,
                    width: 0.5,
                    height: 0.1,
                }
            },
        })
        .collect();
    crate::capture::TruthCase {
        asset: "control".to_owned(),
        transcript: "control signal".to_owned(),
        labels: vec!["deterministic-protocol-not-inference".to_owned()],
        technical: vec![],
        numbers: vec![],
        segments,
        queries: vec!["signal".to_owned()],
        corrections: vec![super::CorrectionTask {
            target: "segment-0".to_owned(),
            replacement: "reviewed signal".to_owned(),
            query: "reviewed".to_owned(),
        }],
    }
}

fn product_reprocess_checks(
    vault: &mneme_desktop::notes::Vault,
    capture: mneme_core::SourcePin,
    modality: crate::capture::Modality,
) -> Result<Vec<crate::capture::Check>, String> {
    let next = super::lifecycle::control_job(
        vault,
        capture,
        super::lifecycle::ControlRun {
            modality,
            mode: "control",
            gate: None,
            arm: "reprocess",
        },
    )?;
    let result = vault
        .run_job(&next, &mneme_recall::inference::InvocationControl::new())
        .map_err(crate::capture::err)?;
    let machine = crate::capture::product::observe_job(vault, capture, &result)?;
    Ok(vec![crate::capture::protocol::check(
        "raw-reprocess-not-human-output",
        Some(
            !machine.segments.is_empty()
                && machine
                    .segments
                    .iter()
                    .all(|segment| !segment.corrected && segment.text == "control signal"),
        ),
        "raw job scoring never substitutes selected human corrections",
    )])
}

fn product_revision_checks(
    vault: &mneme_desktop::notes::Vault,
    document: mneme_core::RecordId,
    capture: mneme_core::SourcePin,
    truth: &crate::capture::TruthCase,
    session: &std::path::Path,
) -> Result<Vec<crate::capture::Check>, String> {
    let restarted = mneme_desktop::notes::Vault::open(
        vault.root(),
        crate::capture::product::ACTOR,
        crate::capture::product::scope()?,
    );
    let mut checks = crate::capture::product::held_search_checks(
        &restarted, document, capture, "reviewed", session,
    )?;
    checks.extend(crate::capture::product::correction_checks(
        &restarted, capture, truth, 0.5,
    )?);
    Ok(checks)
}

fn ink_edits() -> Result<(), String> {
    let directory = tempfile::tempdir().map_err(crate::capture::err)?;
    let controls = directory.path().join("controls");
    let corpus = super::write_controls(&controls)?;
    let asset = corpus
        .assets
        .iter()
        .find(|asset| asset.modality == crate::capture::Modality::Ink)
        .ok_or("ink control absent")?;
    let drawing = mneme_desktop::model::media::ink::decode(&crate::capture::corpus::original(
        &controls, asset,
    )?)?;
    let vault = mneme_desktop::notes::Vault::ensure(
        directory.path().join("workspace"),
        crate::capture::product::ACTOR,
        crate::capture::product::scope()?,
    )
    .map_err(crate::capture::err)?;
    let imported = vault
        .import_ink(&drawing, "Editable control")
        .map_err(crate::capture::err)?;
    let original = vault
        .ink_original(imported.capture)
        .map_err(crate::capture::err)?;
    let page = &drawing.pages[0];
    let (first, moved, erased, restored) = move_erase_and_restore(&vault, &imported, page)?;
    let moved_document = vault
        .ink_document(moved.capture)
        .map_err(crate::capture::err)?;
    let restored_document = vault
        .ink_document(restored.capture)
        .map_err(crate::capture::err)?;
    let old = vault
        .ink_document(imported.capture)
        .map_err(crate::capture::err)?;
    if !moved.note_updated
        || !erased.note_updated
        || !restored.note_updated
        || old != drawing
        || moved_document != restored_document
        || vault
            .ink_original(imported.capture)
            .map_err(crate::capture::err)?
            != original
        || vault
            .ink_document(erased.capture)
            .map_err(crate::capture::err)?
            .pages[0]
            .layers[0]
            .strokes
            .iter()
            .any(|stroke| stroke.id == first)
    {
        return Err(
            "ink edit/history failed to retain old exact JSON, stable IDs, erasure or undo"
                .to_owned(),
        );
    }
    crate::capture::product::forget(&vault, imported.capture)?;
    if vault.ink_original(imported.capture).is_ok() || vault.ink_original(restored.capture).is_ok()
    {
        return Err("forgotten old or edited ink remains readable".to_owned());
    }
    Ok(())
}

/// Move the first stroke, erase it, then undo the erase. Returns its id and
/// each save.
fn move_erase_and_restore(
    vault: &mneme_desktop::notes::Vault,
    imported: &mneme_desktop::model::media::ink::Note,
    page: &mneme_notes::ink::Page,
) -> Result<
    (
        String,
        mneme_desktop::model::media::ink::Saved,
        mneme_desktop::model::media::ink::Saved,
        mneme_desktop::model::media::ink::Saved,
    ),
    String,
> {
    let layer = &page.layers[0];
    let first = layer
        .strokes
        .first()
        .ok_or("ink control has no strokes")?
        .id
        .clone();
    let mut session =
        mneme_desktop::model::media::ink::Session::open(vault, imported.document, imported.capture)
            .map_err(crate::capture::err)?;
    let moved = session
        .apply(
            vault,
            mneme_notes::ink::Change::Move {
                page: page.id.clone(),
                layer: layer.id.clone(),
                ids: vec![first.clone()],
                dx: 1.0,
                dy: 1.0,
            },
        )
        .map_err(crate::capture::err)?;
    let erased = session
        .apply(
            vault,
            mneme_notes::ink::Change::Remove {
                page: page.id.clone(),
                layer: layer.id.clone(),
                ids: vec![first.clone()],
            },
        )
        .map_err(crate::capture::err)?;
    let restored = session
        .undo(vault)
        .map_err(crate::capture::err)?
        .ok_or("ink erase had no undo")?;
    Ok((first, moved, erased, restored))
}
