//! Live semantic accessibility tree projection from desktop shell [`State`].

use super::super::*;
use super::focus::{
    ContextTabKey, DirectionModeKey, FocusControl, GraphScopeKey, MAX_INBOX_FOCUS_ITEMS,
    MAX_SIDEBAR_FOCUS_NOTES, SidebarModeKey, active_focus,
};
use super::schema::{
    AccessibilityTree, LivePoliteness, NativeBridgeStatus, Node, NodeAction, NodeId, NodeState,
    Role,
};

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

fn project_research_main(builder: &mut TreeBuilder, root: NodeId, state: &State) {
    let summary = state.research.summary();
    let main = builder.add_child(
        root,
        "mneme.main",
        Role::Main,
        "Research workspace",
        NodeSpec {
            state: NodeState {
                is_busy: summary.is_busy,
                ..NodeState::default()
            },
            ..NodeSpec::landmark()
        },
    );
    builder.add_child(
        main,
        "mneme.research.heading",
        Role::Heading,
        "Research",
        NodeSpec::heading(1),
    );
    builder.add_child(
        main,
        FocusControl::ResearchClose.semantic_key(),
        Role::Button,
        "Close research",
        NodeSpec::button(),
    );
    builder.add_child(
        main,
        FocusControl::ResearchReload.semantic_key(),
        Role::Button,
        "Reload research",
        NodeSpec::button(),
    );
    builder.add_child(
        main,
        FocusControl::ResearchFilter.semantic_key(),
        Role::TextInput,
        "Filter research results",
        NodeSpec::text_input(summary.result_query),
    );
    builder.add_child(
        main,
        FocusControl::ResearchNew.semantic_key(),
        Role::Button,
        "New research entry",
        NodeSpec::button(),
    );
    builder.add_child(
        main,
        FocusControl::ResearchEdit.semantic_key(),
        Role::Button,
        "Edit research entry",
        NodeSpec::button(),
    );
    if summary.is_editing {
        builder.add_child(
            main,
            FocusControl::ResearchSave.semantic_key(),
            Role::Button,
            "Save research entry",
            NodeSpec {
                state: NodeState {
                    is_focusable: true,
                    is_dirty: summary.is_dirty,
                    ..NodeState::default()
                },
                actions: vec![NodeAction::Focus, NodeAction::Click],
                ..NodeSpec::default()
            },
        );
    }
    let results = builder.add_child(
        main,
        "mneme.research.results",
        Role::List,
        "Research results",
        NodeSpec::default(),
    );
    for (index, item) in summary
        .items
        .into_iter()
        .take(MAX_CONTEXT_LIST_ITEMS)
        .enumerate()
    {
        builder.add_child(
            results,
            format!("mneme.research.item.{index}"),
            Role::ListItem,
            non_empty(&item.title, "Research record").to_owned(),
            NodeSpec {
                state: NodeState {
                    is_selected: Some(item.is_selected),
                    ..NodeState::default()
                },
                ..NodeSpec::default()
            },
        );
    }
}

