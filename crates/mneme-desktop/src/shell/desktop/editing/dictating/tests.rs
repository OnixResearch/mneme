//! Deterministic delivery fixtures. They do not open a microphone or claim
//! speech accuracy; they exercise the native final/draft path used by Tick.
#![allow(clippy::expect_used)]

use super::*;

fn session() -> (tempfile::TempDir, State) {
    prepared_session(mneme_desktop::model::dictation::Retention::NonRetained)
}

fn prepared_session(
    retention: mneme_desktop::model::dictation::Retention,
) -> (tempfile::TempDir, State) {
    let temp = tempfile::tempdir().expect("vault directory");
    mneme_store::Workspace::create(
        temp.path(),
        mneme_store::WorkspaceConfig::new(
            Box::new(mneme_store::SystemClock),
            Box::new(mneme_store::NoFaults),
        ),
    )
    .expect("workspace");
    let scope = parse_scope("project:dictation").expect("scope");
    let vault = mneme_desktop::notes::Vault::open(temp.path(), "dictation-fixture", scope.clone());
    let document = vault
        .create_note("Dictation fixture", mneme_notes::Format::Markdown)
        .expect("note");
    let mut state = State::new(Config {
        workspace: temp.path().to_path_buf(),
        scope,
        document: Some(document),
        is_folder: false,
        settings: None,
    });
    let target = Target::capture(&state).expect("editable target");
    let (store, mut journal) = mneme_desktop::model::dictation::files::Store::create(
        &vault,
        state.controller.as_ref().expect("controller"),
        retention,
        String::new(),
    )
    .expect("journal");
    journal.lifecycle = mneme_desktop::model::dictation::Lifecycle::Listening;
    journal.backend_identity = Some("deterministic native events; not inference".to_owned());
    state.dictating.next = 1;
    state.dictating.starting = Some(Opening {
        token: 1,
        target: target.clone(),
        cancel: std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
        is_cancelled: false,
    });
    let active = Active {
        journal,
        store,
        runner: None,
        recording: None,
        target,
    };
    let delivery = std::sync::Arc::new(std::sync::Mutex::new(Some(Ok(active))));
    let _task = started(&mut state, 1, delivery, false);
    assert!(
        state.dictating.active.is_some(),
        "{}",
        state.dictating.message
    );
    (temp, state)
}

fn hypothesis(
    sequence: u64,
    text: &str,
    is_final: bool,
) -> mneme_desktop::model::dictation::streaming::Hypothesis {
    mneme_desktop::model::dictation::streaming::Hypothesis {
        sequence,
        text: text.to_owned(),
        start_frame: sequence * 16_000,
        end_frame: (sequence + 1) * 16_000,
        elapsed_ms: (sequence + 1) * 1000 + 100,
        is_final,
    }
}

fn accept(state: &mut State, event: mneme_desktop::model::dictation::streaming::Hypothesis) {
    let mut active = state.dictating.active.take().expect("active session");
    accept_hypothesis(state, &mut active, event).expect("native delivery");
    state.dictating.active = Some(active);
}

fn abandoned(state: &mut State) -> Result<(crate::notes::Vault, mneme_core::RecordId), String> {
    let mut active = state.dictating.active.take().expect("listening session");
    active
        .journal
        .finalize(0, "Words not yet delivered.".to_owned(), 0, 16_000, 1000)?;
    active.store.save(&active.journal)?;
    Ok((active.store.vault().clone(), active.target.document))
}

#[test]
fn viewing_utterances_does_not_replay_an_unacknowledged_final() -> Result<(), String> {
    let (_temp, mut state) = prepared_session(mneme_desktop::model::dictation::Retention::Retained);
    let (vault, document) = abandoned(&mut state)?;
    let inventory = || mneme_desktop::model::dictation::files::discover(&vault, document);
    let before = inventory()?.pop().expect("abandoned journal");
    assert!(before.journal.delivered.is_empty());
    let source = state.editor.text();
    let scan = state.dictating.session_scan;
    apply_sessions(&mut state, scan, Delivery::new(inventory()));

    let task = update(&mut state, Event::ViewSession(before.session));
    assert!(task.units() == 0, "viewing launched a background effect");
    assert_eq!(shown(&state.dictating), Some(&before.journal));
    assert_eq!(state.editor.text(), source);
    assert_eq!(
        inventory()?.pop().expect("journal still exists").journal,
        before.journal
    );
    Ok(())
}

