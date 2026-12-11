//! Interactive keyboard, focus, editing, navigation, and command handlers.

use super::*;

/// Leave the workspace open but release the last note's editor. The ordinary
/// persisted draft remains recoverable; closing a tab is not a discard.
pub(super) fn close_note(state: &mut State) {
    cancel_load(state);
    reads::cancel_all(state);
    reads::clear_history(state);
    state.controller = None;
    state.recall_runner = None;
    state.recovery = None;
    state.draft_inventory = None;
    state.draft_inventory_message.clear();
    state.pending_search_line = None;
    state.focus_target = None;
    state.focus_status.clear();
    state.links = None;
    state.navigation.is_delete_armed = false;
    editing::load_source(state, "");
    clear_attachment_preview(state);
    reset_note_panels(state);
    state.refresh_preview();
}

pub(super) fn open_note(state: &mut State, document: mneme_core::RecordId) -> iced::Task<Message> {
    state.pending_search_line = None;
    if state
        .controller
        .as_ref()
        .is_some_and(|controller| controller.state().document == document)
    {
        if matches!(state.work.load_wait, LoadWait::Note(_)) {
            // A pending load for another note must not replace the currently
            // open note after the user returns to it through this refresh path.
            cancel_load(state);
            state.work.load_status.clear();
        }
        return commands::begin_command(
            state,
            commands::CommandInstruction::Document(commands::DocumentInstruction::Refresh(
                commands::RefreshCause::Requested,
            )),
        );
    }
    begin_note_load(state, document, open_announcement())
}

pub(in crate::shell::desktop) fn open_daily_note(
    state: &mut State,
    document: mneme_core::RecordId,
    path: &str,
    is_utc_fallback: bool,
) -> iced::Task<Message> {
    let announcement = NoteAnnouncement {
        message: Some(format!("opened daily note · {path}")),
        settings: None,
        suffix: is_utc_fallback.then(|| "local time zone unavailable; using UTC".to_owned()),
        is_focus_requested: false,
    };
    begin_note_load(state, document, announcement)
}

/// Open the note a link names. A `#Heading` part moves the caret to that
/// heading once the note is open; a link of only `#Heading` stays in this note.
pub(super) fn open_link(state: &mut State, target: String) -> iced::Task<Message> {
    if let Ok(capture) = mneme_desktop::model::media::ink::parse_target(&target) {
        return editing::ink::update(
            state,
            editing::ink::Event::Open {
                capture,
                location: None,
            },
        );
    }
    if let Some(reference) = mneme_notes::linking::blocks::parse_target(&target)
        .filter(|reference| reference.kind == mneme_notes::linking::blocks::ReferenceKind::Uuid)
    {
        return open_block_reference(state, &reference);
    }
    let (note, heading) = match target.split_once('#') {
        Some((note, heading)) => (
            note.trim().to_owned(),
            Some(heading.trim().to_owned()).filter(|heading| !heading.is_empty()),
        ),
        None => (target, None),
    };
    let open = state
        .controller
        .as_ref()
        .map(|controller| controller.state().document);
    let resolved = if note.is_empty() {
        open.ok_or_else(|| "no note is open".to_owned())
    } else {
        resolve_link(state, &note)
    };
    match resolved {
        Ok(document) if Some(document) == open && heading.is_some() => {
            navigation::jump_to_heading(state, heading.as_deref().unwrap_or_default())
        }
        Ok(document) => {
            state.navigation.pending_heading = heading.map(navigation::PendingHeading::Link);
            open_note(state, document)
        }
        Err(message) => {
            state.message = message;
            iced::Task::none()
        }
    }
}

/// Open the block a `((id))` reference names, when exactly one note holds
/// the id.
pub(super) fn open_block_reference(
    state: &mut State,
    reference: &mneme_notes::linking::blocks::Reference,
) -> iced::Task<Message> {
    let open = state
        .controller
        .as_ref()
        .map(|controller| controller.state().document);
    let (Some(index), Some(from)) = (state.index.as_ref(), open) else {
        state.message =
            "the note index is still loading; open the link again in a moment".to_owned();
        return iced::Task::none();
    };
    match index.find_block(from, reference) {
        mneme_notes::linking::blocks::Found::Block { document, .. } if document == from => {
            navigation::jump_to_heading(state, &format!("^{}", reference.id))
        }
        mneme_notes::linking::blocks::Found::Block { document, .. } => {
            state.navigation.pending_heading = Some(navigation::PendingHeading::Link(format!(
                "^{}",
                reference.id
            )));
            open_note(state, document)
        }
        found @ (mneme_notes::linking::blocks::Found::Note(_)
        | mneme_notes::linking::blocks::Found::Missing
        | mneme_notes::linking::blocks::Found::Ambiguous) => {
            state.message = found.problem(reference).unwrap_or_default();
            iced::Task::none()
        }
    }
}

/// Resolve a link, including one typed in an unsaved draft, against every
/// committed note in the note index, without reading storage.
pub(super) fn resolve_link(state: &State, target: &str) -> Result<mneme_core::RecordId, String> {
    let Some(index) = state.index.as_ref() else {
        return Err("the note index is still loading; open the link again in a moment".to_owned());
    };
    match index.resolve(target) {
        mneme_notes::linking::Resolution::Resolved(document) => Ok(document),
        mneme_notes::linking::Resolution::Ambiguous => Err(format!(
            "link \"{target}\" is ambiguous between more than one note"
        )),
        mneme_notes::linking::Resolution::Unresolved => {
            Err(format!("link \"{target}\" does not resolve to a note"))
        }
    }
}

