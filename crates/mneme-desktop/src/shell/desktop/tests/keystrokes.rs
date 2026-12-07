//! Shell tests for the keyboard: typing in the source editor (undo, find and
//! replace, link completion, checklist toggles, autosave and highlighting),
//! and reviewing and correcting recognized media text, with reads and
//! corrections that belong to another note and saves that do not commit.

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
        &state.editor,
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
        &state.editor,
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

#[test]
fn the_source_highlighter_opens_front_matter_only_when_it_closes() {
    use iced::advanced::text::Highlighter as _;
    use mneme_notes::editing::highlight::Category;
    let (_temp, state) = demo_state();
    let first_categories = |text: &str| {
        let content = editing::EditorText::with_text(text);
        let mut highlighter = editing::SourceHighlighter::new(&editing::source_settings(
            &state,
            mneme_notes::Format::Markdown,
            &content,
        ));
        text.lines()
            .map(|line| {
                highlighter
                    .highlight_line(line)
                    .map(|(_, category)| category)
                    .next()
            })
            .collect::<Vec<_>>()
    };
    // Without a closer the outline and the preview read the heading as body.
    assert_eq!(
        first_categories("---\n# Heading\nbody"),
        vec![Some(Category::Delimiter), Some(Category::Title), None]
    );
    assert_eq!(
        first_categories("---\n# Heading\n---\nbody"),
        vec![
            Some(Category::Delimiter),
            Some(Category::Attribute),
            Some(Category::Delimiter),
            None
        ]
    );
}

#[test]
fn the_kept_front_matter_answer_follows_every_edit() {
    use iced::widget::text_editor::{Action, Cursor, Edit, Position};
    let markdown = mneme_notes::Format::Markdown;
    let open = mneme_notes::editing::highlight::LineState::start(markdown);
    let unclosed = mneme_notes::editing::highlight::LineState::without_front_matter(markdown);
    let mut text = editing::EditorText::with_text("---\n# Heading\nbody");
    assert_eq!(text.first_line_state(markdown), unclosed);
    // A caret move keeps the text, and the answer stays right.
    text.move_to(Cursor {
        position: Position { line: 2, column: 4 },
        selection: None,
    });
    text.perform(Action::Move(iced::widget::text_editor::Motion::End));
    assert_eq!(text.first_line_state(markdown), unclosed);
    text.perform(Action::Edit(Edit::Paste(std::sync::Arc::new(
        "\n---".to_owned(),
    ))));
    assert_eq!(
        text.first_line_state(markdown),
        open,
        "typing the closer opens the front matter"
    );
    text.perform(Action::Edit(Edit::Backspace));
    assert_eq!(text.first_line_state(markdown), unclosed);
}

#[test]
fn a_media_read_or_correction_for_another_note_never_reaches_the_open_one() {
    let (_temp, mut state) = demo_state();
    let alpha = state
        .controller
        .as_ref()
        .expect("controller")
        .state()
        .document;
    let beta = state
        .notes
        .iter()
        .find(|note| note.title == "Beta")
        .expect("beta")
        .document;
    let _ = update(&mut state, Message::SetContextTab(ContextTab::Media));
    let revision = state.media.review.as_ref().expect("alpha's media").revision;
    assert_eq!(
        state.media.review.as_ref().map(|review| review.document),
        Some(alpha)
    );
    // A read that finishes for another note is dropped.
    editing::media::apply_review(
        &mut state,
        Ok(mneme_desktop::model::media::Review {
            document: beta,
            revision,
            media: Vec::new(),
        }),
    );
    assert_eq!(
        state.media.review.as_ref().map(|review| review.document),
        Some(alpha)
    );
    // A correction being written does not survive opening another note.
    state.media.edit = Some(editing::media::Edit {
        document: alpha,
        capture: mneme_core::SourcePin::new(
            mneme_core::RecordId::from_bytes([1; 16]),
            mneme_core::RevisionId::from_bytes([1; 16]),
        ),
        text: mneme_core::SourcePin::new(
            mneme_core::RecordId::from_bytes([2; 16]),
            mneme_core::RevisionId::from_bytes([2; 16]),
        ),
        segment: 0,
        span: mneme_core::SourceSpan::new(0, 6).expect("span"),
        location: None,
        is_detached: false,
        started_from: "unsaved".to_owned(),
        buffer: "unsaved".to_owned(),
    });
    let _ = update(&mut state, Message::OpenNote(beta));
    assert!(state.media.edit.is_none());
    assert_eq!(
        state.media.review.as_ref().map(|review| review.document),
        Some(beta)
    );
}

