//! Deterministic delivery fixtures. They do not open a microphone or claim
//! speech accuracy; they exercise the native final/draft path used by Tick.
#![allow(clippy::expect_used)]

use super::*;

fn session() -> (tempfile::TempDir, State) {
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
        mneme_desktop::model::dictation::Retention::NonRetained,
        String::new(),
    )
    .expect("journal");
    journal.lifecycle = mneme_desktop::model::dictation::Lifecycle::Listening;
    journal.backend_identity = Some("deterministic native events; not inference".to_owned());
    state.dictating.next = 1;
    state.dictating.starting = Some((1, target.clone()));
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
    state.dictating.next = 2;
    state.dictating.starting = Some((2, target));
    let _task = update(&mut state, Event::Cancel);
    assert!(is_active(&state));
    assert_eq!(state.dictating.next, 3);
    let result = std::sync::Arc::new(std::sync::Mutex::new(Some(Err(
        "opening cancelled".to_owned()
    ))));
    let _task = started(&mut state, 2, result, false);
    assert!(!is_active(&state));
    assert_eq!(state.dictating.message, "opening cancelled");
}