pub(super) fn handle_keyboard(
    state: &mut State,
    event: iced::keyboard::Event,
) -> Option<iced::Task<Message>> {
    let is_vim_normal = state.editing.vim.is_enabled()
        && state.editing.vim.mode() != mneme_notes::editing::VimMode::Insert
        && state.editing.is_editor_focused;
    let shortcut = navigation::chords::shortcut_for_keymap(&event, &state.keymap, is_vim_normal)?;
    // A proposal decision is only legal while a proposal or cluster edge
    // inspector is visible.
    if proposal_decision_without_inspector(state, &shortcut) {
        state.proposal_message = "open a proposal before deciding".to_owned();
        return Some(iced::Task::none());
    }
    Some(update(state, shortcut))
}

/// Whether `shortcut` decides a proposal while neither inspector is visible.
pub(super) fn proposal_decision_without_inspector(state: &State, shortcut: &Message) -> bool {
    if !matches!(shortcut, Message::AcceptProposal | Message::RejectProposal) {
        return false;
    }
    if state.claim_inspector.is_some() {
        return false;
    }
    !(state.navigation.link_graph == Some(navigation::GraphScope::Cluster)
        && state.cluster.edge_inspector.is_some())
}

/// The focusable controls the current tab actually renders.
pub(super) fn available_focus_targets(state: &State) -> Vec<FocusTarget> {
    const MAX_FOCUS_TARGETS: usize = 6; // sidebar, largest panel, and cluster filter
    let mut targets = Vec::with_capacity(MAX_FOCUS_TARGETS);
    let has_note = state
        .controller
        .as_ref()
        .is_some_and(|controller| controller.state().unavailable.is_none());
    append_context_targets(state, has_note, &mut targets);
    if state.navigation.link_graph == Some(navigation::GraphScope::Cluster) {
        targets.push(FocusTarget::ClusterFilter);
    }
    targets
}

pub(super) const SIDEBAR: [FocusTarget; 2] = [FocusTarget::NoteFilter, FocusTarget::NewNote];

/// The focusable controls the selected context tab renders, in tab order.
pub(super) fn append_context_targets(
    state: &State,
    has_note: bool,
    targets: &mut Vec<FocusTarget>,
) {
    match state.context_tab {
        ContextTab::Links
        | ContextTab::Outline
        | ContextTab::History
        | ContextTab::Comments
        | ContextTab::Media
        | ContextTab::Direction
        | ContextTab::Explore => {
            targets.extend(has_note.then_some(FocusTarget::Editor));
            targets.extend(SIDEBAR);
        }
        ContextTab::Properties => {
            targets.extend(has_note.then_some(FocusTarget::Editor));
            targets.extend(SIDEBAR);
            append_property_targets(state, has_note, targets);
        }
        ContextTab::Engine => {
            targets.extend(SIDEBAR);
            append_engine_targets(state, targets);
        }
        ContextTab::Assistant => {
            targets.extend([SIDEBAR[0], SIDEBAR[1], FocusTarget::AssistantQuery])
        }
    }
}

pub(super) fn append_property_targets(
    state: &State,
    has_note: bool,
    targets: &mut Vec<FocusTarget>,
) {
    if has_note {
        targets.push(FocusTarget::PropertyName);
        targets.extend((!state.property_read_only).then_some(FocusTarget::PropertyValue));
    }
}

pub(super) fn append_engine_targets(state: &State, targets: &mut Vec<FocusTarget>) {
    targets.push(FocusTarget::TableFilter);
    targets.extend(state.graph.is_some().then_some(FocusTarget::GraphFilter));
    targets.push(FocusTarget::RecallQuery);
}

pub(super) fn handle_focus_target(
    state: &mut State,
    target: FocusTarget,
) -> Option<iced::Task<Message>> {
    let target = if target == FocusTarget::GraphFilter
        && state.navigation.link_graph == Some(navigation::GraphScope::Cluster)
    {
        FocusTarget::ClusterFilter
    } else {
        target
    };
    if !available_focus_targets(state).contains(&target) {
        // Naming a control that this tab does not render would leave the user
        // with a focus claim and no focused widget (DesktopAudit-7).
        state.message = format!("the {} control is not visible in this tab", target.label());
        return Some(iced::Task::none());
    }
    if target == FocusTarget::Editor {
        open_rendered_part(state);
    }
    state.focus_target = Some(target);
    state.focus_status = format!("focus: {}", target.label());
    Some(iced::widget::operation::focus(target.id()))
}

/// Focus the source editor when the active tab renders it; in the rendered
/// view, open the part that holds the caret first.
///
/// The Engine tab replaces the writing pane, so the status names that limit
/// instead of claiming a control that is not on screen (DesktopAudit-7).
pub(super) fn focus_source_editor(state: &mut State) -> iced::Task<Message> {
    if available_focus_targets(state).contains(&FocusTarget::Editor) {
        open_rendered_part(state);
        state.focus_target = Some(FocusTarget::Editor);
        state.focus_status = "focus: source editor".to_owned();
        iced::widget::operation::focus(FocusTarget::Editor.id())
    } else {
        state.focus_status = "focus: none (the Engine tab hides the source editor)".to_owned();
        iced::Task::none()
    }
}