#[test]
fn an_old_session_read_cannot_show_text_after_invalidation() -> Result<(), String> {
    let (_temp, mut state) = prepared_session(mneme_desktop::model::dictation::Retention::Retained);
    let (vault, document) = abandoned(&mut state)?;
    let found = mneme_desktop::model::dictation::files::discover(&vault, document)?;
    let session = found[0].session.clone();
    let scan = state.dictating.session_scan;
    let delivery = Delivery::new(Ok(found));
    super::super::super::invalidate_content_caches(&mut state, "test: eligibility changed");
    let _task = update(
        &mut state,
        Event::Sessions {
            scan,
            result: delivery,
        },
    );
    let _task = update(&mut state, Event::ViewSession(session));
    assert!(shown(&state.dictating).is_none());
    Ok(())
}

#[test]
fn revised_partials_never_enter_the_draft_and_endpoint_finals_are_ordered_once() {
    let (_temp, mut state) = session();
    let before = state.editor.text();
    accept(&mut state, hypothesis(0, "Alice recorded 60", false));
    accept(&mut state, hypothesis(0, "Alice recorded 16", false));
    assert_eq!(state.editor.text(), before);
    assert_eq!(
        state
            .dictating
            .active
            .as_ref()
            .expect("active")
            .journal
            .provisional
            .as_ref()
            .expect("partial")
            .text,
        "Alice recorded 16"
    );
    accept(
        &mut state,
        hypothesis(0, "Alice recorded 16 samples.", true),
    );
    accept(&mut state, hypothesis(1, "The next sample is 42.", true));
    let final_source = state.editor.text();
    assert_eq!(
        final_source.matches("Alice recorded 16 samples.").count(),
        1
    );
    assert_eq!(final_source.matches("The next sample is 42.").count(), 1);
    assert!(
        final_source.find("Alice recorded").expect("first")
            < final_source.find("The next").expect("second")
    );
    assert_eq!(
        state
            .controller
            .as_ref()
            .expect("controller")
            .draft_source(),
        final_source
    );
    assert!(
        !state
            .controller
            .as_ref()
            .expect("controller")
            .state()
            .source
            .contains("Alice recorded")
    );
    let mut replay = hypothesis(0, "Alice recorded 16 samples.", true);
    replay.end_frame = 48_000; // arrival time is not part of an endpoint's identity
    accept(&mut state, replay);
    assert_eq!(state.editor.text(), final_source);
}

/// sherpa-onnx ends a silent stretch with an empty final and keeps that
/// segment number for the next utterance, as observed against the pinned
/// online server. Speech after a long pause must still arrive, once, and its
/// retained interval must reach back to the silent segment: the endpoint can
/// fire after the next word has begun but before any token for it.
#[test]
fn speech_after_a_silent_endpoint_keeps_its_segment_number() {
    let (_temp, mut state) = session();
    accept(&mut state, hypothesis(0, "Before the pause.", true));
    let at = |text: &str, start_frame: u64, end_frame: u64, is_final: bool| {
        mneme_desktop::model::dictation::streaming::Hypothesis {
            sequence: 1,
            text: text.to_owned(),
            start_frame,
            end_frame,
            elapsed_ms: end_frame / 16,
            is_final,
        }
    };
    accept(&mut state, at("", 20_000, 64_000, true));
    accept(&mut state, at("", 60_000, 104_000, true));
    accept(&mut state, at("After the pause", 100_000, 120_000, false));
    accept(&mut state, at("After the pause.", 100_000, 140_000, true));
    let source = state.editor.text();
    assert_eq!(source.matches("Before the pause.").count(), 1);
    assert_eq!(source.matches("After the pause.").count(), 1);
    let journal = &state.dictating.active.as_ref().expect("active").journal;
    assert_eq!(
        journal
            .finalized
            .iter()
            .map(|utterance| utterance.text.as_str())
            .collect::<Vec<_>>(),
        ["Before the pause.", "After the pause."]
    );
    let after = &journal.finalized[1];
    // The server's segment start stays the utterance's identity and latency
    // origin; the retained source starts at the last silent segment.
    assert_eq!(
        (after.start_frame, after.source_start_frame, after.end_frame),
        (100_000, 60_000, 140_000)
    );
    assert_eq!(journal.finalized[0].source_start_frame, 0);
    assert!(journal.provisional.is_none());
}