/// A review of the open note with one audio memo whose selected text, at
/// `text`, has two aligned passages.
/// One passage of a memo: its span, words and ticks.
type Passage<'a> = ((u64, u64), &'a str, (u64, u64));

const MEMO: [Passage<'static>; 2] = [
    ((0, 15), "we picked sqlite", (1000, 4000)),
    ((17, 26), "then lunch", (4000, 6500)),
];

fn memo_review(state: &State, text: mneme_core::SourcePin) -> mneme_desktop::model::media::Review {
    memo_review_with(state, text, &MEMO)
}

/// A review of the open note with one audio memo whose selected text, at
/// `text`, has `passages`.
fn memo_review_with(
    state: &State,
    text: mneme_core::SourcePin,
    passages: &[Passage<'_>],
) -> mneme_desktop::model::media::Review {
    let review = state.media.review.as_ref().expect("the note's media");
    let time_base = mneme_core::TimeBase::new(1, 1000).expect("time base");
    let segment =
        |(start, end), words: &str, (start_tick, end_tick)| mneme_desktop::model::media::Segment {
            span: mneme_core::SourceSpan::new(start, end).expect("span"),
            text: words.to_owned(),
            location: Some(mneme_core::MediaLocation::Audio {
                start_tick,
                end_tick,
                time_base,
                channel: 0,
            }),
            block: None,
        };
    mneme_desktop::model::media::Review {
        document: review.document,
        revision: review.revision,
        media: vec![mneme_desktop::model::media::Medium {
            kind: mneme_notes::linking::media::Medium::Audio,
            pin: mneme_core::SourcePin::new(
                mneme_core::RecordId::from_bytes([1; 16]),
                mneme_core::RevisionId::from_bytes([1; 16]),
            ),
            original: mneme_desktop::model::media::Original::Retained,
            media_type: Some("audio/wav".to_owned()),
            extent: None,
            frame: None,
            selected: vec![mneme_desktop::model::media::Text {
                pin: text,
                content: Ok(passages
                    .iter()
                    .map(|(_, words, _)| *words)
                    .collect::<Vec<_>>()
                    .join("\n")),
                is_corrected: false,
                is_alignment_invalidated: false,
                segments: passages
                    .iter()
                    .map(|(span, words, ticks)| segment(*span, words, *ticks))
                    .collect(),
                model: "fixture".to_owned(),
                covers: mneme_core::CapturePart::Whole,
                coverage: (1, 1),
                provenance: "fixture".to_owned(),
                telemetry: Vec::new(),
                page: None,
                machine_output: None,
            }],
            alternatives: Vec::new(),
        }],
    }
}

fn memo_text(revision: u8) -> mneme_core::SourcePin {
    mneme_core::SourcePin::new(
        mneme_core::RecordId::from_bytes([2; 16]),
        mneme_core::RevisionId::from_bytes([revision; 16]),
    )
}

/// The message an Alt chord sends under the default keymap.
fn alt(state: &State, key: &str) -> Message {
    navigation::chords::shortcut_for_keymap(
        &key_event(
            iced::keyboard::Key::Character(key.into()),
            iced::keyboard::Modifiers::ALT,
        ),
        &state.keymap,
        false,
    )
    .expect("media chord")
}

/// Press an Alt chord.
fn press(state: &mut State, key: &str) {
    let message = alt(state, key);
    let _ = update(state, message);
}

#[test]
fn the_keyboard_moves_to_a_passage_and_opens_its_correction() {
    let (_temp, mut state) = demo_state();
    let _ = update(&mut state, Message::SetContextTab(ContextTab::Media));
    state.media.review = Some(memo_review(&state, memo_text(2)));
    // Before a passage is focused there is nothing to correct.
    press(&mut state, "e");
    assert!(state.media.edit.is_none());
    assert_eq!(state.media.message, "move to a recognized passage first");
    press(&mut state, ".");
    press(&mut state, ".");
    press(&mut state, "e");
    let edit = state
        .media
        .edit
        .as_ref()
        .expect("a correction of the focused passage");
    assert_eq!((edit.segment, edit.buffer.as_str()), (1, "then lunch"));
    // Stepping back past the first passage stays on it.
    press(&mut state, ",");
    press(&mut state, ",");
    press(&mut state, "e");
    let edit = state
        .media
        .edit
        .as_ref()
        .expect("a correction of the first passage");
    assert_eq!(
        (edit.segment, edit.buffer.as_str()),
        (0, "we picked sqlite")
    );
}

#[test]
fn the_focus_follows_a_corrected_passage_into_its_new_revision() {
    let (_temp, mut state) = demo_state();
    let _ = update(&mut state, Message::SetContextTab(ContextTab::Media));
    state.media.review = Some(memo_review(&state, memo_text(2)));
    press(&mut state, ".");
    press(&mut state, ".");
    // The read after a correction shows the text at a new revision.
    let corrected = memo_review(&state, memo_text(3));
    editing::media::apply_review(&mut state, Ok(corrected));
    press(&mut state, "e");
    let edit = state
        .media
        .edit
        .as_ref()
        .expect("the focused passage opens");
    assert_eq!((edit.text, edit.segment), (memo_text(3), 1));
}

#[test]
fn a_correction_saved_while_another_command_runs_is_kept() {
    let (_temp, mut state) = demo_state();
    let _ = update(&mut state, Message::SetContextTab(ContextTab::Media));
    state.media.review = Some(memo_review(&state, memo_text(2)));
    press(&mut state, ".");
    press(&mut state, "e");
    let _ = update(
        &mut state,
        Message::Media(editing::media::Event::EditChanged(
            "we picked postgres".to_owned(),
        )),
    );
    state.work.command.instruction = Some(commands::CommandInstruction::Note(
        commands::NoteInstruction::Review(commands::ReviewInstruction::ResolveComment(
            mneme_core::RecordId::from_bytes([9; 16]),
        )),
    ));
    let _ = update(&mut state, Message::Media(editing::media::Event::SaveEdit));
    let edit = state
        .media
        .edit
        .as_ref()
        .expect("the typed correction is kept");
    assert_eq!(edit.buffer, "we picked postgres");
    assert!(
        state
            .media
            .failure
            .as_deref()
            .is_some_and(|reason| reason.ends_with("must finish before it can be saved.")),
        "{:?}",
        state.media.failure
    );
}

#[test]
fn a_media_chord_with_the_tab_hidden_only_shows_the_tab() {
    let (_temp, mut state) = demo_state();
    let _ = update(&mut state, Message::SetContextTab(ContextTab::Media));
    state.media.review = Some(memo_review(&state, memo_text(2)));
    press(&mut state, ".");
    let _ = update(&mut state, Message::SetContextTab(ContextTab::Links));
    press(&mut state, "e");
    assert_eq!(state.context_tab, ContextTab::Media);
    assert!(state.media.edit.is_none(), "no editor opened off screen");
}

/// Open the correction of the memo's second passage and type into it.
fn typed_correction(state: &mut State, typed: &str) {
    let _ = update(state, Message::SetContextTab(ContextTab::Media));
    state.media.review = Some(memo_review(state, memo_text(2)));
    press(state, ".");
    press(state, ".");
    press(state, "e");
    let _ = update(
        state,
        Message::Media(editing::media::Event::EditChanged(typed.to_owned())),
    );
}

#[test]
fn a_correction_being_typed_follows_its_text_into_a_new_revision() {
    let (_temp, mut state) = demo_state();
    typed_correction(&mut state, "then dinner");
    // Someone else corrected the text: a newer read shows a new revision.
    let newer = memo_review(&state, memo_text(3));
    editing::media::apply_review(&mut state, Ok(newer));
    let edit = state.media.edit.as_ref().expect("the correction is kept");
    assert_eq!((edit.text, edit.segment), (memo_text(3), 1));
    assert_eq!(edit.buffer, "then dinner");
    assert!(!edit.is_detached, "it is drawn on its passage");
}

#[test]
fn a_moved_passage_is_found_by_where_it_lies_on_the_original() {
    let (_temp, mut state) = demo_state();
    typed_correction(&mut state, "then dinner");
    // A correction emptied the first passage: the second is now first.
    let newer = memo_review_with(
        &state,
        memo_text(3),
        &[((0, 9), "then lunch", (4000, 6500))],
    );
    editing::media::apply_review(&mut state, Ok(newer));
    let edit = state.media.edit.as_ref().expect("the correction is kept");
    let expected_span = mneme_core::SourceSpan::new(0, 9).expect("span");
    assert_eq!((edit.segment, edit.span), (0, expected_span));
    let focus = state.media.focus.as_ref().expect("focus");
    assert_eq!(focus.segment, Some((memo_text(3), 0)));
}

#[test]
fn a_correction_whose_passage_is_gone_is_kept_but_not_saved() {
    let (_temp, mut state) = demo_state();
    typed_correction(&mut state, "then dinner");
    let newer = memo_review_with(
        &state,
        memo_text(3),
        &[((0, 15), "we picked sqlite", (1000, 4000))],
    );
    editing::media::apply_review(&mut state, Ok(newer));
    let edit = state.media.edit.as_ref().expect("the typed text is kept");
    assert!(edit.is_detached);
    let _ = update(&mut state, Message::Media(editing::media::Event::SaveEdit));
    assert!(
        state.work.command.instruction.is_none(),
        "nothing was saved"
    );
    assert_eq!(
        state.media.edit.as_ref().map(|edit| edit.buffer.as_str()),
        Some("then dinner")
    );
}

#[test]
fn text_typed_while_a_save_ran_stays_in_the_editor() {
    let (_temp, mut state) = demo_state();
    typed_correction(&mut state, "then dinner");
    let edit = state.media.edit.clone().expect("edit");
    let saved = commands::CommandInstruction::Note(commands::NoteInstruction::Review(
        commands::ReviewInstruction::CorrectRecognition(mneme_desktop::model::media::SegmentEdit {
            capture: edit.capture,
            text: edit.text,
            segment: edit.segment,
            span: edit.span,
            replacement: "then din".to_owned(),
        }),
    ));
    editing::media::committed(&mut state, Some(&saved));
    assert!(
        state.media.edit.is_some(),
        "the newer typing is not discarded"
    );
}

#[test]
fn a_failed_correction_is_kept_and_another_notes_failure_is_ignored() {
    let (_temp, mut state) = demo_state();
    typed_correction(&mut state, "then dinner");
    let edit = state.media.edit.clone().expect("edit");
    let failed = |capture| {
        commands::CommandInstruction::Note(commands::NoteInstruction::Review(
            commands::ReviewInstruction::ChooseRecognition {
                capture,
                alternative: memo_text(9),
                selected: Vec::new(),
            },
        ))
    };
    let elsewhere = mneme_core::SourcePin::new(
        mneme_core::RecordId::from_bytes([7; 16]),
        mneme_core::RevisionId::from_bytes([7; 16]),
    );
    let _ = editing::media::not_committed(&mut state, Some(&failed(elsewhere)), "conflict");
    assert_eq!(
        state.media.failure, None,
        "another note's failure stays there"
    );
    let _ = editing::media::not_committed(&mut state, Some(&failed(edit.capture)), "conflict");
    assert_eq!(
        state.media.failure.as_deref(),
        Some("The choice was not saved: conflict")
    );
    assert!(state.media.edit.is_some());
}

#[test]
fn a_citation_placed_after_the_reader_moved_on_opens_nothing() {
    let (_temp, mut state) = demo_state();
    let alpha = state
        .controller
        .as_ref()
        .expect("controller")
        .state()
        .document;
    let capture = mneme_core::SourcePin::new(
        mneme_core::RecordId::from_bytes([5; 16]),
        mneme_core::RevisionId::from_bytes([5; 16]),
    );
    let resolved = |request| {
        Message::Media(editing::media::Event::CitationResolved {
            request,
            outcome: Ok(Some((
                capture,
                mneme_core::MediaLocation::Audio {
                    start_tick: 0,
                    end_tick: 10,
                    time_base: mneme_core::TimeBase::new(1, 1000).expect("time base"),
                    channel: 0,
                },
            ))),
        })
    };
    // No placement was requested, or an older one: the answer is dropped.
    let _ = update(&mut state, resolved(1));
    assert_eq!(
        state
            .controller
            .as_ref()
            .map(|controller| controller.state().document),
        Some(alpha)
    );
    assert!(!state.message.contains("references the cited original"));
}

#[test]
fn a_newer_citation_is_not_lost_to_an_older_answer() {
    let (_temp, mut state) = demo_state();
    let unreferenced = mneme_core::SourcePin::new(
        mneme_core::RecordId::from_bytes([6; 16]),
        mneme_core::RevisionId::from_bytes([6; 16]),
    );
    let location = mneme_core::MediaLocation::Audio {
        start_tick: 0,
        end_tick: 10,
        time_base: mneme_core::TimeBase::new(1, 1000).expect("time base"),
        channel: 0,
    };
    let click = || {
        Message::Media(editing::media::Event::OpenCitation {
            capture: unreferenced,
            location: Some(location.clone()),
        })
    };
    // Two clicks before either is placed: only the second is current.
    let _ = update(&mut state, click());
    let _ = update(&mut state, click());
    let answer = |request| {
        Message::Media(editing::media::Event::CitationResolved {
            request,
            outcome: Ok(None),
        })
    };
    let _ = update(&mut state, answer(1));
    assert!(
        state.message.contains("placing the citation"),
        "{}",
        state.message
    );
    let _ = update(&mut state, answer(2));
    assert!(
        state.message.contains("references the cited original"),
        "{}",
        state.message
    );
}

#[test]
fn a_save_answered_after_a_reread_still_closes_its_editor() {
    let (_temp, mut state) = demo_state();
    typed_correction(&mut state, "then dinner");
    let edit = state.media.edit.clone().expect("edit");
    // A read lands first and shows the saved text's new revision.
    let newer = memo_review(&state, memo_text(3));
    editing::media::apply_review(&mut state, Ok(newer));
    let saved = commands::CommandInstruction::Note(commands::NoteInstruction::Review(
        commands::ReviewInstruction::CorrectRecognition(mneme_desktop::model::media::SegmentEdit {
            capture: edit.capture,
            text: edit.text,
            segment: edit.segment,
            span: edit.span,
            replacement: "then dinner".to_owned(),
        }),
    ));
    editing::media::committed(&mut state, Some(&saved));
    assert!(state.media.edit.is_none());
}

#[test]
fn a_failed_read_keeps_the_correction_being_written() {
    let (_temp, mut state) = demo_state();
    typed_correction(&mut state, "then dinner");
    editing::media::apply_review(&mut state, Err("the workspace is busy".to_owned()));
    assert_eq!(
        state.media.edit.as_ref().map(|edit| edit.buffer.as_str()),
        Some("then dinner"),
        "it is drawn detached until the tab can be read again"
    );
}
