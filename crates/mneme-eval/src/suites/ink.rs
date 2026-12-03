//! Synthetic contract cases over real storage, search, corrections, retention
//! and signed exchange. These cases never dispatch or claim model inference.

fn err(error: impl std::fmt::Display) -> String {
    error.to_string()
}

pub fn execute(
    _root: &std::path::Path,
    fixtures: &[crate::cases::ResolvedFixture],
) -> Result<crate::summary::SuiteOutcome, crate::HarnessError> {
    super::ui::load_and_run(fixtures, "ui/native-ink", "native-ink", run_case)
}

fn run_case(case: &crate::cases::Case) -> Result<(), String> {
    match case.id.as_str() {
        "finalized-ink-reopens-after-move-erase-undo-redo" => editing(),
        "interrupted-note-publication-keeps-finalized-ink" => recovery(),
        "selected-raster-maps-only-painted-retained-strokes" => mapping(),
        "corrections-survive-reprocessing-and-ink-history" => corrections(case),
        "scope-and-forgetting-reach-ink-rasters-and-text" => forgetting(),
        "signed-exchange-keeps-editable-ink-and-raster-map" => exchange(),
        other => Err(format!("unknown native ink acceptance case {other}")),
    }
}

fn drawing() -> mneme_notes::ink::Document {
    let mut drawing = mneme_notes::ink::Document::new(
        "synthetic-ink".to_owned(),
        mneme_notes::ink::Capabilities {
            has_stylus: false,
            has_pressure: false,
            has_tilt: false,
        },
    );
    for (id, x, y) in [("stroke-a", 10.0, 10.0), ("stroke-b", 400.0, 400.0)] {
        drawing.pages[0].layers[0]
            .strokes
            .push(mneme_notes::ink::Stroke {
                id: id.to_owned(),
                pen: mneme_notes::ink::Pen::Pen,
                input: mneme_notes::ink::Input::Finger,
                color: [20, 30, 40, 255],
                width: 2.0,
                offset: mneme_notes::ink::Point { x: 0.0, y: 0.0 },
                samples: vec![
                    mneme_notes::ink::Sample {
                        point: mneme_notes::ink::Point { x, y },
                        time_ms: 1,
                        pressure: None,
                        tilt_x: None,
                        tilt_y: None,
                    },
                    mneme_notes::ink::Sample {
                        point: mneme_notes::ink::Point {
                            x: x + 100.0,
                            y: y + 100.0,
                        },
                        time_ms: 2,
                        pressure: None,
                        tilt_x: None,
                        tilt_y: None,
                    },
                ],
            });
    }
    drawing
}

fn selection() -> mneme_desktop::model::media::ink::raster::Selection {
    mneme_desktop::model::media::ink::raster::Selection {
        page: 0,
        layer: "layer-1".to_owned(),
        region: mneme_desktop::model::media::ink::raster::Rect {
            x: 0.0,
            y: 0.0,
            width: 200.0,
            height: 200.0,
        },
    }
}

fn move_a(dx: f64) -> mneme_notes::ink::Change {
    mneme_notes::ink::Change::Move {
        page: "page-1".to_owned(),
        layer: "layer-1".to_owned(),
        ids: vec!["stroke-a".to_owned()],
        dx,
        dy: 0.0,
    }
}

fn editing() -> Result<(), String> {
    let (_temp, _root, vault) = super::ui::fresh_vault()?;
    let original = drawing();
    let note = vault.import_ink(&original, "Editable ink").map_err(err)?;
    let exact = vault.ink_original(note.capture).map_err(err)?;
    let mut session =
        mneme_desktop::model::media::ink::Session::open(&vault, note.document, note.capture)
            .map_err(err)?;
    session.apply(&vault, move_a(50.0)).map_err(err)?;
    session
        .apply(
            &vault,
            mneme_notes::ink::Change::Remove {
                page: "page-1".to_owned(),
                layer: "layer-1".to_owned(),
                ids: vec!["stroke-b".to_owned()],
            },
        )
        .map_err(err)?;
    session
        .undo(&vault)
        .map_err(err)?
        .ok_or("erase has no undo")?;
    session
        .redo(&vault)
        .map_err(err)?
        .ok_or("erase has no redo")?;
    let capture = session.pin;
    drop(session);
    let reopened = mneme_desktop::model::media::ink::Session::open(&vault, note.document, capture)
        .map_err(err)?;
    let strokes = &reopened.editor.document().pages[0].layers[0].strokes;
    if strokes.len() != 1
        || strokes[0].id != "stroke-a"
        || strokes[0].offset.x != 50.0
        || strokes[0].samples != original.pages[0].layers[0].strokes[0].samples
    {
        return Err(
            "reopened edited ink lost stable identity, exact samples, erasure or translation"
                .to_owned(),
        );
    }
    if vault.ink_original(note.capture).map_err(err)? != exact {
        return Err("old ink citation changed its original bytes".to_owned());
    }
    Ok(())
}

