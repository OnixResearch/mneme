//! Find/replace, part editing, autosave, paste, and editor widgets.

use super::*;

pub(super) fn open_find(state: &mut State) -> iced::Task<Message> {
    let selected = state
        .editor
        .selection()
        .filter(|text| !text.contains('\n') && !text.is_empty());
    let find = state.editing.find.get_or_insert_with(|| FindBar {
        query: String::new(),
        replacement: String::new(),
        case: mneme_notes::editing::find::Case::Ignored,
        matches: mneme_notes::editing::find::Matches::none(),
        current: None,
        message: String::new(),
    });
    if let Some(selected) = selected {
        find.query = selected;
    }
    let task = search(state, Direction::Here);
    iced::Task::batch([task, iced::widget::operation::focus(FOCUS_FIND)])
}

/// Which match a search selects.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Direction {
    /// The first match at or after the selection's start.
    Here,
    Next,
    Previous,
}

/// Rerun the find bar's query and select a match.
pub(super) fn search(state: &mut State, direction: Direction) -> iced::Task<Message> {
    let source = state.editor.text();
    let cursor = state.editor.cursor();
    let Some(find) = state.editing.find.as_mut() else {
        return iced::Task::none();
    };
    match mneme_notes::editing::find::matches(&source, &find.query, find.case) {
        Ok(matches) => {
            find.message.clear();
            let start = cursor.selection.map_or(cursor.position, |selection| {
                if (selection.line, selection.column)
                    < (cursor.position.line, cursor.position.column)
                {
                    selection
                } else {
                    cursor.position
                }
            });
            let start = caret(start);
            let end = caret(cursor.position);
            find.current = match direction {
                Direction::Here => matches.next_from(start),
                Direction::Next => matches.next_from(mneme_notes::editing::Caret {
                    line: end.line,
                    column: end.column.max(start.column.saturating_add(1)),
                }),
                Direction::Previous => matches.previous_from(start),
            };
            find.matches = matches;
        }
        Err(refusal) => {
            find.matches = mneme_notes::editing::find::Matches::none();
            find.current = None;
            find.message = if find.query.is_empty() {
                String::new()
            } else {
                refusal.reason()
            };
        }
    }
    let selected = find
        .current
        .and_then(|index| find.matches.found.get(index))
        .copied();
    if let Some(found) = selected {
        state.editor.move_to(iced::widget::text_editor::Cursor {
            position: position(found.end),
            selection: Some(position(found.start)),
        });
        if state.editing.writing == Writing::Rendered {
            follow_caret(state);
            return reveal_part(state);
        }
    }
    iced::Task::none()
}

/// The part of the rendered view that holds `line`, or that line alone when
/// it is blank between parts or past the last part.
pub(super) fn part_at(state: &State, line: usize) -> std::ops::Range<usize> {
    state
        .preview_parts
        .iter()
        .find(|part| part.lines.contains(&line))
        .map_or(line..line.saturating_add(1), |part| part.lines.clone())
}

/// The source editor's text of `lines`.
pub(super) fn lines_text(state: &State, lines: &std::ops::Range<usize>) -> String {
    let texts: Vec<String> = lines
        .clone()
        .filter_map(|line| state.editor.line(line).map(|text| text.text.to_string()))
        .collect();
    texts.join("\n")
}

/// A source editor cursor as the part starting at line `start` holds it.
pub(super) fn into_part(
    cursor: iced::widget::text_editor::Cursor,
    start: usize,
) -> iced::widget::text_editor::Cursor {
    let inside =
        |position: iced::widget::text_editor::Position| iced::widget::text_editor::Position {
            line: position.line.saturating_sub(start),
            column: if position.line < start {
                0
            } else {
                position.column
            },
        };
    iced::widget::text_editor::Cursor {
        position: inside(cursor.position),
        selection: cursor.selection.map(inside),
    }
}

/// A part editor cursor as the source editor holds it.
pub(super) fn out_of_part(
    cursor: iced::widget::text_editor::Cursor,
    start: usize,
) -> iced::widget::text_editor::Cursor {
    let outside =
        |position: iced::widget::text_editor::Position| iced::widget::text_editor::Position {
            line: position.line.saturating_add(start),
            column: position.column,
        };
    iced::widget::text_editor::Cursor {
        position: outside(cursor.position),
        selection: cursor.selection.map(outside),
    }
}

/// Open the part that holds the source editor's caret, carrying the caret
/// and selection into it. The part editor is rebuilt when its lines or text
/// changed, and moving to another part ends the open undo step.
pub(in crate::shell::desktop) fn follow_caret(state: &mut State) {
    let cursor = state.editor.cursor();
    let lines = part_at(state, cursor.position.line);
    let text = lines_text(state, &lines);
    let is_same_part = state.editing.active_part.as_ref() == Some(&lines);
    if !is_same_part {
        seal_history(state);
        state.editing.is_appending = false;
    }
    if !is_same_part || state.editing.part_editor.text() != text {
        state.editing.part_editor = EditorText::with_text(&text);
    }
    state
        .editing
        .part_editor
        .move_to(into_part(cursor, lines.start));
    state.editing.active_part = Some(lines);
}

