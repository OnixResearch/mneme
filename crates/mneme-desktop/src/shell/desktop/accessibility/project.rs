//! Live semantic accessibility tree projection from desktop shell [`State`].

use super::super::*;

mod panes;
use super::focus::{
    ContextTabKey, DirectionModeKey, FocusControl, GraphScopeKey, MAX_INBOX_FOCUS_ITEMS,
    MAX_SIDEBAR_FOCUS_NOTES, SidebarModeKey, active_focus,
};
use super::schema::{
    AccessibilityTree, LivePoliteness, NativeBridgeStatus, Node, NodeAction, NodeId, NodeState,
    Role,
};
use panes::*;

/// Minimum valid ARIA heading level.
const MIN_HEADING_LEVEL: u8 = 1;
/// Maximum valid ARIA heading level.
const MAX_HEADING_LEVEL: u8 = 6;
/// Maximum characters of editor text included inline in the accessibility node value.
const MAX_EDITOR_VALUE_CHARS: usize = 512;
/// Maximum preview items projected into the rendered preview region.
const MAX_PREVIEW_TASKS: usize = 32;
/// Maximum links or outline items projected in context inspector lists.
const MAX_CONTEXT_LIST_ITEMS: usize = 32;

/// Project a complete AccessKit-aligned [`AccessibilityTree`] from live desktop [`State`].
pub(in crate::shell::desktop) fn project_tree(state: &State) -> AccessibilityTree {
    let focused_key = active_focus(state).map(|control| control.semantic_key());
    let mut builder = TreeBuilder::new(focused_key);

    let window_title = window_accessible_name(state);
    let root_id = builder.add_root("mneme.window", Role::Window, window_title);

    if let onboarding::Session::Initial {
        dialog: Some(dialog),
        ..
    } = &state.folder_open
    {
        project_onboarding_dialog(&mut builder, root_id, dialog);
        return builder.finish(root_id);
    }

    project_banner(&mut builder, root_id, state);
    project_live_regions(&mut builder, root_id, state);
    project_navigation(&mut builder, root_id, state);
    project_main(&mut builder, root_id, state);
    project_context(&mut builder, root_id, state);

    if let Some(picker) = state.navigation.picker.as_ref() {
        project_picker_dialog(&mut builder, root_id, state, picker);
    }
    if let Some(form) = state.export_form.as_ref() {
        project_export_dialog(&mut builder, root_id, form);
    }

    builder.finish(root_id)
}

fn window_accessible_name(state: &State) -> String {
    match state.controller.as_ref() {
        Some(controller) => {
            let title = non_empty(&controller.state().title, "Untitled note");
            format!("Mneme — {title}")
        }
        None => "Mneme — local knowledge workspace".to_owned(),
    }
}

fn non_empty<'a>(text: &'a str, fallback: &'a str) -> &'a str {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        fallback
    } else {
        trimmed
    }
}

struct TreeBuilder {
    nodes: Vec<Node>,
    focused_key: Option<String>,
    focused_node_id: Option<NodeId>,
}

impl TreeBuilder {
    fn new(focused_key: Option<String>) -> Self {
        Self {
            nodes: Vec::new(),
            focused_key,
            focused_node_id: None,
        }
    }

    fn add_root(&mut self, key: &str, role: Role, name: impl Into<String>) -> NodeId {
        let id = NodeId::from_key(key);
        self.nodes.push(Node {
            id,
            semantic_key: key.to_owned(),
            role,
            name: name.into(),
            description: None,
            value: None,
            level: None,
            state: NodeState::default(),
            live: LivePoliteness::Off,
            actions: Vec::new(),
            children: Vec::new(),
            parent: None,
        });
        id
    }

