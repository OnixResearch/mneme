//! Shell tests for the rendered view's parts, and for pasting and dropping
//! into them.

use super::*;

/// A Markdown note with front matter, a title, paragraphs around fenced code
/// with a blank line inside, and a list.
const PARTS_SOURCE: &str = "---\nstatus: todo\n---\n# Parts\n\nFirst paragraph.\n\n```\ncode\n\nmore code\n```\n\n- one\n- two\n\nLast paragraph.\n";

/// The shell with the parts note open in the rendered view.
fn parts_state() -> (tempfile::TempDir, State) {
    let (temp, _) = demo_state();
    let vault = mneme_desktop::notes::Vault::open(
        temp.path(),
        "ui-test",
        parse_scope("project:cedar").expect("scope"),
    );
    let document = vault
        .create_note("Parts", mneme_notes::Format::Markdown)
        .expect("note");
    let mut controller = vault.open_note(document).expect("open");
    controller.set_draft(PARTS_SOURCE).expect("draft");
    controller.save_draft().expect("save");
    let state = State::new(Config {
        workspace: temp.path().to_path_buf(),
        scope: parse_scope("project:cedar").expect("scope"),
        document: Some(document),
        is_folder: false,
        settings: None,
    });
    assert_eq!(state.editing.writing, editing::Writing::Rendered);
    (temp, state)
}

fn part_action(state: &mut State, action: iced::widget::text_editor::Action) {
    let _ = update(
        state,
        Message::Editor(editing::EditorMessage::PartAction(action)),
    );
}

fn type_into_part(state: &mut State, text: &str) {
    for character in text.chars() {
        let edit = if character == '\n' {
            iced::widget::text_editor::Edit::Enter
        } else {
            iced::widget::text_editor::Edit::Insert(character)
        };
        part_action(state, iced::widget::text_editor::Action::Edit(edit));
    }
}

fn open_lines(state: &State) -> Option<std::ops::Range<usize>> {
    state.editing.active_part.clone()
}

#[test]
fn editing_a_rendered_part_changes_only_its_lines() {
    let (_temp, mut state) = parts_state();
    let lines: Vec<std::ops::Range<usize>> = state
        .preview_parts
        .iter()
        .map(|part| part.lines.clone())
        .collect();
    assert_eq!(lines, vec![0..3, 3..4, 5..6, 7..12, 13..15, 16..17]);
    edit_part(&mut state, 2);
    assert_eq!(open_lines(&state), Some(5..6));
    assert_eq!(state.editing.part_editor.text(), "First paragraph.");
    type_into_part(&mut state, " More.");
    let expected = PARTS_SOURCE.replace("First paragraph.", "First paragraph. More.");
    assert_eq!(state.editor.text(), expected);
    assert_eq!(
        state.controller.as_ref().expect("note").draft_source(),
        expected,
        "the edit is the note's draft"
    );
    assert_eq!(open_lines(&state), Some(5..6));
    assert_eq!(state.editing.part_editor.text(), "First paragraph. More.");
    edit_part(&mut state, 3);
    assert_eq!(
        state.editing.part_editor.text(),
        "```\ncode\n\nmore code\n```",
        "fenced code opens whole, blank line included"
    );
}

#[test]
fn undo_restores_edits_in_two_parts_newest_first() {
    let (_temp, mut state) = parts_state();
    edit_part(&mut state, 2);
    type_into_part(&mut state, "A");
    edit_part(&mut state, 5);
    type_into_part(&mut state, "B");
    let undo = |state: &mut State| {
        let _ = update(state, Message::Editor(editing::EditorMessage::Undo));
    };
    undo(&mut state);
    assert_eq!(
        state.editor.text(),
        PARTS_SOURCE.replace("First paragraph.", "First paragraph.A")
    );
    assert_eq!(
        open_lines(&state),
        Some(16..17),
        "the open part follows the caret"
    );
    undo(&mut state);
    assert_eq!(state.editor.text(), PARTS_SOURCE);
    assert_eq!(open_lines(&state), Some(5..6));
}

#[test]
fn arrows_leave_a_part_at_its_edges() {
    let (_temp, mut state) = parts_state();
    let arrow = |motion| iced::widget::text_editor::Action::Move(motion);
    edit_part(&mut state, 2);
    part_action(&mut state, arrow(iced::widget::text_editor::Motion::Down));
    assert_eq!(open_lines(&state), Some(7..12), "down past the last line");
    assert_eq!(state.editing.part_editor.cursor().position.line, 0);
    part_action(&mut state, arrow(iced::widget::text_editor::Motion::Down));
    assert_eq!(open_lines(&state), Some(7..12), "down inside the part");
    part_action(&mut state, arrow(iced::widget::text_editor::Motion::Up));
    part_action(&mut state, arrow(iced::widget::text_editor::Motion::Up));
    assert_eq!(open_lines(&state), Some(5..6), "up past the first line");
    part_action(&mut state, arrow(iced::widget::text_editor::Motion::Up));
    assert_eq!(open_lines(&state), Some(3..4), "the title opens too");
    assert_eq!(state.editor.text(), PARTS_SOURCE, "moving never edits");
}

