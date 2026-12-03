//! Keyboard chords: the remappable keymap, the built-in shortcuts and the
//! legend that names them.

use super::*;

pub(in crate::shell::desktop) fn shortcut_for(event: &iced::keyboard::Event) -> Option<Message> {
    let iced::keyboard::Event::KeyPressed { key, modifiers, .. } = event else {
        return None;
    };
    shortcut_for_key(key.as_ref(), *modifiers)
}

/// The shortcut a pressed key and its modifiers mean.
fn shortcut_for_key(
    key: iced::keyboard::Key<&str>,
    modifiers: iced::keyboard::Modifiers,
) -> Option<Message> {
    chord_shortcut(&key, modifiers).or_else(|| plain_shortcut(&key, modifiers))
}

/// The control+alt and alt chords, which fall through to each other.
fn chord_shortcut(
    key: &iced::keyboard::Key<&str>,
    modifiers: iced::keyboard::Modifiers,
) -> Option<Message> {
    if modifiers.control()
        && modifiers.alt()
        && let Some(message) = control_alt_shortcut(key)
    {
        return Some(message);
    }
    if modifiers.alt()
        && let Some(message) = alt_shortcut(key)
    {
        return Some(message);
    }
    None
}

/// Escape and the plain control chords.
fn plain_shortcut(
    key: &iced::keyboard::Key<&str>,
    modifiers: iced::keyboard::Modifiers,
) -> Option<Message> {
    if key == &iced::keyboard::Key::Named(iced::keyboard::key::Named::Escape) {
        return Some(Message::Escape);
    }
    if modifiers.control() {
        return control_shortcut_for(key, modifiers);
    }
    None
}

/// The control and alt chords that are always available.
fn control_alt_shortcut(key: &iced::keyboard::Key<&str>) -> Option<Message> {
    if matches!(key, iced::keyboard::Key::Character(character) if character.eq_ignore_ascii_case("d"))
    {
        return Some(Message::Navigation(navigation::Action::OpenToday));
    }
    if key == &iced::keyboard::Key::Named(iced::keyboard::key::Named::ArrowLeft) {
        return Some(Message::Navigation(navigation::Action::Back));
    }
    if key == &iced::keyboard::Key::Named(iced::keyboard::key::Named::ArrowRight) {
        return Some(Message::Navigation(navigation::Action::Forward));
    }
    None
}

/// The alt chords that are always available.
fn alt_shortcut(key: &iced::keyboard::Key<&str>) -> Option<Message> {
    if key == &iced::keyboard::Key::Named(iced::keyboard::key::Named::ArrowLeft) {
        return Some(Message::ReturnToResult);
    }
    if key == &iced::keyboard::Key::Named(iced::keyboard::key::Named::ArrowDown) {
        return Some(Message::NextNote(true));
    }
    if key == &iced::keyboard::Key::Named(iced::keyboard::key::Named::ArrowUp) {
        return Some(Message::NextNote(false));
    }
    if key == &iced::keyboard::Key::Named(iced::keyboard::key::Named::Enter) {
        return Some(Message::InspectSelectedResult);
    }
    let iced::keyboard::Key::Character(character) = key else {
        return None;
    };
    alt_character_shortcut(&character.to_lowercase())
}

/// The alt chords that a character selects.
fn alt_character_shortcut(character: &str) -> Option<Message> {
    match character {
        "1" => Some(Message::SetContextTab(ContextTab::Links)),
        "2" => Some(Message::SetContextTab(ContextTab::Properties)),
        "3" => Some(Message::SetContextTab(ContextTab::Engine)),
        "4" => Some(Message::SetContextTab(ContextTab::Outline)),
        "5" => Some(Message::SetContextTab(ContextTab::Assistant)),
        "6" => Some(Message::SetContextTab(ContextTab::History)),
        "9" => Some(Message::Cluster(cluster::Action::Open)),
        "a" => Some(Message::AcceptProposal),
        "r" => Some(Message::RejectProposal),
        "j" => Some(Message::GraphNextNode),
        "k" => Some(Message::GraphPrevNode),
        "n" => Some(Message::TableNext),
        "p" => Some(Message::TablePrev),
        "c" => Some(Message::TableNextCell),
        "v" => Some(Message::TablePrevCell),
        _ => None,
    }
}

/// The control chords that a key selects.
fn control_shortcut_for(
    key: &iced::keyboard::Key<&str>,
    modifiers: iced::keyboard::Modifiers,
) -> Option<Message> {
    if modifiers.shift() && key == &iced::keyboard::Key::Named(iced::keyboard::key::Named::Enter) {
        return Some(Message::CommitForm);
    }
    if key == &iced::keyboard::Key::Named(iced::keyboard::key::Named::Enter) {
        return Some(Message::RunRecall);
    }
    if key == &iced::keyboard::Key::Named(iced::keyboard::key::Named::Tab) {
        return Some(Message::FocusNext(!modifiers.shift()));
    }
    let iced::keyboard::Key::Character(character) = key else {
        return None;
    };
    control_shortcut(&character.to_lowercase(), modifiers)
}