    fn add_child(
        &mut self,
        parent: NodeId,
        key: impl Into<String>,
        role: Role,
        name: impl Into<String>,
        mut spec: NodeSpec,
    ) -> NodeId {
        let key = key.into();
        let id = NodeId::from_key(&key);
        let is_focused = self.focused_key.as_deref() == Some(key.as_str())
            && spec.state.is_focusable
            && !spec.state.is_disabled;
        if is_focused {
            spec.state.is_focused = true;
            self.focused_node_id = Some(id);
        }
        if let Some(parent_node) = self.nodes.iter_mut().find(|node| node.id == parent) {
            parent_node.children.push(id);
        }
        self.nodes.push(Node {
            id,
            semantic_key: key,
            role,
            name: name.into(),
            description: spec.description,
            value: spec.value,
            level: spec.level,
            state: spec.state,
            live: spec.live,
            actions: spec.actions,
            children: Vec::new(),
            parent: Some(parent),
        });
        id
    }

    fn finish(self, root_id: NodeId) -> AccessibilityTree {
        AccessibilityTree {
            root_id,
            focused_node_id: self.focused_node_id,
            nodes: self.nodes,
            native_bridge: NativeBridgeStatus::current(),
        }
    }
}

#[derive(Default)]
struct NodeSpec {
    description: Option<String>,
    value: Option<String>,
    level: Option<u8>,
    state: NodeState,
    live: LivePoliteness,
    actions: Vec<NodeAction>,
}

impl NodeSpec {
    fn landmark() -> Self {
        Self::default()
    }

    fn heading(level: u8) -> Self {
        Self {
            level: Some(level.clamp(MIN_HEADING_LEVEL, MAX_HEADING_LEVEL)),
            ..Self::default()
        }
    }

    fn button() -> Self {
        Self {
            state: NodeState {
                is_focusable: true,
                ..NodeState::default()
            },
            actions: vec![NodeAction::Focus, NodeAction::Click],
            ..Self::default()
        }
    }

    fn tab(is_selected: bool) -> Self {
        Self {
            state: NodeState {
                is_focusable: true,
                is_selected: Some(is_selected),
                ..NodeState::default()
            },
            actions: vec![NodeAction::Focus, NodeAction::Click],
            ..Self::default()
        }
    }

    fn text_input(value: impl Into<String>) -> Self {
        Self {
            value: Some(value.into()),
            state: NodeState {
                is_focusable: true,
                ..NodeState::default()
            },
            actions: vec![NodeAction::Focus, NodeAction::SetValue],
            ..Self::default()
        }
    }

    fn selectable_item(is_selected: bool) -> Self {
        Self {
            state: NodeState {
                is_focusable: true,
                is_selected: Some(is_selected),
                ..NodeState::default()
            },
            actions: vec![NodeAction::Focus, NodeAction::Click],
            ..Self::default()
        }
    }
}

fn project_banner(builder: &mut TreeBuilder, root: NodeId, state: &State) {
    let banner = builder.add_child(
        root,
        "mneme.banner",
        Role::Banner,
        "Workspace header",
        NodeSpec::landmark(),
    );
    let scope_text = state
        .vault
        .as_ref()
        .map(|vault| vault.scope().to_string())
        .unwrap_or_else(|| "no workspace".to_owned());
    builder.add_child(
        banner,
        "mneme.header.brand",
        Role::Label,
        format!("Mneme ({scope_text})"),
        NodeSpec::default(),
    );
    if let Some(work_label) = views::running_work(state) {
        builder.add_child(
            banner,
            FocusControl::HeaderCancelWork.semantic_key(),
            Role::Button,
            work_label,
            NodeSpec::button(),
        );
    }
    let theme_label = if state.dark {
        "Switch to Light mode"
    } else {
        "Switch to Dark mode"
    };
    builder.add_child(
        banner,
        FocusControl::HeaderThemeToggle.semantic_key(),
        Role::Button,
        theme_label,
        NodeSpec::button(),
    );
}

fn project_live_regions(builder: &mut TreeBuilder, root: NodeId, state: &State) {
    if let Some(status_text) = polite_status_text(state) {
        builder.add_child(
            root,
            "mneme.live.status",
            Role::Status,
            "Workspace status",
            NodeSpec {
                value: Some(status_text),
                live: LivePoliteness::Polite,
                ..NodeSpec::default()
            },
        );
    }
    if let Some(alert_text) = assertive_alert_text(state) {
        builder.add_child(
            root,
            "mneme.live.alert",
            Role::Alert,
            "Workspace alert",
            NodeSpec {
                value: Some(alert_text),
                live: LivePoliteness::Assertive,
                ..NodeSpec::default()
            },
        );
    }
}

