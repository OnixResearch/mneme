//! Shell tests for typing in the source editor: undo, find and replace, link
//! completion, checklist toggles, autosave and highlighting.

use super::*;

/// Put the caret at the end of the source.
fn move_to_end(state: &mut State) {
    let _ = update(
        state,
        Message::Edit(iced::widget::text_editor::Action::Move(
            iced::widget::text_editor::Motion::DocumentEnd,
        )),
    );
}

/// Type `text` into the editor one key at a time.
fn type_into_editor(state: &mut State, text: &str) {
    for character in text.chars() {
        let edit = if character == '\n' {
            iced::widget::text_editor::Edit::Enter
        } else {
            iced::widget::text_editor::Edit::Insert(character)
        };
        let _ = update(
            state,
            Message::Edit(iced::widget::text_editor::Action::Edit(edit)),
        );
    }
}

fn send_editor(state: &mut State, message: editing::EditorMessage) {
    let _ = update(state, Message::Editor(message));
}

#[test]
fn undo_and_redo_step_through_words_and_persist_each_step_as_the_draft() {
    let (_temp, mut state) = demo_state();
    let committed = state.editor.text();
    move_to_end(&mut state);
    type_into_editor(&mut state, "one two");
    send_editor(&mut state, editing::EditorMessage::Undo);
    assert_eq!(state.editor.text(), format!("{committed}one "));
    assert_eq!(draft_source(&state), Some(format!("{committed}one ")));
    send_editor(&mut state, editing::EditorMessage::Undo);
    assert_eq!(state.editor.text(), committed);
    assert_eq!(draft_source(&state), None, "the committed text is no draft");
    send_editor(&mut state, editing::EditorMessage::Redo);
    send_editor(&mut state, editing::EditorMessage::Redo);
    assert_eq!(state.editor.text(), format!("{committed}one two"));
    send_editor(&mut state, editing::EditorMessage::Redo);
    assert_eq!(state.message, "nothing to redo");
    // The shortcuts reach the same commands from any focus.
    assert!(matches!(
        navigation::chords::shortcut_for(&key_event(
            iced::keyboard::Key::Character("z".into()),
            iced::keyboard::Modifiers::CTRL
        )),
        Some(Message::Editor(editing::EditorMessage::Undo))
    ));
    assert!(matches!(
        navigation::chords::shortcut_for(&key_event(
            iced::keyboard::Key::Character("z".into()),
            iced::keyboard::Modifiers::CTRL | iced::keyboard::Modifiers::SHIFT
        )),
        Some(Message::Editor(editing::EditorMessage::Redo))
    ));
}

#[test]
fn find_selects_matches_in_order_and_replace_all_is_one_undo_step() {
    let (_temp, mut state) = demo_state();
    move_to_end(&mut state);
    type_into_editor(&mut state, "cat cat Cat");
    let typed = state.editor.text();
    send_editor(&mut state, editing::EditorMessage::OpenFind);
    send_editor(
        &mut state,
        editing::EditorMessage::FindQuery("cat".to_owned()),
    );
    let find = state.editing.find.as_ref().expect("find bar");
    assert_eq!(find.matches.found.len(), 3);
    assert_eq!(find.status(), "1 of 3");
    assert_eq!(state.editor.selection().as_deref(), Some("cat"));
    send_editor(&mut state, editing::EditorMessage::FindNext);
    send_editor(&mut state, editing::EditorMessage::FindNext);
    assert_eq!(state.editor.selection().as_deref(), Some("Cat"));
    send_editor(&mut state, editing::EditorMessage::ToggleCase);
    assert_eq!(
        state
            .editing
            .find
            .as_ref()
            .expect("find bar")
            .matches
            .found
            .len(),
        2
    );
    send_editor(&mut state, editing::EditorMessage::ToggleCase);
    send_editor(
        &mut state,
        editing::EditorMessage::ReplaceText("dog".to_owned()),
    );
    send_editor(&mut state, editing::EditorMessage::ReplaceAll);
    assert!(
        state.editor.text().ends_with("dog dog dog"),
        "{}",
        state.editor.text()
    );
    assert_eq!(state.message, "replaced 3 matches");
    assert_eq!(draft_source(&state), Some(state.editor.text()));
    send_editor(&mut state, editing::EditorMessage::Undo);
    assert_eq!(state.editor.text(), typed);
}

#[test]
fn link_completion_offers_vault_titles_and_inserts_the_chosen_one() {
    let (_temp, mut state) = demo_state();
    assert!(state.index.is_some(), "the boot read indexes the vault");
    move_to_end(&mut state);
    type_into_editor(&mut state, "See [[Be");
    let completion = state.editing.completion.as_ref().expect("completion");
    let titles: Vec<&str> = completion
        .candidates
        .iter()
        .map(|candidate| candidate.title.as_str())
        .collect();
    assert_eq!(titles, vec!["Beta"]);
    send_editor(&mut state, editing::EditorMessage::AcceptCompletion);
    assert!(
        state.editor.text().ends_with("See [[Beta]]"),
        "{}",
        state.editor.text()
    );
    assert!(state.editing.completion.is_none());
    assert_eq!(draft_source(&state), Some(state.editor.text()));
    send_editor(&mut state, editing::EditorMessage::Undo);
    assert!(
        state.editor.text().ends_with("See [[Be"),
        "{}",
        state.editor.text()
    );
    // A caret move away closes an open completion.
    type_into_editor(&mut state, "t");
    assert!(state.editing.completion.is_some());
    let _ = update(
        &mut state,
        Message::Edit(iced::widget::text_editor::Action::Move(
            iced::widget::text_editor::Motion::DocumentStart,
        )),
    );
    assert!(state.editing.completion.is_none());
}