/// Render every part again.
pub(in crate::shell::desktop) fn leave_part(state: &mut State) {
    state.editing.is_appending = false;
    if state.editing.active_part.take().is_some() {
        seal_history(state);
        state.editing.completion = None;
    }
}

/// Scroll the rendered view so the open part is near the top, by its share
/// of the note's lines.
pub(super) fn reveal_part(state: &State) -> iced::Task<Message> {
    let Some(lines) = state.editing.active_part.as_ref() else {
        return iced::Task::none();
    };
    let last = state.editor.line_count().saturating_sub(1).max(1);
    let share = lines.start.min(last) as f32 / last as f32;
    iced::widget::operation::snap_to(
        RENDERED_SCROLL,
        iced::widget::scrollable::RelativeOffset {
            x: None,
            y: Some(share),
        },
    )
}

/// Put the source caret at `line` and `column`, open its part and focus it.
pub(super) fn open_part_at(state: &mut State, line: usize, column: usize) -> iced::Task<Message> {
    state.editor.move_to(iced::widget::text_editor::Cursor {
        position: iced::widget::text_editor::Position { line, column },
        selection: None,
    });
    follow_caret(state);
    iced::widget::operation::focus(FOCUS_EDITOR)
}

/// The byte length of the source editor's line `line`.
pub(super) fn line_length(state: &State, line: usize) -> usize {
    state.editor.line(line).map_or(0, |text| text.text.len())
}

/// Open part `index` of the rendered view with the caret at its end.
pub(super) fn edit_part(state: &mut State, index: usize) -> iced::Task<Message> {
    if !has_editable_note(state) {
        return iced::Task::none();
    }
    let Some(last) = state
        .preview_parts
        .get(index)
        .map(|part| part.lines.end.saturating_sub(1))
    else {
        return iced::Task::none();
    };
    let column = line_length(state, last);
    open_part_at(state, last, column)
}

/// Open the part holding source line `line` with the caret at its end.
pub(super) fn edit_line(state: &mut State, line: usize) -> iced::Task<Message> {
    if !has_editable_note(state) {
        return iced::Task::none();
    }
    let column = line_length(state, line);
    open_part_at(state, line, column)
}

/// Open the note's last line for editing. When that line is empty and the
/// line above it is not, the first edit there adds a blank line first, so
/// what is written below the last part becomes a part of its own.
pub(super) fn edit_end(state: &mut State) -> iced::Task<Message> {
    if !has_editable_note(state) {
        return iced::Task::none();
    }
    let last = state.editor.line_count().saturating_sub(1);
    let column = line_length(state, last);
    let task = open_part_at(state, last, column);
    let is_blank = |line: usize| {
        state
            .editor
            .line(line)
            .is_none_or(|text| text.text.trim().is_empty())
    };
    state.editing.is_appending = last > 0 && is_blank(last) && !is_blank(last - 1);
    task
}

/// Which way a caret motion leaves the open part when it cannot move inside
/// it: `Some(true)` backward, `Some(false)` forward.
pub(super) fn leaving(action: &iced::widget::text_editor::Action) -> Option<bool> {
    let iced::widget::text_editor::Action::Move(motion) = action else {
        return None;
    };
    match motion {
        iced::widget::text_editor::Motion::Up
        | iced::widget::text_editor::Motion::PageUp
        | iced::widget::text_editor::Motion::Left => Some(true),
        iced::widget::text_editor::Motion::Down
        | iced::widget::text_editor::Motion::PageDown
        | iced::widget::text_editor::Motion::Right => Some(false),
        iced::widget::text_editor::Motion::WordLeft
        | iced::widget::text_editor::Motion::WordRight
        | iced::widget::text_editor::Motion::Home
        | iced::widget::text_editor::Motion::End
        | iced::widget::text_editor::Motion::DocumentStart
        | iced::widget::text_editor::Motion::DocumentEnd => None,
    }
}