fn polite_status_text(state: &State) -> Option<String> {
    let footer = views::footer(state);
    if !footer.trim().is_empty() {
        return Some(footer);
    }
    if !state.editing.autosave_status.trim().is_empty() {
        return Some(state.editing.autosave_status.clone());
    }
    if !state.folder_status.trim().is_empty() {
        return Some(state.folder_status.clone());
    }
    state
        .accessibility
        .latest_announcement(LivePoliteness::Polite)
        .map(|entry| entry.text.clone())
}

fn assertive_alert_text(state: &State) -> Option<String> {
    let mut alerts = Vec::new();
    if let Some(controller) = state.controller.as_ref()
        && let Some(unavailable) = controller.state().unavailable.as_ref()
    {
        alerts.push(format!("document unavailable: {unavailable:?}"));
    }
    if let Some(recovery) = state.recovery.as_ref()
        && !recovery.trim().is_empty()
    {
        alerts.push(format!("recovery: {recovery}"));
    }
    if !state.keymap_problem.trim().is_empty() {
        alerts.push(state.keymap_problem.clone());
    }
    if let Some(problem) = state.assistant_config_problem.as_ref()
        && !problem.trim().is_empty()
    {
        alerts.push(format!("assistant configuration error: {problem}"));
    }
    if let Some(problem) = state.window_problem.as_ref()
        && !problem.trim().is_empty()
    {
        alerts.push(format!("window settings error: {problem}"));
    }
    if let Some(failure) = state.media.failure.as_ref()
        && !failure.trim().is_empty()
    {
        alerts.push(format!("media error: {failure}"));
    }
    if let Some((_, error)) = state.media.playback_error.as_ref()
        && !error.trim().is_empty()
    {
        alerts.push(format!("audio playback error: {error}"));
    }
    if super::is_error_message(&state.message) {
        alerts.push(state.message.clone());
    }
    if alerts.is_empty()
        && let Some(announcement) = state
            .accessibility
            .latest_announcement(LivePoliteness::Assertive)
    {
        alerts.push(announcement.text.clone());
    }
    (!alerts.is_empty()).then(|| alerts.join(" · "))
}

fn project_navigation(builder: &mut TreeBuilder, root: NodeId, state: &State) {
    let nav = builder.add_child(
        root,
        "mneme.navigation",
        Role::Navigation,
        "Workspace navigation",
        NodeSpec::landmark(),
    );
    project_sidebar_actions(builder, nav, state);
    project_sidebar_modes(builder, nav, state);
    project_open_tabs(builder, nav, state);
    project_bookmarks(builder, nav, state);
    project_sidebar_notes(builder, nav, state);
    project_new_note_form(builder, nav, state);
}

