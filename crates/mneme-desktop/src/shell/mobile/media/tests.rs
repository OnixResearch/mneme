//! Synthetic platform receipts exercise production admission/navigation, not
//! microphone, camera, playback hardware, PDF rendering or model quality.
#![allow(clippy::expect_used)]

use crate::shell::mobile::*;

struct Fixture {
    _temporary: tempfile::TempDir,
    folder: std::path::PathBuf,
    private: std::path::PathBuf,
    state: State,
}

fn fixture() -> Fixture {
    let temporary = tempfile::tempdir().expect("fixture");
    let folder = temporary.path().join("synced");
    let private = temporary.path().join("private");
    std::fs::create_dir(&folder).expect("folder");
    let state = State::open_folder(&folder, &private);
    Fixture {
        _temporary: temporary,
        folder,
        private,
        state,
    }
}

fn wav(seconds: u32) -> Vec<u8> {
    let samples = seconds * 16_000;
    let data = samples * 2;
    let mut bytes = Vec::with_capacity(44 + usize::try_from(data).expect("WAV size fits memory"));
    bytes.extend_from_slice(b"RIFF");
    bytes.extend_from_slice(&(data + 36).to_le_bytes());
    bytes
        .extend_from_slice(b"WAVEfmt \x10\0\0\0\x01\0\x01\0\x80\x3e\0\0\0\x7d\0\0\x02\0\x10\0data");
    bytes.extend_from_slice(&data.to_le_bytes());
    for sample in 0..samples {
        bytes.extend_from_slice(
            &(i16::try_from(sample % 1024).expect("sample") - 512).to_le_bytes(),
        );
    }
    bytes
}

fn begin(state: &mut State) -> capture::JournalEntry {
    state
        .begin_media_capture(capture::Kind::Record)
        .expect("begin capture");
    state.captures.last().expect("journal").clone()
}

fn receipt(state: &mut State, id: &str, phase: &str) {
    state
        .native_media_events(
            &serde_json::json!([{"id":id,"state":phase,"detail":"synthetic native receipt"}])
                .to_string(),
        )
        .expect("receipt");
}

#[test]
fn denied_save_attempts_do_not_turn_leftover_bytes_into_a_retryable_capture() {
    let mut fixture = fixture();
    let item = begin(&mut fixture.state);
    let path = fixture
        .state
        .capture_store
        .original(&item.id)
        .expect("path");
    std::fs::write(&path, wav(1)).expect("leftover");
    receipt(&mut fixture.state, &item.id, "denied");
    for _ in 0..2 {
        assert!(fixture.state.save_media_capture(&item.id).is_err());
        assert!(fixture.state.capture_save.is_none());
        assert_eq!(fixture.state.captures[0].phase, capture::Phase::Denied);
    }
    // A late success notification cannot reverse an explicit denial.
    receipt(&mut fixture.state, &item.id, "finalized");
    assert_eq!(fixture.state.captures[0].phase, capture::Phase::Denied);
    assert_eq!(
        fixture
            .state
            .vault
            .as_ref()
            .expect("vault")
            .notes()
            .expect("notes")
            .total,
        0
    );
}

#[test]
fn suspend_and_uncertain_jni_delivery_wait_for_the_native_writers_receipt() {
    let mut fixture = fixture();
    let item = begin(&mut fixture.state);
    std::fs::write(
        fixture
            .state
            .capture_store
            .original(&item.id)
            .expect("path"),
        wav(1),
    )
    .expect("writer bytes");
    receipt(&mut fixture.state, &item.id, "recording");
    fixture.state.suspend_media();
    assert_eq!(fixture.state.captures[0].phase, capture::Phase::Recording);
    assert!(fixture.state.save_media_capture(&item.id).is_err());
    fixture.state.update(Message::PlatformFailed(
        "JNI completion uncertain".to_owned(),
    ));
    assert_eq!(fixture.state.captures[0].phase, capture::Phase::Uncertain);
    assert!(fixture.state.save_media_capture(&item.id).is_err());
    assert!(
        fixture
            .state
            .begin_media_capture(capture::Kind::Record)
            .is_err()
    );
    receipt(&mut fixture.state, &item.id, "interrupted");
    assert_eq!(fixture.state.captures[0].phase, capture::Phase::Interrupted);
    assert!(fixture.state.captures[0].recoverable());
}