fn project_graph_main(
    builder: &mut TreeBuilder,
    root: NodeId,
    state: &State,
    scope: navigation::GraphScope,
) {
    let title = if scope == navigation::GraphScope::Cluster {
        "Graph and clusters"
    } else {
        "Link graph"
    };
    let main = builder.add_child(root, "mneme.main", Role::Main, title, NodeSpec::landmark());
    builder.add_child(
        main,
        "mneme.graph.heading",
        Role::Heading,
        title,
        NodeSpec::heading(1),
    );
    let scopes = builder.add_child(
        main,
        "mneme.graph.scopes",
        Role::TabList,
        "Graph scope",
        NodeSpec::default(),
    );
    let current = GraphScopeKey::from_internal(scope);
    for choice in GraphScopeKey::ALL {
        builder.add_child(
            scopes,
            FocusControl::GraphScopeTab(choice).semantic_key(),
            Role::Tab,
            choice.label(),
            NodeSpec::tab(choice == current),
        );
    }
    builder.add_child(
        main,
        FocusControl::GraphBackToNotes.semantic_key(),
        Role::Button,
        "Back to notes",
        NodeSpec::button(),
    );
    if scope == navigation::GraphScope::Cluster {
        builder.add_child(
            main,
            FocusControl::ClusterFilter.semantic_key(),
            Role::TextInput,
            "Filter cluster graph",
            NodeSpec::text_input(state.cluster.query.filter_text.clone()),
        );
        let toggle_label = if state.cluster.query.show_coverage_overlay {
            "Coverage: On"
        } else {
            "Coverage overlay"
        };
        builder.add_child(
            main,
            FocusControl::ClusterCoverageToggle.semantic_key(),
            Role::Button,
            toggle_label,
            NodeSpec {
                state: NodeState {
                    is_focusable: true,
                    is_selected: Some(state.cluster.query.show_coverage_overlay),
                    ..NodeState::default()
                },
                actions: vec![NodeAction::Focus, NodeAction::Click],
                ..NodeSpec::default()
            },
        );
        if let Some(summary) = state
            .cluster
            .graph
            .as_ref()
            .and_then(|graph| graph.coverage_overlay.as_ref())
        {
            let region = builder.add_child(
                main,
                "mneme.cluster.coverage",
                Role::Region,
                "Dual-Graph coverage overlay",
                NodeSpec::landmark(),
            );
            builder.add_child(
                region,
                "mneme.cluster.coverage.summary",
                Role::Label,
                summary.summary_line(),
                NodeSpec {
                    description: Some(format!(
                        "{} proven goals · {} unproven goals · {}",
                        summary.proven_goals,
                        summary.unproven_goals,
                        if summary.is_complete {
                            "complete"
                        } else {
                            "partial"
                        }
                    )),
                    ..NodeSpec::default()
                },
            );
        }
    }
}

fn project_epistemics_main(builder: &mut TreeBuilder, root: NodeId, state: &State) {
    let main = builder.add_child(
        root,
        "mneme.main",
        Role::Main,
        "Epistemics time-travel explorer",
        NodeSpec::landmark(),
    );
    builder.add_child(
        main,
        "mneme.epistemics.heading",
        Role::Heading,
        "Epistemics time-travel explorer",
        NodeSpec::heading(1),
    );
    for (control, label) in [
        (FocusControl::EpistemicsEarlier, "Earlier timeline stop"),
        (FocusControl::EpistemicsLater, "Later timeline stop"),
        (FocusControl::EpistemicsLive, "Jump to live timeline"),
        (
            FocusControl::EpistemicsTogglePreview,
            "Toggle blast-radius preview",
        ),
        (FocusControl::EpistemicsClose, "Close epistemics"),
    ] {
        builder.add_child(
            main,
            control.semantic_key(),
            Role::Button,
            label,
            NodeSpec::button(),
        );
    }
    let command_count = views::epistemics::palette(state).len();
    builder.add_child(
        main,
        "mneme.epistemics.summary",
        Role::Label,
        format!("Epistemics controls available: {command_count}"),
        NodeSpec::default(),
    );
}