fn project_sidebar_actions(builder: &mut TreeBuilder, nav: NodeId, state: &State) {
    let waiting = state
        .inbox
        .as_ref()
        .map_or(0, |inbox| inbox.proposals.total)
        .saturating_add(state.conflicts.len())
        .saturating_add(state.missing_files.len())
        .saturating_add(state.unmerged.len());
    let inbox_label = if waiting > 0 {
        format!("Inbox ({waiting} waiting)")
    } else {
        "Inbox".to_owned()
    };
    builder.add_child(
        nav,
        FocusControl::SidebarInboxToggle.semantic_key(),
        Role::Button,
        inbox_label,
        NodeSpec {
            state: NodeState {
                is_focusable: true,
                is_selected: Some(state.navigation.is_inbox_open),
                ..NodeState::default()
            },
            actions: vec![NodeAction::Focus, NodeAction::Click],
            ..NodeSpec::default()
        },
    );
    builder.add_child(
        nav,
        FocusControl::SidebarGraphToggle.semantic_key(),
        Role::Button,
        "Graph",
        NodeSpec {
            state: NodeState {
                is_focusable: true,
                is_selected: Some(state.navigation.link_graph.is_some()),
                ..NodeState::default()
            },
            actions: vec![NodeAction::Focus, NodeAction::Click],
            ..NodeSpec::default()
        },
    );
    builder.add_child(
        nav,
        FocusControl::SidebarResearchToggle.semantic_key(),
        Role::Button,
        "Research",
        NodeSpec {
            state: NodeState {
                is_focusable: true,
                is_selected: Some(state.research.is_open),
                ..NodeState::default()
            },
            actions: vec![NodeAction::Focus, NodeAction::Click],
            ..NodeSpec::default()
        },
    );
    builder.add_child(
        nav,
        FocusControl::SidebarEpistemicsToggle.semantic_key(),
        Role::Button,
        "Time travel",
        NodeSpec {
            state: NodeState {
                is_focusable: true,
                is_selected: Some(state.epistemics.is_open()),
                ..NodeState::default()
            },
            actions: vec![NodeAction::Focus, NodeAction::Click],
            ..NodeSpec::default()
        },
    );
    builder.add_child(
        nav,
        FocusControl::SidebarNoteFilter.semantic_key(),
        Role::TextInput,
        "Filter notes",
        NodeSpec::text_input(state.note_filter.clone()),
    );
    builder.add_child(
        nav,
        FocusControl::SidebarSearchButton.semantic_key(),
        Role::Button,
        "Search notes",
        NodeSpec::button(),
    );
    let archived_label = if state.show_archived {
        format!("Hide archived ({})", state.archived_count)
    } else {
        format!("Show archived ({})", state.archived_count)
    };
    builder.add_child(
        nav,
        FocusControl::SidebarArchivedToggle.semantic_key(),
        Role::Button,
        archived_label,
        NodeSpec::button(),
    );
}

fn project_sidebar_modes(builder: &mut TreeBuilder, nav: NodeId, state: &State) {
    let tablist = builder.add_child(
        nav,
        "mneme.sidebar.modes",
        Role::TabList,
        "Sidebar view",
        NodeSpec::default(),
    );
    let current = SidebarModeKey::from_internal(state.navigation.sidebar);
    for mode in SidebarModeKey::ALL {
        builder.add_child(
            tablist,
            FocusControl::SidebarModeTab(mode).semantic_key(),
            Role::Tab,
            mode.label(),
            NodeSpec::tab(mode == current),
        );
    }
}

fn project_open_tabs(builder: &mut TreeBuilder, nav: NodeId, state: &State) {
    let items = state.navigation.tabs.open();
    if items.is_empty() {
        return;
    }
    let active = state
        .controller
        .as_ref()
        .map(|controller| controller.state().document);
    let tablist = builder.add_child(
        nav,
        "mneme.sidebar.tabs",
        Role::TabList,
        "Open note tabs",
        NodeSpec::default(),
    );
    for document in items {
        let title = note_title_for(state, *document);
        builder.add_child(
            tablist,
            FocusControl::OpenTab(*document).semantic_key(),
            Role::Tab,
            title,
            NodeSpec::tab(active == Some(*document)),
        );
    }
}

fn project_bookmarks(builder: &mut TreeBuilder, nav: NodeId, state: &State) {
    if state.bookmarks.is_empty() {
        return;
    }
    let list = builder.add_child(
        nav,
        "mneme.sidebar.bookmarks",
        Role::List,
        "Bookmarks",
        NodeSpec::default(),
    );
    for (index, target) in state.bookmarks.iter().enumerate() {
        let Ok(position) = u32::try_from(index) else {
            break;
        };
        let label = bookmark_label(target, position);
        builder.add_child(
            list,
            FocusControl::BookmarkItem(position).semantic_key(),
            Role::ListItem,
            label,
            NodeSpec::selectable_item(false),
        );
    }
}