/// Apply one action of the open part's editor. An edit is performed in the
/// source editor at the same place, through the typing path; a caret motion
/// that cannot move inside the part opens the neighbouring part.
pub(super) fn part_action(
    state: &mut State,
    action: iced::widget::text_editor::Action,
) -> iced::Task<Message> {
    let Some(lines) = state.editing.active_part.clone() else {
        return iced::Task::none();
    };
    if action.is_edit() {
        let cursor = out_of_part(state.editing.part_editor.cursor(), lines.start);
        state.editor.move_to(cursor);
        if std::mem::take(&mut state.editing.is_appending) {
            perform(
                state,
                iced::widget::text_editor::Action::Edit(iced::widget::text_editor::Edit::Enter),
            );
        }
        let task = super::super::handle_edit(state, action);
        follow_caret(state);
        return task;
    }
    let direction = leaving(&action);
    match &action {
        iced::widget::text_editor::Action::Focus => state.editing.is_editor_focused = true,
        iced::widget::text_editor::Action::Blur => state.editing.is_editor_focused = false,
        iced::widget::text_editor::Action::Move(_)
        | iced::widget::text_editor::Action::Select(_)
        | iced::widget::text_editor::Action::SelectWord
        | iced::widget::text_editor::Action::SelectLine
        | iced::widget::text_editor::Action::SelectAll
        | iced::widget::text_editor::Action::Edit(_)
        | iced::widget::text_editor::Action::Click(_)
        | iced::widget::text_editor::Action::Drag(_)
        | iced::widget::text_editor::Action::Scroll { .. } => {}
    }
    let should_close_completion = !matches!(
        action,
        iced::widget::text_editor::Action::Scroll { .. }
            | iced::widget::text_editor::Action::Focus
            | iced::widget::text_editor::Action::Blur
    );
    let before = state.editing.part_editor.cursor();
    state.editing.part_editor.perform(action);
    let after = state.editing.part_editor.cursor();
    if should_close_completion {
        state.editing.completion = None;
    }
    if before == after
        && let Some(is_backward) = direction
    {
        return step_part(state, &lines, is_backward);
    }
    state.editor.move_to(out_of_part(after, lines.start));
    iced::Task::none()
}

/// Open the part before or after `lines`: its last line's end going back,
/// its first line's start going forward.
pub(super) fn step_part(
    state: &mut State,
    lines: &std::ops::Range<usize>,
    is_backward: bool,
) -> iced::Task<Message> {
    let target = if is_backward {
        state
            .preview_parts
            .iter()
            .rev()
            .find(|part| part.lines.end <= lines.start)
            .map(|part| part.lines.end.saturating_sub(1))
            .map(|line| (line, line_length(state, line)))
    } else {
        state
            .preview_parts
            .iter()
            .find(|part| part.lines.start >= lines.end)
            .map(|part| (part.lines.start, 0))
    };
    let Some((line, column)) = target else {
        return iced::Task::none();
    };
    let focus = open_part_at(state, line, column);
    iced::Task::batch([focus, reveal_part(state)])
}

/// Replace the selected match, then select the next one.
pub(super) fn replace_one(state: &mut State) -> iced::Task<Message> {
    if !has_editable_note(state) {
        return iced::Task::none();
    }
    let Some(find) = state.editing.find.as_ref() else {
        return iced::Task::none();
    };
    let cursor = state.editor.cursor();
    let selected = find
        .current
        .and_then(|index| find.matches.found.get(index))
        .copied()
        .filter(|found| {
            cursor.selection == Some(position(found.start))
                && cursor.position == position(found.end)
        });
    let Some(found) = selected else {
        return search(state, Direction::Here);
    };
    let replacement = find.replacement.clone();
    let before = snapshot(state);
    record_edit(
        state,
        mneme_notes::editing::undo::Edit::Replace,
        found.start,
        found.end,
        || before,
    );
    state
        .editor
        .perform(iced::widget::text_editor::Action::Edit(
            iced::widget::text_editor::Edit::Paste(std::sync::Arc::new(replacement)),
        ));
    state.editing.idle_ticks = 0;
    let persisted = super::super::persist_editor_text(state);
    let next = search(state, Direction::Here);
    iced::Task::batch([persisted, next])
}

pub(super) fn replace_all(state: &mut State) -> iced::Task<Message> {
    if !has_editable_note(state) {
        return iced::Task::none();
    }
    let Some(find) = state.editing.find.as_ref() else {
        return iced::Task::none();
    };
    let source = state.editor.text();
    let outcome =
        mneme_notes::editing::find::replace_all(&source, &find.query, &find.replacement, find.case);
    match outcome {
        Ok((_, 0)) => {
            state.message = "no matches to replace".to_owned();
            iced::Task::none()
        }
        Ok((replaced, count)) => {
            let caret = caret(state.editor.cursor().position);
            let persisted = replace_source(state, &replaced, caret);
            let found = search(state, Direction::Here);
            state.message = format!("replaced {count} matches");
            iced::Task::batch([persisted, found])
        }
        Err(refusal) => {
            state.message = refusal.reason();
            iced::Task::none()
        }
    }
}

pub(super) fn move_completion(state: &mut State, direction: Direction) -> iced::Task<Message> {
    if let Some(completion) = state.editing.completion.as_mut() {
        let count = completion.candidates.len().max(1);
        completion.selected = match direction {
            Direction::Previous => completion
                .selected
                .checked_sub(1)
                .unwrap_or(count.saturating_sub(1)),
            Direction::Next | Direction::Here => completion
                .selected
                .saturating_add(1)
                .checked_rem(count)
                .unwrap_or(0),
        };
    }
    iced::Task::none()
}