pub(super) fn handle_focus_next(state: &mut State, forward: bool) -> Option<iced::Task<Message>> {
    let targets = available_focus_targets(state);
    if targets.is_empty() {
        state.message = "no focusable control is visible".to_owned();
        return Some(iced::Task::none());
    }
    let current = state
        .focus_target
        .and_then(|target| targets.iter().position(|candidate| *candidate == target));
    let index = match (current, forward) {
        (Some(index), true) => (index + 1).checked_rem(targets.len()).unwrap_or(0),
        (Some(index), false) => (index + targets.len() - 1)
            .checked_rem(targets.len())
            .unwrap_or(0),
        (None, _) => 0,
    };
    let target = targets[index];
    if target == FocusTarget::Editor {
        open_rendered_part(state);
    }
    state.focus_target = Some(target);
    state.focus_status = format!("focus: {}", target.label());
    Some(iced::widget::operation::focus(target.id()))
}

/// Escape cancels a running recall, closes an inspector, or does nothing.
pub(super) fn handle_escape(state: &mut State) -> Option<iced::Task<Message>> {
    if let Some(task) = escape_overlays(state) {
        return Some(task);
    }
    if let Some(task) = escape_editing(state) {
        return Some(task);
    }
    if let Some(task) = escape_running_work(state) {
        return Some(task);
    }
    escape_navigation(state)
}

/// Close a form, plugin panel, picker, vault switcher, glass modal or clip form first.
pub(super) fn escape_overlays(state: &mut State) -> Option<iced::Task<Message>> {
    if state.explore.switcher_open {
        state.explore.switcher_open = false;
        return Some(iced::Task::none());
    }
    if state.explore.vm.glass.take().is_some() {
        return Some(iced::Task::none());
    }
    if state.export_form.take().is_some() {
        return Some(iced::Task::none());
    }
    if state.plugins.is_panel_open {
        state.plugins.is_panel_open = false;
        return Some(iced::Task::none());
    }
    if state.navigation.picker.take().is_some() {
        return Some(iced::Task::none());
    }
    if state.is_clip_form_open {
        state.is_clip_form_open = false;
        state.clip_url.clear();
        state.clip_message.clear();
        return Some(iced::Task::none());
    }
    None
}

/// Cancel an answer, leave the active part, or disarm a deletion next.
pub(super) fn escape_editing(state: &mut State) -> Option<iced::Task<Message>> {
    if state.assistant.is_running() {
        reads::asking::cancel_assistant(state);
        return Some(iced::Task::none());
    }
    if state.editing.active_part.is_some() {
        editing::leave_part(state);
        return Some(iced::Task::none());
    }
    if state.navigation.is_delete_armed {
        state.navigation.is_delete_armed = false;
        state.message = "deletion cancelled".to_owned();
        return Some(iced::Task::none());
    }
    None
}

/// Stop a dispatched background job/export, Datalog query, read, load, recall, or commit.
pub(super) fn escape_running_work(state: &mut State) -> Option<iced::Task<Message>> {
    if state.work.has_active_job() {
        return Some(commands::cancel_work(state));
    }
    if cancel_datalog_query(state) {
        return Some(iced::Task::none());
    }
    if state.work.read_command.cancel() {
        state.message = "cancelled the running read; its result will be discarded".to_owned();
        return Some(iced::Task::none());
    }
    // Escape is the cancellation for a running load: the handler records a new
    // generation, so the read that was in flight discards its result instead of
    // replacing the note or its draft (workspace-interface: cancellation).
    reads::cancel_all(state);
    if cancel_load(state) {
        return Some(iced::Task::none());
    }
    if state.work.has_active_commit() {
        return Some(commands::cancel_work(state));
    }
    if state.recall.is_running() {
        handle_cancel_recall(state);
        return Some(iced::Task::none());
    }
    None
}

/// Close the inbox, graph selection or graph, then return to the result.
pub(super) fn escape_navigation(state: &mut State) -> Option<iced::Task<Message>> {
    if state.sync_panel.is_open() {
        state.sync_panel.close();
        return Some(iced::Task::none());
    }
    if state.claim_inspector.is_none() && state.navigation.is_inbox_open {
        state.navigation.is_inbox_open = false;
        return Some(iced::Task::none());
    }
    if state.navigation.link_graph == Some(navigation::GraphScope::Cluster)
        && state.cluster.selection.is_some()
    {
        return Some(cluster::update(state, cluster::Action::ClearSelection));
    }
    if state.navigation.link_graph.take().is_some() {
        return Some(iced::Task::none());
    }
    if state.claim_inspector.is_none() {
        state.message = "nothing to return from".to_owned();
        return Some(iced::Task::none());
    }
    handle_return_to_result(state)
}

pub(super) fn handle_return_to_result(state: &mut State) -> Option<iced::Task<Message>> {
    let was_open = state.claim_inspector.is_some();
    let target = state.focus_return;
    state.claim_inspector = None;
    state.claim_message = if was_open {
        "inspector closed; the originating graph selection is still shown".to_owned()
    } else {
        String::new()
    };
    if !was_open {
        state.message = "nothing to return from".to_owned();
        return Some(iced::Task::none());
    }
    let Some(target) = target.filter(|target| available_focus_targets(state).contains(target))
    else {
        state.focus_status = "focus: graph node selection".to_owned();
        return Some(iced::Task::none());
    };
    state.focus_status = format!("focus: {}", target.label());
    Some(iced::widget::operation::focus(target.id()))
}