#[test]
fn a_blank_line_opens_on_its_own_and_writing_there_makes_a_new_part() {
    let (_temp, mut state) = parts_state();
    edit_part(&mut state, 5);
    type_into_part(&mut state, "\n");
    assert_eq!(
        open_lines(&state),
        Some(17..18),
        "a new blank line opens alone"
    );
    type_into_part(&mut state, "\nNew part");
    assert!(
        state
            .editor
            .text()
            .ends_with("Last paragraph.\n\nNew part\n"),
        "{:?}",
        state.editor.text()
    );
    assert_eq!(open_lines(&state), Some(18..19));
    assert_eq!(
        state.preview_parts.last().map(|part| part.lines.clone()),
        Some(18..19)
    );
}

#[test]
fn escape_closes_the_part_and_the_source_view_keeps_the_caret() {
    let (_temp, mut state) = parts_state();
    edit_part(&mut state, 2);
    let _ = update(&mut state, Message::Escape);
    assert_eq!(open_lines(&state), None);
    let _ = update(&mut state, Message::ToggleSource);
    assert_eq!(state.editing.writing, editing::Writing::Source);
    assert_eq!(state.message, "editing the source");
    assert_eq!(open_lines(&state), None);
    let _ = update(&mut state, Message::ToggleSource);
    assert_eq!(state.editing.writing, editing::Writing::Rendered);
    assert_eq!(
        open_lines(&state),
        Some(5..6),
        "the rendered view opens the part that holds the caret"
    );
}

#[test]
fn finding_text_opens_the_part_that_holds_it() {
    let (_temp, mut state) = parts_state();
    let _ = update(
        &mut state,
        Message::Editor(editing::EditorMessage::OpenFind),
    );
    let _ = update(
        &mut state,
        Message::Editor(editing::EditorMessage::FindQuery("more code".to_owned())),
    );
    assert_eq!(open_lines(&state), Some(7..12));
    assert_eq!(
        state.editing.part_editor.selection().as_deref(),
        Some("more code"),
        "the match is selected in the part"
    );
}

#[test]
fn writing_below_the_last_part_starts_a_new_part() {
    let (_temp, mut state) = parts_state();
    let _ = update(&mut state, Message::Editor(editing::EditorMessage::EditEnd));
    assert_eq!(
        open_lines(&state),
        Some(17..18),
        "the empty last line opens"
    );
    assert_eq!(
        state.editor.text(),
        PARTS_SOURCE,
        "opening alone edits nothing"
    );
    type_into_part(&mut state, "Tail");
    assert!(
        state.editor.text().ends_with("Last paragraph.\n\nTail"),
        "{:?}",
        state.editor.text()
    );
    assert_eq!(
        state.preview_parts.last().map(|part| part.lines.clone()),
        Some(18..19)
    );
    assert_eq!(open_lines(&state), Some(18..19));
}

/// A one-pixel PNG file in `folder`.
fn png_file(folder: &std::path::Path, name: &str) -> std::path::PathBuf {
    let path = folder.join(name);
    let bytes =
        mneme_desktop::notes::intake::transfer::png(1, 1, &[200, 30, 30, 255]).expect("png");
    std::fs::write(&path, bytes).expect("png file");
    path
}

#[test]
fn dropped_images_attach_in_order_after_the_open_part_as_one_edit() {
    let (temp, mut state) = parts_state();
    let first = png_file(temp.path(), "Beds.png");
    let second = png_file(temp.path(), "Fence.PNG");
    edit_part(&mut state, 2);
    // Files dropped while a command runs wait for it.
    state.work.command.instruction = Some(commands::CommandInstruction::Document(
        commands::DocumentInstruction::SaveDraft,
    ));
    let _ = update(&mut state, Message::FileDropped(first));
    let _ = update(&mut state, Message::FileDropped(second));
    assert_eq!(state.attachments.queue.len(), 2);
    assert_eq!(state.editor.text(), PARTS_SOURCE, "nothing is attached yet");
    state.work.command.instruction = None;
    let _ = start_queued_images(&mut state);
    assert!(state.attachments.queue.is_empty());
    let source = state.editor.text();
    let beds = source.find("![Beds](mneme-image:").expect("first image");
    let fence = source.find("![Fence](mneme-image:").expect("second image");
    let paragraph = source.find("First paragraph.").expect("paragraph");
    let code = source.find("```").expect("code");
    assert!(
        paragraph < beds,
        "the images follow the open paragraph: {source:?}"
    );
    assert!(beds < fence, "the images keep their order: {source:?}");
    assert!(
        fence < code,
        "the images come before the next part: {source:?}"
    );
    assert_eq!(state.editing.active_part, None, "the images show rendered");
    let _ = update(&mut state, Message::Editor(editing::EditorMessage::Undo));
    assert_eq!(state.editor.text(), PARTS_SOURCE, "one undo removes both");
}