/// Replace the typed prefix with the chosen note's title and `]]`.
pub(super) fn accept_completion(state: &mut State, index: usize) -> iced::Task<Message> {
    let Some(completion) = state.editing.completion.take() else {
        return iced::Task::none();
    };
    let Some(candidate) = completion.candidates.get(index) else {
        return iced::Task::none();
    };
    if !has_editable_note(state) {
        return iced::Task::none();
    }
    let before = snapshot(state);
    record_edit(
        state,
        mneme_notes::editing::undo::Edit::Replace,
        completion.context.start,
        completion.context.end,
        || before,
    );
    state.editor.move_to(iced::widget::text_editor::Cursor {
        position: position(completion.context.end),
        selection: (completion.context.start != completion.context.end)
            .then(|| position(completion.context.start)),
    });
    state
        .editor
        .perform(iced::widget::text_editor::Action::Edit(
            iced::widget::text_editor::Edit::Paste(std::sync::Arc::new(candidate.insertion())),
        ));
    seal_history(state);
    state.editing.idle_ticks = 0;
    let persisted = super::super::persist_editor_text(state);
    iced::Task::batch([persisted, super::super::focus_source_editor(state)])
}

/// Toggle the checklist item on a source line.
pub(super) fn toggle_task(state: &mut State, line: usize) -> iced::Task<Message> {
    if !has_editable_note(state) {
        return iced::Task::none();
    }
    let source = state.editor.text();
    match mneme_notes::editing::tasks::toggle(&source, line) {
        Some(toggled) => {
            let caret = caret(state.editor.cursor().position);
            replace_source(state, &toggled, caret)
        }
        None => {
            state.message = format!("line {} is not a checklist item", line.saturating_add(1));
            iced::Task::none()
        }
    }
}

/// Save the draft once typing has paused, as the autosave policy decides.
pub(super) fn autosave(state: &mut State) -> iced::Task<Message> {
    state.editing.idle_ticks = state.editing.idle_ticks.saturating_add(1);
    let Some(controller) = state.controller.as_ref() else {
        return iced::Task::none();
    };
    let document = controller.state();
    let is_command_running = state.work.command.instruction.is_some();
    let has_draft = document.draft.is_some();
    let facts = mneme_notes::editing::autosave::Facts {
        has_draft,
        idle_millis: state
            .editing
            .idle_ticks
            .saturating_mul(AUTOSAVE_TICK_MILLIS),
        is_command_running,
        is_unavailable: document.unavailable.is_some(),
        is_stale: document
            .draft
            .as_ref()
            .is_some_and(|draft| draft.base_revision != document.revision),
        has_failed: !is_command_running
            && state.editing.autosaved_sequence == Some(state.edit_sequence),
    };
    match mneme_notes::editing::autosave::decide(facts) {
        mneme_notes::editing::autosave::Decision::Save => {
            state.editing.autosaved_sequence = Some(state.edit_sequence);
            state.editing.autosave_status.clear();
            seal_history(state);
            super::super::handle_save(state)
        }
        mneme_notes::editing::autosave::Decision::Hold(hold) => {
            state.editing.autosave_status = hold.reason().to_owned();
            iced::Task::none()
        }
        mneme_notes::editing::autosave::Decision::Wait => {
            if !has_draft {
                state.editing.autosave_status.clear();
            }
            iced::Task::none()
        }
    }
}

/// The editor's key bindings: completion keys while a completion is open,
/// the default bindings otherwise.
pub(in crate::shell::desktop) fn key_binding(
    is_completing: bool,
    vim: mneme_notes::editing::VimState,
) -> impl Fn(iced::widget::text_editor::KeyPress) -> Option<iced::widget::text_editor::Binding<Message>>
{
    move |press| {
        if is_completing
            && press.modifiers.is_empty()
            && let Some(message) = completion_key(&press.key)
        {
            return Some(iced::widget::text_editor::Binding::Custom(Message::Editor(
                message,
            )));
        }
        let is_vim_command =
            vim.is_enabled() && vim.mode() != mneme_notes::editing::VimMode::Insert;
        if !is_vim_command
            && !press.modifiers.control()
            && !press.modifiers.alt()
            && press.key == iced::keyboard::Key::Named(iced::keyboard::key::Named::Tab)
        {
            // Tab indents and Shift+Tab outdents the list item holding the caret.
            let change = if press.modifiers.shift() {
                mneme_notes::editing::outline::lists::Shift::Outdent
            } else {
                mneme_notes::editing::outline::lists::Shift::Indent
            };
            return Some(iced::widget::text_editor::Binding::Custom(Message::Editor(
                EditorMessage::Outline(outliner::Command::Key(change)),
            )));
        }
        if vim.is_enabled()
            && vim.mode() == mneme_notes::editing::VimMode::Insert
            && is_vim_escape_press(&press)
        {
            return Some(iced::widget::text_editor::Binding::Custom(Message::Editor(
                EditorMessage::VimKey(mneme_notes::editing::VimKey::Escape),
            )));
        }
        if vim.is_enabled() && vim.mode() != mneme_notes::editing::VimMode::Insert {
            if is_vim_control_r(&press) {
                return Some(iced::widget::text_editor::Binding::Custom(Message::Editor(
                    EditorMessage::Redo,
                )));
            }
            if vim.mode() == mneme_notes::editing::VimMode::VisualLine
                && is_vim_escape_press(&press)
            {
                return Some(iced::widget::text_editor::Binding::Custom(Message::Editor(
                    EditorMessage::VimKey(mneme_notes::editing::VimKey::Escape),
                )));
            }
            if let Some(key) = vim_command_press(&press) {
                return Some(iced::widget::text_editor::Binding::Custom(Message::Editor(
                    EditorMessage::VimKey(key),
                )));
            }
        }
        match iced::widget::text_editor::Binding::from_key_press(press) {
            // Pasting looks for an image or copied files first.
            Some(iced::widget::text_editor::Binding::Paste) => Some(
                iced::widget::text_editor::Binding::Custom(Message::Editor(EditorMessage::Paste)),
            ),
            binding => binding,
        }
    }
}