fn project_sync_main(builder: &mut TreeBuilder, root: NodeId, state: &State) {
    let main = builder.add_child(
        root,
        "mneme.main",
        Role::Main,
        "P2P Sync and Pairing",
        NodeSpec::landmark(),
    );
    builder.add_child(
        main,
        "mneme.sync.heading",
        Role::Heading,
        "P2P Sync & Pairing",
        NodeSpec::heading(1),
    );
    for (control, label) in [
        (FocusControl::SyncRefresh, "Refresh P2P sync status"),
        (
            FocusControl::SyncCheckConflicts,
            "Check three-way merge conflicts",
        ),
        (FocusControl::SyncClose, "Close P2P sync panel"),
    ] {
        builder.add_child(
            main,
            control.semantic_key(),
            Role::Button,
            label,
            NodeSpec::button(),
        );
    }
    let summary = views::sync::status_summary(state);
    if summary.is_some() {
        builder.add_child(
            main,
            FocusControl::SyncExportTicket.semantic_key(),
            Role::Button,
            "Export pairing ticket",
            NodeSpec::button(),
        );
        builder.add_child(
            main,
            FocusControl::SyncTicketInput.semantic_key(),
            Role::TextInput,
            "Pairing ticket input",
            NodeSpec::text_input(state.sync_panel.import_ticket_input.clone()),
        );
        builder.add_child(
            main,
            FocusControl::SyncLabelInput.semantic_key(),
            Role::TextInput,
            "Peer label",
            NodeSpec::text_input(state.sync_panel.import_label_input.clone()),
        );
        builder.add_child(
            main,
            FocusControl::SyncEnrollPeer.semantic_key(),
            Role::Button,
            "Enroll peer from ticket",
            NodeSpec::button(),
        );
    }

    let status_region = builder.add_child(
        main,
        "mneme.sync.status",
        Role::Region,
        "P2P sync status and forget-barrier summary",
        NodeSpec::landmark(),
    );
    let summary_text = match summary {
        Some(summary) => format!(
            "Peers: {} enrolled ({} active, {} revoked) · erasure generation {} · pending three-way conflicts {}",
            summary.enrolled_peers,
            summary.active_peers,
            summary.revoked_peers,
            summary.current_erasure_generation,
            summary.pending_three_way_conflicts,
        ),
        None => "No workspace P2P sync state loaded".to_owned(),
    };
    builder.add_child(
        status_region,
        "mneme.sync.status.summary",
        Role::Label,
        summary_text,
        NodeSpec::default(),
    );

    let peers_list = builder.add_child(
        main,
        "mneme.sync.peers",
        Role::List,
        "Enrolled P2P peers",
        NodeSpec::default(),
    );
    if let Some(p2p) = state.sync_panel.state.as_ref() {
        for (index, peer) in p2p.peers.iter().take(MAX_CONTEXT_LIST_ITEMS).enumerate() {
            let status = if peer.revoked { "revoked" } else { "active" };
            let label = format!(
                "{} ({}, {})",
                non_empty(&peer.label, "Paired peer"),
                peer.authority.label(),
                status,
            );
            builder.add_child(
                peers_list,
                format!("mneme.sync.peer.{index}"),
                Role::ListItem,
                label,
                NodeSpec::default(),
            );
        }
    }
}

fn project_engine_main(builder: &mut TreeBuilder, root: NodeId, state: &State) {
    let main = builder.add_child(
        root,
        "mneme.main",
        Role::Main,
        "Memory and engine workspace",
        NodeSpec::landmark(),
    );
    builder.add_child(
        main,
        "mneme.engine.heading",
        Role::Heading,
        "Memory & Engine",
        NodeSpec::heading(1),
    );
    let table = builder.add_child(
        main,
        "mneme.engine.table",
        Role::Region,
        "Entity table",
        NodeSpec::landmark(),
    );
    builder.add_child(
        table,
        FocusControl::EngineTableFilter.semantic_key(),
        Role::TextInput,
        "Table filter",
        NodeSpec::text_input(state.table_filter.clone()),
    );
    if state.graph.is_some() {
        let graph = builder.add_child(
            main,
            "mneme.engine.graph",
            Role::Region,
            "Entity relation graph",
            NodeSpec::landmark(),
        );
        builder.add_child(
            graph,
            FocusControl::EngineGraphFilter.semantic_key(),
            Role::TextInput,
            "Graph filter",
            NodeSpec::text_input(state.graph_filter.clone()),
        );
    }
    let recall = builder.add_child(
        main,
        "mneme.engine.recall",
        Role::Region,
        "Memory recall",
        NodeSpec::landmark(),
    );
    builder.add_child(
        recall,
        FocusControl::EngineRecallQuery.semantic_key(),
        Role::TextInput,
        "Recall query",
        NodeSpec::text_input(state.recall_query.clone()),
    );
    builder.add_child(
        recall,
        FocusControl::EngineRunRecall.semantic_key(),
        Role::Button,
        "Run recall",
        NodeSpec::button(),
    );
    if state.recall.is_running() {
        builder.add_child(
            recall,
            FocusControl::EngineCancelRecall.semantic_key(),
            Role::Button,
            "Cancel recall",
            NodeSpec::button(),
        );
    }
}