fn recovery() -> Result<(), String> {
    let (_temp, _root, vault) = super::ui::fresh_vault()?;
    let note = vault
        .import_ink(&drawing(), "Interrupted ink")
        .map_err(err)?;
    let mut session =
        mneme_desktop::model::media::ink::Session::open(&vault, note.document, note.capture)
            .map_err(err)?;
    let mut note_edit = vault.open_note(note.document).map_err(err)?;
    let independent = format!(
        "{}\nIndependently authored prose.\n",
        note_edit.state().source
    );
    note_edit.set_draft(independent.clone()).map_err(err)?;
    note_edit.save_draft().map_err(err)?;
    let saved = session.apply(&vault, move_a(40.0)).map_err(err)?;
    if saved.note_updated {
        return Err("ink silently overwrote the independent note edit".to_owned());
    }
    let recovery = session
        .recoveries(&vault)
        .map_err(err)?
        .into_iter()
        .next()
        .ok_or("finalized gesture has no recovery artifact")?;
    drop(session);
    let mut next =
        mneme_desktop::model::media::ink::Session::open(&vault, note.document, note.capture)
            .map_err(err)?;
    if next
        .recover(&vault, &recovery.candidate)
        .map_err(err)?
        .capture
        != saved.capture
    {
        return Err("recovery duplicated or lost the committed original".to_owned());
    }
    next.link_latest(&vault).map_err(err)?;
    let updated = vault.open_note(note.document).map_err(err)?;
    if !updated
        .state()
        .source
        .contains("Independently authored prose.")
        || !updated
            .state()
            .source
            .contains(&mneme_desktop::model::media::ink::target(saved.capture))
    {
        return Err(
            "explicit recovery did not preserve independent prose and the new exact embed"
                .to_owned(),
        );
    }
    Ok(())
}

fn mapping() -> Result<(), String> {
    let raster = mneme_desktop::model::media::ink::raster::render(&drawing(), &selection())?;
    let ids = raster
        .mapping
        .locate(mneme_desktop::model::media::ink::raster::Rect {
            x: 0.0,
            y: 0.0,
            width: 1.0,
            height: 1.0,
        })?;
    if ids != ["stroke-a"] {
        return Err(format!(
            "selected raster maps to unrelated strokes: {ids:?}"
        ));
    }
    let gap = mneme_desktop::model::media::ink::raster::Rect {
        x: 0.05,
        y: 0.8,
        width: 0.1,
        height: 0.1,
    };
    if !raster.mapping.locate(gap)?.is_empty() {
        return Err("a bounding-box gap was assigned a fabricated stroke".to_owned());
    }
    let mut answer = serde_json::json!({"status":"partial","coverage":{"completed":1,"total":2},"text":"café λ","segments":[{"start":0,"end":"café λ".len()-1,"location":{"kind":"region","frame":"normalized","x":0.0,"y":0.0,"width":1.0,"height":1.0},"block":{"reading":"structure","identity":"page-0/block-1","label":"formula","order":0}}],"scores":[],"alternatives":[]});
    let mapped =
        mneme_desktop::model::media::ink::recognition::map_answer(answer.clone(), &raster.mapping)?;
    if mapped["segments"][0]["location"]["strokes"] != serde_json::json!(["stroke-a"])
        || mapped["segments"][0]["block"] != answer["segments"][0]["block"]
        || mapped["coverage"] != answer["coverage"]
    {
        return Err(
            "ink mapping lost exact IDs, interpretation class, UTF-8 span or provider coverage"
                .to_owned(),
        );
    }
    answer["segments"][0]["location"]["x"] = 0.05.into();
    answer["segments"][0]["location"]["y"] = 0.8.into();
    answer["segments"][0]["location"]["width"] = 0.1.into();
    answer["segments"][0]["location"]["height"] = 0.1.into();
    if mneme_desktop::model::media::ink::recognition::map_answer(answer, &raster.mapping).is_ok() {
        return Err(
            "unplaceable recognition was published with an invented stroke citation".to_owned(),
        );
    }
    Ok(())
}

