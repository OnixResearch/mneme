//! The source editor's shell: undo and redo, find and replace, `[[` link
//! completion, checklist toggles, autosave and highlighting, and the rendered
//! view's part editor.
//!
//! Every decision is taken by `mneme_notes::editing`. This module reads the
//! editor widget and the clock, applies the result to the widget, and persists
//! the changed text through the same draft path as typing.
//!
//! The note's whole source stays in one editor, the source of truth for undo,
//! drafts and find. The rendered view opens one part of it at a time in a
//! second editor: its caret and selection are carried into the source editor,
//! its edits are performed there through the typing path, and it is rebuilt
//! from the source editor after every change.

use super::*;

/// The find field, focused when the find bar opens.
pub(super) const FOCUS_FIND: &str = "mneme.focus.find";

/// Milliseconds between two autosave ticks.
const AUTOSAVE_TICK_MILLIS: u64 = 500;

/// How often the autosave timer asks whether to save.
pub(super) const AUTOSAVE_TICK: std::time::Duration =
    std::time::Duration::from_millis(AUTOSAVE_TICK_MILLIS);

/// One editor command.
#[derive(Debug, Clone)]
pub(super) enum EditorMessage {
    Undo,
    Redo,
    OpenFind,
    CloseFind,
    FindQuery(String),
    ReplaceText(String),
    ToggleCase,
    FindNext,
    FindPrevious,
    ReplaceOne,
    ReplaceAll,
    CompletionUp,
    CompletionDown,
    AcceptCompletion,
    PickCompletion(usize),
    DismissCompletion,
    ToggleTask(usize),
    AutosaveTick,
    /// Open one part of the rendered view for editing, by its index.
    EditPart(usize),
    /// Open the end of the note for editing.
    EditEnd,
    /// One action of the open part's editor.
    PartAction(iced::widget::text_editor::Action),
    /// Paste into the editor: an image or copied files when the clipboard
    /// holds them, otherwise its text.
    Paste,
    /// The clipboard's text, read through the window.
    PasteText(Option<String>),
}

/// How the open note is shown and edited.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Writing {
    /// Rendered parts, one of them open as source at a time.
    #[default]
    Rendered,
    /// The whole source in one editor.
    Source,
}

/// Editor state kept beside the text widget.
#[derive(Default)]
pub(super) struct EditorState {
    pub(super) undo: mneme_notes::editing::undo::Stack,
    pub(super) find: Option<FindBar>,
    pub(super) completion: Option<Completion>,
    /// Autosave ticks since the user last changed the source; autosave
    /// waits for a pause without reading the clock.
    pub(super) idle_ticks: u64,
    /// The edit sequence an automatic save was dispatched for.
    pub(super) autosaved_sequence: Option<u64>,
    pub(super) autosave_status: String,
    pub(super) writing: Writing,
    /// The source of the part open in the rendered view.
    pub(super) part_editor: iced::widget::text_editor::Content,
    /// The source lines of that part; `None` while every part is rendered.
    pub(super) active_part: Option<std::ops::Range<usize>>,
    /// Set when the open part is the empty last line right under a part, so
    /// the first edit there starts a part of its own.
    pub(super) is_appending: bool,
}

/// The open find bar.
pub(super) struct FindBar {
    pub(super) query: String,
    pub(super) replacement: String,
    pub(super) case: mneme_notes::editing::find::Case,
    pub(super) matches: mneme_notes::editing::find::Matches,
    /// The match the editor selection shows.
    pub(super) current: Option<usize>,
    pub(super) message: String,
}

impl FindBar {
    /// "3 of 12", "no matches" or the refusal.
    pub(super) fn status(&self) -> String {
        if !self.message.is_empty() {
            return self.message.clone();
        }
        let total = self.matches.found.len();
        let more = if self.matches.is_truncated { "+" } else { "" };
        match self.current {
            Some(index) => format!("{} of {total}{more}", index.saturating_add(1)),
            None if total == 0 => "no matches".to_owned(),
            None => format!("{total}{more} matches"),
        }
    }
}

/// An open `[[` completion and its candidates.
pub(super) struct Completion {
    pub(super) context: mneme_notes::editing::completion::Context,
    pub(super) candidates: Vec<mneme_notes::editing::completion::Candidate>,
    pub(super) selected: usize,
}