fn project_context(builder: &mut TreeBuilder, root: NodeId, state: &State) {
    let context = builder.add_child(
        root,
        "mneme.context",
        Role::Complementary,
        "Context inspector",
        NodeSpec::landmark(),
    );
    let tabs = builder.add_child(
        context,
        "mneme.context.tabs",
        Role::TabList,
        "Context tabs",
        NodeSpec::default(),
    );
    let current = ContextTabKey::from_internal(state.context_tab);
    for tab in ContextTabKey::ALL {
        builder.add_child(
            tabs,
            FocusControl::ContextTabControl(tab).semantic_key(),
            Role::Tab,
            tab.label(),
            NodeSpec::tab(tab == current),
        );
    }
    let panel = builder.add_child(
        context,
        format!("mneme.context.panel.{}", current.key_slug()),
        Role::Region,
        format!("{} panel", current.label()),
        NodeSpec::landmark(),
    );
    match state.context_tab {
        ContextTab::Links => project_links_panel(builder, panel, state),
        ContextTab::Outline => project_outline_panel(builder, panel, state),
        ContextTab::Properties => project_properties_panel(builder, panel, state),
        ContextTab::Engine => {
            builder.add_child(
                panel,
                "mneme.context.engine.hint",
                Role::Label,
                "Memory tables, relation graph, recall, and checkpoints are shown in the main pane",
                NodeSpec::default(),
            );
        }
        ContextTab::Assistant => project_assistant_panel(builder, panel, state),
        ContextTab::History => project_history_panel(builder, panel, state),
        ContextTab::Comments => project_comments_panel(builder, panel, state),
        ContextTab::Media => project_media_panel(builder, panel, state),
        ContextTab::Direction => project_direction_panel(builder, panel, state),
    }
}

fn project_links_panel(builder: &mut TreeBuilder, panel: NodeId, state: &State) {
    let Some(links) = state.links.as_ref() else {
        builder.add_child(
            panel,
            "mneme.links.empty",
            Role::Label,
            "No note links loaded",
            NodeSpec::default(),
        );
        return;
    };
    let list = builder.add_child(
        panel,
        "mneme.links.outgoing",
        Role::List,
        "Outgoing links",
        NodeSpec::default(),
    );
    for (index, link) in links
        .outgoing
        .iter()
        .take(MAX_CONTEXT_LIST_ITEMS)
        .enumerate()
    {
        builder.add_child(
            list,
            format!("mneme.links.out.{index}"),
            Role::Link,
            non_empty(&link.target, "Link").to_owned(),
            NodeSpec {
                state: NodeState {
                    is_focusable: true,
                    ..NodeState::default()
                },
                actions: vec![NodeAction::Focus, NodeAction::Click],
                ..NodeSpec::default()
            },
        );
    }
}

fn project_outline_panel(builder: &mut TreeBuilder, panel: NodeId, state: &State) {
    let list = builder.add_child(
        panel,
        "mneme.outline.headings",
        Role::List,
        "Document outline",
        NodeSpec::default(),
    );
    for (index, heading) in state
        .headings
        .iter()
        .take(MAX_CONTEXT_LIST_ITEMS)
        .enumerate()
    {
        builder.add_child(
            list,
            format!("mneme.outline.item.{index}"),
            Role::ListItem,
            non_empty(&heading.text, "Heading").to_owned(),
            NodeSpec::default(),
        );
    }
}