/// Open the next or previous note in sidebar order.
pub(super) fn open_next_note(state: &mut State, forward: bool) -> iced::Task<Message> {
    let Some(controller) = state.controller.as_ref() else {
        state.message = "no note is open".to_owned();
        return iced::Task::none();
    };
    let current = controller.state().document;
    let notes: Vec<mneme_core::RecordId> = state
        .notes
        .iter()
        .filter(|note| state.show_archived || !mneme_notes::linking::is_archived_path(&note.path))
        .filter(|note| {
            state.navigation.sidebar != navigation::SidebarMode::List
                || !mneme_notes::vault::templates::is_path(&note.path)
        })
        .map(|note| note.document)
        .collect();
    let Some(index) = notes.iter().position(|document| *document == current) else {
        state.message = "the open note is not in the visible list".to_owned();
        return iced::Task::none();
    };
    if notes.len() < 2 {
        state.message = "no other visible note to open".to_owned();
        return iced::Task::none();
    }
    let next = if forward {
        (index + 1).checked_rem(notes.len()).unwrap_or(0)
    } else {
        (index + notes.len() - 1)
            .checked_rem(notes.len())
            .unwrap_or(0)
    };
    open_note(state, notes[next])
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum DraftAction {
    Discard,
    Rebase,
    SaveAsCopy,
}

/// Apply one explicit draft reconciliation action.
pub(super) fn handle_draft_action(state: &mut State, action: DraftAction) -> iced::Task<Message> {
    let instruction = match action {
        DraftAction::Discard => {
            commands::CommandInstruction::Document(commands::DocumentInstruction::DiscardDraft)
        }
        DraftAction::Rebase => {
            commands::CommandInstruction::Document(commands::DocumentInstruction::RebaseDraft)
        }
        DraftAction::SaveAsCopy => {
            commands::CommandInstruction::Document(commands::DocumentInstruction::SaveAsCopy)
        }
    };
    commands::begin_command(state, instruction)
}

/// Inventory candidates off the UI thread; view rendering only uses the cache.
pub(super) fn handle_find_drafts(state: &mut State) -> iced::Task<Message> {
    state.draft_inventory_message = "finding recoverable drafts …".to_owned();
    commands::begin_command(
        state,
        commands::CommandInstruction::Document(commands::DocumentInstruction::ListDrafts),
    )
}

/// Recover one exact candidate only when no newer editor input arrived.
pub(super) fn handle_recover_draft(
    state: &mut State,
    candidate: mneme_desktop::model::views::persistence::DraftCandidate,
) -> iced::Task<Message> {
    if state
        .controller
        .as_ref()
        .is_some_and(|controller| controller.state().draft.is_some())
    {
        state.draft_inventory_message =
            "save or discard the current draft before recovering another session".to_owned();
        return iced::Task::none();
    }
    commands::begin_command(
        state,
        commands::CommandInstruction::Document(commands::DocumentInstruction::RecoverDraft(
            candidate,
        )),
    )
}

/// Commit the focused form: a property in Properties, a cell in the Engine tab.
pub(super) fn handle_commit_form(state: &mut State) -> iced::Task<Message> {
    match state.context_tab {
        ContextTab::Properties if state.controller.is_some() => {
            handle_commit_property(state).unwrap_or_else(iced::Task::none)
        }
        ContextTab::Engine if state.table_selection.is_some() => {
            table::commit_cell(state).unwrap_or_else(iced::Task::none)
        }
        _ => {
            state.message =
                "select a property or table cell before committing with Ctrl+Shift+Enter"
                    .to_owned();
            iced::Task::none()
        }
    }
}

pub(super) fn handle_inspect_selected(state: &mut State) -> Option<iced::Task<Message>> {
    let Some(graph) = state.graph.as_ref() else {
        state.graph_message = "no graph page is loaded".to_owned();
        return Some(iced::Task::none());
    };
    let Some(GraphSelection::Node(node_id)) = &state.graph_selection else {
        state.graph_message = "select a graph node before opening its claim/evidence".to_owned();
        return Some(iced::Task::none());
    };
    let Some(node) = graph.nodes.iter().find(|node| node.canonical == *node_id) else {
        state.graph_message = "selected graph node is no longer loaded".to_owned();
        return Some(iced::Task::none());
    };
    if let Some(claim) = node.assertions.first() {
        return Some(update(state, Message::InspectClaim(*claim)));
    }
    if let Some(evidence) = node.evidence.first() {
        return Some(update(state, Message::InspectEvidence(*evidence)));
    }
    state.graph_message = "selected graph node has no linked claim or evidence".to_owned();
    None
}

pub(super) fn handle_note_filter(state: &mut State, text: String) -> iced::Task<Message> {
    state.note_filter = text;
    state.search = None;
    state.search_message.clear();
    state.search_offset = 0;
    state.replacement_preview = None;
    state.replacement_offset = 0;
    state.replacement_message.clear();
    scroll_sidebar_to_top(state)
}

/// Show the top of the sidebar list after the set of visible rows changed.
pub(super) fn scroll_sidebar_to_top(state: &mut State) -> iced::Task<Message> {
    if let Some(viewport) = state.sidebar_viewport.as_mut() {
        viewport.offset = 0.0;
    }
    iced::widget::operation::scroll_to(
        SIDEBAR_LIST,
        iced::widget::scrollable::AbsoluteOffset {
            x: None,
            y: Some(0.0),
        },
    )
}

pub(super) fn handle_create_note(state: &mut State) -> Option<iced::Task<Message>> {
    // The field is cleared when the note exists: a refused title stays so it
    // can be corrected.
    let title = state.new_note_title.trim().to_owned();
    let format = new_note_format(state);
    Some(commands::begin_command(
        state,
        commands::CommandInstruction::Note(commands::NoteInstruction::Create { title, format }),
    ))
}

pub(super) fn handle_clip_submit(state: &mut State) -> iced::Task<Message> {
    let url = state.clip_url.trim().to_owned();
    if url.is_empty() {
        state.clip_message = "enter a page URL".to_owned();
        return iced::Task::none();
    }
    let Some(directory) = state.settings_dir.as_deref() else {
        state.clip_message = "web clipping needs Mneme's configuration directory".to_owned();
        return iced::Task::none();
    };
    let settings = match mneme_desktop::notes::workers::clip::Settings::read(directory) {
        Ok(Some(settings)) => settings,
        Ok(None) => {
            state.clip_message = format!(
                "create {} before clipping",
                directory.join("web-clipper.json").display()
            );
            return iced::Task::none();
        }
        Err(error) => {
            state.clip_message = format!("web clipper configuration is invalid: {error}");
            return iced::Task::none();
        }
    };
    state.is_clip_form_open = false;
    state.clip_message.clear();
    commands::begin_command(
        state,
        commands::CommandInstruction::WebClip { url, settings },
    )
}

pub(super) fn handle_import_graph(state: &mut State) -> iced::Task<Message> {
    let Some(kind) = state.import_kind else {
        state.message = "choose a graph or export format first".to_owned();
        return iced::Task::none();
    };
    let directory = state.import_path.trim();
    if directory.is_empty() {
        state.message = "enter the folder path to import".to_owned();
        return iced::Task::none();
    }
    state.import_kind = None;
    commands::begin_command(
        state,
        commands::CommandInstruction::Note(commands::NoteInstruction::ImportGraph {
            kind,
            directory: std::path::PathBuf::from(directory),
        }),
    )
}

/// The format a new note is created in: the user's pick, otherwise the
/// vault's preferred format once the index is loaded, otherwise AsciiDoc.
pub(super) fn new_note_format(state: &State) -> mneme_notes::Format {
    state
        .new_note_format
        .or_else(|| state.index.as_ref().map(|index| index.preferred_format()))
        .unwrap_or(mneme_notes::Format::AsciiDoc)
}

/// The format of the open note, read from its path.
pub(super) fn open_note_format(state: &State) -> mneme_notes::Format {
    state
        .controller
        .as_ref()
        .map_or(mneme_notes::Format::AsciiDoc, |controller| {
            mneme_notes::Format::of_path(&controller.state().path)
        })
}

/// Switch between the rendered view and the whole source; the caret stays
/// where it is, so the rendered view opens the part that holds it.
pub(super) fn toggle_source(state: &mut State) -> iced::Task<Message> {
    state.editing.writing = match state.editing.writing {
        editing::Writing::Rendered => editing::Writing::Source,
        editing::Writing::Source => editing::Writing::Rendered,
    };
    match state.editing.writing {
        editing::Writing::Source => {
            editing::leave_part(state);
            state.message = "editing the source".to_owned();
        }
        editing::Writing::Rendered => {
            state.message = "editing the rendered note".to_owned();
        }
    }
    focus_source_editor(state)
}

/// In the rendered view, open the part that holds the source caret so the
/// editor a focus request names is on screen.
pub(super) fn open_rendered_part(state: &mut State) {
    let is_editable = state
        .controller
        .as_ref()
        .is_some_and(|controller| controller.state().unavailable.is_none());
    if state.editing.writing == editing::Writing::Rendered && is_editable {
        editing::follow_caret(state);
    }
}

pub(super) fn handle_search_notes(state: &mut State) -> Option<iced::Task<Message>> {
    let outcome = match state.index.as_ref() {
        Some(index) => mneme_notes::search::run(
            index,
            &state.note_filter,
            mneme_notes::search::SEARCH_RESULT_LIMIT,
        )
        .map(|report| mneme_desktop::notes::query::NoteSearch::from_report(index, report))
        .map_err(|refusal| refusal.reason()),
        None => Err("search unavailable: the note index is still loading".to_owned()),
    };
    reads::apply_search(state, outcome);
    state.search_offset = 0;
    state.replacement_preview = None;
    state.replacement_message.clear();
    state.navigation.sidebar = navigation::SidebarMode::Search;
    Some(iced::Task::none())
}

pub(super) fn handle_edit(
    state: &mut State,
    action: iced::widget::text_editor::Action,
) -> iced::Task<Message> {
    let is_edit = action.is_edit();
    editing::perform(state, action);
    if !is_edit {
        // Focus, click, drag, scroll, selection and cursor moves change the
        // editor view only; they must never persist a draft (DesktopAudit-9).
        return iced::Task::none();
    }
    let task = persist_editor_text(state);
    editing::refresh_completion(state);
    task
}

/// Persist the editor's text as the open note's draft after a change.
///
/// Typing, undo and redo, replacements, completions and checklist toggles all
/// change the text through this one path.
pub(super) fn persist_editor_text(state: &mut State) -> iced::Task<Message> {
    research::source_changed(state);
    // A command in flight compares this counter, not the text: an edit made
    // while it ran must never be replaced by the command result (DesktopAudit-11).
    state.edit_sequence = state.edit_sequence.saturating_add(1);
    let text = state.editor.text();
    let outcome = {
        let Some(controller) = state.controller.as_mut() else {
            return iced::Task::none();
        };
        if controller.state().unavailable.is_some() {
            Err("the document is unavailable; the draft was not saved".to_owned())
        } else if text == controller.state().source {
            // The buffer is back to the committed text: there is no draft.
            if controller.state().draft.is_some() {
                controller
                    .discard_draft()
                    .map(|()| "editor matches the committed source".to_owned())
                    .map_err(|error| error.to_string())
            } else {
                Ok(String::new())
            }
        } else {
            controller
                .set_draft(text.as_str())
                .map(|()| String::new())
                .map_err(|error| error.to_string())
        }
    };
    if state.history_selected_sequence.is_some() {
        reads::clear_history_comparison(state);
    }
    match outcome {
        Ok(message) => {
            if !message.is_empty() {
                state.message = message;
            }
            state.refresh_preview();
            if state.editing.active_part.is_some() {
                editing::follow_caret(state);
            }
            reads::begin_images(state)
        }
        Err(message) => {
            state.message = message;
            iced::Task::none()
        }
    }
}

pub(super) fn handle_attach_image(state: &mut State) -> iced::Task<Message> {
    if state.work.command.instruction.is_some() {
        state.attachments.message = "wait for the current workspace command to finish".to_owned();
        return iced::Task::none();
    }
    let Some(document) = state
        .controller
        .as_ref()
        .map(|controller| controller.state())
    else {
        state.attachments.message = "open a note before attaching an image".to_owned();
        return iced::Task::none();
    };
    if document.unavailable.is_some() {
        state.attachments.message =
            "the current note is unavailable; image import was not started".to_owned();
        return iced::Task::none();
    }
    let path = state.attachments.path.trim();
    if path.is_empty() {
        state.attachments.message = "enter a local image path".to_owned();
        return iced::Task::none();
    }
    let path = std::path::PathBuf::from(path);
    let caption = state.attachments.caption.clone();
    if caption
        .chars()
        .take(mneme_doc::images::MAX_CAPTION_CHARS + 1)
        .count()
        > mneme_doc::images::MAX_CAPTION_CHARS
        || caption
            .chars()
            .any(|character| character == '\n' || character == '\r')
    {
        state.attachments.message = format!(
            "caption must be one line and at most {} characters",
            mneme_doc::images::MAX_CAPTION_CHARS
        );
        return iced::Task::none();
    }
    let base = document.revision;
    let scope = document.scope.clone();
    let Ok(nonce) = mneme_store::payload::random_bytes() else {
        state.attachments.message =
            "a fresh command identity is unavailable; image import was not started".to_owned();
        return iced::Task::none();
    };
    let key = format!(
        "desktop-image-{}",
        mneme_core::RecordId::from_bytes(nonce).to_hex()
    );
    state.attachments.message = "importing the local image off the UI thread …".to_owned();
    commands::begin_command(
        state,
        commands::CommandInstruction::ImageImport {
            images: vec![commands::ImageSource {
                origin: commands::ImageOrigin::File(path),
                caption,
            }],
            scope,
            base,
            key,
        },
    )
}

/// The caption a dropped image takes: its file name without the extension,
/// cut to the caption bound.
pub(super) fn dropped_caption(path: &std::path::Path) -> String {
    path.file_stem()
        .map(|stem| stem.to_string_lossy().replace(['\n', '\r'], " "))
        .unwrap_or_default()
        .chars()
        .take(mneme_doc::images::MAX_CAPTION_CHARS)
        .collect()
}

/// Take in a file dropped on the window: an image is attached to the open
/// note, a note file in this vault's folder opens and one from elsewhere is
/// imported as a new note; anything else is refused with a reason.
pub(super) fn handle_drop(state: &mut State, path: std::path::PathBuf) -> iced::Task<Message> {
    if path
        .extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| extension.eq_ignore_ascii_case("pdf"))
    {
        return editing::pages::import_file(state, path);
    }
    match mneme_desktop::notes::intake::transfer::classify(&path) {
        mneme_desktop::notes::intake::transfer::Dropped::Image if state.controller.is_none() => {
            editing::pages::import_file(state, path)
        }
        mneme_desktop::notes::intake::transfer::Dropped::Image => {
            let caption = dropped_caption(&path);
            state.attachments.queue.push(commands::ImageSource {
                origin: commands::ImageOrigin::File(path),
                caption,
            });
            start_queued_images(state)
        }
        mneme_desktop::notes::intake::transfer::Dropped::Note => open_dropped_note(state, path),
        mneme_desktop::notes::intake::transfer::Dropped::Other => {
            state.message = format!(
                "{} is not a PNG, JPEG, PDF, Markdown or AsciiDoc file",
                path.display()
            );
            iced::Task::none()
        }
    }
}