#[test]
fn a_dropped_note_file_from_elsewhere_becomes_a_new_note() {
    let (temp, mut state) = parts_state();
    let outside = tempfile::tempdir().expect("outside");
    let path = outside.path().join("Ideas.md");
    std::fs::write(&path, "# Ideas\n\nGrow squash.\n").expect("note file");
    let _ = update(&mut state, Message::FileDropped(path.clone()));
    let document = state.controller.as_ref().expect("opened").state();
    assert_eq!(document.title, "Ideas");
    assert_eq!(document.source, "# Ideas\n\nGrow squash.\n");
    let document_id = document.document;
    assert!(temp.path().exists());
    let _ = update(
        &mut state,
        Message::FileDropped(outside.path().join("report.zip")),
    );
    assert!(state.message.contains("report.zip"), "{}", state.message);
    assert_eq!(
        state
            .controller
            .as_ref()
            .expect("note unchanged")
            .state()
            .document,
        document_id
    );
    assert!(
        state.attachments.queue.is_empty(),
        "unsupported input entered the attachment queue"
    );
}

/// With no note open only a paste no field captured takes in the clipboard:
/// a focused field's own paste, auto-repeat and Ctrl+Alt+V import nothing.
#[test]
fn only_an_uncaptured_paste_key_takes_in_the_clipboard() {
    let press = |modifiers: iced::keyboard::Modifiers, is_repeat: bool| {
        iced::Event::Keyboard(iced::keyboard::Event::KeyPressed {
            key: iced::keyboard::Key::Character("v".into()),
            modified_key: iced::keyboard::Key::Character("v".into()),
            physical_key: iced::keyboard::key::Physical::Code(iced::keyboard::key::Code::KeyV),
            location: iced::keyboard::Location::Standard,
            modifiers,
            text: None,
            repeat: is_repeat,
        })
    };
    let window = iced::window::Id::unique();
    let command = iced::keyboard::Modifiers::COMMAND;
    let ignored = iced::event::Status::Ignored;
    assert!(matches!(
        uncaptured_paste(press(command, false), ignored, window),
        Some(Message::Editor(editing::EditorMessage::Paste))
    ));
    let refused = [
        uncaptured_paste(press(command, false), iced::event::Status::Captured, window),
        uncaptured_paste(press(command, true), ignored, window),
        uncaptured_paste(
            press(command | iced::keyboard::Modifiers::ALT, false),
            ignored,
            window,
        ),
        uncaptured_paste(
            press(iced::keyboard::Modifiers::empty(), false),
            ignored,
            window,
        ),
    ];
    assert!(refused.iter().all(Option::is_none));
}

#[test]
fn a_pasted_image_attaches_and_pasted_text_goes_into_the_open_part() {
    let (_temp, mut state) = parts_state();
    let png = mneme_desktop::notes::intake::transfer::png(1, 1, &[0, 0, 0, 255]).expect("png");
    let _ = editing::paste_held(
        &mut state,
        Ok(Some(mneme_desktop::notes::intake::transfer::Held::Image(
            png,
        ))),
    );
    assert!(
        state.editor.text().contains("![Pasted image](mneme-image:"),
        "{:?}",
        state.editor.text()
    );
    edit_part(&mut state, 2);
    let _ = update(
        &mut state,
        Message::Editor(editing::EditorMessage::PasteText(Some(" More.".to_owned()))),
    );
    assert_eq!(state.editing.part_editor.text(), "First paragraph. More.");
}

#[test]
fn definition_marker_does_not_capture_backlink() {
    let source = "[^cite]: source text\n\nRead this [^cite].";
    let marker = "[^cite]";
    let offset = footnote_source_offset(source, marker).expect("reference marker");
    assert_eq!(&source[offset..offset + marker.len()], marker);
    assert_eq!(source[..offset].matches('\n').count(), 2);
}
