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

pub(super) mod comments;
pub(super) mod dictating;
pub(super) mod ink;
pub(super) mod media;
pub(super) mod outliner;
pub(super) mod pages;
pub(super) mod spatial;
pub(super) mod voice;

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
    /// Open the part holding a source line, with the caret at the line's end.
    EditLine(usize),
    /// One action of the open part's editor.
    PartAction(iced::widget::text_editor::Action),
    /// A key in the optional Vim command subset.
    VimKey(mneme_notes::editing::VimKey),
    /// Turn spellcheck on or off for the current vault.
    ToggleSpellcheck,
    /// Turn Vim key handling on or off for this window.
    ToggleVim,
    /// Replace one misspelled word selected from the palette.
    ReplaceSpelling {
        target: SpellTarget,
        replacement: String,
    },
    /// Add one misspelled word selected from the palette to the vault list.
    AddDictionaryWord(SpellTarget),
    /// Paste into the editor: an image or copied files when the clipboard
    /// holds them, otherwise its text.
    Paste,
    /// The clipboard's text, read through the window.
    PasteText(Option<String>),
    /// An outliner or block-link command.
    Outline(outliner::Command),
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
    pub(super) part_editor: EditorText,
    /// The source lines of that part; `None` while every part is rendered.
    pub(super) active_part: Option<std::ops::Range<usize>>,
    /// Set when the open part is the empty last line right under a part, so
    /// the first edit there starts a part of its own.
    pub(super) is_appending: bool,
    /// Optional Vim mode and its line register/visual anchor.
    pub(super) vim: mneme_notes::editing::VimState,
    pub(super) vim_register: String,
    pub(super) vim_anchor: Option<usize>,
    pub(super) is_editor_focused: bool,
    /// The marker line of the list item the rendered view is zoomed into.
    pub(super) zoom: Option<usize>,
    /// Per note, the texts of list items whose collapsed state the reader
    /// turned from what the note says; kept in the vault's settings.
    pub(super) toggled:
        std::collections::BTreeMap<mneme_core::RecordId, std::collections::BTreeSet<String>>,
}