fn project_properties_panel(builder: &mut TreeBuilder, panel: NodeId, state: &State) {
    let has_note = state
        .controller
        .as_ref()
        .is_some_and(|controller| controller.state().unavailable.is_none());
    if !has_note {
        builder.add_child(
            panel,
            "mneme.properties.empty",
            Role::Label,
            "Open a note to inspect properties",
            NodeSpec::default(),
        );
        return;
    }
    builder.add_child(
        panel,
        FocusControl::PropertyName.semantic_key(),
        Role::TextInput,
        "Property name",
        NodeSpec::text_input(state.property_name.clone()),
    );
    if !state.property_read_only {
        builder.add_child(
            panel,
            FocusControl::PropertyValue.semantic_key(),
            Role::TextInput,
            "Property value",
            NodeSpec::text_input(state.property_value.clone()),
        );
        builder.add_child(
            panel,
            FocusControl::CommitProperty.semantic_key(),
            Role::Button,
            "Commit property",
            NodeSpec::button(),
        );
    }
}

fn project_assistant_panel(builder: &mut TreeBuilder, panel: NodeId, state: &State) {
    builder.add_child(
        panel,
        FocusControl::AssistantQuery.semantic_key(),
        Role::TextInput,
        "Assistant question",
        NodeSpec::text_input(state.assistant.query.clone()),
    );
    builder.add_child(
        panel,
        FocusControl::AssistantAsk.semantic_key(),
        Role::Button,
        "Ask assistant",
        NodeSpec::button(),
    );
    builder.add_child(
        panel,
        FocusControl::AssistantSummarize.semantic_key(),
        Role::Button,
        "Summarize note",
        NodeSpec::button(),
    );
    builder.add_child(
        panel,
        FocusControl::AssistantDraftSelection.semantic_key(),
        Role::Button,
        "Draft selection",
        NodeSpec::button(),
    );
    if state.assistant.is_running() {
        builder.add_child(
            panel,
            FocusControl::AssistantCancel.semantic_key(),
            Role::Button,
            "Cancel assistant",
            NodeSpec::button(),
        );
    }
}

fn project_history_panel(builder: &mut TreeBuilder, panel: NodeId, state: &State) {
    builder.add_child(
        panel,
        FocusControl::HistoryOlder.semantic_key(),
        Role::Button,
        "Older revisions",
        NodeSpec::button(),
    );
    builder.add_child(
        panel,
        FocusControl::HistoryNewer.semantic_key(),
        Role::Button,
        "Newer revisions",
        NodeSpec::button(),
    );
    builder.add_child(
        panel,
        FocusControl::HistoryReload.semantic_key(),
        Role::Button,
        "Reload history",
        NodeSpec::button(),
    );
    let list = builder.add_child(
        panel,
        "mneme.history.revisions",
        Role::List,
        "Revision history",
        NodeSpec::default(),
    );
    if let Some(page) = state.history_pages.get(state.history_page_index) {
        for (index, entry) in page.entries.iter().take(MAX_CONTEXT_LIST_ITEMS).enumerate() {
            builder.add_child(
                list,
                format!("mneme.history.entry.{index}"),
                Role::ListItem,
                format!("Revision sequence {}", entry.sequence),
                NodeSpec::default(),
            );
        }
    }
}

fn project_comments_panel(builder: &mut TreeBuilder, panel: NodeId, state: &State) {
    let count = state
        .comments
        .as_ref()
        .map_or(0, |discussion| discussion.threads.len());
    builder.add_child(
        panel,
        "mneme.comments.summary",
        Role::Label,
        format!("Comment threads: {count}"),
        NodeSpec::default(),
    );
}