#[test]
fn manual_correction_fences_late_text_and_preserves_the_persons_draft() {
    let (_temp, mut state) = session();
    accept(
        &mut state,
        hypothesis(0, "Alice recorded sixty samples.", true),
    );
    let corrected = state.editor.text().replace("sixty", "sixteen");
    let _task = super::super::replace_source(
        &mut state,
        &corrected,
        mneme_notes::editing::Caret { line: 0, column: 0 },
    );
    let _fence = guard(&mut state);
    assert!(state.dictating.active.is_none());
    let mut journal = state
        .dictating
        .last
        .clone()
        .expect("visible stopped status");
    assert_eq!(
        journal.lifecycle,
        mneme_desktop::model::dictation::Lifecycle::TargetClosed
    );
    assert!(
        !journal
            .finalize(1, "late text".to_owned(), 16_000, 32_000, 1)
            .expect("fenced final")
    );
    assert!(
        mneme_desktop::model::dictation::recovery_delivery(
            &journal,
            &corrected,
            0,
            journal.generation
        )
        .is_err()
    );
    assert_eq!(state.editor.text(), corrected);
    assert_eq!(
        state
            .controller
            .as_ref()
            .expect("controller")
            .draft_source(),
        corrected
    );
}

#[test]
fn moving_the_caret_or_opening_another_note_detaches_the_original_target() {
    let (_temp, mut state) = session();
    state.editor.move_to(iced::widget::text_editor::Cursor {
        position: iced::widget::text_editor::Position { line: 1, column: 0 },
        selection: None,
    });
    let _fence = guard(&mut state);
    assert_eq!(
        state.dictating.last.as_ref().expect("status").lifecycle,
        mneme_desktop::model::dictation::Lifecycle::TargetClosed
    );
    let (_other_temp, mut switched) = session();
    let vault = switched.vault.as_ref().expect("vault");
    let other = vault
        .create_note("Another note", mneme_notes::Format::Markdown)
        .expect("other note");
    switched.controller = Some(vault.open_note(other).expect("other controller"));
    let untouched = switched
        .controller
        .as_ref()
        .expect("controller")
        .draft_source()
        .to_owned();
    let _fence = guard(&mut switched);
    assert!(switched.dictating.active.is_none());
    assert_eq!(
        switched
            .controller
            .as_ref()
            .expect("controller")
            .draft_source(),
        untouched
    );
}

#[test]
fn closing_the_only_tab_fences_delivery_and_preserves_the_draft() {
    let (_temp, mut state) = session();
    let document = Target::capture(&state).expect("editable target").document;
    accept(&mut state, hypothesis(0, "Keep this final.", true));
    accept(&mut state, hypothesis(1, "Not committed", false));
    let draft = state.editor.text();

    let _close = crate::shell::desktop::update(
        &mut state,
        Message::Navigation(navigation::Action::CloseTab(document)),
    );
    assert!(state.navigation.tabs.open().is_empty());
    assert!(state.controller.is_none());
    assert!(state.editor.text().trim().is_empty());
    assert!(state.dictating.active.is_none());
    let last = state.dictating.last.as_ref().expect("closed session");
    assert_eq!(
        last.lifecycle,
        mneme_desktop::model::dictation::Lifecycle::TargetClosed
    );
    assert!(last.provisional.is_none());

    let _reopen = crate::shell::desktop::update(&mut state, Message::OpenNote(document));
    assert_eq!(state.editor.text(), draft);
}