pub(super) fn is_vim_escape_press(press: &iced::widget::text_editor::KeyPress) -> bool {
    press.modifiers.is_empty()
        && press.key == iced::keyboard::Key::Named(iced::keyboard::key::Named::Escape)
}

pub(super) fn is_vim_control_r(press: &iced::widget::text_editor::KeyPress) -> bool {
    press.modifiers.control()
        && !press.modifiers.alt()
        && !press.modifiers.shift()
        && press.key == iced::keyboard::Key::Character("r".into())
}

pub(super) fn vim_command_press(
    press: &iced::widget::text_editor::KeyPress,
) -> Option<mneme_notes::editing::VimKey> {
    if press.modifiers.control() || press.modifiers.alt() || press.modifiers.logo() {
        return None;
    }
    let key = if press.modifiers.shift() {
        &press.modified_key
    } else {
        &press.key
    };
    match key {
        iced::keyboard::Key::Character(character) => {
            let mut characters = character.chars();
            match (characters.next(), characters.next()) {
                (Some(character), None) => Some(mneme_notes::editing::VimKey::Character(character)),
                _ => Some(mneme_notes::editing::VimKey::Other),
            }
        }
        iced::keyboard::Key::Named(iced::keyboard::key::Named::Escape) => None,
        iced::keyboard::Key::Named(_) | iced::keyboard::Key::Unidentified => {
            Some(mneme_notes::editing::VimKey::Other)
        }
    }
}

/// Paste what the clipboard holds: an image is attached to the note, copied
/// files are taken in as if dropped, and anything else, or a clipboard the
/// system cannot read, is pasted as the window's clipboard text.
/// With no note open an image becomes a new handwriting note, and a clipboard
/// with neither an image nor files is reported rather than typed out of sight.
pub(in crate::shell::desktop) fn paste_held(
    state: &mut State,
    held: Result<Option<mneme_desktop::notes::intake::transfer::Held>, String>,
) -> iced::Task<Message> {
    match held {
        Ok(Some(mneme_desktop::notes::intake::transfer::Held::Image(png)))
            if state.controller.is_none() =>
        {
            pages::import_image(state, png)
        }
        Ok(Some(mneme_desktop::notes::intake::transfer::Held::Image(png))) => {
            state.attachments.queue.push(commands::ImageSource {
                origin: commands::ImageOrigin::Bytes(png),
                caption: "Pasted image".to_owned(),
            });
            super::super::start_queued_images(state)
        }
        Ok(Some(mneme_desktop::notes::intake::transfer::Held::Files(paths))) => {
            let tasks: Vec<iced::Task<Message>> = paths
                .into_iter()
                .map(|path| super::super::handle_drop(state, path))
                .collect();
            iced::Task::batch(tasks)
        }
        Ok(None) if state.controller.is_none() => {
            state.message = "The clipboard holds no image or copied files.".to_owned();
            iced::Task::none()
        }
        Err(error) if state.controller.is_none() => {
            state.message = format!("Clipboard unavailable: {error}");
            iced::Task::none()
        }
        Ok(None) | Err(_) => {
            iced::clipboard::read().map(|text| Message::Editor(EditorMessage::PasteText(text)))
        }
    }
}

/// Paste text into the editor on screen: the open part in the rendered
/// view, the source editor otherwise.
pub(super) fn paste_text(state: &mut State, text: Option<String>) -> iced::Task<Message> {
    let Some(text) = text.filter(|text| !text.is_empty()) else {
        return iced::Task::none();
    };
    let paste = iced::widget::text_editor::Action::Edit(iced::widget::text_editor::Edit::Paste(
        std::sync::Arc::new(text),
    ));
    match (state.editing.writing, state.editing.active_part.is_some()) {
        (Writing::Rendered, true) => part_action(state, paste),
        (Writing::Rendered, false) => iced::Task::none(),
        (Writing::Source, _) => super::super::handle_edit(state, paste),
    }
}

/// The completion command a plain key press means while completion is open.
pub(super) fn completion_key(key: &iced::keyboard::Key) -> Option<EditorMessage> {
    let iced::keyboard::Key::Named(name) = key else {
        return None;
    };
    let named = [
        (
            iced::keyboard::key::Named::Tab,
            EditorMessage::AcceptCompletion,
        ),
        (
            iced::keyboard::key::Named::Enter,
            EditorMessage::AcceptCompletion,
        ),
        (
            iced::keyboard::key::Named::ArrowUp,
            EditorMessage::CompletionUp,
        ),
        (
            iced::keyboard::key::Named::ArrowDown,
            EditorMessage::CompletionDown,
        ),
        (
            iced::keyboard::key::Named::Escape,
            EditorMessage::DismissCompletion,
        ),
    ];
    named
        .into_iter()
        .find(|(candidate, _)| candidate == name)
        .map(|(_, message)| message)
}