/// Apply one editor command.
pub(super) fn update(state: &mut State, message: EditorMessage) -> iced::Task<Message> {
    match message {
        EditorMessage::Undo => step_history(state, History::Undo),
        EditorMessage::Redo => step_history(state, History::Redo),
        EditorMessage::OpenFind => open_find(state),
        EditorMessage::CloseFind => {
            state.editing.find = None;
            super::focus_source_editor(state)
        }
        EditorMessage::FindQuery(query) => {
            if let Some(find) = state.editing.find.as_mut() {
                find.query = query;
            }
            search(state, Direction::Here)
        }
        EditorMessage::ReplaceText(replacement) => {
            if let Some(find) = state.editing.find.as_mut() {
                find.replacement = replacement;
            }
            iced::Task::none()
        }
        EditorMessage::ToggleCase => {
            if let Some(find) = state.editing.find.as_mut() {
                find.case = match find.case {
                    mneme_notes::editing::find::Case::Ignored => {
                        mneme_notes::editing::find::Case::Matched
                    }
                    mneme_notes::editing::find::Case::Matched => {
                        mneme_notes::editing::find::Case::Ignored
                    }
                };
            }
            search(state, Direction::Here)
        }
        EditorMessage::FindNext => search(state, Direction::Next),
        EditorMessage::FindPrevious => search(state, Direction::Previous),
        EditorMessage::ReplaceOne => replace_one(state),
        EditorMessage::ReplaceAll => replace_all(state),
        EditorMessage::EditPart(index) => edit_part(state, index),
        EditorMessage::EditEnd => edit_end(state),
        EditorMessage::PartAction(action) => part_action(state, action),
        EditorMessage::Paste => {
            let held = mneme_desktop::notes::intake::transfer::read_clipboard();
            paste_held(state, held)
        }
        EditorMessage::PasteText(text) => paste_text(state, text),
        _ => update_completion(state, message),
    }
}

/// Completion, checklist and autosave commands.
fn update_completion(state: &mut State, message: EditorMessage) -> iced::Task<Message> {
    match message {
        EditorMessage::CompletionUp => move_completion(state, Direction::Previous),
        EditorMessage::CompletionDown => move_completion(state, Direction::Next),
        EditorMessage::AcceptCompletion => {
            let selected = state
                .editing
                .completion
                .as_ref()
                .map_or(0, |completion| completion.selected);
            accept_completion(state, selected)
        }
        EditorMessage::PickCompletion(index) => accept_completion(state, index),
        EditorMessage::DismissCompletion => {
            state.editing.completion = None;
            iced::Task::none()
        }
        EditorMessage::ToggleTask(line) => toggle_task(state, line),
        EditorMessage::AutosaveTick => autosave(state),
        _ => iced::Task::none(),
    }
}

/// Forget the previous note's history and editor overlays.
fn reset(state: &mut State) {
    state.editing.undo = mneme_notes::editing::undo::Stack::new();
    state.editing.completion = None;
    state.editing.idle_ticks = 0;
    state.editing.autosaved_sequence = None;
    state.editing.autosave_status.clear();
    state.editing.active_part = None;
    if let Some(find) = state.editing.find.as_mut() {
        find.matches = mneme_notes::editing::find::Matches::none();
        find.current = None;
    }
}

/// Show a newly loaded note's source with a fresh history.
pub(super) fn load_source(state: &mut State, source: &str) {
    state.editor = iced::widget::text_editor::Content::with_text(source);
    reset(state);
}

/// Perform one editor action, recording an edit in the undo history.
pub(super) fn perform(state: &mut State, action: iced::widget::text_editor::Action) {
    let iced::widget::text_editor::Action::Edit(edit) = &action else {
        // A click or a caret move ends the open completion.
        let should_close_completion = !matches!(
            action,
            iced::widget::text_editor::Action::Scroll { .. }
                | iced::widget::text_editor::Action::Focus
        );
        state.editor.perform(action);
        if should_close_completion {
            state.editing.completion = None;
        }
        return;
    };
    let cursor = state.editor.cursor();
    let kind = if cursor.selection.is_some() {
        mneme_notes::editing::undo::Edit::Replace
    } else {
        edit_kind(edit)
    };
    let from = caret(cursor.position);
    let before = state
        .editing
        .undo
        .starts_step(kind, from)
        .then(|| snapshot(state));
    state.editor.perform(action);
    let to = caret(state.editor.cursor().position);
    record_edit(state, kind, from, to, || before.unwrap_or_default());
    state.editing.idle_ticks = 0;
}

/// Record an edit in the undo history.
fn record_edit(
    state: &mut State,
    kind: mneme_notes::editing::undo::Edit,
    from: mneme_notes::editing::Caret,
    to: mneme_notes::editing::Caret,
    before: impl FnOnce() -> mneme_notes::editing::undo::Snapshot,
) {
    let history = std::mem::take(&mut state.editing.undo);
    state.editing.undo = history.record(kind, from, to, before);
}