#[test]
fn stop_and_cancel_clear_provisional_without_inserting_it() {
    for event in [Event::Stop, Event::Cancel] {
        let (_temp, mut state) = session();
        accept(&mut state, hypothesis(0, "not stable", false));
        let source = state.editor.text();
        let _task = update(&mut state, event);
        assert!(state.dictating.active.is_none());
        let last = state
            .dictating
            .last
            .as_ref()
            .expect("visible stopped status");
        assert!(matches!(
            last.lifecycle,
            mneme_desktop::model::dictation::Lifecycle::Complete
                | mneme_desktop::model::dictation::Lifecycle::Cancelled
        ));
        assert!(last.provisional.is_none());
        assert_eq!(state.editor.text(), source);
        assert!(!source.contains("not stable"));
    }
}

#[test]
fn cancelling_an_open_keeps_its_microphone_lease_until_acknowledged() {
    let (_temp, mut state) = session();
    state.dictating.active = None;
    let target = Target::capture(&state).expect("target");
    let cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    state.dictating.next = 2;
    state.dictating.starting = Some(Opening {
        token: 2,
        target,
        cancel: cancel.clone(),
        is_cancelled: false,
    });
    let _task = update(&mut state, Event::Cancel);
    assert!(cancel.load(std::sync::atomic::Ordering::Acquire));
    assert!(is_active(&state));
    assert!(is_busy(&state));
    assert_eq!(state.dictating.next, 3);
    // Voice note recording and a second dictation open must both be refused
    // until the pending open settles.
    let _voice =
        super::super::voice::update(&mut state, super::super::voice::Event::StartRecording);
    assert!(state.voice.recording.is_none());
    assert!(state.voice.message.contains("stop live dictation"));
    let _second = update(&mut state, Event::Start);
    assert!(state.dictating.message.contains("finish the current"));

    let result = std::sync::Arc::new(std::sync::Mutex::new(Some(Err(
        "opening cancelled".to_owned()
    ))));
    let _task = started(&mut state, 2, result, false);
    assert!(!is_active(&state));
    assert!(!is_busy(&state));
    assert_eq!(state.dictating.message, "opening cancelled");
}

#[test]
fn stop_during_pending_open_cancels_the_opener_and_keeps_the_lease() {
    let (_temp, mut state) = session();
    state.dictating.active = None;
    let target = Target::capture(&state).expect("target");
    let cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    state.dictating.next = 4;
    state.dictating.starting = Some(Opening {
        token: 4,
        target,
        cancel: cancel.clone(),
        is_cancelled: false,
    });
    let _task = update(&mut state, Event::Stop);
    assert!(cancel.load(std::sync::atomic::Ordering::Acquire));
    assert!(is_active(&state));
    assert_eq!(state.dictating.next, 5);
}

#[test]
fn voice_recording_is_refused_while_dictation_is_finishing() {
    let (_temp, mut state) = session();
    let _stop = update(&mut state, Event::Stop);
    assert!(!is_active(&state));
    assert!(state.dictating.finishing);
    assert!(is_busy(&state));
    let _voice =
        super::super::voice::update(&mut state, super::super::voice::Event::StartRecording);
    assert!(state.voice.recording.is_none());
    assert!(state.voice.message.contains("stop live dictation"));
}

#[test]
fn moving_caret_and_returning_during_open_still_fences_the_late_open() -> Result<(), String> {
    let (_temp, mut state) = prepared_session(mneme_desktop::model::dictation::Retention::Retained);
    let active = state.dictating.active.take().expect("opened capture");
    let vault = active.store.vault().clone();
    let document = active.target.document;
    let token = state.dictating.next;
    let cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let original_cursor = state.editor.cursor();
    state.dictating.starting = Some(Opening {
        token,
        target: active.target.clone(),
        cancel: cancel.clone(),
        is_cancelled: false,
    });
    // Move the caret away and move it back before Event::Started arrives.
    state.editor.move_to(iced::widget::text_editor::Cursor {
        position: iced::widget::text_editor::Position { line: 1, column: 0 },
        selection: None,
    });
    let _guard = guard(&mut state);
    assert!(cancel.load(std::sync::atomic::Ordering::Acquire));
    state.editor.move_to(original_cursor);
    let delivery = std::sync::Arc::new(std::sync::Mutex::new(Some(Ok(active))));
    let _finish = started(&mut state, token, delivery, false);
    assert!(state.dictating.active.is_none());
    let sessions = mneme_desktop::model::dictation::files::discover(&vault, document)?;
    assert_eq!(
        sessions[0].journal.lifecycle,
        mneme_desktop::model::dictation::Lifecycle::TargetClosed
    );
    Ok(())
}