/// A small text button in the editor strips.
pub(super) fn strip_button(
    label: &str,
    message: Option<Message>,
) -> iced::Element<'static, Message> {
    iced::widget::button(iced::widget::text(label.to_owned()).size(mneme_desktop::design::TEXT_SM))
        .padding([3, 8])
        .style(mneme_desktop::design::ghost_button)
        .on_press_maybe(message)
        .into()
}

/// The find and replace bar above the editor, when it is open.
pub(in crate::shell::desktop) fn find_bar(state: &State) -> iced::Element<'_, Message> {
    let Some(find) = state.editing.find.as_ref() else {
        return iced::widget::space().height(0).into();
    };
    let has_matches = !find.matches.found.is_empty();
    let case_label = match find.case {
        mneme_notes::editing::find::Case::Ignored => "Aa: any case",
        mneme_notes::editing::find::Case::Matched => "Aa: match case",
    };
    let editor = Message::Editor;
    iced::widget::column![
        iced::widget::row![
            iced::widget::text_input("Find (Enter for next)", &find.query)
                .id(FOCUS_FIND)
                .on_input(move |query| editor(EditorMessage::FindQuery(query)))
                .on_submit(editor(EditorMessage::FindNext))
                .size(mneme_desktop::design::TEXT_SM)
                .style(mneme_desktop::design::text_input_style)
                .width(iced::Length::Fill),
            iced::widget::text(find.status())
                .size(mneme_desktop::design::TEXT_SM)
                .style(mneme_desktop::design::muted_text),
        ]
        .spacing(mneme_desktop::design::SPACE_XS)
        .align_y(iced::Alignment::Center),
        iced::widget::text_input("Replace with", &find.replacement)
            .on_input(move |replacement| editor(EditorMessage::ReplaceText(replacement)))
            .on_submit(editor(EditorMessage::ReplaceOne))
            .size(mneme_desktop::design::TEXT_SM)
            .style(mneme_desktop::design::text_input_style)
            .width(iced::Length::Fill),
        iced::widget::row![
            strip_button(
                "Previous",
                has_matches.then(|| editor(EditorMessage::FindPrevious))
            ),
            strip_button("Next", has_matches.then(|| editor(EditorMessage::FindNext))),
            strip_button(case_label, Some(editor(EditorMessage::ToggleCase))),
            strip_button(
                "Replace",
                has_matches.then(|| editor(EditorMessage::ReplaceOne))
            ),
            strip_button(
                "Replace all",
                has_matches.then(|| editor(EditorMessage::ReplaceAll))
            ),
            strip_button("Close", Some(editor(EditorMessage::CloseFind))),
        ]
        .spacing(2)
        .wrap(),
    ]
    .spacing(mneme_desktop::design::SPACE_XS)
    .into()
}

/// The `[[` completion candidates under the editor, when a completion is open:
/// each title with its path, the chosen one marked.
pub(in crate::shell::desktop) fn completion_strip(state: &State) -> iced::Element<'_, Message> {
    let Some(completion) = state.editing.completion.as_ref() else {
        return iced::widget::space().height(0).into();
    };
    let mut list = iced::widget::column![
        iced::widget::text("Link to · Tab or Enter inserts · Up/Down chooses · Esc closes")
            .size(mneme_desktop::design::TEXT_SM)
            .style(mneme_desktop::design::faint_text),
    ]
    .spacing(2);
    for (index, candidate) in completion.candidates.iter().enumerate() {
        let selection = if index == completion.selected {
            mneme_desktop::design::Selected::Yes
        } else {
            mneme_desktop::design::Selected::No
        };
        list = list.push(
            iced::widget::button(
                iced::widget::row![
                    iced::widget::text(candidate.title.clone())
                        .size(mneme_desktop::design::TEXT_SM),
                    iced::widget::text(candidate.path.clone())
                        .size(mneme_desktop::design::TEXT_SM)
                        .style(mneme_desktop::design::faint_text),
                ]
                .spacing(mneme_desktop::design::SPACE_SM),
            )
            .padding([2, 8])
            .width(iced::Length::Fill)
            .style(mneme_desktop::design::selectable(selection))
            .on_press(Message::Editor(EditorMessage::PickCompletion(index))),
        );
    }
    iced::widget::container(list)
        .padding(mneme_desktop::design::SPACE_XS)
        .width(iced::Length::Fill)
        .style(mneme_desktop::design::raised_surface)
        .into()
}

/// The autosave status under the editor, when there is one.
pub(in crate::shell::desktop) fn autosave_line(state: &State) -> iced::Element<'_, Message> {
    let has_draft = state
        .controller
        .as_ref()
        .is_some_and(|controller| controller.state().draft.is_some());
    if state.editing.autosave_status.is_empty() || !has_draft {
        return iced::widget::space().height(0).into();
    }
    iced::widget::text(state.editing.autosave_status.clone())
        .size(mneme_desktop::design::TEXT_SM)
        .style(mneme_desktop::design::faint_text)
        .into()
}