/// Open a dropped note file that this folder vault already holds, or import
/// it as a new note.
pub(super) fn open_dropped_note(
    state: &mut State,
    path: std::path::PathBuf,
) -> iced::Task<Message> {
    let folder = state
        .vault
        .as_ref()
        .and_then(mneme_desktop::notes::Vault::folder);
    let held = folder
        .zip(std::fs::canonicalize(&path).ok())
        .and_then(|(folder, file)| {
            file.strip_prefix(&folder)
                .ok()
                .map(|relative| relative.to_string_lossy().replace('\\', "/"))
        });
    if let Some(relative) = held {
        let document = state
            .index
            .as_ref()
            .and_then(|index| index.at_path(&relative))
            .map(|note| note.document);
        return match document {
            Some(document) => open_note(state, document),
            None => {
                state.message = format!(
                    "{relative} is in this vault's folder; the next folder sync imports it"
                );
                iced::Task::none()
            }
        };
    }
    commands::begin_command(
        state,
        commands::CommandInstruction::Note(commands::NoteInstruction::ImportFile(path)),
    )
}

/// Import the images waiting in the queue, together, when no command runs and
/// a note can take them.
pub(super) fn start_queued_images(state: &mut State) -> iced::Task<Message> {
    if state.attachments.queue.is_empty() || state.work.command.instruction.is_some() {
        return iced::Task::none();
    }
    let Some(document) = state
        .controller
        .as_ref()
        .map(|controller| controller.state())
        .filter(|document| document.unavailable.is_none())
    else {
        state.attachments.queue.clear();
        state.message = "open a note to attach images to it".to_owned();
        return iced::Task::none();
    };
    let base = document.revision;
    let scope = document.scope.clone();
    let Ok(nonce) = mneme_store::payload::random_bytes() else {
        state.attachments.queue.clear();
        state.attachments.message =
            "a fresh command identity is unavailable; image import was not started".to_owned();
        return iced::Task::none();
    };
    let key = format!(
        "desktop-image-{}",
        mneme_core::RecordId::from_bytes(nonce).to_hex()
    );
    let images = std::mem::take(&mut state.attachments.queue);
    let message = match images.len() {
        1 => "importing the image off the UI thread …".to_owned(),
        count => format!("importing {count} images off the UI thread …"),
    };
    commands::report_image(state, message);
    commands::begin_command(
        state,
        commands::CommandInstruction::ImageImport {
            images,
            scope,
            base,
            key,
        },
    )
}