#[test]
fn process_restart_keeps_an_unrecognized_original_and_releases_saved_staging() {
    let mut fixture = fixture();
    let item = begin(&mut fixture.state);
    let bytes = wav(1);
    std::fs::write(
        fixture
            .state
            .capture_store
            .original(&item.id)
            .expect("path"),
        &bytes,
    )
    .expect("persisted frames");
    let mut reopened = State::open_folder(&fixture.folder, &fixture.private);
    assert_eq!(reopened.captures[0].phase, capture::Phase::Interrupted);
    let mut recovered = reopened.captures[0].clone();
    let document = reopened
        .capture_store
        .admit(&mut recovered, reopened.vault.as_ref().expect("vault"))
        .expect("recover");
    let review = reopened
        .vault
        .as_ref()
        .expect("vault")
        .media_review(document)
        .expect("review");
    let pin = review.media.first().expect("saved original").pin;
    assert_eq!(
        Some(pin.source().to_hex()).as_ref(),
        recovered.source.as_ref()
    );
    assert_eq!(
        Some(pin.revision().to_hex()).as_ref(),
        recovered.revision.as_ref()
    );
    assert_eq!(
        review.medium(pin).expect("capture").original,
        crate::model::media::Original::Retained
    );
    assert!(review.medium(pin).expect("capture").selected.is_empty());
    assert_eq!(
        reopened
            .vault
            .as_ref()
            .expect("vault")
            .audio_bytes(pin)
            .expect("original"),
        bytes
    );
    assert_eq!(
        reopened
            .capture_store
            .admit(&mut recovered, reopened.vault.as_ref().expect("vault"))
            .expect("same saved note"),
        document
    );
    reopened.open_note(document);
    assert_eq!(reopened.open_title(), Some(item.title.as_str()));
    assert!(
        reopened
            .capture_store
            .all()
            .expect("released staging")
            .is_empty()
    );
    assert!(!fixture.folder.join(mneme_store::LEDGER_FILE).exists());
    assert!(!fixture.folder.join(".mneme").exists());
}

#[test]
fn a_seek_on_one_original_never_moves_playback_of_another() {
    let mut fixture = fixture();
    let vault = fixture.state.vault.as_ref().expect("vault");
    let first = vault
        .import_audio(
            &wav(2),
            "First memo",
            &crate::model::media::intake::AudioOrigin::Recording,
        )
        .expect("first");
    let second = vault
        .import_audio(
            &wav(3),
            "Second memo",
            &crate::model::media::intake::AudioOrigin::Recording,
        )
        .expect("second");
    let target =
        |pin| mneme_notes::linking::media::target(mneme_notes::linking::media::Medium::Audio, pin);
    let source = format!(
        "# Both\n\n![First]({})\n\n![Second]({})\n",
        target(first.capture),
        target(second.capture)
    );
    let document = vault
        .create_note_from_source(crate::notes::creation::AuthoredNote {
            title: "Both",
            format: mneme_notes::Format::Markdown,
            source: &source,
        })
        .expect("combined");
    fixture.state.open_note(document);
    fixture.state.update(Message::Media(media::Event::Seek {
        capture: second.capture,
        seconds: 1.0,
    }));
    let effect = fixture
        .state
        .update(Message::Media(media::Event::Play(first.capture)));
    let requests = if let Effect::NativeMedia(requests) = effect {
        Some(requests)
    } else {
        None
    }
    .expect("playback plan");
    let command = requests
        .iter()
        .filter_map(|request| serde_json::from_str::<serde_json::Value>(request).ok())
        .find(|command| command["op"] == "play")
        .expect("play request");
    assert_eq!(command["startUs"], 0);
    assert_eq!(command["endUs"], 2_000_000);
    let path = command["path"].as_str().expect("owned path");
    assert_eq!(std::fs::read(path).expect("playback source"), wav(2));
    assert_eq!(
        fixture.state.media.focus.as_ref().expect("focus").capture,
        first.capture
    );
}