fn bookmark_label(target: &mneme_desktop::notes::pins::Target, index: u32) -> String {
    match target {
        mneme_desktop::notes::pins::Target::Document { document } => {
            format!("Bookmarked note {}", non_empty(document, "item"))
        }
        mneme_desktop::notes::pins::Target::Heading { heading, .. } => {
            non_empty(heading, "Bookmarked heading").to_owned()
        }
        mneme_desktop::notes::pins::Target::Search { query, .. } => {
            format!(
                "Search bookmark {}: {}",
                index.saturating_add(1),
                non_empty(query, "query")
            )
        }
    }
}

fn project_sidebar_notes(builder: &mut TreeBuilder, nav: NodeId, state: &State) {
    let list = builder.add_child(
        nav,
        "mneme.sidebar.notes",
        Role::List,
        "Notes",
        NodeSpec {
            description: Some(format!("{} notes", state.notes_total)),
            ..NodeSpec::default()
        },
    );
    if state.navigation.sidebar != navigation::SidebarMode::List {
        return;
    }
    let open = state
        .controller
        .as_ref()
        .map(|controller| controller.state().document);
    for position in navigation::visible_positions(state, open)
        .into_iter()
        .take(MAX_SIDEBAR_FOCUS_NOTES)
    {
        if let Some(note) = state.notes.get(position) {
            let label = non_empty(&note.title, non_empty(&note.path, "Untitled note")).to_owned();
            builder.add_child(
                list,
                FocusControl::SidebarNoteItem(note.document).semantic_key(),
                Role::ListItem,
                label,
                NodeSpec {
                    description: Some(note.path.clone()),
                    ..NodeSpec::selectable_item(open == Some(note.document))
                },
            );
        }
    }
}

fn project_new_note_form(builder: &mut TreeBuilder, nav: NodeId, state: &State) {
    builder.add_child(
        nav,
        FocusControl::SidebarNewNoteTitle.semantic_key(),
        Role::TextInput,
        "New note title",
        NodeSpec::text_input(state.new_note_title.clone()),
    );
    builder.add_child(
        nav,
        FocusControl::SidebarCreateNoteButton.semantic_key(),
        Role::Button,
        "Create note",
        NodeSpec::button(),
    );
}

fn project_main(builder: &mut TreeBuilder, root: NodeId, state: &State) {
    if state.research.is_open {
        project_research_main(builder, root, state);
        return;
    }
    if let Some(scope) = state.navigation.link_graph {
        project_graph_main(builder, root, state, scope);
        return;
    }
    if state.navigation.is_inbox_open {
        project_inbox_main(builder, root, state);
        return;
    }
    if state.epistemics.is_open() {
        project_epistemics_main(builder, root, state);
        return;
    }
    if state.sync_panel.is_open() {
        project_sync_main(builder, root, state);
        return;
    }
    if state.context_tab == ContextTab::Engine {
        project_engine_main(builder, root, state);
        return;
    }
    project_note_main(builder, root, state);
}