fn project_media_panel(builder: &mut TreeBuilder, panel: NodeId, state: &State) {
    for (control, label) in [
        (
            FocusControl::MediaPrevPassage,
            "Previous recognized passage",
        ),
        (FocusControl::MediaNextPassage, "Next recognized passage"),
        (FocusControl::MediaTogglePlay, "Play or stop passage"),
        (FocusControl::MediaEditPassage, "Correct passage"),
    ] {
        builder.add_child(
            panel,
            control.semantic_key(),
            Role::Button,
            label,
            NodeSpec::button(),
        );
    }
    let captures = builder.add_child(
        panel,
        "mneme.media.captures",
        Role::List,
        "Media and voice captures",
        NodeSpec::default(),
    );
    if let Some(review) = state.media.review.as_ref() {
        for (index, item) in review.media.iter().take(MAX_CONTEXT_LIST_ITEMS).enumerate() {
            let label = item
                .media_type
                .as_deref()
                .map(|media_type| format!("{:?} ({media_type})", item.kind))
                .unwrap_or_else(|| format!("{:?} capture", item.kind));
            builder.add_child(
                captures,
                format!("mneme.media.item.{index}"),
                Role::ListItem,
                label,
                NodeSpec::default(),
            );
        }
    }
    let voice_status = if state.voice.recording.is_some() {
        "Voice capture recording in progress".to_owned()
    } else if !state.voice.transcriptions.is_empty() {
        format!(
            "Voice transcriptions active: {}",
            state.voice.transcriptions.len()
        )
    } else {
        "Voice capture ready".to_owned()
    };
    builder.add_child(
        panel,
        "mneme.media.voice-status",
        Role::Label,
        voice_status,
        NodeSpec::default(),
    );
}

fn project_direction_panel(builder: &mut TreeBuilder, panel: NodeId, state: &State) {
    let summary = state.direction.summary();
    let mode_tabs = builder.add_child(
        panel,
        "mneme.direction.modes",
        Role::TabList,
        "Direction mode",
        NodeSpec::default(),
    );
    let current = DirectionModeKey::from_internal(summary.mode);
    for mode in DirectionModeKey::ALL {
        builder.add_child(
            mode_tabs,
            FocusControl::DirectionModeTab(mode).semantic_key(),
            Role::Tab,
            mode.label(),
            NodeSpec::tab(mode == current),
        );
    }
    for (control, label) in [
        (FocusControl::DirectionList, "List directions"),
        (FocusControl::DirectionNew, "New direction"),
        (FocusControl::DirectionInspect, "Inspect handoff"),
        (FocusControl::DirectionHistory, "Direction history"),
        (FocusControl::DirectionSave, "Save direction"),
        (FocusControl::DirectionDiscard, "Discard direction draft"),
    ] {
        builder.add_child(
            panel,
            control.semantic_key(),
            Role::Button,
            label,
            NodeSpec::button(),
        );
    }
    let heading_text = if summary.id.trim().is_empty() {
        "Direction workspace".to_owned()
    } else {
        format!("Direction {}", summary.id)
    };
    builder.add_child(
        panel,
        "mneme.direction.summary",
        Role::Label,
        heading_text,
        NodeSpec {
            state: NodeState {
                is_dirty: summary.is_dirty,
                is_busy: summary.is_busy,
                ..NodeState::default()
            },
            ..NodeSpec::default()
        },
    );
}

fn project_picker_dialog(
    builder: &mut TreeBuilder,
    root: NodeId,
    state: &State,
    picker: &navigation::Picker,
) {
    let dialog_name = match picker.kind {
        navigation::PickerKind::Switcher => "Quick switcher",
        navigation::PickerKind::Palette => "Command palette",
        navigation::PickerKind::TemplateForNew => "New note from template",
        navigation::PickerKind::TemplateForInsert => "Insert template",
        navigation::PickerKind::TemplateTitle => "Template title",
        navigation::PickerKind::DailyFolder => "Daily notes folder",
        navigation::PickerKind::DailyDateFormat => "Daily notes date format",
    };
    let dialog = builder.add_child(
        root,
        "mneme.dialog.picker",
        Role::Dialog,
        dialog_name,
        NodeSpec {
            state: NodeState {
                is_modal: true,
                ..NodeState::default()
            },
            ..NodeSpec::default()
        },
    );
    builder.add_child(
        dialog,
        FocusControl::PickerQuery.semantic_key(),
        Role::TextInput,
        navigation::picker_placeholder(picker.kind),
        NodeSpec::text_input(picker.query.clone()),
    );
    let results = builder.add_child(
        dialog,
        "mneme.picker.results",
        Role::List,
        format!("{dialog_name} results"),
        NodeSpec::default(),
    );
    let rows = navigation::picker_rows(state, picker);
    for (index, (label, detail, _)) in rows.into_iter().enumerate() {
        let Ok(row_index) = u32::try_from(index) else {
            break;
        };
        builder.add_child(
            results,
            FocusControl::PickerRow(row_index).semantic_key(),
            Role::ListItem,
            non_empty(&label, "Option").to_owned(),
            NodeSpec {
                description: (!detail.is_empty()).then_some(detail),
                ..NodeSpec::selectable_item(index == picker.selected)
            },
        );
    }
    builder.add_child(
        dialog,
        FocusControl::PickerCloseButton.semantic_key(),
        Role::Button,
        "Close dialog",
        NodeSpec::button(),
    );
}