pub(super) fn handle_save(state: &mut State) -> iced::Task<Message> {
    commands::begin_command(
        state,
        commands::CommandInstruction::Document(commands::DocumentInstruction::SaveDraft),
    )
}

pub(super) fn handle_refresh(state: &mut State) -> iced::Task<Message> {
    commands::begin_command(
        state,
        commands::CommandInstruction::Document(commands::DocumentInstruction::Refresh(
            commands::RefreshCause::Requested,
        )),
    )
}

/// Today's local calendar date for the agenda, from the daily notes' clock
/// (the local zone's TZif offset, or UTC when no zone can be read).
pub(super) fn local_today_from_system_clock() -> Option<String> {
    let local = mneme_desktop::notes::daily::now()?;
    mneme_notes::editing::tasks::parse_date(&local.date_time.date_text())
}

/// Revalidate through a background metadata read.
///
/// The read never opens the workspace on the UI thread; its result decides
/// whether a refresh command is dispatched (DesktopAudit-1, DesktopAudit-10).
pub(super) fn handle_revalidate(state: &mut State) -> iced::Task<Message> {
    // The time-travel view is vault-scoped: its custody is rechecked on
    // every tick, whether or not a note is open.
    let custody = views::epistemics::poll(state);
    if state.ink.is_open() {
        return iced::Task::batch([custody, editing::ink::revalidate(state)]);
    }
    state.local_date_ticks = state.local_date_ticks.saturating_add(1);
    if state.local_date_ticks >= LOCAL_DATE_CHECK_TICKS {
        state.local_date_ticks = 0;
        let today = local_today_from_system_clock();
        if state.local_today != today {
            state.local_today = today;
            state.refresh_embeds();
        }
    }
    if let Some(sync) = begin_folder_sync(state) {
        return iced::Task::batch([custody, sync]);
    }
    // Direction is vault-scoped: its fence is checked whether or not a note
    // is open, so another process's direction revision clears a stale
    // listing either way.
    let direction = direction::poll(state);
    if state.controller.is_none() {
        return iced::Task::batch([custody, direction]);
    }
    if state.work.command.instruction.is_some() {
        // The command's own result refreshes the shell; the automatic poll is
        // skipped while one is in flight.
        return iced::Task::batch([custody, direction]);
    }
    iced::Task::batch([
        custody,
        direction,
        reads::begin_read(state, reads::ReadKind::Metadata, None),
    ])
}