fn project_note_main(builder: &mut TreeBuilder, root: NodeId, state: &State) {
    let main = builder.add_child(
        root,
        "mneme.main",
        Role::Main,
        "Note editor and preview",
        NodeSpec::landmark(),
    );
    let Some(controller) = state.controller.as_ref() else {
        builder.add_child(
            main,
            "mneme.note.empty-heading",
            Role::Heading,
            "No note open",
            NodeSpec::heading(1),
        );
        return;
    };
    let doc = controller.state();
    let title = non_empty(&doc.title, "Untitled note").to_owned();
    let is_dirty = doc.draft.is_some();
    let is_unavailable = doc.unavailable.is_some();
    builder.add_child(
        main,
        "mneme.note.title",
        Role::Heading,
        title.clone(),
        NodeSpec::heading(1),
    );
    if !is_unavailable {
        let toggle_label = match state.editing.writing {
            editing::Writing::Rendered => "Switch to source editor",
            editing::Writing::Source => "Switch to rendered preview",
        };
        builder.add_child(
            main,
            FocusControl::NoteToggleSource.semantic_key(),
            Role::Button,
            toggle_label,
            NodeSpec::button(),
        );
        builder.add_child(
            main,
            FocusControl::NoteSave.semantic_key(),
            Role::Button,
            if is_dirty {
                "Save note (unsaved changes)"
            } else {
                "Save note"
            },
            NodeSpec::button(),
        );
        builder.add_child(
            main,
            FocusControl::NoteRefresh.semantic_key(),
            Role::Button,
            "Refresh note",
            NodeSpec::button(),
        );
    }
    let document_node = builder.add_child(
        main,
        "mneme.note.document",
        Role::Document,
        title,
        NodeSpec {
            description: Some(format!(
                "{} · revision {} · {}",
                doc.path,
                doc.revision,
                if is_dirty { "draft" } else { "committed" }
            )),
            state: NodeState {
                is_dirty,
                is_read_only: is_unavailable || state.editing.writing == editing::Writing::Rendered,
                ..NodeState::default()
            },
            ..NodeSpec::default()
        },
    );
    for (index, heading) in state
        .headings
        .iter()
        .take(MAX_CONTEXT_LIST_ITEMS)
        .enumerate()
    {
        let heading_label = non_empty(&heading.text, "Section heading").to_owned();
        builder.add_child(
            document_node,
            format!("mneme.note.heading.{index}"),
            Role::Heading,
            heading_label,
            NodeSpec::heading(heading.level),
        );
    }
    if !is_unavailable {
        let cursor = state.editor.cursor();
        let line = cursor.position.line.saturating_add(1);
        let column = cursor.position.column.saturating_add(1);
        let snippet: String = state
            .editor
            .text()
            .chars()
            .take(MAX_EDITOR_VALUE_CHARS)
            .collect();
        builder.add_child(
            document_node,
            FocusControl::SourceEditor.semantic_key(),
            Role::TextInput,
            "Source editor",
            NodeSpec {
                value: Some(snippet),
                description: Some(format!(
                    "line {line}, column {column} · {} · {}",
                    if is_dirty { "modified draft" } else { "saved" },
                    match state.editing.writing {
                        editing::Writing::Rendered => "rendered mode",
                        editing::Writing::Source => "source mode",
                    }
                )),
                state: NodeState {
                    is_focusable: true,
                    is_dirty,
                    is_read_only: false,
                    ..NodeState::default()
                },
                actions: vec![NodeAction::Focus, NodeAction::SetValue],
                ..NodeSpec::default()
            },
        );
    }
    if state.editing.writing == editing::Writing::Rendered {
        let preview_region = builder.add_child(
            document_node,
            "mneme.note.rendered-preview",
            Role::Region,
            "Rendered note preview",
            NodeSpec {
                state: NodeState {
                    is_read_only: true,
                    ..NodeState::default()
                },
                ..NodeSpec::default()
            },
        );
        project_preview_tasks(builder, preview_region, state);
    }
    if let Some(find) = state.editing.find.as_ref() {
        let find_region = builder.add_child(
            main,
            "mneme.note.find",
            Role::Region,
            "Find and replace",
            NodeSpec::landmark(),
        );
        builder.add_child(
            find_region,
            editing::FOCUS_FIND,
            Role::TextInput,
            "Find in note",
            NodeSpec {
                description: Some(find.status()),
                ..NodeSpec::text_input(find.query.clone())
            },
        );
    }
}

fn project_preview_tasks(builder: &mut TreeBuilder, preview_region: NodeId, state: &State) {
    let mut emitted = 0usize;
    for block in &state.preview {
        if let mneme_desktop::preview::Block::List { items, .. } = block {
            for item in items {
                if emitted >= MAX_PREVIEW_TASKS {
                    return;
                }
                if let Some(task) = item.task {
                    let label = item
                        .spans
                        .iter()
                        .map(span_plain_text)
                        .collect::<Vec<_>>()
                        .join(" ");
                    let name = non_empty(&label, "Checklist item").to_owned();
                    builder.add_child(
                        preview_region,
                        format!("mneme.note.task.{emitted}"),
                        Role::CheckBox,
                        name,
                        NodeSpec {
                            state: NodeState {
                                is_focusable: true,
                                is_checked: Some(task.is_done),
                                ..NodeState::default()
                            },
                            actions: vec![NodeAction::Focus, NodeAction::Click],
                            ..NodeSpec::default()
                        },
                    );
                    emitted = emitted.saturating_add(1);
                }
            }
        }
    }
}