/// The shortcut Ctrl and one character mean, with or without Shift.
pub(in crate::shell::desktop) fn control_shortcut(
    character: &str,
    modifiers: iced::keyboard::Modifiers,
) -> Option<Message> {
    match (character, modifiers.shift()) {
        ("=" | "+", _) => Some(Message::Zoom(ZoomChange::In)),
        ("-" | "_", _) => Some(Message::Zoom(ZoomChange::Out)),
        ("0", _) => Some(Message::Zoom(ZoomChange::Reset)),
        ("s", false) => Some(Message::Save),
        ("r", true) => Some(Message::Refresh),
        ("z", true) | ("y", _) => Some(Message::Editor(editing::EditorMessage::Redo)),
        ("z", false) => Some(Message::Editor(editing::EditorMessage::Undo)),
        ("f", _) => Some(Message::Editor(editing::EditorMessage::OpenFind)),
        ("p", false) => Some(Message::Focus(FocusTarget::NoteFilter)),
        ("p", true) | ("k", _) => Some(Message::Navigation(navigation::Action::OpenPalette)),
        ("o", _) => Some(Message::Navigation(navigation::Action::OpenSwitcher)),
        ("w", _) => Some(Message::Navigation(navigation::Action::CloseActiveTab)),
        ("n", _) => Some(Message::Focus(FocusTarget::NewNote)),
        ("e", _) => Some(Message::ToggleSource),
        ("1", _) => Some(Message::Focus(FocusTarget::Editor)),
        ("2", _) => Some(Message::Focus(FocusTarget::PropertyName)),
        ("3", _) => Some(Message::Focus(FocusTarget::PropertyValue)),
        ("4", _) => Some(Message::Focus(FocusTarget::TableFilter)),
        ("5", _) => Some(Message::Focus(FocusTarget::GraphFilter)),
        ("6", _) => Some(Message::Focus(FocusTarget::RecallQuery)),
        ("7", _) => Some(Message::Focus(FocusTarget::AssistantQuery)),
        _ => None,
    }
}

pub(in crate::shell::desktop) fn shortcut_for_keymap(
    event: &iced::keyboard::Event,
    keymap: &mneme_desktop::keys::Keymap,
    is_vim_normal: bool,
) -> Option<Message> {
    if is_vim_normal && is_control_r(event) {
        return Some(Message::Editor(editing::EditorMessage::Redo));
    }
    if let Some(command) = keymap.command_for(event) {
        return shortcut_message(command);
    }
    if keymap.is_suppressed(event) {
        return None;
    }
    shortcut_for(event)
}

pub(in crate::shell::desktop) fn is_control_r(event: &iced::keyboard::Event) -> bool {
    let iced::keyboard::Event::KeyPressed { key, modifiers, .. } = event else {
        return false;
    };
    modifiers.control()
        && !modifiers.alt()
        && !modifiers.shift()
        && key.as_ref() == iced::keyboard::Key::Character("r")
}

pub(in crate::shell::desktop) fn is_escape_key(event: &iced::keyboard::Event) -> bool {
    matches!(
        event,
        iced::keyboard::Event::KeyPressed {
            key: iced::keyboard::Key::Named(iced::keyboard::key::Named::Escape),
            ..
        }
    )
}

pub(in crate::shell::desktop) fn shortcut_message(command: &str) -> Option<Message> {
    research_message(command)
        .or_else(|| editing_message(command))
        .or_else(|| workspace_message(command))
}

/// Research and citation commands.
fn research_message(command: &str) -> Option<Message> {
    match command {
        "research_open" => Some(Message::Research(research::Event::Open)),
        "passage_select" => Some(Message::Research(research::Event::SelectPassage)),
        "passage_copy" => Some(Message::Research(research::Event::Copy)),
        "passage_attach" => Some(Message::Research(research::Event::Attach)),
        "research_edit" => Some(Message::Research(research::Event::Edit)),
        "research_next" => Some(Message::Research(research::Event::Step(true))),
        "research_previous" => Some(Message::Research(research::Event::Step(false))),
        "research_evidence" => Some(Message::Research(research::Event::FirstEvidence)),
        _ => None,
    }
}

/// Context tabs, media playback and the editor's own commands.
fn editing_message(command: &str) -> Option<Message> {
    context_message(command)
        .or_else(|| proposal_message(command))
        .or_else(|| outline_message(command))
}