/// Revalidation ticks between two syncs of a folder vault: about six seconds.
pub(super) const FOLDER_SYNC_TICKS: u32 = 3;
/// Thirty two-second revalidation ticks keep agenda dates current.
pub(super) const LOCAL_DATE_CHECK_TICKS: u8 = 30;

/// Start a sync of a folder vault every [`FOLDER_SYNC_TICKS`] revalidations
/// while no command runs.
pub(super) fn begin_folder_sync(state: &mut State) -> Option<iced::Task<Message>> {
    let scan = state.folder_scan.clone()?;
    if state.work.job.is_command_running() {
        return None;
    }
    state.folder_ticks = state.folder_ticks.saturating_add(1);
    if state.folder_ticks < FOLDER_SYNC_TICKS {
        return None;
    }
    state.folder_ticks = 0;
    Some(commands::begin_command(
        state,
        commands::CommandInstruction::FolderSync(Box::new(scan)),
    ))
}

pub(super) fn handle_commit_property(state: &mut State) -> Option<iced::Task<Message>> {
    let Some(selection) = state.property_selection.clone() else {
        state.message = "document has no bound entity".to_owned();
        return Some(iced::Task::none());
    };
    if state.property_stale {
        state.message = "the property form is stale; reload the note before committing".to_owned();
        return Some(iced::Task::none());
    }
    if state.property_read_only {
        state.message =
            "this property value is read-only; unsupported typed values are not edited".to_owned();
        return Some(iced::Task::none());
    }
    if state.property_name.trim().is_empty() {
        state.message = "property name is required".to_owned();
        return Some(iced::Task::none());
    }
    let name = state.property_name.trim().to_owned();
    let Some(original) = state
        .controller
        .as_ref()
        .and_then(|controller| bound_entity(controller.state()))
        .and_then(|entity| {
            entity
                .editable_properties
                .iter()
                .find(|property| property.name == name)
        })
        .map(|property| property.value.clone())
    else {
        state.message = "the property form no longer matches this entity".to_owned();
        return Some(iced::Task::none());
    };
    let value = match parse_property_text(&original, &state.property_value) {
        Ok(value) => value,
        Err(error) => {
            state.message = error;
            return Some(iced::Task::none());
        }
    };
    Some(commands::begin_command(
        state,
        commands::CommandInstruction::Document(commands::DocumentInstruction::EditProperty {
            selection,
            name,
            value,
        }),
    ))
}