#[test]
fn target_change_during_pending_recovery_preserves_retained_session_and_audio() -> Result<(), String>
{
    let (_temp, mut state) = prepared_session(mneme_desktop::model::dictation::Retention::Retained);
    let mut active = state.dictating.active.take().expect("active capture");
    let vault = active.store.vault().clone();
    let document = active.target.document;
    let wav_path = active.store.audio_path();
    let wav = millisecond_wav();
    std::fs::write(&wav_path, &wav).map_err(|e| e.to_string())?;
    active.journal.fence(
        mneme_desktop::model::dictation::Lifecycle::Interrupted,
        "interrupted",
    );
    active.store.save(&active.journal)?;
    let token = state.dictating.next;
    let cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    state.dictating.starting = Some(Opening {
        token,
        target: active.target.clone(),
        cancel,
        is_cancelled: false,
    });
    // Move the caret while reopen is in flight.
    state.editor.move_to(iced::widget::text_editor::Cursor {
        position: iced::widget::text_editor::Position { line: 1, column: 0 },
        selection: None,
    });
    let _guard = guard(&mut state);
    let delivery = std::sync::Arc::new(std::sync::Mutex::new(Some(Ok(active))));
    let task = started(&mut state, token, delivery, true);
    assert_eq!(task.units(), 0, "stale recovery must not delete audio");
    assert!(
        wav_path.is_file(),
        "retained WAV was deleted on stale recovery"
    );
    let sessions = mneme_desktop::model::dictation::files::discover(&vault, document)?;
    assert_eq!(
        sessions[0].journal.lifecycle,
        mneme_desktop::model::dictation::Lifecycle::Interrupted
    );
    Ok(())
}

#[test]
fn recovering_a_cancelled_retained_session_discards_the_recording() -> Result<(), String> {
    let (_temp, mut state) = prepared_session(mneme_desktop::model::dictation::Retention::Retained);
    accept(
        &mut state,
        mneme_desktop::model::dictation::streaming::Hypothesis {
            sequence: 0,
            text: "Preserve the finalized words.".to_owned(),
            start_frame: 0,
            end_frame: 1,
            elapsed_ms: 1,
            is_final: true,
        },
    );
    let source = state.editor.text();
    let mut active = state.dictating.active.take().expect("active input");
    let document = active.target.document;
    let path = active.store.audio_path();
    let vault = active.store.vault().clone();
    let pin = mneme_desktop::model::dictation::publication::capture_pin(&active.journal)?;
    // One millisecond of valid 16 kHz mono PCM. An invalid WAV masks admission.
    let wav = millisecond_wav();
    assert_eq!(mneme_desktop::model::audio::probe(&wav)?.duration_ms, 1);
    std::fs::write(&path, wav).map_err(|error| error.to_string())?;
    // Simulate process exit after the Cancel fence, before capture cleanup.
    active.journal.fence(
        mneme_desktop::model::dictation::Lifecycle::Cancelled,
        "cancelled",
    );
    active.store.save(&active.journal)?;
    let session = active.journal.session_id;
    drop(active.store);
    let (store, journal) =
        mneme_desktop::model::dictation::files::Store::reopen(&vault, document, &session)?;
    let reopened = Active {
        store,
        journal,
        target: active.target,
        runner: None,
        recording: None,
    };
    let (journal, result) = complete_session(reopened, false, Ok(()));
    assert!(
        vault.audio_bytes(pin).is_err(),
        "recovery admitted cancelled PCM"
    );
    result?;
    assert!(!path.exists(), "cancelled PCM survived explicit recovery");
    assert_eq!(
        journal.lifecycle,
        mneme_desktop::model::dictation::Lifecycle::Cancelled
    );
    assert!(!journal.original_available);
    assert_eq!(
        journal.original_unavailable_reason.as_deref(),
        Some("dictation cancelled: temporary audio discarded")
    );
    assert_eq!(
        vault
            .open_note(document)
            .map_err(|e| e.to_string())?
            .draft_source(),
        source
    );
    Ok(())
}