#[derive(Clone)]
pub(in crate::shell::desktop) struct SourceSettings {
    format: mneme_notes::Format,
    /// The state the edited text's first line starts in: it may open front
    /// matter only when the header closes, as the outline and the preview
    /// read it.
    first: mneme_notes::editing::highlight::LineState,
    dictionary: Option<std::sync::Arc<mneme_notes::editing::Dictionary>>,
    words: std::sync::Arc<Vec<String>>,
    is_spellcheck_enabled: bool,
}

impl PartialEq for SourceSettings {
    fn eq(&self, other: &Self) -> bool {
        self.format == other.format
            && self.first == other.first
            && self.is_spellcheck_enabled == other.is_spellcheck_enabled
            && match (&self.dictionary, &other.dictionary) {
                (Some(left), Some(right)) => std::sync::Arc::ptr_eq(left, right),
                (None, None) => true,
                (Some(_), None) | (None, Some(_)) => false,
            }
            && std::sync::Arc::ptr_eq(&self.words, &other.words)
    }
}

/// The highlighter settings for `content`, the text of the source or part
/// editor.
pub(in crate::shell::desktop) fn source_settings(
    state: &State,
    format: mneme_notes::Format,
    content: &EditorText,
) -> SourceSettings {
    SourceSettings {
        format,
        first: content.first_line_state(format),
        dictionary: state.dictionary.clone(),
        words: state.spelling_words.clone(),
        is_spellcheck_enabled: state.spelling.is_enabled,
    }
}

/// The text of the source or part editor, and whether its first line opens
/// front matter that a later line closes, kept from the first time it is
/// asked until the text changes.
///
/// Every change to the text goes through [`EditorText::perform`] or a new
/// value, which forget the kept answer, so drawing the editor again for an
/// unrelated reason reads no line past the first to choose its highlighting,
/// however long a note with an unclosed `---` is.
#[derive(Default)]
pub(in crate::shell::desktop) struct EditorText {
    content: iced::widget::text_editor::Content,
    has_header: std::cell::Cell<Option<bool>>,
}

impl EditorText {
    pub(in crate::shell::desktop) fn with_text(text: &str) -> EditorText {
        EditorText {
            content: iced::widget::text_editor::Content::with_text(text),
            has_header: std::cell::Cell::new(None),
        }
    }

    /// Perform one editor action; an edit forgets whether the text has a
    /// header.
    pub(in crate::shell::desktop) fn perform(&mut self, action: iced::widget::text_editor::Action) {
        if matches!(action, iced::widget::text_editor::Action::Edit(_)) {
            self.has_header.set(None);
        }
        self.content.perform(action);
    }

    /// Move the caret and selection, which leaves the text as it is.
    pub(in crate::shell::desktop) fn move_to(&mut self, cursor: iced::widget::text_editor::Cursor) {
        self.content.move_to(cursor);
    }

    /// The highlight state the first line of the text, a note in `format`,
    /// starts in: a `---` first line opens front matter only when a later
    /// line closes it with the delimiters [`mneme_notes::frontmatter`]
    /// accepts.
    pub(in crate::shell::desktop) fn first_line_state(
        &self,
        format: mneme_notes::Format,
    ) -> mneme_notes::editing::highlight::LineState {
        if format == mneme_notes::Format::Markdown && self.has_header() {
            mneme_notes::editing::highlight::LineState::start(format)
        } else {
            mneme_notes::editing::highlight::LineState::without_front_matter(format)
        }
    }

    /// Whether the first line opens front matter that a later line closes.
    /// Only text whose first line is `---` is read further, up to its
    /// closer, and only once for each text.
    fn has_header(&self) -> bool {
        if let Some(has_header) = self.has_header.get() {
            return has_header;
        }
        let content = &self.content;
        let has_header = content
            .line(0)
            .is_some_and(|first| mneme_notes::frontmatter::is_opener(&first.text))
            && (1..content.line_count()).any(|index| {
                content
                    .line(index)
                    .is_some_and(|line| mneme_notes::frontmatter::is_closer(&line.text))
            });
        self.has_header.set(Some(has_header));
        has_header
    }
}

impl std::ops::Deref for EditorText {
    type Target = iced::widget::text_editor::Content;

    fn deref(&self) -> &Self::Target {
        &self.content
    }
}

