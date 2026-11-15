//! Canvas editing: creating, opening and changing JSON Canvas boards.

use super::*;

pub(in crate::shell::desktop) fn update_canvas(
    state: &mut State,
    action: CanvasAction,
) -> iced::Task<Message> {
    match action {
        CanvasAction::New => begin_canvas_prompt(state, CanvasMode::New),
        CanvasAction::Open => begin_canvas_prompt(state, CanvasMode::Open),
        CanvasAction::Close => {
            state.canvas.mode = CanvasMode::Closed;
            state.canvas.selected = None;
            iced::Task::none()
        }
        CanvasAction::Path(path) => {
            state.canvas.path = path;
            iced::Task::none()
        }
        CanvasAction::Create => create_canvas(state),
        CanvasAction::Load => load_canvas(state),
        CanvasAction::LoadPath(path) => {
            state.canvas.path = path;
            load_canvas(state)
        }
        CanvasAction::Undo => undo_canvas(state),
        CanvasAction::AddText => add_canvas_node(state, false),
        CanvasAction::AddGroup => add_canvas_node(state, true),
        CanvasAction::NoteQuery(query) => {
            state.canvas.note_query = query;
            iced::Task::none()
        }
        CanvasAction::AddNote => add_note_card(state),
        CanvasAction::SelectText(id) => select_canvas_text(state, &id),
        CanvasAction::OpenFile(path) => open_canvas_file(state, &path),
        CanvasAction::Move { id, dx, dy } => {
            edit_canvas(state, |document| document.move_node(&id, dx, dy))
        }
        CanvasAction::Resize { id, width, height } => {
            edit_canvas(state, |document| document.resize_node(&id, width, height))
        }
        CanvasAction::Connect {
            from,
            from_side,
            to,
            to_side,
        } => edit_canvas(state, |document| {
            document.connect(&from, from_side, &to, to_side).map(|_| ())
        }),
        CanvasAction::TextEdit(action) => edit_canvas_text(state, action),
    }
}

pub(in crate::shell::desktop) fn begin_canvas_prompt(
    state: &mut State,
    mode: CanvasMode,
) -> iced::Task<Message> {
    state.canvas.mode = mode;
    state.canvas.path = if mode == CanvasMode::New {
        "Canvas.canvas".to_owned()
    } else {
        String::new()
    };
    state.canvas.document = None;
    state.canvas.selected = None;
    state.canvas.undo.clear();
    state.canvas.message.clear();
    state.navigation.link_graph = None;
    state.navigation.is_inbox_open = false;
    iced::Task::none()
}

pub(in crate::shell::desktop) fn create_canvas(state: &mut State) -> iced::Task<Message> {
    let Some(directory) = state.canvas.directory.as_deref() else {
        state.canvas.message =
            "canvas storage is unavailable; configure a user settings directory".to_owned();
        return iced::Task::none();
    };
    let document = mneme_desktop::model::canvas::Document {
        nodes: Vec::new(),
        edges: Vec::new(),
        extra: std::collections::BTreeMap::new(),
    };
    match mneme_desktop::model::canvas::Store::create(directory, &state.canvas.path, &document) {
        Ok(_) => {
            state.canvas.document = Some(document);
            state.canvas.mode = CanvasMode::Drawing;
            state.canvas.undo.clear();
            state.canvas.selected = None;
            state.canvas.message = format!("Created {}", state.canvas.path);
        }
        Err(error) => state.canvas.message = error,
    }
    iced::Task::none()
}

pub(in crate::shell::desktop) fn load_canvas(state: &mut State) -> iced::Task<Message> {
    let Some(directory) = state.canvas.directory.as_deref() else {
        state.canvas.message =
            "canvas storage is unavailable; configure a user settings directory".to_owned();
        return iced::Task::none();
    };
    match mneme_desktop::model::canvas::Store::read(directory, &state.canvas.path) {
        Ok(document) => {
            state.canvas.document = Some(document);
            state.canvas.mode = CanvasMode::Drawing;
            state.canvas.undo.clear();
            state.canvas.selected = None;
            state.canvas.message = format!("Opened {}", state.canvas.path);
        }
        Err(error) => state.canvas.message = error,
    }
    iced::Task::none()
}

pub(in crate::shell::desktop) fn save_canvas_candidate(
    state: &mut State,
    document: mneme_desktop::model::canvas::Document,
) -> bool {
    let Some(directory) = state.canvas.directory.as_deref() else {
        state.canvas.message = "canvas storage is unavailable".to_owned();
        return false;
    };
    let Some(previous) = state.canvas.document.as_ref() else {
        state.canvas.message = "no canvas is open".to_owned();
        return false;
    };
    if previous == &document {
        return true;
    }
    if let Err(error) =
        mneme_desktop::model::canvas::Store::write(directory, &state.canvas.path, &document)
    {
        state.canvas.message = error;
        return false;
    }
    if state.canvas.undo.len() == 32 {
        state.canvas.undo.remove(0);
    }
    state.canvas.undo.push(previous.clone());
    state.canvas.document = Some(document);
    state.canvas.message = format!("Saved {}", state.canvas.path);
    true
}