fn millisecond_wav() -> Vec<u8> {
    let mut wav = Vec::with_capacity(76);
    wav.extend_from_slice(
        b"RIFFD\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x80\x3e\0\0\0\x7d\0\0\x02\0\x10\0data \0\0\0",
    );
    wav.extend_from_slice(&[0x11; 32]);
    wav
}

#[test]
fn a_failed_input_cannot_publish_its_capture_after_reopen() -> Result<(), String> {
    for (has_input_error, lost_samples) in [(true, 0), (false, 16)] {
        assert_unavailable_after_reopen(has_input_error, lost_samples)?;
    }
    Ok(())
}

fn assert_unavailable_after_reopen(has_input_error: bool, lost_samples: u64) -> Result<(), String> {
    let (_temp, mut state) = prepared_session(mneme_desktop::model::dictation::Retention::Retained);
    let mut final_event = hypothesis(0, "Preserve the finalized words.", true);
    final_event.end_frame = 1;
    accept(&mut state, final_event);
    accept(&mut state, hypothesis(1, "Never insert these words", false));
    let source = state.editor.text();
    let mut active = state.dictating.active.take().expect("active input");
    let document = active.target.document;
    let path = active.store.audio_path();
    let vault = active.store.vault().clone();
    let pin = mneme_desktop::model::dictation::publication::capture_pin(&active.journal)?;
    let wav = millisecond_wav();
    std::fs::write(&path, &wav).map_err(|error| error.to_string())?;
    let recorded = mneme_desktop::model::audio::Recorded {
        path: path.clone(),
        channels: 1,
        sample_rate: 16_000,
        samples: 16,
        is_cut_short: true,
        has_input_error,
        lost_samples,
        is_unresponsive: false,
    };
    assert!(active.journal.finish_capture(Ok(recorded)).is_err());
    active.store.save(&active.journal)?;
    let session = active.journal.session_id;
    drop(active.store);
    let (store, journal) =
        mneme_desktop::model::dictation::files::Store::reopen(&vault, document, &session)?;
    assert!(journal.audio_has_gaps);
    assert!(journal.provisional.is_none());
    assert_eq!(
        store.audio_bytes()?,
        wav,
        "fixture has valid recoverable PCM"
    );
    let reopened = Active {
        store,
        journal,
        target: active.target,
        runner: None,
        recording: None,
    };
    let (journal, result) = complete_session(reopened, false, Ok(()));
    assert!(result.is_err());
    assert!(!journal.original_available);
    assert!(
        vault.audio_bytes(pin).is_err(),
        "the gapped original was admitted"
    );
    assert_eq!(
        vault
            .open_note(document)
            .map_err(|error| error.to_string())?
            .draft_source(),
        source
    );
    Ok(())
}

#[test]
fn a_late_successful_open_keeps_the_cancelled_fence() -> Result<(), String> {
    let (_temp, mut state) = prepared_session(mneme_desktop::model::dictation::Retention::Retained);
    let active = state.dictating.active.take().expect("opened capture");
    let vault = active.store.vault().clone();
    let document = active.target.document;
    let token = state.dictating.next;
    state.dictating.starting = Some(Opening {
        token,
        target: active.target.clone(),
        cancel: std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
        is_cancelled: false,
    });
    let source = state.editor.text();
    let _cancel = update(&mut state, Event::Cancel);
    let delivery = std::sync::Arc::new(std::sync::Mutex::new(Some(Ok(active))));
    let _finish = started(&mut state, token, delivery, false);
    let sessions = mneme_desktop::model::dictation::files::discover(&vault, document)?;
    assert_eq!(
        sessions[0].journal.lifecycle,
        mneme_desktop::model::dictation::Lifecycle::Cancelled
    );
    assert_eq!(state.editor.text(), source);
    Ok(())
}