/// Context tab, media playback and cluster commands.
fn context_message(command: &str) -> Option<Message> {
    match command {
        "context_links" => Some(Message::SetContextTab(ContextTab::Links)),
        "context_properties" => Some(Message::SetContextTab(ContextTab::Properties)),
        "context_engine" => Some(Message::SetContextTab(ContextTab::Engine)),
        "context_outline" => Some(Message::SetContextTab(ContextTab::Outline)),
        "context_assistant" => Some(Message::SetContextTab(ContextTab::Assistant)),
        "context_history" => Some(Message::SetContextTab(ContextTab::History)),
        "context_media" => Some(Message::SetContextTab(ContextTab::Media)),
        "open_cluster_graph" => Some(Message::Cluster(cluster::Action::Open)),
        "media_next" => Some(Message::Media(editing::media::Event::Step(true))),
        "media_previous" => Some(Message::Media(editing::media::Event::Step(false))),
        "media_play" => Some(Message::Media(editing::media::Event::Toggle)),
        "media_edit" => Some(Message::Media(editing::media::Event::EditFocused)),
        _ => None,
    }
}

/// Proposal, graph and table commands.
fn proposal_message(command: &str) -> Option<Message> {
    match command {
        "accept_proposal" => Some(Message::AcceptProposal),
        "reject_proposal" => Some(Message::RejectProposal),
        "graph_next" => Some(Message::GraphNextNode),
        "graph_previous" => Some(Message::GraphPrevNode),
        "table_next" => Some(Message::TableNext),
        "table_previous" => Some(Message::TablePrev),
        "table_next_cell" => Some(Message::TableNextCell),
        "table_previous_cell" => Some(Message::TablePrevCell),
        _ => None,
    }
}

/// Editor and outline commands.
fn outline_message(command: &str) -> Option<Message> {
    editor_message(command)
        .or_else(|| outline_shift_message(command))
        .or_else(|| outline_fold_message(command))
}

/// Plain editor commands.
fn editor_message(command: &str) -> Option<Message> {
    match command {
        "redo" => Some(Message::Editor(editing::EditorMessage::Redo)),
        "undo" => Some(Message::Editor(editing::EditorMessage::Undo)),
        "find" => Some(Message::Editor(editing::EditorMessage::OpenFind)),
        "copy_block_link" => Some(outline_command_message(
            editing::outliner::Command::CopyLink,
        )),
        _ => None,
    }
}

/// List item move commands.
fn outline_shift_message(command: &str) -> Option<Message> {
    match command {
        "move_item_up" => Some(outline_command_message(editing::outliner::Command::Shift(
            mneme_notes::editing::outline::lists::Shift::Up,
        ))),
        "move_item_down" => Some(outline_command_message(editing::outliner::Command::Shift(
            mneme_notes::editing::outline::lists::Shift::Down,
        ))),
        _ => None,
    }
}

/// List item collapse, expand and zoom commands.
fn outline_fold_message(command: &str) -> Option<Message> {
    match command {
        "collapse_item" => Some(outline_command_message(editing::outliner::Command::Fold(
            true,
        ))),
        "expand_item" => Some(outline_command_message(editing::outliner::Command::Fold(
            false,
        ))),
        "zoom_into_item" => Some(outline_command_message(editing::outliner::Command::ZoomIn)),
        "zoom_out_of_item" => Some(outline_command_message(editing::outliner::Command::ZoomOut)),
        _ => None,
    }
}

/// The editor message for one outline command.
fn outline_command_message(command: editing::outliner::Command) -> Message {
    Message::Editor(editing::EditorMessage::Outline(command))
}

/// Navigation, focus and workspace commands.
fn workspace_message(command: &str) -> Option<Message> {
    match command {
        "back" => Some(Message::Navigation(navigation::Action::Back)),
        "forward" => Some(Message::Navigation(navigation::Action::Forward)),
        "open_today" => Some(Message::Navigation(navigation::Action::OpenToday)),
        "return_to_result" => Some(Message::ReturnToResult),
        "next_note" => Some(Message::NextNote(true)),
        "previous_note" => Some(Message::NextNote(false)),
        "inspect_selected_result" => Some(Message::InspectSelectedResult),
        "escape" => Some(Message::Escape),
        "commit_form" => Some(Message::CommitForm),
        "run_recall" => Some(Message::RunRecall),
        "focus_next" => Some(Message::FocusNext(true)),
        "focus_previous" => Some(Message::FocusNext(false)),
        "zoom_in" => Some(Message::Zoom(ZoomChange::In)),
        "zoom_out" => Some(Message::Zoom(ZoomChange::Out)),
        "zoom_reset" => Some(Message::Zoom(ZoomChange::Reset)),
        "save" => Some(Message::Save),
        "refresh" => Some(Message::Refresh),
        "filter_notes" => Some(Message::Focus(FocusTarget::NoteFilter)),
        "open_palette" => Some(Message::Navigation(navigation::Action::OpenPalette)),
        "open_switcher" => Some(Message::Navigation(navigation::Action::OpenSwitcher)),
        "close_tab" => Some(Message::Navigation(navigation::Action::CloseActiveTab)),
        "new_note" => Some(Message::Focus(FocusTarget::NewNote)),
        "toggle_source" => Some(Message::ToggleSource),
        "focus_editor" => Some(Message::Focus(FocusTarget::Editor)),
        "focus_property_name" => Some(Message::Focus(FocusTarget::PropertyName)),
        "focus_property_value" => Some(Message::Focus(FocusTarget::PropertyValue)),
        "focus_table_filter" => Some(Message::Focus(FocusTarget::TableFilter)),
        "focus_graph_filter" => Some(Message::Focus(FocusTarget::GraphFilter)),
        "focus_recall_query" => Some(Message::Focus(FocusTarget::RecallQuery)),
        "focus_assistant_query" => Some(Message::Focus(FocusTarget::AssistantQuery)),
        _ => None,
    }
}