fn project_export_dialog(builder: &mut TreeBuilder, root: NodeId, form: &ExportForm) {
    let dialog_name = match form.kind {
        ExportKind::NoteHtml => "Export note as HTML",
        ExportKind::NotePdf => "Export note as PDF",
        ExportKind::Site => "Export site",
    };
    let dialog = builder.add_child(
        root,
        "mneme.dialog.export",
        Role::Dialog,
        dialog_name,
        NodeSpec {
            state: NodeState {
                is_modal: true,
                is_busy: form.is_running,
                ..NodeState::default()
            },
            ..NodeSpec::default()
        },
    );
    builder.add_child(
        dialog,
        FocusControl::ExportDestination.semantic_key(),
        Role::TextInput,
        "Export destination",
        NodeSpec::text_input(form.destination.clone()),
    );
    builder.add_child(
        dialog,
        FocusControl::ExportRunButton.semantic_key(),
        Role::Button,
        "Run export",
        NodeSpec::button(),
    );
    builder.add_child(
        dialog,
        FocusControl::ExportCancelButton.semantic_key(),
        Role::Button,
        "Cancel export",
        NodeSpec::button(),
    );
}

fn project_onboarding_dialog(builder: &mut TreeBuilder, root: NodeId, dialog: &onboarding::Dialog) {
    let node = builder.add_child(
        root,
        "mneme.dialog.onboarding",
        Role::Dialog,
        "Open existing folder",
        NodeSpec {
            state: NodeState {
                is_modal: true,
                ..NodeState::default()
            },
            ..NodeSpec::default()
        },
    );
    match dialog {
        onboarding::Dialog::Entry { path, error } => {
            builder.add_child(
                node,
                FocusControl::OnboardingFolderPath.semantic_key(),
                Role::TextInput,
                "Folder path",
                NodeSpec::text_input(path.clone()),
            );
            builder.add_child(
                node,
                FocusControl::OnboardingOpenButton.semantic_key(),
                Role::Button,
                "Open folder",
                NodeSpec::button(),
            );
            builder.add_child(
                node,
                FocusControl::OnboardingCancelButton.semantic_key(),
                Role::Button,
                "Cancel",
                NodeSpec::button(),
            );
            if !error.trim().is_empty() {
                builder.add_child(
                    node,
                    "mneme.dialog.onboarding.error",
                    Role::Alert,
                    "Folder error",
                    NodeSpec {
                        value: Some(error.clone()),
                        live: LivePoliteness::Assertive,
                        ..NodeSpec::default()
                    },
                );
            }
        }
        onboarding::Dialog::Opening { path } => {
            builder.add_child(
                node,
                "mneme.dialog.onboarding.status",
                Role::Status,
                "Opening folder",
                NodeSpec {
                    value: Some(format!("Opening folder {path}")),
                    live: LivePoliteness::Polite,
                    ..NodeSpec::default()
                },
            );
        }
    }
}

fn note_title_for(state: &State, document: mneme_core::RecordId) -> String {
    state
        .notes
        .iter()
        .find(|note| note.document == document)
        .map(|note| non_empty(&note.title, non_empty(&note.path, "Note")).to_owned())
        .or_else(|| {
            state
                .controller
                .as_ref()
                .filter(|controller| controller.state().document == document)
                .map(|controller| non_empty(&controller.state().title, "Note").to_owned())
        })
        .unwrap_or_else(|| "Note".to_owned())
}