/// End the open undo run, so the next edit starts a new step.
fn seal_history(state: &mut State) {
    let history = std::mem::take(&mut state.editing.undo);
    state.editing.undo = history.sealed();
}

/// Offer link completion for the caret after an edit.
pub(super) fn refresh_completion(state: &mut State) {
    let cursor = state.editor.cursor();
    let context = cursor
        .selection
        .is_none()
        .then(|| state.editor.line(cursor.position.line))
        .flatten()
        .and_then(|line| {
            mneme_notes::editing::completion::context(&line.text, caret(cursor.position))
        });
    state.editing.completion = match (context, state.index.as_ref()) {
        (Some(context), Some(index)) => {
            let candidates = mneme_notes::editing::completion::candidates(index, &context.prefix);
            (!candidates.is_empty()).then_some(Completion {
                context,
                candidates,
                selected: 0,
            })
        }
        _ => None,
    };
}

/// The undo history's view of an editor edit.
fn edit_kind(edit: &iced::widget::text_editor::Edit) -> mneme_notes::editing::undo::Edit {
    match edit {
        iced::widget::text_editor::Edit::Insert(character) => {
            mneme_notes::editing::undo::Edit::Type {
                is_word: character.is_alphanumeric(),
            }
        }
        iced::widget::text_editor::Edit::Paste(_) => mneme_notes::editing::undo::Edit::Paste,
        iced::widget::text_editor::Edit::Enter => mneme_notes::editing::undo::Edit::Break,
        iced::widget::text_editor::Edit::Backspace | iced::widget::text_editor::Edit::Delete => {
            mneme_notes::editing::undo::Edit::Delete
        }
        iced::widget::text_editor::Edit::Indent | iced::widget::text_editor::Edit::Unindent => {
            mneme_notes::editing::undo::Edit::Replace
        }
    }
}

pub(super) fn caret(position: iced::widget::text_editor::Position) -> mneme_notes::editing::Caret {
    mneme_notes::editing::Caret {
        line: position.line,
        column: position.column,
    }
}

fn position(caret: mneme_notes::editing::Caret) -> iced::widget::text_editor::Position {
    iced::widget::text_editor::Position {
        line: caret.line,
        column: caret.column,
    }
}

fn snapshot(state: &State) -> mneme_notes::editing::undo::Snapshot {
    mneme_notes::editing::undo::Snapshot {
        source: state.editor.text(),
        caret: caret(state.editor.cursor().position),
    }
}

/// Which way a history step goes.
#[derive(Clone, Copy)]
enum History {
    Undo,
    Redo,
}

fn step_history(state: &mut State, history: History) -> iced::Task<Message> {
    if !has_editable_note(state) {
        return iced::Task::none();
    }
    let current = snapshot(state);
    let stack = std::mem::take(&mut state.editing.undo);
    let stepped = match history {
        History::Undo => stack.undo(current),
        History::Redo => stack.redo(current),
    };
    let restored = match stepped {
        Ok(mneme_notes::editing::undo::Stepped { stack, restored }) => {
            state.editing.undo = stack;
            restored
        }
        Err(stack) => {
            state.editing.undo = stack;
            state.message = match history {
                History::Undo => "nothing to undo".to_owned(),
                History::Redo => "nothing to redo".to_owned(),
            };
            return iced::Task::none();
        }
    };
    load_snapshot(state, &restored);
    super::persist_editor_text(state)
}

/// Whether an open, available note can be edited.
fn has_editable_note(state: &mut State) -> bool {
    match state.controller.as_ref() {
        Some(controller) if controller.state().unavailable.is_none() => true,
        Some(_) => {
            state.message = "the note is unavailable; it cannot be edited".to_owned();
            false
        }
        None => false,
    }
}

/// Show a source in the editor with its caret, clamped to the text.
fn load_snapshot(state: &mut State, restored: &mneme_notes::editing::undo::Snapshot) {
    state.editor = iced::widget::text_editor::Content::with_text(&restored.source);
    let line = restored
        .caret
        .line
        .min(state.editor.line_count().saturating_sub(1));
    let length = state.editor.line(line).map_or(0, |text| text.text.len());
    let column = restored.caret.column.min(length);
    state.editor.move_to(iced::widget::text_editor::Cursor {
        position: iced::widget::text_editor::Position { line, column },
        selection: None,
    });
    state.editing.completion = None;
    state.editing.idle_ticks = 0;
}