#[test]
fn a_late_page_result_and_failed_note_open_cannot_reuse_the_previous_note() {
    let mut fixture = fixture();
    let document = fixture
        .state
        .vault
        .as_ref()
        .expect("vault")
        .create_note_from_source(crate::notes::creation::AuthoredNote {
            title: "Note",
            format: mneme_notes::Format::Markdown,
            source: "# Note\n",
        })
        .expect("note");
    fixture.state.open_note(document);
    let previous = "abcdef0123456789abcdef0123456789";
    fixture.state.media.view_id = previous.to_owned();
    let absent = mneme_core::RecordId::from_hex("ffffffffffffffffffffffffffffffff").expect("id");
    fixture.state.open_note(absent);
    assert!(fixture.state.controller.is_none());
    fixture
        .state
        .native_media_events(
            &serde_json::json!([{"id":previous,"state":"page","page":0,"width":10,"height":10}])
                .to_string(),
        )
        .expect("late result ignored");
    assert!(fixture.state.media.image.is_none());
    assert!(fixture.state.media.focus.is_none());
}

struct PendingPage {
    id: String,
    output: std::path::PathBuf,
}

/// A synthetic PDF: the seed note's title and its owned-capture key.
struct PdfRequest<'a> {
    title: &'a str,
    key: &'a str,
}

fn request_pdf(state: &mut State, request: &PdfRequest<'_>) -> PendingPage {
    let pdf = synthetic_pdf(state, request);
    let imported = import_pdf(state, &pdf, request);
    let page = page_render_request(state, &imported);
    pending_page(&page)
}

/// The exported PDF of a synthetic seed note titled `request.title`.
fn synthetic_pdf(state: &State, request: &PdfRequest<'_>) -> crate::preview::export::PdfDocument {
    let vault = state.vault.as_ref().expect("vault");
    let source = format!("# {}\n\nSynthetic page.\n", request.title);
    let note = vault
        .create_note_from_source(crate::notes::creation::AuthoredNote {
            title: request.title,
            format: mneme_notes::Format::Markdown,
            source: &source,
        })
        .expect("PDF seed note");
    crate::preview::export::pdf(&vault.index().expect("scoped index"), note).expect("synthetic PDF")
}

/// Import the synthetic PDF under the request's owned key and open it.
fn import_pdf(
    state: &mut State,
    pdf: &crate::preview::export::PdfDocument,
    request: &PdfRequest<'_>,
) -> crate::model::media::pages::Imported {
    let imported = state
        .vault
        .as_ref()
        .expect("vault")
        .import_pages_owned(&crate::model::media::pages::Owned {
            bytes: &pdf.bytes,
            title: request.title,
            name: "synthetic.pdf",
            native_page_count: Some(1),
            key: request.key,
            is_captured: false,
        })
        .expect("owned PDF");
    state.update(Message::OpenNote(imported.document));
    imported
}

/// Apply the imported PDF and wait for the platform's page render request.
fn page_render_request(
    state: &mut State,
    imported: &crate::model::media::pages::Imported,
) -> serde_json::Value {
    let effect = state.update(Message::Media(media::Event::Open(Some(imported.capture))));
    let requests = if let Effect::NativeMedia(requests) = effect {
        Some(requests)
    } else {
        None
    }
    .expect("native PDF request");
    let request = requests
        .iter()
        .filter_map(|request| serde_json::from_str::<serde_json::Value>(request).ok())
        .find(|request| request["op"] == "page")
        .expect("page render request");
    assert_eq!(request["page"], 0);
    request
}