pub(in crate::shell::desktop) fn undo_canvas(state: &mut State) -> iced::Task<Message> {
    let Some(previous) = state.canvas.undo.last().cloned() else {
        state.canvas.message = "nothing to undo".to_owned();
        return iced::Task::none();
    };
    let Some(directory) = state.canvas.directory.as_deref() else {
        state.canvas.message = "canvas storage is unavailable".to_owned();
        return iced::Task::none();
    };
    match mneme_desktop::model::canvas::Store::write(directory, &state.canvas.path, &previous) {
        Ok(()) => {
            state.canvas.undo.pop();
            state.canvas.document = Some(previous);
            state.canvas.selected = None;
            state.canvas.message = "Undid the last canvas change".to_owned();
        }
        Err(error) => state.canvas.message = error,
    }
    iced::Task::none()
}

pub(in crate::shell::desktop) fn add_canvas_node(
    state: &mut State,
    is_group: bool,
) -> iced::Task<Message> {
    let Some(mut document) = state.canvas.document.clone() else {
        state.canvas.message = "open a canvas before adding a card".to_owned();
        return iced::Task::none();
    };
    let added = if is_group {
        document.add_group()
    } else {
        document.add_text()
    };
    let mut task = iced::Task::none();
    match added {
        Ok(id) => {
            if save_canvas_candidate(state, document) && !is_group {
                task = select_canvas_text(state, &id);
            }
        }
        Err(error) => state.canvas.message = error,
    }
    task
}

pub(in crate::shell::desktop) fn add_note_card(state: &mut State) -> iced::Task<Message> {
    let Some(index) = state.index.as_ref() else {
        state.canvas.message = "the note index is not ready".to_owned();
        return iced::Task::none();
    };
    let document_id = match index.resolve(&state.canvas.note_query) {
        mneme_notes::linking::Resolution::Resolved(document) => document,
        mneme_notes::linking::Resolution::Unresolved => {
            state.canvas.message = "no note matches that title or path".to_owned();
            return iced::Task::none();
        }
        mneme_notes::linking::Resolution::Ambiguous => {
            state.canvas.message = "more than one note matches; enter its full path".to_owned();
            return iced::Task::none();
        }
    };
    let Some(path) = index
        .notes()
        .find(|note| note.document == document_id)
        .map(|note| note.path.clone())
    else {
        state.canvas.message = "the note is not in the current index".to_owned();
        return iced::Task::none();
    };
    let Some(mut document) = state.canvas.document.clone() else {
        state.canvas.message = "open a canvas before adding a card".to_owned();
        return iced::Task::none();
    };
    match document.add_file(&path) {
        Ok(_) => {
            save_canvas_candidate(state, document);
            state.canvas.note_query.clear();
        }
        Err(error) => state.canvas.message = error,
    }
    iced::Task::none()
}

pub(in crate::shell::desktop) fn select_canvas_text(
    state: &mut State,
    id: &str,
) -> iced::Task<Message> {
    let text = state
        .canvas
        .document
        .as_ref()
        .and_then(|document| document.node(id))
        .filter(|node| node.kind == "text")
        .and_then(|node| node.text.as_deref())
        .unwrap_or_default();
    state.canvas.selected = Some(id.to_owned());
    state.canvas.text = iced::widget::text_editor::Content::with_text(text);
    iced::Task::none()
}

pub(in crate::shell::desktop) fn open_canvas_file(
    state: &mut State,
    path: &str,
) -> iced::Task<Message> {
    let Some(index) = state.index.as_ref() else {
        state.canvas.message = "the note index is not ready".to_owned();
        return iced::Task::none();
    };
    match index.resolve(path) {
        mneme_notes::linking::Resolution::Resolved(document) => {
            state.canvas.mode = CanvasMode::Closed;
            open_note(state, document)
        }
        mneme_notes::linking::Resolution::Unresolved => {
            state.canvas.message = format!("note {path:?} is not in this vault");
            iced::Task::none()
        }
        mneme_notes::linking::Resolution::Ambiguous => {
            state.canvas.message = format!("note path {path:?} is ambiguous");
            iced::Task::none()
        }
    }
}

pub(in crate::shell::desktop) fn edit_canvas(
    state: &mut State,
    change: impl FnOnce(&mut mneme_desktop::model::canvas::Document) -> Result<(), String>,
) -> iced::Task<Message> {
    let Some(mut document) = state.canvas.document.clone() else {
        state.canvas.message = "open a canvas before changing it".to_owned();
        return iced::Task::none();
    };
    match change(&mut document) {
        Ok(()) => {
            save_canvas_candidate(state, document);
        }
        Err(error) => state.canvas.message = error,
    }
    iced::Task::none()
}

pub(in crate::shell::desktop) fn edit_canvas_text(
    state: &mut State,
    action: iced::widget::text_editor::Action,
) -> iced::Task<Message> {
    let is_edit = action.is_edit();
    state.canvas.text.perform(action);
    if !is_edit {
        return iced::Task::none();
    }
    let Some(id) = state.canvas.selected.clone() else {
        return iced::Task::none();
    };
    let text = state.canvas.text.text();
    edit_canvas(state, |document| document.set_text(&id, text))
}