/// Claim the key chords the shell uses as shortcuts before any widget sees
/// them, so a chord works in every focus state and is never typed into a field.
///
/// Escape is shared: the shell cancels or returns, and a focused widget still
/// releases its focus.
pub(in crate::shell::desktop) fn claim_key(
    event: &iced::keyboard::Event,
    keymap: &mneme_desktop::keys::Keymap,
    vim: VimKeyRouting,
) -> Option<mneme_desktop::keys::Claim<Message>> {
    if vim.is_insert && is_escape_key(event) {
        return None;
    }
    let shortcut = shortcut_for_keymap(event, keymap, vim.is_normal)?;
    let message = Message::Keyboard(event.clone());
    Some(
        if matches!(shortcut, Message::Escape) && is_escape_key(event) {
            mneme_desktop::keys::Claim::Share(message)
        } else {
            mneme_desktop::keys::Claim::Take(message)
        },
    )
}

pub(in crate::shell::desktop) fn shortcut_hint(state: &State) -> String {
    [
        ("open_switcher", "open"),
        ("open_palette", "commands"),
        ("filter_notes", "filter"),
        ("save", "save"),
    ]
    .into_iter()
    .filter_map(|(command, label)| {
        let chords = state.keymap.chords_for(command);
        (!chords.is_empty()).then(|| format!("{} {label}", chords.join(" / ")))
    })
    .collect::<Vec<_>>()
    .join(" · ")
}

/// The commands and labels the shortcut legend lists, in order.
const LEGEND_ENTRIES: &[(&str, &str)] = &[
    ("open_switcher", "open note"),
    ("open_palette", "commands"),
    ("open_today", "today's note"),
    ("back", "back"),
    ("forward", "forward"),
    ("close_tab", "close tab"),
    ("filter_notes", "filter notes"),
    ("new_note", "new note"),
    ("save", "save"),
    ("undo", "undo"),
    ("redo", "redo"),
    ("find", "find"),
    ("toggle_source", "source or preview"),
    ("zoom_in", "zoom in"),
    ("zoom_out", "zoom out"),
    ("zoom_reset", "reset zoom"),
    ("context_links", "links"),
    ("context_properties", "properties"),
    ("context_engine", "engine"),
    ("context_outline", "outline"),
    ("context_assistant", "assistant"),
    ("context_history", "history"),
    ("context_media", "media"),
    ("open_cluster_graph", "cluster explorer"),
    ("media_next", "next recognized passage"),
    ("media_previous", "previous recognized passage"),
    ("media_play", "play or stop the passage"),
    ("media_edit", "correct the passage"),
    ("previous_note", "previous note"),
    ("next_note", "next note"),
    ("graph_next", "next graph item"),
    ("graph_previous", "previous graph item"),
    ("accept_proposal", "accept proposal"),
    ("reject_proposal", "reject proposal"),
    ("commit_form", "commit form"),
    ("escape", "cancel or return"),
    ("focus_next", "next field"),
    ("copy_block_link", "copy block link"),
    ("move_item_up", "move list item up"),
    ("move_item_down", "move list item down"),
    ("collapse_item", "collapse list item"),
    ("expand_item", "expand list item"),
    ("zoom_into_item", "zoom into list item"),
    ("zoom_out_of_item", "zoom out of list item"),
];

pub(in crate::shell::desktop) fn shortcut_legend(state: &State) -> String {
    let mut entries = Vec::with_capacity(LEGEND_ENTRIES.len().saturating_add(1));
    for (command, label) in LEGEND_ENTRIES {
        let chords = state.keymap.chords_for(command);
        if !chords.is_empty() {
            entries.push(format!("{} {label}", chords.join(" / ")));
        }
    }
    if !state.keymap_problem.is_empty() {
        entries.push(state.keymap_problem.clone());
    }
    entries.join(" · ")
}