pub(in crate::shell::desktop) fn feature_status(state: &State) -> iced::Element<'_, Message> {
    let mut labels = Vec::with_capacity(3);
    if state.editing.vim.is_enabled() {
        let mode = match state.editing.vim.mode() {
            mneme_notes::editing::VimMode::Normal => "NORMAL",
            mneme_notes::editing::VimMode::Insert => "INSERT",
            mneme_notes::editing::VimMode::VisualLine => "VISUAL-LINE",
        };
        labels.push(format!("Vim {mode}"));
    }
    if state.spelling.is_enabled && state.dictionary.is_some() {
        labels.push("Spellcheck on".to_owned());
        if let Some(path) = state.dictionary_location.as_ref() {
            let name = path.file_stem().map_or_else(
                || path.display().to_string(),
                |name| name.to_string_lossy().into_owned(),
            );
            labels.push(format!("Dictionary {name}"));
        }
    } else if state.dictionary.is_none() {
        labels.push(state.dictionary_problem.as_ref().map_or_else(
            || "No Hunspell dictionary found; spellcheck off".to_owned(),
            |problem| format!("Spellcheck off: {problem}"),
        ));
    } else {
        labels.push("Spellcheck off".to_owned());
    }
    if !state.keymap_problem.is_empty() {
        labels.push(state.keymap_problem.clone());
    }
    iced::widget::text(labels.join(" · "))
        .size(mneme_desktop::design::TEXT_SM)
        .style(mneme_desktop::design::faint_text)
        .into()
}

/// Highlights the source editor line by line with the core scanner for the
/// open note's format, which is the highlighter's setting.
pub(in crate::shell::desktop) struct SourceHighlighter {
    settings: SourceSettings,
    /// The scanner state each line starts in, up to the next line to highlight.
    starts: Vec<mneme_notes::editing::highlight::LineState>,
    current: usize,
}

impl iced::advanced::text::Highlighter for SourceHighlighter {
    type Settings = SourceSettings;
    type Highlight = mneme_notes::editing::highlight::Category;
    type Iterator<'a> = std::vec::IntoIter<(std::ops::Range<usize>, Self::Highlight)>;

    fn new(settings: &Self::Settings) -> Self {
        SourceHighlighter {
            settings: settings.clone(),
            starts: vec![settings.first.clone()],
            current: 0,
        }
    }

    /// A note in another format is highlighted again from its first line.
    fn update(&mut self, settings: &Self::Settings) {
        if *settings != self.settings {
            *self = Self::new(settings);
        }
    }

    fn change_line(&mut self, line: usize) {
        let line = line.min(self.starts.len().saturating_sub(1));
        self.starts.truncate(line.saturating_add(1));
        self.current = line;
    }

    fn highlight_line(&mut self, line: &str) -> Self::Iterator<'_> {
        let state = self
            .starts
            .get(self.current)
            .cloned()
            .unwrap_or_else(|| self.settings.first.clone());
        let (spans, next) = match (
            self.settings.is_spellcheck_enabled,
            self.settings.dictionary.as_deref(),
        ) {
            (true, Some(dictionary)) => mneme_notes::editing::spellcheck_line(
                state,
                line,
                dictionary,
                self.settings.words.as_slice(),
            ),
            (false, _) | (true, None) => mneme_notes::editing::highlight::scan(state, line),
        };
        self.current = self.current.saturating_add(1);
        self.starts.truncate(self.current);
        self.starts.push(next);
        spans
            .into_iter()
            .map(|span| (span.start..span.end, span.category))
            .collect::<Vec<_>>()
            .into_iter()
    }

    fn current_line(&self) -> usize {
        self.current
    }
}

/// How the editor draws one highlighted range in the active theme.
pub(in crate::shell::desktop) fn source_format(
    category: &mneme_notes::editing::highlight::Category,
    theme: &iced::Theme,
) -> iced::advanced::text::highlighter::Format<iced::Font> {
    let palette = theme.palette();
    let typeface = mneme_desktop::design::typeface::support();
    let (color, font) = match category {
        mneme_notes::editing::highlight::Category::Title
        | mneme_notes::editing::highlight::Category::Heading => {
            (Some(palette.primary), Some(typeface.bold()))
        }
        mneme_notes::editing::highlight::Category::Attribute
        | mneme_notes::editing::highlight::Category::BlockTitle
        | mneme_notes::editing::highlight::Category::Macro
        | mneme_notes::editing::highlight::Category::Admonition => (Some(palette.warning), None),
        mneme_notes::editing::highlight::Category::ListMarker
        | mneme_notes::editing::highlight::Category::Task
        | mneme_notes::editing::highlight::Category::Link => (Some(palette.primary), None),
        mneme_notes::editing::highlight::Category::Delimiter => {
            (Some(mneme_desktop::design::faint(theme)), None)
        }
        mneme_notes::editing::highlight::Category::Comment => (
            Some(mneme_desktop::design::faint(theme)),
            Some(typeface.italic()),
        ),
        mneme_notes::editing::highlight::Category::Verbatim
        | mneme_notes::editing::highlight::Category::Monospace => {
            (Some(palette.success), Some(typeface.monospace()))
        }
        mneme_notes::editing::highlight::Category::Strong => (None, Some(typeface.bold())),
        mneme_notes::editing::highlight::Category::Emphasis => (None, Some(typeface.italic())),
        mneme_notes::editing::highlight::Category::Misspelling => {
            (Some(palette.danger), Some(typeface.bold()))
        }
    };
    iced::advanced::text::highlighter::Format { color, font }
}