/// Exact identities shared by the records of one synthetic ink recognition.
struct Recognition {
    pin: mneme_core::SourcePin,
    run: mneme_core::RecordId,
    run_revision: mneme_core::RevisionId,
    segment: mneme_core::RecordId,
    segment_revision: mneme_core::RevisionId,
    digest: mneme_core::ContentDigest,
}

/// Staged records and exact source pin of one synthetic ink recognition.
struct Fixture {
    pin: mneme_core::SourcePin,
    records: Vec<mneme_store::RecordDraft>,
    blob: mneme_store::SourceBlobDraft,
}

fn fixture_text(
    vault: &mneme_desktop::notes::Vault,
    capture: mneme_core::SourcePin,
    text: &str,
    seed: u8,
) -> Result<mneme_core::SourcePin, String> {
    let fixture = fixture_records(vault, capture, text, seed)?;
    let mut workspace = vault.open_workspace_handle().map_err(err)?;
    mneme_memory::Engine::new(&mut workspace, mneme_memory::Access::Operator)
        .commit(mneme_memory::Batch {
            actor: "ink-fixture".to_owned(),
            scope: vault.scope().clone(),
            idempotency_key: format!("ink-text-{seed}"),
            records: fixture.records,
            source_blobs: vec![fixture.blob],
            publications: Vec::new(),
        })
        .map_err(err)?;
    Ok(fixture.pin)
}

fn fixture_records(
    vault: &mneme_desktop::notes::Vault,
    capture: mneme_core::SourcePin,
    text: &str,
    seed: u8,
) -> Result<Fixture, String> {
    let recognition = recognition(vault, capture, seed)?;
    let (source, blob) = mneme_memory::build_recognized_source(
        recognition.pin.source(),
        recognition.pin.revision(),
        vault.scope(),
        mneme_memory::SourceOptions {
            bytes: text.as_bytes(),
            media_type: "text/plain; charset=utf-8",
            entity: None,
            path_hint: None,
        },
        capture,
    )
    .map_err(err)?;
    let records = vec![
        source,
        run_record(vault, capture, &recognition, text)?,
        segment_record(vault, capture, &recognition, text)?,
    ];
    Ok(Fixture {
        pin: recognition.pin,
        records,
        blob,
    })
}

fn recognition(
    vault: &mneme_desktop::notes::Vault,
    capture: mneme_core::SourcePin,
    seed: u8,
) -> Result<Recognition, String> {
    Ok(Recognition {
        pin: mneme_core::SourcePin::new(
            mneme_core::RecordId::from_bytes([seed; 16]),
            mneme_core::RevisionId::from_bytes([seed; 16]),
        ),
        run: mneme_core::RecordId::from_bytes([seed + 1; 16]),
        run_revision: mneme_core::RevisionId::from_bytes([seed + 1; 16]),
        segment: mneme_core::RecordId::from_bytes([seed + 2; 16]),
        segment_revision: mneme_core::RevisionId::from_bytes([seed + 2; 16]),
        digest: mneme_core::ContentDigest::of_source_bytes(
            &vault.ink_original(capture).map_err(err)?,
        ),
    })
}

fn run_record(
    vault: &mneme_desktop::notes::Vault,
    capture: mneme_core::SourcePin,
    recognition: &Recognition,
    text: &str,
) -> Result<mneme_store::RecordDraft, String> {
    let covers =
        mneme_desktop::model::media::ink::recognition::selection_key("layer-1", ["stroke-a"])?;
    mneme_memory::build_recognition_run(
        recognition.run,
        recognition.run_revision,
        vault.scope(),
        mneme_memory::RecognitionRunOptions {
            page: None,
            input: capture,
            input_digest: recognition.digest,
            output: recognition.pin,
            output_digest: mneme_core::ContentDigest::of_source_bytes(text.as_bytes()),
            model: "synthetic-contract-fixture-not-inference",
            runtime: "none",
            adapter: "fixture",
            preprocessing: "selected stroke-a",
            configuration: "no model dispatch",
            segments: &[recognition.segment],
            coverage: mneme_core::RecognitionCoverage::new(1, 1).map_err(err)?,
            status: mneme_core::RecognitionStatus::Complete,
            scores: &[],
            alternatives: &[],
            covers: mneme_core::CapturePart::Region {
                page: 0,
                key: covers,
            },
        },
    )
    .map_err(err)
}