fn pending_page(request: &serde_json::Value) -> PendingPage {
    PendingPage {
        id: request["id"].as_str().expect("render ID").to_owned(),
        output: std::path::PathBuf::from(request["output"].as_str().expect("raster path")),
    }
}

fn rendered_page(pending: &PendingPage, label: &str, rgba: [u8; 4]) -> String {
    image::save_buffer_with_format(
        &pending.output,
        &rgba,
        1,
        1,
        image::ColorType::Rgba8,
        image::ImageFormat::Png,
    )
    .expect("stage the platform's raster");
    serde_json::json!([{"id":pending.id,"state":"page","page":0,"width":1,"height":1,"detail":label}])
        .to_string()
}

#[test]
fn a_pending_pdf_raster_stays_out_of_the_new_scope() {
    let mut fixture = fixture();
    let state = &mut fixture.state;
    let previous = request_pdf(
        state,
        &PdfRequest {
            title: "Previous",
            key: "11111111111111111111111111111111",
        },
    );
    let delayed = rendered_page(&previous, "Previous scope page", [240, 40, 20, 255]);
    assert!(
        state.media.image.is_none(),
        "completion has not been delivered"
    );

    state.update(Message::Scope("user:other".to_owned()));
    let obsolete = previous.output.parent().expect("staging directory");
    assert!(
        !obsolete.exists(),
        "leaving removes the old raster directory"
    );
    state.update(Message::RetryAccess);
    let current = request_pdf(
        state,
        &PdfRequest {
            title: "Current",
            key: "22222222222222222222222222222222",
        },
    );
    let completed = rendered_page(&current, "Current scope page", [20, 80, 160, 255]);
    state.update(Message::NativeEvents(delayed.clone()));
    assert!(
        state.media.image.is_none(),
        "old callback must not paint page zero"
    );
    assert!(
        current.output.exists(),
        "old callback must not consume the new raster"
    );
    assert!(!obsolete.exists(), "old callback must not reopen its cache");

    state.update(Message::NativeEvents(completed));
    let (installed, _) = state
        .media
        .image
        .clone()
        .expect("current preview installed");
    assert_eq!(state.media.image_label, "Current scope page");
    assert!(
        !current.output.exists(),
        "installation releases the staged raster"
    );
    state.update(Message::NativeEvents(delayed));
    assert_eq!(
        state.media.image.as_ref().map(|(handle, _)| handle),
        Some(&installed),
        "duplicate old callback also cannot replace the installed preview"
    );
}

#[test]
fn changing_scope_clears_originals_and_a_previous_exchanges_report() {
    let mut fixture = fixture();
    let document = fixture
        .state
        .vault
        .as_ref()
        .expect("vault")
        .create_note_from_source(crate::notes::creation::AuthoredNote {
            title: "Private",
            format: mneme_notes::Format::Markdown,
            source: "# Private\n",
        })
        .expect("note");
    fixture.state.open_note(document);
    fixture.state.transport.report = "private peer progress".to_owned();
    // An exchange from the old scope that has already finished.
    let late = std::thread::spawn(|| Ok(serde_json::json!({"private":"old scope"})));
    while !late.is_finished() {
        std::thread::yield_now();
    }
    fixture.state.transport.work = Some(late);
    fixture.state.transport.work_owner = Some((
        fixture.state.workspace_path().expect("workspace"),
        fixture.state.scope_text.clone(),
    ));
    fixture
        .state
        .update(Message::Scope("user:other".to_owned()));
    fixture.state.transport_tick();
    assert!(fixture.state.vault.is_none());
    assert!(fixture.state.controller.is_none());
    assert!(fixture.state.listing.is_none());
    assert!(fixture.state.transport.report.is_empty());
    assert_eq!(fixture.state.route(), Route::Access);
}
