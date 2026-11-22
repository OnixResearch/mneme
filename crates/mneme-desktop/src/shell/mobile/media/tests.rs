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
        .create_note_from_source("Both", mneme_notes::Format::Markdown, &source)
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
        .create_note_from_source("Note", mneme_notes::Format::Markdown, "# Note\n")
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

#[test]
fn changing_scope_clears_originals_and_a_previous_exchanges_report() {
    let mut fixture = fixture();
    let document = fixture
        .state
        .vault
        .as_ref()
        .expect("vault")
        .create_note_from_source("Private", mneme_notes::Format::Markdown, "# Private\n")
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