fn segment_record(
    vault: &mneme_desktop::notes::Vault,
    capture: mneme_core::SourcePin,
    recognition: &Recognition,
    text: &str,
) -> Result<mneme_store::RecordDraft, String> {
    let location = mneme_core::MediaLocation::InkStrokes {
        page: 0,
        layer: "layer-1".to_owned(),
        strokes: vec!["stroke-a".to_owned()],
    };
    let span = mneme_core::SourceSpan::new(
        0,
        u64::try_from(text.len())
            .map_err(err)?
            .checked_sub(1)
            .ok_or("empty fixture text")?,
    )
    .map_err(err)?;
    mneme_memory::build_recognition_segment(
        recognition.segment,
        recognition.segment_revision,
        vault.scope(),
        mneme_memory::RecognitionSegmentOptions {
            run: Some(recognition.run),
            text_source: recognition.pin,
            span,
            media_source: capture,
            media_digest: recognition.digest,
            location: &location,
            block: None,
        },
    )
    .map_err(err)
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Correction {
    machine: String,
    corrected: String,
    query: String,
    late: String,
}

fn corrections(case: &crate::cases::Case) -> Result<(), String> {
    let fixture: Correction = super::ui::decode(case)?;
    let (_temp, _root, vault) = super::ui::fresh_vault()?;
    let note = vault
        .import_ink(&drawing(), "Recognized ink")
        .map_err(err)?;
    let machine = fixture_text(&vault, note.capture, &fixture.machine, 40)?;
    let shown = vault.capture_review(note.capture).map_err(err)?;
    let text = shown.selected.first().ok_or("no fixture selection")?;
    let segment = text.segments.first().ok_or("fixture segment missing")?;
    vault
        .correct_recognized_segment(&mneme_desktop::model::media::SegmentEdit {
            capture: note.capture,
            text: machine,
            segment: 0,
            span: segment.span,
            replacement: fixture.corrected.clone(),
        })
        .map_err(err)?;
    fixture_text(&vault, note.capture, &fixture.late, 50)?;
    let review = vault.capture_review(note.capture).map_err(err)?;
    if !review
        .selected
        .iter()
        .any(|text| text.is_corrected && text.content.as_deref() == Ok(fixture.corrected.as_str()))
    {
        return Err("late machine output displaced the human correction".to_owned());
    }
    let report = mneme_notes::search::run(&vault.index().map_err(err)?, &fixture.query, 50)
        .map_err(|error| error.reason())?;
    let passage = report
        .hits
        .iter()
        .flat_map(|hit| &hit.passages)
        .next()
        .ok_or("corrected ink is not searched")?;
    let location = passage
        .location
        .as_ref()
        .and_then(mneme_notes::ports::Location::media);
    if location
        != Some(mneme_core::MediaLocation::InkStrokes {
            page: 0,
            layer: "layer-1".to_owned(),
            strokes: vec!["stroke-a".to_owned()],
        })
        || passage.media != note.capture
    {
        return Err("search did not retain the exact page/layer/stroke pin".to_owned());
    }
    let mut session =
        mneme_desktop::model::media::ink::Session::open(&vault, note.document, note.capture)
            .map_err(err)?;
    let new = session.apply(&vault, move_a(30.0)).map_err(err)?.capture;
    if !vault.capture_review(new).map_err(err)?.selected.is_empty() {
        return Err("old alignment silently slid to moved ink".to_owned());
    }
    if !vault
        .capture_review(note.capture)
        .map_err(err)?
        .selected
        .iter()
        .any(|text| text.is_corrected && text.content.as_deref() == Ok(fixture.corrected.as_str()))
    {
        return Err("old exact citation lost its correction history".to_owned());
    }
    Ok(())
}

fn forgetting() -> Result<(), String> {
    let (_temp, root, vault) = super::ui::fresh_vault()?;
    let note = vault.import_ink(&drawing(), "Forget ink").map_err(err)?;
    let (_raster, derived) = mneme_desktop::model::media::ink::recognition::retain_raster(
        &vault,
        note.capture,
        &selection(),
    )
    .map_err(err)?;
    fixture_text(&vault, note.capture, "private ink phrase", 60)?;
    let recovered = divergent_copy(&vault, &note)?;
    require_other_scope_denied(&root, note.capture)?;
    forget_original(&vault, note.capture)?;
    require_forgotten(&vault, note.capture, &recovered, &derived)
}

fn forget_original(
    vault: &mneme_desktop::notes::Vault,
    capture: mneme_core::SourcePin,
) -> Result<(), String> {
    let mut workspace = vault.open_workspace_handle().map_err(err)?;
    super::recognition::retain(
        &mut workspace,
        vault.scope(),
        capture,
        mneme_retention::OperationKind::Forget,
    )
}

fn divergent_copy(
    vault: &mneme_desktop::notes::Vault,
    note: &mneme_desktop::model::media::ink::Note,
) -> Result<mneme_desktop::model::media::ink::Note, String> {
    let mut first =
        mneme_desktop::model::media::ink::Session::open(vault, note.document, note.capture)
            .map_err(err)?;
    let mut second =
        mneme_desktop::model::media::ink::Session::open(vault, note.document, note.capture)
            .map_err(err)?;
    first.apply(vault, move_a(10.0)).map_err(err)?;
    if second.apply(vault, move_a(20.0)).is_ok() {
        return Err("divergent ink was not refused".to_owned());
    }
    recover_first_draft(vault, &second)
}

fn recover_first_draft(
    vault: &mneme_desktop::notes::Vault,
    session: &mneme_desktop::model::media::ink::Session,
) -> Result<mneme_desktop::model::media::ink::Note, String> {
    let drafts = session.recoveries(vault).map_err(err)?;
    let draft = drafts.first().ok_or("missing divergent ink recovery")?;
    session
        .recover_as_copy(vault, &draft.candidate)
        .map_err(err)
}

fn require_other_scope_denied(
    root: &std::path::Path,
    capture: mneme_core::SourcePin,
) -> Result<(), String> {
    let other = mneme_desktop::notes::Vault::open(root, "other-reader", super::ui::other_scope()?);
    if other.ink_original(capture).is_ok() {
        return Err("another scope read editable ink".to_owned());
    }
    Ok(())
}

fn require_forgotten(
    vault: &mneme_desktop::notes::Vault,
    capture: mneme_core::SourcePin,
    recovered: &mneme_desktop::model::media::ink::Note,
    derived: &mneme_desktop::model::media::ink::recognition::Artifacts,
) -> Result<(), String> {
    require_sources_absent(vault, capture, recovered.capture, derived)?;
    if !vault
        .capture_review(capture)
        .map_err(err)?
        .selected
        .is_empty()
    {
        return Err("forgotten ink text is still selected".to_owned());
    }
    Ok(())
}

fn require_sources_absent(
    vault: &mneme_desktop::notes::Vault,
    capture: mneme_core::SourcePin,
    recovered: mneme_core::SourcePin,
    derived: &mneme_desktop::model::media::ink::recognition::Artifacts,
) -> Result<(), String> {
    let is_original_readable = [capture, recovered]
        .into_iter()
        .any(|pin| vault.ink_original(pin).is_ok());
    if is_original_readable || derivative_is_readable(vault, derived) {
        return Err(
            "forgetting left ink, a recovered copy or a raster derivative readable".to_owned(),
        );
    }
    Ok(())
}

fn derivative_is_readable(
    vault: &mneme_desktop::notes::Vault,
    derived: &mneme_desktop::model::media::ink::recognition::Artifacts,
) -> bool {
    [derived.image, derived.mapping]
        .into_iter()
        .any(|pin| vault.medium_bytes(pin).is_ok())
}

fn mirror_note(
    a: &mneme_desktop::notes::Vault,
    b: &mneme_desktop::notes::Vault,
    note: &mneme_desktop::model::media::ink::Note,
) -> Result<(), String> {
    // Notes travel by folder sync, not in bundles: the second device has the
    // same note file, which the exchange maps by path and content.
    let source = a
        .open_note(note.document)
        .map_err(err)?
        .state()
        .source
        .clone();
    b.create_note_from_source(mneme_desktop::notes::creation::AuthoredNote {
        title: &note.title,
        format: mneme_notes::Format::Markdown,
        source: &source,
    })
    .map(|_| ())
    .map_err(err)
}

fn signed_export(
    a: &mneme_desktop::notes::Vault,
    secret: &[u8; 32],
) -> Result<mneme_memory::exchange::Export, String> {
    let workspace = a.open_workspace_handle().map_err(err)?;
    let exported = mneme_memory::exchange::export_workspace(
        &workspace,
        "ink-device",
        secret,
        &std::collections::BTreeSet::from([a.scope().clone()]),
    )
    .map_err(err)?;
    if !exported.assets.is_empty() {
        return Err("small synthetic ink unexpectedly requires the chunk lane; large-media cases live in ui/media-exchange".to_owned());
    }
    Ok(exported)
}

fn trusted_policy(
    secret: &[u8; 32],
    b: &mneme_desktop::notes::Vault,
) -> Result<mneme_memory::exchange::Policy, String> {
    mneme_memory::exchange::Policy::new([mneme_memory::exchange::Peer {
        issuer: "ink-device".to_owned(),
        public_key: mneme_memory::exchange::public_key(secret),
        scopes: std::collections::BTreeSet::from([b.scope().clone()]),
    }])
    .map_err(err)
}

fn require_exchanged_media(
    b: &mneme_desktop::notes::Vault,
    note: &mneme_desktop::model::media::ink::Note,
    original: &mneme_notes::ink::Document,
    raster: &mneme_desktop::model::media::ink::raster::Image,
    artifacts: &mneme_desktop::model::media::ink::recognition::Artifacts,
) -> Result<(), String> {
    if b.ink_document(note.capture).map_err(err)? != *original {
        return Err("signed exchange flattened ink or changed stable stroke identities".to_owned());
    }
    if b.medium_bytes(artifacts.image).map_err(err)? != raster.bytes {
        return Err("signed exchange changed the retained raster derivative".to_owned());
    }
    require_exchanged_map(b, artifacts)
}

fn require_exchanged_map(
    b: &mneme_desktop::notes::Vault,
    artifacts: &mneme_desktop::model::media::ink::recognition::Artifacts,
) -> Result<(), String> {
    let map: mneme_desktop::model::media::ink::raster::Mapping =
        serde_json::from_slice(&b.medium_bytes(artifacts.mapping).map_err(err)?).map_err(err)?;
    if map.locate(mneme_desktop::model::media::ink::raster::Rect {
        x: 0.0,
        y: 0.0,
        width: 1.0,
        height: 1.0,
    })? != ["stroke-a"]
    {
        return Err("exchanged map no longer names its exact retained strokes".to_owned());
    }
    Ok(())
}

fn exchange() -> Result<(), String> {
    let (_a, _root_a, a) = super::ui::fresh_vault()?;
    let (_b, _root_b, b) = super::ui::fresh_vault()?;
    let original = drawing();
    let note = a.import_ink(&original, "Shared ink").map_err(err)?;
    let (raster, artifacts) = mneme_desktop::model::media::ink::recognition::retain_raster(
        &a,
        note.capture,
        &selection(),
    )
    .map_err(err)?;
    mirror_note(&a, &b, &note)?;
    receive_signed_media(&a, &b)?;
    require_exchanged_media(&b, &note, &original, &raster, &artifacts)
}

fn receive_signed_media(
    a: &mneme_desktop::notes::Vault,
    b: &mneme_desktop::notes::Vault,
) -> Result<(), String> {
    let secret = [91; 32];
    let exported = signed_export(a, &secret)?;
    let policy = trusted_policy(&secret, b)?;
    let bundle = mneme_memory::exchange::authenticate_json(exported.bundle.as_bytes(), &policy)
        .map_err(err)?;
    let mut receiver = b.open_workspace_handle().map_err(err)?;
    mneme_memory::exchange::import_records(&mut receiver, bundle, "ink-fixture").map_err(err)?;
    Ok(())
}