/// A misspelled word at the source caret, captured before opening the palette.
#[derive(Clone, Debug)]
pub(super) struct SpellTarget {
    pub(super) line: usize,
    pub(super) start: usize,
    pub(super) end: usize,
    pub(super) word: String,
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
    if matches!(message, EditorMessage::AutosaveTick) && dictating::is_active(state) {
        return iced::Task::none();
    }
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
        EditorMessage::EditLine(line) => edit_line(state, line),
        EditorMessage::PartAction(action) => part_action(state, action),
        EditorMessage::Paste => {
            let held = mneme_desktop::notes::intake::transfer::read_clipboard();
            paste_held(state, held)
        }
        EditorMessage::PasteText(text) => paste_text(state, text),
        EditorMessage::VimKey(key) => vim_key(state, key),
        EditorMessage::ToggleSpellcheck => toggle_spellcheck(state),
        EditorMessage::ToggleVim => toggle_vim(state),
        EditorMessage::ReplaceSpelling {
            target,
            replacement,
        } => replace_spelling(state, target, &replacement),
        EditorMessage::AddDictionaryWord(target) => add_dictionary_word(state, target),
        EditorMessage::Outline(command) => outliner::update(state, command),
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

fn vim_key(state: &mut State, key: mneme_notes::editing::VimKey) -> iced::Task<Message> {
    let (vim, action) = state.editing.vim.process(key);
    state.editing.vim = vim;
    apply_vim_action(state, action)
}

fn apply_vim_action(
    state: &mut State,
    action: mneme_notes::editing::VimAction,
) -> iced::Task<Message> {
    match action {
        mneme_notes::editing::VimAction::Ignore | mneme_notes::editing::VimAction::LeaveInsert => {
            iced::Task::none()
        }
        mneme_notes::editing::VimAction::EnterInsert => iced::Task::none(),
        mneme_notes::editing::VimAction::EnterInsertAfter => insert_after_cursor(state),
        mneme_notes::editing::VimAction::EnterInsertAtHome => {
            move_vim_cursor(state, iced::widget::text_editor::Motion::Home)
        }
        mneme_notes::editing::VimAction::EnterInsertAtEnd => {
            move_vim_cursor(state, iced::widget::text_editor::Motion::End)
        }
        mneme_notes::editing::VimAction::EnterInsertAbove => insert_vim_line(state, true),
        mneme_notes::editing::VimAction::EnterInsertBelow => insert_vim_line(state, false),
        mneme_notes::editing::VimAction::Motion(motion, count) => vim_motion(state, motion, count),
        mneme_notes::editing::VimAction::DeleteCharacters(count) => delete_characters(state, count),
        mneme_notes::editing::VimAction::DeleteLines(count) => delete_line_range(state, count),
        mneme_notes::editing::VimAction::YankLines(count) => yank_line_range(state, count),
        mneme_notes::editing::VimAction::DeleteSelection => delete_visual_lines(state),
        mneme_notes::editing::VimAction::YankSelection => yank_visual_lines(state),
        mneme_notes::editing::VimAction::PasteAfter(count) => {
            paste_vim_register(state, count, false)
        }
        mneme_notes::editing::VimAction::PasteBefore(count) => {
            paste_vim_register(state, count, true)
        }
        mneme_notes::editing::VimAction::Undo => step_history(state, History::Undo),
        mneme_notes::editing::VimAction::EnterVisualLine => enter_visual_line(state),
        mneme_notes::editing::VimAction::LeaveVisualLine => leave_visual_line(state),
        mneme_notes::editing::VimAction::GoToLine(line) => go_to_line(state, line),
    }
}

fn vim_motion(
    state: &mut State,
    motion: mneme_notes::editing::VimMotion,
    count: u16,
) -> iced::Task<Message> {
    if motion == mneme_notes::editing::VimMotion::WordEnd {
        for _ in 0..count {
            move_to_word_end(state);
        }
    } else if let Some(motion) = iced_motion(motion) {
        let is_visual = state.editing.vim.mode() == mneme_notes::editing::VimMode::VisualLine;
        for _ in 0..count {
            state.editor.perform(if is_visual {
                iced::widget::text_editor::Action::Select(motion)
            } else {
                iced::widget::text_editor::Action::Move(motion)
            });
        }
    }
    if state.editing.vim.mode() == mneme_notes::editing::VimMode::VisualLine {
        set_visual_selection(state);
    }
    sync_vim_caret(state);
    iced::Task::none()
}

fn iced_motion(
    motion: mneme_notes::editing::VimMotion,
) -> Option<iced::widget::text_editor::Motion> {
    match motion {
        mneme_notes::editing::VimMotion::Left => Some(iced::widget::text_editor::Motion::Left),
        mneme_notes::editing::VimMotion::Down => Some(iced::widget::text_editor::Motion::Down),
        mneme_notes::editing::VimMotion::Up => Some(iced::widget::text_editor::Motion::Up),
        mneme_notes::editing::VimMotion::Right => Some(iced::widget::text_editor::Motion::Right),
        mneme_notes::editing::VimMotion::WordLeft => {
            Some(iced::widget::text_editor::Motion::WordLeft)
        }
        mneme_notes::editing::VimMotion::WordRight => {
            Some(iced::widget::text_editor::Motion::WordRight)
        }
        mneme_notes::editing::VimMotion::Home => Some(iced::widget::text_editor::Motion::Home),
        mneme_notes::editing::VimMotion::End => Some(iced::widget::text_editor::Motion::End),
        mneme_notes::editing::VimMotion::DocumentStart => {
            Some(iced::widget::text_editor::Motion::DocumentStart)
        }
        mneme_notes::editing::VimMotion::DocumentEnd => {
            Some(iced::widget::text_editor::Motion::DocumentEnd)
        }
        mneme_notes::editing::VimMotion::WordEnd | mneme_notes::editing::VimMotion::Line => None,
    }
}

fn move_vim_cursor(
    state: &mut State,
    motion: iced::widget::text_editor::Motion,
) -> iced::Task<Message> {
    state
        .editor
        .perform(iced::widget::text_editor::Action::Move(motion));
    sync_vim_caret(state);
    iced::Task::none()
}

fn sync_vim_caret(state: &mut State) {
    if state.editing.writing == Writing::Rendered && state.editing.active_part.is_some() {
        follow_caret(state);
    }
}

fn enter_visual_line(state: &mut State) -> iced::Task<Message> {
    state.editing.vim_anchor = Some(state.editor.cursor().position.line);
    set_visual_selection(state);
    sync_vim_caret(state);
    iced::Task::none()
}

fn leave_visual_line(state: &mut State) -> iced::Task<Message> {
    state.editing.vim_anchor = None;
    let cursor = state.editor.cursor();
    state.editor.move_to(iced::widget::text_editor::Cursor {
        position: cursor.position,
        selection: None,
    });
    sync_vim_caret(state);
    iced::Task::none()
}

fn set_visual_selection(state: &mut State) {
    let Some(anchor) = state.editing.vim_anchor else {
        return;
    };
    let cursor = state.editor.cursor().position;
    let anchor = anchor.min(state.editor.line_count().saturating_sub(1));
    let line = cursor.line.min(state.editor.line_count().saturating_sub(1));
    let anchor_end = editor_line_length(state, anchor);
    let position = if line >= anchor {
        iced::widget::text_editor::Position {
            line,
            column: editor_line_length(state, line),
        }
    } else {
        iced::widget::text_editor::Position { line, column: 0 }
    };
    let selection = if line >= anchor {
        iced::widget::text_editor::Position {
            line: anchor,
            column: 0,
        }
    } else {
        iced::widget::text_editor::Position {
            line: anchor,
            column: anchor_end,
        }
    };
    state.editor.move_to(iced::widget::text_editor::Cursor {
        position,
        selection: Some(selection),
    });
}

fn go_to_line(state: &mut State, line: u16) -> iced::Task<Message> {
    let index =
        usize::from(line.saturating_sub(1)).min(state.editor.line_count().saturating_sub(1));
    let position = state.editor.cursor().position;
    state.editor.move_to(iced::widget::text_editor::Cursor {
        position: iced::widget::text_editor::Position {
            line: index,
            column: position.column.min(editor_line_length(state, index)),
        },
        selection: None,
    });
    sync_vim_caret(state);
    iced::Task::none()
}

fn editor_line_length(state: &State, line: usize) -> usize {
    state
        .editor
        .line(line)
        .map_or(0, |text| text.text.trim_end_matches('\r').len())
}

fn move_to_word_end(state: &mut State) {
    let source = state.editor.text();
    let cursor = state.editor.cursor().position;
    let offset = caret_offset(&source, cursor.line, cursor.column);
    let mut end = None;
    if let Some(remaining) = source.get(offset..) {
        for (index, character) in remaining.char_indices() {
            if character.is_alphanumeric() {
                end = Some(
                    offset
                        .saturating_add(index)
                        .saturating_add(character.len_utf8()),
                );
            } else if end.is_some() {
                break;
            }
        }
    }
    let end = end.unwrap_or(source.len());
    let (line, column) = offset_caret(&source, end);
    state.editor.move_to(iced::widget::text_editor::Cursor {
        position: iced::widget::text_editor::Position { line, column },
        selection: None,
    });
}

fn caret_offset(source: &str, line: usize, column: usize) -> usize {
    let start = source
        .split('\n')
        .take(line)
        .fold(0usize, |total, text| {
            total.saturating_add(text.len()).saturating_add(1)
        })
        .min(source.len());
    start.saturating_add(column).min(source.len())
}

fn offset_caret(source: &str, offset: usize) -> (usize, usize) {
    let before = source.get(..offset.min(source.len())).unwrap_or_default();
    let line = before.bytes().filter(|byte| *byte == b'\n').count();
    let column = before
        .rsplit('\n')
        .next()
        .unwrap_or_default()
        .strip_suffix('\r')
        .unwrap_or_else(|| before.rsplit('\n').next().unwrap_or_default())
        .len();
    (line, column)
}

fn insert_after_cursor(state: &mut State) -> iced::Task<Message> {
    let cursor = state.editor.cursor().position;
    if cursor.column < editor_line_length(state, cursor.line) {
        move_vim_cursor(state, iced::widget::text_editor::Motion::Right)
    } else {
        iced::Task::none()
    }
}

fn insert_vim_line(state: &mut State, is_above: bool) -> iced::Task<Message> {
    let motion = if is_above {
        iced::widget::text_editor::Motion::Home
    } else {
        iced::widget::text_editor::Motion::End
    };
    state
        .editor
        .perform(iced::widget::text_editor::Action::Move(motion));
    sync_vim_caret(state);
    let task = perform_vim_edit(state, iced::widget::text_editor::Edit::Enter);
    if is_above {
        state
            .editor
            .perform(iced::widget::text_editor::Action::Move(
                iced::widget::text_editor::Motion::Up,
            ));
        state
            .editor
            .perform(iced::widget::text_editor::Action::Move(
                iced::widget::text_editor::Motion::Home,
            ));
    }
    sync_vim_caret(state);
    task
}

fn perform_vim_edit(
    state: &mut State,
    edit: iced::widget::text_editor::Edit,
) -> iced::Task<Message> {
    let action = iced::widget::text_editor::Action::Edit(edit);
    if state.editing.writing == Writing::Rendered && state.editing.active_part.is_some() {
        part_action(state, action)
    } else {
        super::handle_edit(state, action)
    }
}

fn delete_characters(state: &mut State, count: u16) -> iced::Task<Message> {
    let source = state.editor.text();
    let cursor = state.editor.cursor().position;
    let Some(line) = state.editor.line(cursor.line) else {
        return iced::Task::none();
    };
    let line_text = line.text.trim_end_matches('\r');
    let start_column = line_text
        .char_indices()
        .find(|(index, _)| *index >= cursor.column)
        .map_or(line_text.len(), |(index, _)| index);
    let removed_bytes = line_text.get(start_column..).map_or(0, |tail| {
        tail.chars()
            .take(usize::from(count))
            .map(char::len_utf8)
            .sum()
    });
    if removed_bytes == 0 {
        return iced::Task::none();
    }
    let start = caret_offset(&source, cursor.line, start_column);
    let end = start.saturating_add(removed_bytes).min(source.len());
    let mut updated = String::with_capacity(source.len().saturating_sub(removed_bytes));
    updated.push_str(&source[..start]);
    updated.push_str(&source[end..]);
    let task = replace_source(
        state,
        &updated,
        mneme_notes::editing::Caret {
            line: cursor.line,
            column: start_column,
        },
    );
    sync_vim_caret(state);
    task
}

fn delete_line_range(state: &mut State, count: u16) -> iced::Task<Message> {
    let line = state.editor.cursor().position.line;
    delete_lines_from(state, line, usize::from(count))
}

fn delete_lines_from(state: &mut State, line: usize, count: usize) -> iced::Task<Message> {
    let source = state.editor.text();
    let last = line
        .saturating_add(count.max(1).saturating_sub(1))
        .min(state.editor.line_count().saturating_sub(1));
    let start = line_start_offset(&source, line);
    let mut end = line_start_offset(&source, last.saturating_add(1)).min(source.len());
    let mut remove_start = start;
    if last.saturating_add(1) >= state.editor.line_count() {
        end = source.len();
        if line > 0 {
            remove_start = preceding_line_break(&source, start);
        }
    }
    let mut updated = String::with_capacity(source.len().saturating_sub(end - remove_start));
    updated.push_str(&source[..remove_start]);
    updated.push_str(&source[end..]);
    let caret = if line > 0 && last.saturating_add(1) >= state.editor.line_count() {
        mneme_notes::editing::Caret {
            line: line - 1,
            column: editor_line_length(state, line - 1),
        }
    } else {
        mneme_notes::editing::Caret { line, column: 0 }
    };
    let task = replace_source(state, &updated, caret);
    state.editing.vim_anchor = None;
    sync_vim_caret(state);
    task
}

fn line_start_offset(source: &str, line: usize) -> usize {
    source
        .split('\n')
        .take(line)
        .fold(0usize, |total, text| {
            total.saturating_add(text.len()).saturating_add(1)
        })
        .min(source.len())
}

fn preceding_line_break(source: &str, line_start: usize) -> usize {
    if line_start >= 2
        && source
            .get(..line_start)
            .is_some_and(|prefix| prefix.ends_with("\r\n"))
    {
        line_start - 2
    } else {
        line_start.saturating_sub(1)
    }
}

fn yank_line_range(state: &mut State, count: u16) -> iced::Task<Message> {
    let start = state.editor.cursor().position.line;
    let end = start
        .saturating_add(usize::from(count.max(1)).saturating_sub(1))
        .min(state.editor.line_count().saturating_sub(1));
    set_line_register(state, start, end);
    iced::Task::none()
}

fn yank_visual_lines(state: &mut State) -> iced::Task<Message> {
    let anchor = state.editing.vim_anchor.unwrap_or_default();
    let current = state.editor.cursor().position.line;
    set_line_register(state, anchor.min(current), anchor.max(current));
    leave_visual_line(state)
}

fn delete_visual_lines(state: &mut State) -> iced::Task<Message> {
    let anchor = state.editing.vim_anchor.unwrap_or_default();
    let current = state.editor.cursor().position.line;
    let task = delete_lines_from(
        state,
        anchor.min(current),
        anchor.abs_diff(current).saturating_add(1),
    );
    state.editing.vim_anchor = None;
    task
}

fn set_line_register(state: &mut State, start: usize, end: usize) {
    let mut register = String::new();
    for index in start..=end {
        if let Some(line) = state.editor.line(index) {
            if index > start {
                register.push('\n');
            }
            register.push_str(line.text.trim_end_matches('\r'));
        }
    }
    register.push('\n');
    state.editing.vim_register = register;
}

fn paste_vim_register(state: &mut State, count: u16, is_before: bool) -> iced::Task<Message> {
    const VIM_PASTE_LIMIT: usize = 4 * 1024 * 1024;
    let register = state.editing.vim_register.clone();
    if register.is_empty() {
        return iced::Task::none();
    }
    let source = state.editor.text();
    let cursor_line = state.editor.cursor().position.line;
    let insert_at = if is_before {
        line_start_offset(&source, cursor_line)
    } else if cursor_line + 1 < state.editor.line_count() {
        line_start_offset(&source, cursor_line + 1)
    } else {
        source.len()
    };
    let prefix = if !is_before && insert_at == source.len() && !source.ends_with('\n') {
        "\n"
    } else {
        ""
    };
    let Some(repeated) = register.len().checked_mul(usize::from(count.max(1))) else {
        state.message = "Vim paste refused: size overflow".to_owned();
        return iced::Task::none();
    };
    let Some(new_length) = source
        .len()
        .checked_add(prefix.len())
        .and_then(|length| length.checked_add(repeated))
    else {
        state.message = "Vim paste refused: size overflow".to_owned();
        return iced::Task::none();
    };
    if new_length > VIM_PASTE_LIMIT {
        state.message = "Vim paste refused: result exceeds the 4 MiB edit limit".to_owned();
        return iced::Task::none();
    }
    let insertion = insert_at.saturating_add(prefix.len());
    let mut updated = String::with_capacity(new_length);
    updated.push_str(&source[..insert_at]);
    updated.push_str(prefix);
    for _ in 0..count.max(1) {
        updated.push_str(&register);
    }
    updated.push_str(&source[insert_at..]);
    let (line, column) = offset_caret(&updated, insertion);
    let task = replace_source(
        state,
        &updated,
        mneme_notes::editing::Caret { line, column },
    );
    sync_vim_caret(state);
    task
}

pub(super) fn spelling_target_at_caret(state: &State) -> Option<SpellTarget> {
    if !state.spelling.is_enabled {
        return None;
    }
    let dictionary = state.dictionary.as_ref()?;
    let cursor = state.editor.cursor().position;
    let mut scanner = state
        .editor
        .first_line_state(super::open_note_format(state));
    for index in 0..cursor.line {
        if let Some(line) = state.editor.line(index) {
            let (_, next) = mneme_notes::editing::highlight::scan(scanner, &line.text);
            scanner = next;
        }
    }
    let line = state.editor.line(cursor.line)?;
    let (range, word) = mneme_notes::editing::misspelled_word_at(
        scanner,
        &line.text,
        cursor.column,
        dictionary,
        &state.spelling.words,
    )?;
    Some(SpellTarget {
        line: cursor.line,
        start: range.start,
        end: range.end,
        word,
    })
}

fn toggle_spellcheck(state: &mut State) -> iced::Task<Message> {
    if state.dictionary.is_none() {
        state.spelling.is_enabled = false;
        state.message = state.dictionary_problem.clone().unwrap_or_else(|| {
            "spellcheck is unavailable; no Hunspell dictionary was found".to_owned()
        });
        return iced::Task::none();
    }
    state.spelling.is_enabled = !state.spelling.is_enabled;
    let is_enabled = state.spelling.is_enabled;
    let persistence = persist_spelling(state);
    state.message = match (is_enabled, persistence) {
        (true, Some(problem)) => format!("spellcheck on; {problem}"),
        (false, Some(problem)) => format!("spellcheck off; {problem}"),
        (true, None) => "spellcheck on".to_owned(),
        (false, None) => "spellcheck off".to_owned(),
    };
    iced::Task::none()
}

fn toggle_vim(state: &mut State) -> iced::Task<Message> {
    let is_enabled = !state.editing.vim.is_enabled();
    state.editing.vim = if is_enabled {
        state.editing.vim.enable()
    } else {
        state.editing.vim.disable()
    };
    state.editing.vim_anchor = None;
    state.editing.vim_register.clear();
    let persistence = super::remember_vim(state);
    state.message = match (is_enabled, persistence) {
        (true, Some(problem)) => format!("Vim keybindings on; {problem}"),
        (false, Some(problem)) => format!("Vim keybindings off; {problem}"),
        (true, None) => "Vim keybindings on".to_owned(),
        (false, None) => "Vim keybindings off".to_owned(),
    };
    iced::Task::none()
}

fn persist_spelling(state: &mut State) -> Option<String> {
    match state.prefs.as_mut() {
        Some(store) => store
            .put("spelling", &state.spelling)
            .err()
            .map(|error| format!("spell settings not saved: {error}")),
        None => Some("no vault settings store; this change lasts for the session".to_owned()),
    }
}

fn replace_spelling(
    state: &mut State,
    target: SpellTarget,
    replacement: &str,
) -> iced::Task<Message> {
    let Some(line) = state.editor.line(target.line) else {
        state.message = "spelling correction refused: the source line changed".to_owned();
        return iced::Task::none();
    };
    if line.text.get(target.start..target.end) != Some(target.word.as_str()) {
        state.message = "spelling correction refused: the source word changed".to_owned();
        return iced::Task::none();
    }
    let source = state.editor.text();
    let start = caret_offset(&source, target.line, target.start);
    let end = caret_offset(&source, target.line, target.end);
    let mut updated = String::with_capacity(
        source
            .len()
            .saturating_sub(end.saturating_sub(start))
            .saturating_add(replacement.len()),
    );
    updated.push_str(&source[..start]);
    updated.push_str(replacement);
    updated.push_str(&source[end..]);
    let task = replace_source(
        state,
        &updated,
        mneme_notes::editing::Caret {
            line: target.line,
            column: target.start.saturating_add(replacement.len()),
        },
    );
    state.message = format!("replaced {} with {replacement}", target.word);
    sync_vim_caret(state);
    task
}

fn add_dictionary_word(state: &mut State, target: SpellTarget) -> iced::Task<Message> {
    let Some(line) = state.editor.line(target.line) else {
        state.message = "dictionary addition refused: the source line changed".to_owned();
        return iced::Task::none();
    };
    if line.text.get(target.start..target.end) != Some(target.word.as_str()) {
        state.message = "dictionary addition refused: the source word changed".to_owned();
        return iced::Task::none();
    }
    if state
        .spelling
        .words
        .iter()
        .any(|word| word.to_lowercase() == target.word.to_lowercase())
    {
        state.message = format!("{} is already in the user dictionary", target.word);
        return iced::Task::none();
    }
    if state.spelling.words.len() >= mneme_notes::editing::SPELLING_USER_WORD_LIMIT {
        state.message = "user dictionary is full; remove a word before adding another".to_owned();
        return iced::Task::none();
    }
    state.spelling.words.push(target.word.clone());
    state.spelling_words = std::sync::Arc::new(state.spelling.words.clone());
    let persistence = persist_spelling(state);
    state.message = persistence.map_or_else(
        || format!("added {} to the user dictionary", target.word),
        |problem| format!("added {} to the session dictionary; {problem}", target.word),
    );
    iced::Task::none()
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
    state.editor = EditorText::with_text(source);
    reset(state);
}

/// Perform one editor action, recording an edit in the undo history.
pub(super) fn perform(state: &mut State, action: iced::widget::text_editor::Action) {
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
    state.editor = EditorText::with_text(&restored.source);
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
        state.editing.part_editor = EditorText::with_text(&text);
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

/// Open the part holding source line `line` with the caret at its end.
fn edit_line(state: &mut State, line: usize) -> iced::Task<Message> {
    if !has_editable_note(state) {
        return iced::Task::none();
    }
    let column = line_length(state, line);
    open_part_at(state, line, column)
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
        let task = super::handle_edit(state, action);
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

fn is_vim_escape_press(press: &iced::widget::text_editor::KeyPress) -> bool {
    press.modifiers.is_empty()
        && press.key == iced::keyboard::Key::Named(iced::keyboard::key::Named::Escape)
}

fn is_vim_control_r(press: &iced::widget::text_editor::KeyPress) -> bool {
    press.modifiers.control()
        && !press.modifiers.alt()
        && !press.modifiers.shift()
        && press.key == iced::keyboard::Key::Character("r".into())
}

fn vim_command_press(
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
pub(super) fn paste_held(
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
            super::start_queued_images(state)
        }
        Ok(Some(mneme_desktop::notes::intake::transfer::Held::Files(paths))) => {
            let tasks: Vec<iced::Task<Message>> = paths
                .into_iter()
                .map(|path| super::handle_drop(state, path))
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

#[derive(Clone)]
pub(super) struct SourceSettings {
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
pub(super) fn source_settings(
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
pub(super) struct EditorText {
    content: iced::widget::text_editor::Content,
    has_header: std::cell::Cell<Option<bool>>,
}

impl EditorText {
    pub(super) fn with_text(text: &str) -> EditorText {
        EditorText {
            content: iced::widget::text_editor::Content::with_text(text),
            has_header: std::cell::Cell::new(None),
        }
    }

    /// Perform one editor action; an edit forgets whether the text has a
    /// header.
    pub(super) fn perform(&mut self, action: iced::widget::text_editor::Action) {
        if matches!(action, iced::widget::text_editor::Action::Edit(_)) {
            self.has_header.set(None);
        }
        self.content.perform(action);
    }

    /// Move the caret and selection, which leaves the text as it is.
    pub(super) fn move_to(&mut self, cursor: iced::widget::text_editor::Cursor) {
        self.content.move_to(cursor);
    }

    /// The highlight state the first line of the text, a note in `format`,
    /// starts in: a `---` first line opens front matter only when a later
    /// line closes it with the delimiters [`mneme_notes::frontmatter`]
    /// accepts.
    pub(super) fn first_line_state(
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

pub(super) fn feature_status(state: &State) -> iced::Element<'_, Message> {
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
pub(super) struct SourceHighlighter {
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
pub(super) fn source_format(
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