#[test]
fn a_preview_checkbox_toggles_its_source_line_as_an_undoable_draft_edit() {
    let (_temp, mut state) = demo_state();
    move_to_end(&mut state);
    type_into_editor(&mut state, "* [ ] ship it");
    let task = |state: &State| {
        state.preview.iter().find_map(|block| {
            if let mneme_desktop::preview::Block::List { items, .. } = block {
                items[0].task
            } else {
                None
            }
        })
    };
    let open = task(&state).expect("checklist item");
    assert!(!open.is_done);
    send_editor(&mut state, editing::EditorMessage::ToggleTask(open.line));
    assert!(
        state.editor.text().ends_with("* [x] ship it"),
        "{}",
        state.editor.text()
    );
    assert!(task(&state).expect("checklist item").is_done);
    assert_eq!(draft_source(&state), Some(state.editor.text()));
    send_editor(&mut state, editing::EditorMessage::Undo);
    assert!(state.editor.text().ends_with("* [ ] ship it"));
    send_editor(&mut state, editing::EditorMessage::ToggleTask(0));
    assert_eq!(state.message, "line 1 is not a checklist item");
}

#[test]
fn autosave_commits_a_draft_only_after_input_pauses() {
    let (_temp, mut state) = demo_state();
    let revision = state
        .controller
        .as_ref()
        .expect("controller")
        .state()
        .revision;
    move_to_end(&mut state);
    type_into_editor(&mut state, "autosaved");
    // Three ticks are 1.5 s of quiet: still typing as far as autosave knows.
    for _ in 0..3 {
        send_editor(&mut state, editing::EditorMessage::AutosaveTick);
    }
    assert!(draft_source(&state).is_some(), "typing has not paused yet");
    // An edit restarts the pause.
    type_into_editor(&mut state, "!");
    for _ in 0..3 {
        send_editor(&mut state, editing::EditorMessage::AutosaveTick);
    }
    assert!(
        draft_source(&state).is_some(),
        "the edit restarted the pause"
    );
    send_editor(&mut state, editing::EditorMessage::AutosaveTick);
    let document = state.controller.as_ref().expect("controller").state();
    assert!(document.draft.is_none(), "the idle draft was committed");
    assert_ne!(document.revision, revision);
    assert!(document.source.ends_with("autosaved!"));
}

#[test]
fn autosave_holds_a_draft_based_on_an_older_revision() {
    let (_temp, mut state) = demo_state();
    move_to_end(&mut state);
    type_into_editor(&mut state, "mine");
    // Another writer commits the note, so this draft is based on an old revision.
    let document = state
        .controller
        .as_ref()
        .expect("controller")
        .state()
        .document;
    let vault = state.vault.clone().expect("vault");
    let mut other = vault.open_note(document).expect("other controller");
    other.set_draft("= Alpha\n\ntheirs\n").expect("draft");
    other.save_draft().expect("save");
    let _ = update(&mut state, Message::Refresh);
    for _ in 0..4 {
        send_editor(&mut state, editing::EditorMessage::AutosaveTick);
    }
    assert!(draft_source(&state).is_some(), "a stale draft is not saved");
    assert_eq!(
        state.editing.autosave_status,
        mneme_notes::editing::autosave::Hold::Stale.reason()
    );
}

#[test]
fn the_source_highlighter_resumes_block_state_from_a_changed_line() {
    use iced::advanced::text::Highlighter as _;
    let (_temp, state) = demo_state();
    let categories = |highlighter: &mut editing::SourceHighlighter, line: &str| {
        highlighter
            .highlight_line(line)
            .map(|(_, category)| category)
            .collect::<Vec<_>>()
    };
    let mut highlighter = editing::SourceHighlighter::new(&editing::source_settings(
        &state,
        mneme_notes::Format::AsciiDoc,
    ));
    let verbatim = vec![mneme_notes::editing::highlight::Category::Verbatim];
    assert_eq!(
        categories(&mut highlighter, "----"),
        vec![mneme_notes::editing::highlight::Category::Delimiter]
    );
    assert_eq!(categories(&mut highlighter, "*code*"), verbatim);
    let _ = categories(&mut highlighter, "----");
    assert_eq!(
        categories(&mut highlighter, "*strong*"),
        vec![mneme_notes::editing::highlight::Category::Strong]
    );
    // An edit on line 1 rehighlights from the state that line started in.
    highlighter.change_line(1);
    assert_eq!(highlighter.current_line(), 1);
    assert_eq!(categories(&mut highlighter, "*code*"), verbatim);
    // A change past the highlighted lines resumes from the last known state.
    highlighter.change_line(99);
    assert_eq!(highlighter.current_line(), 2);
    // Opening a Markdown note restarts from its first line in Markdown, where
    // `----` is a rule and a backtick fence opens verbatim text.
    highlighter.update(&editing::source_settings(
        &state,
        mneme_notes::Format::Markdown,
    ));
    assert_eq!(highlighter.current_line(), 0);
    assert_eq!(
        categories(&mut highlighter, "```"),
        vec![mneme_notes::editing::highlight::Category::Delimiter]
    );
    assert_eq!(categories(&mut highlighter, "*code*"), verbatim);
    let _ = categories(&mut highlighter, "```");
    assert_eq!(
        categories(&mut highlighter, "*em* **strong**"),
        vec![
            mneme_notes::editing::highlight::Category::Emphasis,
            mneme_notes::editing::highlight::Category::Strong
        ]
    );
}
