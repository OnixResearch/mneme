//! Worker-backed features: the note assistant's shell dispatch and proposal
//! editing, and the web clipper's configuration handling.

use super::*;

#[test]
fn opening_without_profile_shows_actionable_configuration_help() {
    let mut state = State::initial();
    let _ = update(&mut state, Message::AssistantOpen);
    assert_eq!(state.context_tab, ContextTab::Assistant);
    assert!(state.assistant.message.contains("note-assistant.json"));
    assert!(state.assistant.message.contains("mneme-note-assistant-v1"));
    assert!(state.assistant.message.contains("max_wall_time_ms"));
    assert!(state.assistant.active.is_none());
    assert!(state.assistant.output.is_none());
}

#[test]
fn escape_cancels_the_active_worker() {
    let mut state = State::initial();
    let control = mneme_recall::inference::InvocationControl::new();
    state.assistant.active = Some(AssistantRun {
        id: 1,
        control: control.clone(),
    });

    let _ = update(&mut state, Message::Escape);

    assert!(control.is_cancelled());
    assert_eq!(state.assistant.message, "cancellation requested");
}

#[test]
fn insertion_is_one_undoable_unsaved_proposal_edit() {
    let (_temp, mut state) = model_state();
    let document = state
        .controller
        .as_ref()
        .expect("open note")
        .state()
        .document;
    let original = state.editor.text();
    let revision = state
        .controller
        .as_ref()
        .expect("open note")
        .state()
        .revision;
    state.assistant.output = Some(mneme_desktop::notes::workers::assistant::Output::Proposal {
        kind: mneme_desktop::notes::workers::assistant::ProposalKind::Draft,
        text: "A proposed ending.".to_owned(),
        sources: vec![mneme_desktop::notes::workers::assistant::Source {
            document,
            title: "Cedar Notes".to_owned(),
            marker: "selection".to_owned(),
            is_cited: true,
        }],
    });

    let _ = update(&mut state, Message::AssistantInsert);
    let inserted = state.editor.text();
    assert!(inserted.contains("A proposed ending."), "{inserted:?}");
    assert_ne!(inserted, original);
    let controller = state.controller.as_ref().expect("open note");
    assert_eq!(controller.state().revision, revision);
    assert_eq!(controller.draft_source(), inserted);
    assert!(controller.state().source != inserted);

    let _ = update(&mut state, Message::Editor(editing::EditorMessage::Undo));
    assert_eq!(state.editor.text(), original);
    assert_eq!(
        state.controller.as_ref().expect("open note").draft_source(),
        original
    );
}

#[test]
fn discarding_a_proposal_does_not_change_the_note() {
    let (_temp, mut state) = model_state();
    let original = state.editor.text();
    state.assistant.output = Some(mneme_desktop::notes::workers::assistant::Output::Proposal {
        kind: mneme_desktop::notes::workers::assistant::ProposalKind::Summary,
        text: "A proposed summary.".to_owned(),
        sources: Vec::new(),
    });
    let _ = update(&mut state, Message::AssistantDiscard);
    assert!(state.assistant.output.is_none());
    assert_eq!(state.editor.text(), original);
}

#[test]
fn absent_worker_configuration_has_no_side_effects() {
    let mut state = State::initial();
    let _task = navigation::update(&mut state, navigation::Action::ClipUrl);
    assert!(!state.is_clip_form_open);
    assert!(state.message.contains("not configured"));
    assert!(state.work.command.instruction.is_none());
}