#[test]
fn forgetting_an_active_target_revokes_retention_before_the_barrier() -> Result<(), String> {
    let (_temp, mut state) = prepared_session(mneme_desktop::model::dictation::Retention::Retained);
    let vault = state.vault.clone().expect("vault");
    let document = state.controller.as_ref().expect("target").state().document;
    state.work.dispatch = LoadDispatch::Background;
    let _arm = super::super::super::update(
        &mut state,
        Message::Navigation(navigation::Action::ArmDelete),
    );
    assert!(
        is_active(&state),
        "asking for confirmation must not stop recording"
    );
    let _forget = super::super::super::update(
        &mut state,
        Message::Navigation(navigation::Action::ConfirmDelete),
    );
    // The background forget task has not run. If finalization runs first,
    // the durable fence must still prevent admission of an orphaned original.
    let sessions = mneme_desktop::model::dictation::files::discover(&vault, document)?;
    assert_eq!(
        sessions[0].journal.lifecycle,
        mneme_desktop::model::dictation::Lifecycle::Cancelled
    );
    assert!(!is_active(&state), "confirmed forget must stop listening");
    Ok(())
}

#[test]
fn forgetting_during_pending_open_cancels_the_opener_and_keeps_cancelled_fence()
-> Result<(), String> {
    let (_temp, mut state) = prepared_session(mneme_desktop::model::dictation::Retention::Retained);
    let active = state.dictating.active.take().expect("opened capture");
    let vault = active.store.vault().clone();
    let document = active.target.document;
    let token = state.dictating.next;
    let cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    state.dictating.starting = Some(Opening {
        token,
        target: active.target.clone(),
        cancel: cancel.clone(),
        is_cancelled: false,
    });
    state.work.dispatch = LoadDispatch::Background;
    let _arm = super::super::super::update(
        &mut state,
        Message::Navigation(navigation::Action::ArmDelete),
    );
    assert!(
        !cancel.load(std::sync::atomic::Ordering::Acquire),
        "arming delete must not cancel an opening dictation"
    );
    let _forget = super::super::super::update(
        &mut state,
        Message::Navigation(navigation::Action::ConfirmDelete),
    );
    assert!(
        cancel.load(std::sync::atomic::Ordering::Acquire),
        "confirming delete must signal the pending opener to cancel"
    );
    let delivery = std::sync::Arc::new(std::sync::Mutex::new(Some(Ok(active))));
    let _finish = started(&mut state, token, delivery, false);
    assert!(state.dictating.active.is_none());
    let sessions = mneme_desktop::model::dictation::files::discover(&vault, document)?;
    assert_eq!(
        sessions[0].journal.lifecycle,
        mneme_desktop::model::dictation::Lifecycle::Cancelled
    );
    Ok(())
}

#[test]
fn forgetting_with_a_divergent_working_copy_reports_incomplete_cleanup() {
    let (temp, mut state) = session();
    let vault = state.vault.clone().expect("vault");
    let note = state.controller.as_ref().expect("target").state();
    let document = note.document;
    let path = temp.path().join("working").join(&note.path);
    let external = b"# A separate edit\n\nThese bytes were not admitted.\n";
    std::fs::write(&path, external).expect("external edit");
    let _arm = super::super::super::update(
        &mut state,
        Message::Navigation(navigation::Action::ArmDelete),
    );
    let _forget = super::super::super::update(
        &mut state,
        Message::Navigation(navigation::Action::ConfirmDelete),
    );
    assert!(
        state.message.contains("managed cleanup is incomplete"),
        "{}",
        state.message
    );
    assert!(state.message.contains("Retention operation: retention-"));
    assert!(
        vault.open_note(document).is_err(),
        "the barrier still applies"
    );
    assert_eq!(std::fs::read(&path).expect("working copy"), external);
}