/// Replace the whole source as one undo step and persist it.
pub(super) fn replace_source(
    state: &mut State,
    source: &str,
    caret: mneme_notes::editing::Caret,
) -> iced::Task<Message> {
    let before = snapshot(state);
    let from = before.caret;
    record_edit(
        state,
        mneme_notes::editing::undo::Edit::Replace,
        from,
        caret,
        || before,
    );
    load_snapshot(
        state,
        &mneme_notes::editing::undo::Snapshot {
            source: source.to_owned(),
            caret,
        },
    );
    super::persist_editor_text(state)
}

fn open_find(state: &mut State) -> iced::Task<Message> {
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
enum Direction {
    /// The first match at or after the selection's start.
    Here,
    Next,
    Previous,
}

/// Rerun the find bar's query and select a match.
fn search(state: &mut State, direction: Direction) -> iced::Task<Message> {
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
fn part_at(state: &State, line: usize) -> std::ops::Range<usize> {
    state
        .preview_parts
        .iter()
        .find(|part| part.lines.contains(&line))
        .map_or(line..line.saturating_add(1), |part| part.lines.clone())
}

/// The source editor's text of `lines`.
fn lines_text(state: &State, lines: &std::ops::Range<usize>) -> String {
    let texts: Vec<String> = lines
        .clone()
        .filter_map(|line| state.editor.line(line).map(|text| text.text.to_string()))
        .collect();
    texts.join("\n")
}

/// A source editor cursor as the part starting at line `start` holds it.
fn into_part(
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
fn out_of_part(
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
pub(super) fn follow_caret(state: &mut State) {
    let cursor = state.editor.cursor();
    let lines = part_at(state, cursor.position.line);
    let text = lines_text(state, &lines);
    let is_same_part = state.editing.active_part.as_ref() == Some(&lines);
    if !is_same_part {
        seal_history(state);
        state.editing.is_appending = false;
    }
    if !is_same_part || state.editing.part_editor.text() != text {
        state.editing.part_editor = iced::widget::text_editor::Content::with_text(&text);
    }
    state
        .editing
        .part_editor
        .move_to(into_part(cursor, lines.start));
    state.editing.active_part = Some(lines);
}

/// Render every part again.
pub(super) fn leave_part(state: &mut State) {
    state.editing.is_appending = false;
    if state.editing.active_part.take().is_some() {
        seal_history(state);
        state.editing.completion = None;
    }
}

/// Scroll the rendered view so the open part is near the top, by its share
/// of the note's lines.
fn reveal_part(state: &State) -> iced::Task<Message> {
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
fn open_part_at(state: &mut State, line: usize, column: usize) -> iced::Task<Message> {
    state.editor.move_to(iced::widget::text_editor::Cursor {
        position: iced::widget::text_editor::Position { line, column },
        selection: None,
    });
    follow_caret(state);
    iced::widget::operation::focus(FOCUS_EDITOR)
}

/// The byte length of the source editor's line `line`.
fn line_length(state: &State, line: usize) -> usize {
    state.editor.line(line).map_or(0, |text| text.text.len())
}

/// Open part `index` of the rendered view with the caret at its end.
fn edit_part(state: &mut State, index: usize) -> iced::Task<Message> {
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

/// Open the note's last line for editing. When that line is empty and the
/// line above it is not, the first edit there adds a blank line first, so
/// what is written below the last part becomes a part of its own.
fn edit_end(state: &mut State) -> iced::Task<Message> {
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
fn leaving(action: &iced::widget::text_editor::Action) -> Option<bool> {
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
fn part_action(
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
        return super::handle_edit(state, action);
    }
    let direction = leaving(&action);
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
fn step_part(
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
fn replace_one(state: &mut State) -> iced::Task<Message> {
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
    let persisted = super::persist_editor_text(state);
    let next = search(state, Direction::Here);
    iced::Task::batch([persisted, next])
}

fn replace_all(state: &mut State) -> iced::Task<Message> {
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

fn move_completion(state: &mut State, direction: Direction) -> iced::Task<Message> {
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
fn accept_completion(state: &mut State, index: usize) -> iced::Task<Message> {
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
    let persisted = super::persist_editor_text(state);
    iced::Task::batch([persisted, super::focus_source_editor(state)])
}

/// Toggle the checklist item on a source line.
fn toggle_task(state: &mut State, line: usize) -> iced::Task<Message> {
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
fn autosave(state: &mut State) -> iced::Task<Message> {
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
            super::handle_save(state)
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
pub(super) fn key_binding(
    is_completing: bool,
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
        match iced::widget::text_editor::Binding::from_key_press(press) {
            // Pasting looks for an image or copied files first.
            Some(iced::widget::text_editor::Binding::Paste) => Some(
                iced::widget::text_editor::Binding::Custom(Message::Editor(EditorMessage::Paste)),
            ),
            binding => binding,
        }
    }
}

/// Paste what the clipboard holds: an image is attached to the note, copied
/// files are taken in as if dropped, and anything else, or a clipboard the
/// system cannot read, is pasted as the window's clipboard text.
pub(super) fn paste_held(
    state: &mut State,
    held: Result<Option<mneme_desktop::notes::intake::transfer::Held>, String>,
) -> iced::Task<Message> {
    match held {
        Ok(Some(mneme_desktop::notes::intake::transfer::Held::Image(png))) => {
            state.attachments.queue.push(commands::ImageSource {
                origin: commands::ImageOrigin::Bytes(png),
                caption: "Pasted image".to_owned(),
            });
            super::start_queued_images(state)
        }
        Ok(Some(mneme_desktop::notes::intake::transfer::Held::Files(paths))) => {
            let tasks: Vec<iced::Task<Message>> = paths
                .into_iter()
                .map(|path| super::handle_drop(state, path))
                .collect();
            iced::Task::batch(tasks)
        }
        Ok(None) | Err(_) => {
            iced::clipboard::read().map(|text| Message::Editor(EditorMessage::PasteText(text)))
        }
    }
}

/// Paste text into the editor on screen: the open part in the rendered
/// view, the source editor otherwise.
fn paste_text(state: &mut State, text: Option<String>) -> iced::Task<Message> {
    let Some(text) = text.filter(|text| !text.is_empty()) else {
        return iced::Task::none();
    };
    let paste = iced::widget::text_editor::Action::Edit(iced::widget::text_editor::Edit::Paste(
        std::sync::Arc::new(text),
    ));
    match (state.editing.writing, state.editing.active_part.is_some()) {
        (Writing::Rendered, true) => part_action(state, paste),
        (Writing::Rendered, false) => iced::Task::none(),
        (Writing::Source, _) => super::handle_edit(state, paste),
    }
}

/// The completion command a plain key press means while completion is open.
fn completion_key(key: &iced::keyboard::Key) -> Option<EditorMessage> {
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
fn strip_button(label: &str, message: Option<Message>) -> iced::Element<'static, Message> {
    iced::widget::button(iced::widget::text(label.to_owned()).size(mneme_desktop::design::TEXT_SM))
        .padding([3, 8])
        .style(mneme_desktop::design::ghost_button)
        .on_press_maybe(message)
        .into()
}

/// The find and replace bar above the editor, when it is open.
pub(super) fn find_bar(state: &State) -> iced::Element<'_, Message> {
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
pub(super) fn completion_strip(state: &State) -> iced::Element<'_, Message> {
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
pub(super) fn autosave_line(state: &State) -> iced::Element<'_, Message> {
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

/// Highlights the source editor line by line with the core scanner for the
/// open note's format, which is the highlighter's setting.
pub(super) struct SourceHighlighter {
    format: mneme_notes::Format,
    /// The scanner state each line starts in, up to the next line to highlight.
    starts: Vec<mneme_notes::editing::highlight::LineState>,
    current: usize,
}

impl iced::advanced::text::Highlighter for SourceHighlighter {
    type Settings = mneme_notes::Format;
    type Highlight = mneme_notes::editing::highlight::Category;
    type Iterator<'a> = std::vec::IntoIter<(std::ops::Range<usize>, Self::Highlight)>;

    fn new(settings: &Self::Settings) -> Self {
        SourceHighlighter {
            format: *settings,
            starts: vec![mneme_notes::editing::highlight::LineState::start(*settings)],
            current: 0,
        }
    }

    /// A note in another format is highlighted again from its first line.
    fn update(&mut self, settings: &Self::Settings) {
        if *settings != self.format {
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
            .copied()
            .unwrap_or_else(|| mneme_notes::editing::highlight::LineState::start(self.format));
        let (spans, next) = mneme_notes::editing::highlight::scan(state, line);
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
pub(super) fn source_format(
    category: &mneme_notes::editing::highlight::Category,
    theme: &iced::Theme,
) -> iced::advanced::text::highlighter::Format<iced::Font> {
    let palette = theme.palette();
    let typeface = mneme_desktop::typeface::support();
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
    };
    iced::advanced::text::highlighter::Format { color, font }
}