pub(super) fn handle_clear_binding(state: &mut State) -> Option<iced::Task<Message>> {
    let Some(selection) = state.property_selection.clone() else {
        state.message = "document has no bound entity".to_owned();
        return Some(iced::Task::none());
    };
    Some(commands::begin_command(
        state,
        commands::CommandInstruction::Document(commands::DocumentInstruction::ChangeBinding {
            selection,
            entity: None,
        }),
    ))
}

pub(super) fn handle_graph_node(state: &mut State, node: mneme_core::RecordId) {
    state.graph_selection = Some(GraphSelection::Node(node));
    state.graph_message =
        "entity selected; associated documents and evidence are shown below".to_owned();
}

pub(super) fn handle_graph_edge(state: &mut State, edge: mneme_core::RecordId) {
    state.graph_selection = Some(GraphSelection::Edge(edge));
    state.graph_message =
        "edge selected; available canonical relation provenance is shown below".to_owned();
}

pub(super) fn handle_inspect_claim(
    state: &mut State,
    claim: mneme_core::RecordId,
) -> iced::Task<Message> {
    reads::begin_read(state, reads::ReadKind::Claim, Some(claim))
}

pub(super) fn handle_inspect_evidence(
    state: &mut State,
    evidence: mneme_core::RecordId,
) -> iced::Task<Message> {
    reads::begin_read(state, reads::ReadKind::Evidence, Some(evidence))
}

pub(super) fn handle_inspect_checkpoint(
    state: &mut State,
    checkpoint: mneme_core::RecordId,
) -> iced::Task<Message> {
    reads::begin_read(state, reads::ReadKind::Checkpoint, Some(checkpoint))
}

pub(super) fn handle_run_recall(state: &mut State) -> Option<iced::Task<Message>> {
    let Some(runner) = state.recall_runner.clone() else {
        state.recall_message = "no workspace is open".to_owned();
        return Some(iced::Task::none());
    };
    let query = state.recall_query.trim().to_owned();
    if query.is_empty() {
        state.recall_message = "enter a recall query".to_owned();
        return Some(iced::Task::none());
    }
    let (query_id, cancellation) = state.recall.begin(query.clone());
    state.recall_message = format!("query {query_id} running");
    let task_query = query.clone();
    Some(iced::Task::perform(
        async move {
            runner
                .recall(&task_query, 500, cancellation)
                .map_err(|error| error.to_string())
        },
        move |result| Message::RecallFinished {
            query_id,
            query,
            result: Box::new(result),
        },
    ))
}

pub(super) fn handle_cancel_recall(state: &mut State) {
    if state.recall.cancel() {
        state.recall_message = "cancellation requested".to_owned();
    } else {
        state.recall_message = "no recall query is running".to_owned();
    }
}

pub(super) fn handle_recall_finished(
    state: &mut State,
    query_id: u64,
    query: String,
    result: Box<Result<mneme_recall::Response, String>>,
) {
    let is_accepted = state.recall.finish(
        query_id,
        query,
        (*result).map_err(mneme_desktop::model::UiError::State),
    );
    if is_accepted {
        state.recall_message = format!("query {query_id} finished");
    } else {
        state.recall_message =
            format!("query {query_id} was superseded and did not replace the active view");
    }
}