fn span_plain_text(span: &mneme_desktop::preview::Span) -> String {
    match span {
        mneme_desktop::preview::Span::Text(text)
        | mneme_desktop::preview::Span::Strong(text)
        | mneme_desktop::preview::Span::Emphasis(text)
        | mneme_desktop::preview::Span::Code(text) => text.clone(),
        mneme_desktop::preview::Span::Link { label, target, .. } => {
            non_empty(label, target).to_owned()
        }
        mneme_desktop::preview::Span::Math { source, .. } => source.clone(),
        mneme_desktop::preview::Span::FootnoteReference { label, .. } => format!("[{label}]"),
        mneme_desktop::preview::Span::LineBreak => " ".to_owned(),
    }
}

fn project_inbox_main(builder: &mut TreeBuilder, root: NodeId, state: &State) {
    let main = builder.add_child(
        root,
        "mneme.main",
        Role::Main,
        "Inbox",
        NodeSpec::landmark(),
    );
    builder.add_child(
        main,
        "mneme.inbox.heading",
        Role::Heading,
        "Inbox",
        NodeSpec::heading(1),
    );
    builder.add_child(
        main,
        FocusControl::InboxBackToNotes.semantic_key(),
        Role::Button,
        "Back to notes",
        NodeSpec::button(),
    );
    if !state.conflicts.is_empty() {
        let conflicts = builder.add_child(
            main,
            "mneme.inbox.conflicts",
            Role::List,
            "Sync conflicts",
            NodeSpec::default(),
        );
        for conflict in state.conflicts.iter().take(MAX_INBOX_FOCUS_ITEMS) {
            let copy = &conflict.conflict.copy;
            let label = format!("Conflict copy {copy}");
            builder.add_child(
                conflicts,
                FocusControl::InboxConflictItem(copy.clone()).semantic_key(),
                Role::ListItem,
                label,
                NodeSpec::selectable_item(state.compared_copy.as_deref() == Some(copy.as_str())),
            );
        }
    }
    let proposals = builder.add_child(
        main,
        "mneme.inbox.proposals",
        Role::List,
        "Pending proposals",
        NodeSpec::default(),
    );
    if let Some(inbox) = state.inbox.as_ref() {
        for proposal in inbox.proposals.items.iter().take(MAX_INBOX_FOCUS_ITEMS) {
            let summary = format!(
                "{} {} {} (proposed by {})",
                proposal.subject, proposal.predicate, proposal.value, proposal.proposed_by
            );
            builder.add_child(
                proposals,
                FocusControl::InboxProposalItem(proposal.claim).semantic_key(),
                Role::ListItem,
                summary,
                NodeSpec::selectable_item(false),
            );
        }
    }
    if let Some(mneme_desktop::model::views::audit::ClaimInspector::Available {
        explanation, ..
    }) = state.claim_inspector.as_ref()
    {
        let review = builder.add_child(
            main,
            "mneme.inbox.review",
            Role::Region,
            "Proposal review",
            NodeSpec::landmark(),
        );
        if explanation.assertion.lifecycle == mneme_core::Lifecycle::Proposed {
            builder.add_child(
                review,
                FocusControl::InboxRationale.semantic_key(),
                Role::TextInput,
                "Proposal decision rationale",
                NodeSpec::text_input(state.proposal_rationale.clone()),
            );
            builder.add_child(
                review,
                FocusControl::InboxAcceptProposal.semantic_key(),
                Role::Button,
                "Accept proposal",
                NodeSpec::button(),
            );
            builder.add_child(
                review,
                FocusControl::InboxRejectProposal.semantic_key(),
                Role::Button,
                "Reject proposal",
                NodeSpec::button(),
            );
        }
        builder.add_child(
            review,
            FocusControl::InboxToggleInspector.semantic_key(),
            Role::Button,
            if state.navigation.is_inspector_expanded {
                "Hide inspector details"
            } else {
                "Show inspector details"
            },
            NodeSpec::button(),
        );
    }
}
