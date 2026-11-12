//! Mneme native workspace shell.
//!
//! The application owns drafts and presentation. Canonical source and entity
//! state remain in the Mneme workspace coordinator.
#![allow(unknown_lints, non_trait_imports)] // Octet structural exception: domain-qualified names and macro-only imports are intentional

use std::path::PathBuf;
use std::time::Duration;

use iced::widget::{
    button, column, container, operation, rich_text, row, scrollable, space, text, text_editor,
    text_input,
};
use iced::{Element, Font, Length, Task};
use mneme_core::{RecordId, ScopeClass, ScopeId, ValidTime, Value};
use mneme_desktop::design;
use mneme_desktop::model::{
    CheckpointInspection, CheckpointSummary, ClaimInspector, GRAPH_DEFAULT_DEPTH,
    GRAPH_DEFAULT_EDGES, GRAPH_DEFAULT_NODES, GraphPage, GraphQuery, PropertyControl, RecallRunner,
    RecallSession, Selection, TABLE_DEFAULT_LIMIT, TableFilter, TablePage, TableQuery, TableSort,
    UiError, UiIntent, WorkspaceController, property_text, selection_label,
};
use mneme_desktop::notes::{
    LinkProblem, NoteLink, NoteLinks, NoteSearch, NoteSummary, SEARCH_RESULT_LIMIT, Vault,
    is_archived_path, normalize_link_target, resolve_note,
};
use mneme_desktop::preview::{self, AdmonitionKind, Block, ListKind, PREVIEW_SOURCE_LIMIT, Span};
use mneme_recall::RecallResponse;

const FOCUS_EDITOR: &str = "mneme.focus.editor";
const FOCUS_NOTE_FILTER: &str = "mneme.focus.note-filter";
const FOCUS_NEW_NOTE: &str = "mneme.focus.new-note";
const FOCUS_PROPERTY_NAME: &str = "mneme.focus.property-name";
const FOCUS_PROPERTY_VALUE: &str = "mneme.focus.property-value";
const FOCUS_TABLE_FILTER: &str = "mneme.focus.table-filter";
const FOCUS_GRAPH_FILTER: &str = "mneme.focus.graph-filter";
const FOCUS_RECALL_QUERY: &str = "mneme.focus.recall-query";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FocusTarget {
    NoteFilter,
    NewNote,
    Editor,
    PropertyName,
    PropertyValue,
    TableFilter,
    GraphFilter,
    RecallQuery,
}

impl FocusTarget {
    fn id(self) -> &'static str {
        match self {
            FocusTarget::NoteFilter => FOCUS_NOTE_FILTER,
            FocusTarget::NewNote => FOCUS_NEW_NOTE,
            FocusTarget::Editor => FOCUS_EDITOR,
            FocusTarget::PropertyName => FOCUS_PROPERTY_NAME,
            FocusTarget::PropertyValue => FOCUS_PROPERTY_VALUE,
            FocusTarget::TableFilter => FOCUS_TABLE_FILTER,
            FocusTarget::GraphFilter => FOCUS_GRAPH_FILTER,
            FocusTarget::RecallQuery => FOCUS_RECALL_QUERY,
        }
    }

    fn label(self) -> &'static str {
        match self {
            FocusTarget::NoteFilter => "note filter",
            FocusTarget::NewNote => "new note title",
            FocusTarget::Editor => "source editor",
            FocusTarget::PropertyName => "property name",
            FocusTarget::PropertyValue => "property value",
            FocusTarget::TableFilter => "table filter",
            FocusTarget::GraphFilter => "graph filter",
            FocusTarget::RecallQuery => "recall query",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ContextTab {
    Links,
    Properties,
    Memory,
}

const USAGE: &str = "Mneme — local knowledge workspace\n\nUsage: mneme-desktop [OPTIONS]\n\nOptions:\n      --workspace <DIR>    Workspace root (default: $MNEME_WORKSPACE,\n                            $XDG_DATA_HOME/mneme, ~/.local/share/mneme)\n      --scope <SCOPE>      Scope to show, CLASS:LOCAL (default: user:default)\n      --document <ID>      Open one document by canonical record ID\n  -h, --help               Print this help\n  -V, --version            Print version\n";

enum Startup {
    Run(Config),
    Help,
    Version,
}

fn main() -> iced::Result {
    let config = match parse_args() {
        Ok(Startup::Run(config)) => config,
        Ok(Startup::Help) => {
            print!("{USAGE}");
            return Ok(());
        }
        Ok(Startup::Version) => {
            println!("mneme-desktop {}", env!("CARGO_PKG_VERSION"));
            return Ok(());
        }
        Err(error) => {
            eprintln!("mneme-desktop: {error}\n\n{USAGE}");
            std::process::exit(2);
        }
    };
    iced::application(move || State::new(config.clone()), update, view)
        .title("Mneme")
        .theme(|state: &State| {
            design::theme(if state.dark {
                design::ThemeMode::Dark
            } else {
                design::ThemeMode::Light
            })
        })
        .window_size((1360.0, 860.0))
        .subscription(subscription)
        .run()
}

#[allow(unknown_lints, ambient_env)] // process argument boundary for the launcher
fn parse_args() -> Result<Startup, String> {
    let mut workspace: Option<PathBuf> = None;
    let mut scope = "user:default".to_owned();
    let mut document: Option<String> = None;
    let mut arguments = std::env::args().skip(1);
    while let Some(argument) = arguments.next() {
        let (name, inline) = match argument.split_once('=') {
            Some((name, value)) => (name, Some(value.to_owned())),
            None => (argument.as_str(), None),
        };
        let mut take_value = |flag: &str| -> Result<String, String> {
            if let Some(value) = inline.clone() {
                if value.is_empty() {
                    return Err(format!("{flag} requires a value"));
                }
                return Ok(value);
            }
            arguments
                .next()
                .ok_or_else(|| format!("{flag} requires a value"))
        };
        match name {
            "-h" | "--help" => return Ok(Startup::Help),
            "-V" | "--version" => return Ok(Startup::Version),
            "--workspace" => workspace = Some(PathBuf::from(take_value("--workspace")?)),
            "--scope" => scope = take_value("--scope")?,
            "--document" => document = Some(take_value("--document")?),
            other => return Err(format!("unknown argument {other:?}")),
        }
    }
    let scope = parse_scope(&scope)?;
    let document = match document {
        Some(document) => Some(parse_document(&document)?),
        None => None,
    };
    Ok(Startup::Run(Config {
        workspace: workspace.unwrap_or_else(mneme_desktop::notes::default_workspace_path),
        scope,
        document,
    }))
}

fn subscription(_state: &State) -> iced::Subscription<Message> {
    iced::Subscription::batch([
        iced::time::every(Duration::from_secs(2)).map(|_| Message::Revalidate),
        iced::keyboard::listen().map(Message::Keyboard),
    ])
}

#[derive(Clone, Debug)]
struct Config {
    workspace: PathBuf,
    scope: ScopeId,
    document: Option<RecordId>,
}

struct State {
    dark: bool,
    vault_created: bool,
    vault: Option<Vault>,
    notes: Vec<NoteSummary>,
    notes_total: usize,
    notes_truncated: bool,
    notes_message: String,
    note_filter: String,
    new_note_title: String,
    show_archived: bool,
    archived_count: usize,
    rename_title: String,
    rename_path: String,
    settings_message: String,
    search: Option<NoteSearch>,
    search_message: String,
    controller: Option<WorkspaceController>,
    editor: text_editor::Content,
    preview: Vec<Block>,
    preview_limited: bool,
    show_preview: bool,
    links: Option<NoteLinks>,
    links_message: String,
    context_tab: ContextTab,
    property_name: String,
    property_value: String,
    table: Option<TablePage>,
    table_filter: String,
    table_sort: Option<TableSort>,
    table_offset: usize,
    table_limit: usize,
    table_selection: Option<(RecordId, String)>,
    table_value: String,
    table_message: String,
    graph: Option<GraphPage>,
    graph_selection: Option<GraphSelection>,
    graph_message: String,
    graph_filter: String,
    focus_status: String,
    focus_return: Option<FocusTarget>,
    claim_inspector: Option<ClaimInspector>,
    claim_message: String,
    proposal_rationale: String,
    proposal_message: String,
    checkpoints: Vec<CheckpointSummary>,
    checkpoint: Option<CheckpointInspection>,
    checkpoint_message: String,
    recall: RecallSession,
    recall_runner: Option<RecallRunner>,
    recall_query: String,
    recall_message: String,
    message: String,
}

impl Default for State {
    fn default() -> Self {
        State {
            dark: true,
            vault_created: false,
            vault: None,
            notes: Vec::new(),
            notes_total: 0,
            notes_truncated: false,
            notes_message: String::new(),
            note_filter: String::new(),
            new_note_title: String::new(),
            show_archived: false,
            archived_count: 0,
            rename_title: String::new(),
            rename_path: String::new(),
            settings_message: String::new(),
            search: None,
            search_message: String::new(),
            controller: None,
            editor: text_editor::Content::new(),
            preview: Vec::new(),
            preview_limited: false,
            show_preview: true,
            links: None,
            links_message: String::new(),
            context_tab: ContextTab::Links,
            property_name: String::new(),
            property_value: String::new(),
            table: None,
            table_filter: String::new(),
            table_sort: None,
            table_offset: 0,
            table_limit: TABLE_DEFAULT_LIMIT,
            table_selection: None,
            table_value: String::new(),
            table_message: String::new(),
            graph: None,
            graph_selection: None,
            graph_message: String::new(),
            graph_filter: String::new(),
            focus_status: String::new(),
            focus_return: None,
            claim_inspector: None,
            claim_message: String::new(),
            proposal_rationale: String::new(),
            proposal_message: String::new(),
            checkpoints: Vec::new(),
            checkpoint: None,
            checkpoint_message: String::new(),
            recall: RecallSession::new(),
            recall_runner: None,
            recall_query: String::new(),
            recall_message: String::new(),
            message: String::new(),
        }
    }
}

impl State {
    fn new(config: Config) -> Self {
        let mut state = State::default();
        let root = config.workspace;
        let is_created = !root.join(mneme_store::LEDGER_FILE).exists();
        let vault = match Vault::ensure(&root, "desktop-user", config.scope) {
            Ok(vault) => vault,
            Err(error) => {
                state.message = format!("workspace {}: {error}", root.display());
                return state;
            }
        };
        state.vault_created = is_created;
        state.vault = Some(vault);
        state.reload_notes();
        let requested = config.document;
        let document = requested.or_else(|| state.notes.first().map(|note| note.document));
        match document {
            Some(document) => {
                if let Err(error) = state.load_note(document) {
                    state.message = error.to_string();
                }
            }
            None if is_created => {
                state.message = format!("workspace created at {}", root.display());
            }
            None if state.notes.is_empty() => {
                state.message = "no notes yet".to_owned();
            }
            None => {
                state.message = state.notes_message.clone();
            }
        }
        state
    }

    fn reload_notes(&mut self) {
        let Some(vault) = self.vault.as_ref() else {
            return;
        };
        match vault.notes() {
            Ok(listing) => {
                self.archived_count = listing
                    .notes
                    .iter()
                    .filter(|note| is_archived_path(&note.path))
                    .count();
                self.notes = listing.notes;
                self.notes_total = listing.total;
                self.notes_truncated = listing.truncated;
                self.notes_message.clear();
                if self
                    .controller
                    .as_ref()
                    .is_some_and(|controller| controller.state().draft.is_none())
                {
                    self.sync_settings();
                }
            }
            Err(error) => {
                self.notes_message = error.to_string();
            }
        }
    }

    fn sync_settings(&mut self) {
        if let Some(controller) = self.controller.as_ref() {
            self.rename_title = controller.state().title.clone();
            self.rename_path = controller.state().path.clone();
        }
    }

    fn load_note(&mut self, document: RecordId) -> Result<(), UiError> {
        let vault = self
            .vault
            .clone()
            .ok_or_else(|| UiError::State("no vault is open".to_owned()))?;
        let controller = vault.open_note(document)?;
        let property = controller
            .state()
            .cached_rows
            .iter()
            .find(|entity| {
                entity.canonical == controller.state().entity.unwrap_or(entity.canonical)
            })
            .and_then(|entity| {
                entity.editable_properties.first().map(|property| {
                    (
                        property.name.clone(),
                        mneme_core::text::render(&property.value),
                    )
                })
            })
            .unwrap_or_else(|| (String::new(), String::new()));
        self.editor = text_editor::Content::with_text(controller.draft_source());
        self.property_name = property.0;
        self.property_value = property.1;
        self.recall_runner = Some(controller.recall_runner());
        self.controller = Some(controller);
        self.table = None;
        self.table_selection = None;
        self.table_message.clear();
        self.graph = None;
        self.graph_selection = None;
        self.graph_message.clear();
        self.claim_inspector = None;
        self.claim_message.clear();
        self.proposal_message.clear();
        self.proposal_rationale.clear();
        self.checkpoint = None;
        self.sync_settings();
        self.settings_message.clear();
        self.refresh_preview();
        self.reload_links();
        reload_panels(self);
        Ok(())
    }

    fn refresh_preview(&mut self) {
        let Some(controller) = self.controller.as_ref() else {
            self.preview.clear();
            self.preview_limited = false;
            return;
        };
        let source = controller.draft_source();
        if source.len() > PREVIEW_SOURCE_LIMIT {
            self.preview.clear();
            self.preview_limited = true;
            return;
        }
        self.preview = preview::parse(source);
        self.preview_limited = false;
    }

    fn reload_links(&mut self) {
        let (Some(vault), Some(controller)) = (self.vault.clone(), self.controller.as_ref()) else {
            self.links = None;
            return;
        };
        match vault.links_for(controller.state().document) {
            Ok(links) => {
                self.links = Some(links);
                self.links_message.clear();
            }
            Err(error) => {
                self.links = None;
                self.links_message = error.to_string();
            }
        }
    }

    fn resolve_link(&self, target: &str) -> Result<RecordId, String> {
        let normalized = normalize_link_target(target);
        if let Some(link) = self.links.as_ref().and_then(|links| {
            links
                .outgoing
                .iter()
                .find(|link| normalize_link_target(&link.target) == normalized)
        }) {
            return match (&link.resolved, &link.problem) {
                (Some(document), _) => Ok(*document),
                (None, Some(LinkProblem::Ambiguous)) => Err(format!(
                    "link \"{target}\" is ambiguous between more than one note"
                )),
                _ => Err(format!("link \"{target}\" does not resolve to a note")),
            };
        }
        // The draft may contain links that are not committed yet. Navigation
        // resolves them against the current vault inventory; backlinks remain
        // committed-only.
        match resolve_note(&self.notes, target) {
            Ok(document) => Ok(document),
            Err(LinkProblem::Ambiguous) => Err(format!(
                "link \"{target}\" is ambiguous between more than one note"
            )),
            Err(LinkProblem::Unresolved) => {
                Err(format!("link \"{target}\" does not resolve to a note"))
            }
        }
    }

    fn selection(&self) -> Option<Selection> {
        let controller = self.controller.as_ref()?;
        let state = controller.state();
        let projection = controller.projection().ok()?;
        let entity = projection
            .entities
            .iter()
            .find(|entity| Some(entity.canonical) == state.entity)?;
        Some(Selection {
            projection: entity.projection.clone(),
            canonical: entity.canonical,
            revision: projection.revision,
            generation: projection.generation,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum GraphSelection {
    Node(RecordId),
    Edge(RecordId),
}

#[derive(Debug, Clone)]
enum Message {
    NoteFilter(String),
    NewNoteTitle(String),
    CreateNote,
    OpenNote(RecordId),
    OpenLink(String),
    TogglePreview,
    SetContextTab(ContextTab),
    ToggleArchived,
    ToggleTheme,
    SearchNotes,
    RenameTitle(String),
    RenamePath(String),
    RenameNote,
    ArchiveNote,
    RestoreNote,
    Edit(text_editor::Action),
    Save,
    Refresh,
    Revalidate,
    Keyboard(iced::keyboard::Event),
    Focus(FocusTarget),
    FocusNext(bool),
    ReturnToResult,
    GraphFilter(String),
    GraphNextNode,
    GraphPrevNode,
    InspectSelectedResult,
    TableNextCell,
    TablePrevCell,
    PropertyName(String),
    PropertyValue(String),
    CommitProperty,
    ClearBinding,
    TableFilter(String),
    TableSort(String),
    TablePrev,
    TableNext,
    TableCell {
        row: RecordId,
        column: String,
    },
    TableValue(String),
    CommitTableCell,
    GraphNode(RecordId),
    GraphEdge(RecordId),
    InspectClaim(RecordId),
    InspectEvidence(RecordId),
    InspectCheckpoint(RecordId),
    RecallQuery(String),
    RunRecall,
    CancelRecall,
    RecallFinished {
        query_id: u64,
        query: String,
        result: Box<Result<RecallResponse, String>>,
    },
    ProposalRationale(String),
    AcceptProposal,
    RejectProposal,
}

fn shortcut_for(event: &iced::keyboard::Event) -> Option<Message> {
    let iced::keyboard::Event::KeyPressed { key, modifiers, .. } = event else {
        return None;
    };
    let key = key.as_ref();
    if modifiers.alt() && key == iced::keyboard::Key::Named(iced::keyboard::key::Named::ArrowLeft) {
        return Some(Message::ReturnToResult);
    }
    if modifiers.alt() {
        if key == iced::keyboard::Key::Named(iced::keyboard::key::Named::Enter) {
            return Some(Message::InspectSelectedResult);
        }
        if let iced::keyboard::Key::Character(character) = key {
            match character.to_lowercase().as_str() {
                "a" => return Some(Message::AcceptProposal),
                "r" => return Some(Message::RejectProposal),
                "j" => return Some(Message::GraphNextNode),
                "k" => return Some(Message::GraphPrevNode),
                "n" => return Some(Message::TableNext),
                "p" => return Some(Message::TablePrev),
                "c" => return Some(Message::TableNextCell),
                "v" => return Some(Message::TablePrevCell),
                _ => {}
            }
        }
    }
    if key == iced::keyboard::Key::Named(iced::keyboard::key::Named::Escape) {
        return Some(Message::ReturnToResult);
    }
    if modifiers.control() {
        if key == iced::keyboard::Key::Named(iced::keyboard::key::Named::Enter) {
            return Some(Message::RunRecall);
        }
        if key == iced::keyboard::Key::Named(iced::keyboard::key::Named::Tab) {
            return Some(Message::FocusNext(!modifiers.shift()));
        }
        if let iced::keyboard::Key::Character(character) = key {
            return match character.to_lowercase().as_str() {
                "s" if !modifiers.shift() => Some(Message::Save),
                "r" if modifiers.shift() => Some(Message::Refresh),
                "p" => Some(Message::Focus(FocusTarget::NoteFilter)),
                "n" => Some(Message::Focus(FocusTarget::NewNote)),
                "e" => Some(Message::TogglePreview),
                "1" => Some(Message::Focus(FocusTarget::Editor)),
                "2" => Some(Message::Focus(FocusTarget::PropertyName)),
                "3" => Some(Message::Focus(FocusTarget::PropertyValue)),
                "4" => Some(Message::Focus(FocusTarget::TableFilter)),
                "5" => Some(Message::Focus(FocusTarget::GraphFilter)),
                "6" => Some(Message::Focus(FocusTarget::RecallQuery)),
                _ => None,
            };
        }
    }
    None
}

fn reload_table(state: &mut State) {
    let Some(controller) = state.controller.as_ref() else {
        state.table = None;
        return;
    };
    let filter = if state.table_filter.trim().is_empty() {
        None
    } else {
        Some(TableFilter {
            text: state.table_filter.clone(),
        })
    };
    let query = TableQuery {
        offset: state.table_offset,
        limit: state.table_limit,
        filter,
        sort: state.table_sort.clone(),
    };
    match controller.table(&query) {
        Ok(page) => {
            state.table_offset = page.offset;
            state.table_limit = page.limit;
            if let Some((row, column)) = &state.table_selection
                && page.cell(*row, column).is_none()
            {
                state.table_selection = None;
            }
            state.table = Some(page);
        }
        Err(error) => {
            state.table = None;
            state.table_message = error.to_string();
        }
    }
}

fn reload_graph(state: &mut State) {
    let Some(controller) = state.controller.as_ref() else {
        state.graph = None;
        return;
    };
    let Some(root) = controller.state().entity else {
        state.graph = None;
        state.graph_message = "Bind a document entity to open its bounded graph.".to_owned();
        return;
    };
    let query = GraphQuery::new(
        root,
        GRAPH_DEFAULT_NODES,
        GRAPH_DEFAULT_EDGES,
        GRAPH_DEFAULT_DEPTH,
    );
    match controller.graph(&query) {
        Ok(graph) => {
            let is_selection_is_present = match &state.graph_selection {
                Some(GraphSelection::Node(node)) => graph
                    .nodes
                    .iter()
                    .any(|candidate| candidate.canonical == *node),
                Some(GraphSelection::Edge(edge)) => graph
                    .edges
                    .iter()
                    .any(|candidate| candidate.canonical == *edge),
                None => true,
            };
            if !is_selection_is_present {
                state.graph_selection = None;
            }
            state.graph = Some(graph);
            state.graph_message.clear();
        }
        Err(error) => {
            state.graph = None;
            state.graph_message = error.to_string();
        }
    }
}

fn reload_panels(state: &mut State) {
    reload_table(state);
    reload_graph(state);
    reload_checkpoints(state);
    state.claim_inspector = None;
    state.claim_message.clear();
}

fn refresh_after_metadata_change(
    editor: &mut text_editor::Content,
    message: &mut String,
    controller: &mut WorkspaceController,
) -> bool {
    match controller.refresh() {
        Ok(()) => {
            *message = "refreshed after revision/erasure policy change".to_owned();
            *editor = text_editor::Content::with_text(controller.draft_source());
            true
        }
        Err(error) => {
            *message = error.to_string();
            if controller.state().unavailable.is_some() {
                *editor = text_editor::Content::new();
            }
            false
        }
    }
}

fn reset_editor_if_unavailable(editor: &mut text_editor::Content, unavailable: bool) {
    if unavailable {
        *editor = text_editor::Content::new();
    }
}

fn refresh_after_mutation(state: &mut State) {
    state.reload_notes();
    state.reload_links();
    state.refresh_preview();
    reload_panels(state);
}

fn reload_checkpoints(state: &mut State) {
    let Some(controller) = state.controller.as_ref() else {
        state.checkpoints.clear();
        state.checkpoint = None;
        return;
    };
    let summaries = match controller.checkpoints() {
        Ok(summaries) => summaries,
        Err(error) => {
            state.checkpoints.clear();
            state.checkpoint = None;
            state.checkpoint_message = error.to_string();
            return;
        }
    };
    state.checkpoints = summaries;
    let selected = state
        .checkpoint
        .as_ref()
        .map(|inspection| inspection.checkpoint);
    let Some(selected) = selected else {
        return;
    };
    if !state
        .checkpoints
        .iter()
        .any(|summary| summary.checkpoint == selected)
    {
        state.checkpoint = None;
        state.checkpoint_message = "checkpoint is no longer available".to_owned();
        return;
    }
    match controller.checkpoint_inspector(selected) {
        Ok(inspection) => {
            state.checkpoint = Some(inspection);
            state.checkpoint_message.clear();
        }
        Err(error) => {
            state.checkpoint = None;
            state.checkpoint_message = error.to_string();
        }
    }
}

fn select_graph_node(state: &mut State, forward: bool) {
    let Some(graph) = state.graph.as_ref() else {
        state.graph_message = "no graph page is loaded".to_owned();
        return;
    };
    if graph.nodes.is_empty() {
        state.graph_message = "graph has no nodes".to_owned();
        return;
    }
    let current = match &state.graph_selection {
        Some(GraphSelection::Node(node)) => graph
            .nodes
            .iter()
            .position(|candidate| candidate.canonical == *node),
        _ => None,
    };
    let index = match (current, forward) {
        (Some(index), true) => (index + 1).checked_rem(graph.nodes.len()).unwrap_or(0),
        (Some(index), false) => (index + graph.nodes.len() - 1)
            .checked_rem(graph.nodes.len())
            .unwrap_or(0),
        (None, _) => 0,
    };
    let node = graph.nodes[index].canonical;
    state.graph_selection = Some(GraphSelection::Node(node));
    state.graph_message = format!("keyboard-selected graph node {node}");
    state.focus_status = "focus: graph node selection".to_owned();
}

fn move_table_cell(state: &mut State, forward: bool) {
    let Some(page) = state.table.as_ref() else {
        state.table_message = "no table page is loaded".to_owned();
        return;
    };
    let cells = page
        .rows
        .iter()
        .flat_map(|row| {
            row.cells.iter().map(move |cell| {
                (
                    row.canonical,
                    cell.column.clone(),
                    cell.display.clone(),
                    cell.mapping.is_some(),
                )
            })
        })
        .collect::<Vec<_>>();
    if cells.is_empty() {
        state.table_message = "table page has no cells".to_owned();
        return;
    }
    let current = state.table_selection.as_ref().and_then(|(row, column)| {
        cells
            .iter()
            .position(|(candidate, key, _, _)| candidate == row && key == column)
    });
    let index = match (current, forward) {
        (Some(index), true) => (index + 1).checked_rem(cells.len()).unwrap_or(0),
        (Some(index), false) => (index + cells.len() - 1)
            .checked_rem(cells.len())
            .unwrap_or(0),
        (None, _) => 0,
    };
    let (row, column, display, editable) = &cells[index];
    state.table_selection = Some((*row, column.clone()));
    state.table_value = if *editable {
        display.clone()
    } else {
        String::new()
    };
    state.table_message = if *editable {
        format!("keyboard-selected authored cell {column}")
    } else {
        format!("keyboard-selected read-only cell {column}")
    };
    state.focus_status = "focus: table cell selection".to_owned();
}

fn decide_proposal(state: &mut State, accept: bool) {
    let Some(inspector) = state.claim_inspector.clone() else {
        state.proposal_message = "open a proposal before deciding".to_owned();
        return;
    };
    let Some(controller) = state.controller.as_mut() else {
        state.proposal_message = "no workspace is open".to_owned();
        return;
    };
    let result = if accept {
        controller.accept_proposal(&inspector, &state.proposal_rationale)
    } else {
        controller.reject_proposal(&inspector, &state.proposal_rationale)
    };
    match result {
        Ok(outcome) => {
            state.proposal_message = format!(
                "{} at revision {} generation {}",
                outcome.status, outcome.revision, outcome.generation
            );
            reload_panels(state);
        }
        Err(error) => state.proposal_message = error.to_string(),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum NoteSettingsAction {
    Rename,
    Archive,
    Restore,
}

fn apply_note_settings(state: &mut State, action: NoteSettingsAction) {
    let Some(vault) = state.vault.clone() else {
        state.settings_message = "no workspace is open".to_owned();
        return;
    };
    let Some(controller) = state.controller.as_ref() else {
        state.settings_message = "no note is open".to_owned();
        return;
    };
    let document = controller.state().document;
    if controller.state().draft.is_some() {
        state.settings_message =
            "Save or discard the draft before renaming, archiving, or restoring.".to_owned();
        return;
    }
    let result = match action {
        NoteSettingsAction::Rename => {
            vault.rename_note(document, &state.rename_title, &state.rename_path)
        }
        NoteSettingsAction::Archive => vault.archive_note(document),
        NoteSettingsAction::Restore => vault.restore_note(document),
    };
    let label = match action {
        NoteSettingsAction::Rename => "renamed",
        NoteSettingsAction::Archive => "is_archived",
        NoteSettingsAction::Restore => "restored",
    };
    match result {
        Ok(change) => {
            state.reload_notes();
            if let Err(error) = state.load_note(document) {
                state.message = error.to_string();
                return;
            }
            state.message = format!(
                "note {label} · {} · revision {}",
                change.path, change.revision
            );
            state.settings_message = format!("{} · {}", change.title, change.path);
            state.focus_status = "focus: source editor".to_owned();
        }
        Err(error) => state.settings_message = error.to_string(),
    }
}

#[allow(unknown_lints, no_recursion)] // update routes link navigation through open_link
fn update(state: &mut State, message: Message) -> Task<Message> {
    match message {
        Message::Keyboard(event) => handle_keyboard(state, event).unwrap_or_else(Task::none),
        Message::Focus(target) => handle_focus_target(state, target).unwrap_or_else(Task::none),
        Message::FocusNext(forward) => handle_focus_next(state, forward).unwrap_or_else(Task::none),
        Message::ReturnToResult => handle_return_to_result(state).unwrap_or_else(Task::none),
        Message::GraphFilter(filter) => {
            state.graph_filter = filter;
            Task::none()
        }
        Message::GraphNextNode => {
            select_graph_node(state, true);
            Task::none()
        }
        Message::GraphPrevNode => {
            select_graph_node(state, false);
            Task::none()
        }
        Message::TableNextCell => {
            move_table_cell(state, true);
            Task::none()
        }
        Message::TablePrevCell => {
            move_table_cell(state, false);
            Task::none()
        }
        Message::InspectSelectedResult => handle_inspect_selected(state).unwrap_or_else(Task::none),
        Message::NoteFilter(text) => {
            handle_note_filter(state, text);
            Task::none()
        }
        Message::NewNoteTitle(title) => {
            state.new_note_title = title;
            Task::none()
        }
        Message::CreateNote => handle_create_note(state).unwrap_or_else(Task::none),
        Message::OpenNote(document) => open_note(state, document),
        Message::OpenLink(target) => open_link(state, target),
        Message::TogglePreview => handle_toggle_preview(state).unwrap_or_else(Task::none),
        Message::SetContextTab(tab) => {
            state.context_tab = tab;
            Task::none()
        }
        Message::ToggleArchived => {
            state.show_archived = !state.show_archived;
            Task::none()
        }
        Message::ToggleTheme => {
            state.dark = !state.dark;
            Task::none()
        }
        Message::SearchNotes => handle_search_notes(state).unwrap_or_else(Task::none),
        _ => update_middle(state, message),
    }
}

fn update_middle(state: &mut State, message: Message) -> Task<Message> {
    match message {
        Message::RenameTitle(title) => {
            state.rename_title = title;
            Task::none()
        }
        Message::RenamePath(path) => {
            state.rename_path = path;
            Task::none()
        }
        Message::RenameNote => {
            apply_note_settings(state, NoteSettingsAction::Rename);
            Task::none()
        }
        Message::ArchiveNote => {
            apply_note_settings(state, NoteSettingsAction::Archive);
            Task::none()
        }
        Message::RestoreNote => {
            apply_note_settings(state, NoteSettingsAction::Restore);
            Task::none()
        }
        Message::Edit(action) => {
            handle_edit(state, action);
            Task::none()
        }
        Message::Save => {
            handle_save(state);
            Task::none()
        }
        Message::Refresh => {
            handle_refresh(state);
            Task::none()
        }
        Message::Revalidate => {
            handle_revalidate(state);
            Task::none()
        }
        Message::PropertyName(name) => {
            state.property_name = name;
            Task::none()
        }
        Message::PropertyValue(value) => {
            state.property_value = value;
            Task::none()
        }
        Message::CommitProperty => handle_commit_property(state).unwrap_or_else(Task::none),
        Message::ClearBinding => handle_clear_binding(state).unwrap_or_else(Task::none),
        Message::TableFilter(text) => {
            handle_table_filter(state, text);
            Task::none()
        }
        Message::TableSort(column) => {
            handle_table_sort(state, column);
            Task::none()
        }
        Message::TablePrev => {
            handle_table_prev(state);
            Task::none()
        }
        Message::TableNext => {
            handle_table_next(state);
            Task::none()
        }
        Message::TableCell { row, column } => {
            handle_table_cell(state, row, column);
            Task::none()
        }
        _ => update_tail(state, message),
    }
}

fn update_tail(state: &mut State, message: Message) -> Task<Message> {
    match message {
        Message::TableValue(value) => {
            state.table_value = value;
            Task::none()
        }
        Message::CommitTableCell => handle_commit_table_cell(state).unwrap_or_else(Task::none),
        Message::GraphNode(node) => {
            handle_graph_node(state, node);
            Task::none()
        }
        Message::GraphEdge(edge) => {
            handle_graph_edge(state, edge);
            Task::none()
        }
        Message::InspectClaim(claim) => {
            handle_inspect_claim(state, claim);
            Task::none()
        }
        Message::InspectEvidence(evidence) => {
            handle_inspect_evidence(state, evidence);
            Task::none()
        }
        Message::InspectCheckpoint(checkpoint) => {
            handle_inspect_checkpoint(state, checkpoint);
            Task::none()
        }
        Message::RecallQuery(query) => {
            state.recall_query = query;
            Task::none()
        }
        Message::RunRecall => handle_run_recall(state).unwrap_or_else(Task::none),
        Message::CancelRecall => {
            handle_cancel_recall(state);
            Task::none()
        }
        Message::RecallFinished {
            query_id,
            query,
            result,
        } => {
            handle_recall_finished(state, query_id, query, result);
            Task::none()
        }
        Message::ProposalRationale(rationale) => {
            state.proposal_rationale = rationale;
            Task::none()
        }
        Message::AcceptProposal => {
            decide_proposal(state, true);
            Task::none()
        }
        Message::RejectProposal => {
            decide_proposal(state, false);
            Task::none()
        }
        _ => Task::none(),
    }
}

fn open_note(state: &mut State, document: mneme_core::RecordId) -> Task<Message> {
    match state.load_note(document) {
        Ok(()) => {
            let title = state
                .controller
                .as_ref()
                .map(|controller| controller.state().title.clone())
                .unwrap_or_else(|| document.to_hex());
            state.message = format!("opened \"{title}\"");
            state.focus_status = "focus: source editor".to_owned();
            operation::focus(FocusTarget::Editor.id())
        }
        Err(error) => {
            state.message = error.to_string();
            Task::none()
        }
    }
}

fn open_link(state: &mut State, target: String) -> Task<Message> {
    match state.resolve_link(&target) {
        Ok(document) => update(state, Message::OpenNote(document)),
        Err(message) => {
            state.message = message;
            Task::none()
        }
    }
}

fn handle_keyboard(state: &mut State, event: iced::keyboard::Event) -> Option<Task<Message>> {
    if let Some(shortcut) = shortcut_for(&event) {
        return Some(update(state, shortcut));
    }
    None
}

fn handle_focus_target(state: &mut State, target: FocusTarget) -> Option<Task<Message>> {
    state.focus_status = format!("focus: {}", target.label());
    Some(operation::focus(target.id()))
}

fn handle_focus_next(state: &mut State, forward: bool) -> Option<Task<Message>> {
    state.focus_status = if forward {
        "focus: next control".to_owned()
    } else {
        "focus: previous control".to_owned()
    };
    Some(if forward {
        operation::focus_next()
    } else {
        operation::focus_previous()
    })
}

fn handle_return_to_result(state: &mut State) -> Option<Task<Message>> {
    let target = state.focus_return.unwrap_or(FocusTarget::GraphFilter);
    state.claim_inspector = None;
    state.claim_message = "returned to the originating result".to_owned();
    state.focus_status = format!("focus: {}", target.label());
    Some(operation::focus(target.id()))
}

fn handle_inspect_selected(state: &mut State) -> Option<Task<Message>> {
    let Some(graph) = state.graph.as_ref() else {
        state.graph_message = "no graph page is loaded".to_owned();
        return Some(Task::none());
    };
    let Some(GraphSelection::Node(node_id)) = &state.graph_selection else {
        state.graph_message = "select a graph node before opening its claim/evidence".to_owned();
        return Some(Task::none());
    };
    let Some(node) = graph.nodes.iter().find(|node| node.canonical == *node_id) else {
        state.graph_message = "selected graph node is no longer loaded".to_owned();
        return Some(Task::none());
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

fn handle_note_filter(state: &mut State, text: String) {
    state.note_filter = text;
    state.search = None;
    state.search_message.clear();
}

fn handle_create_note(state: &mut State) -> Option<Task<Message>> {
    let Some(vault) = state.vault.clone() else {
        state.message = "no workspace is open".to_owned();
        return Some(Task::none());
    };
    let title = state.new_note_title.trim().to_owned();
    match vault.create_note(&title) {
        Ok(document) => {
            state.new_note_title.clear();
            state.reload_notes();
            match state.load_note(document) {
                Ok(()) => {
                    state.message = format!("created note \"{title}\"");
                    state.focus_status = "focus: source editor".to_owned();
                    return Some(operation::focus(FocusTarget::Editor.id()));
                }
                Err(error) => state.message = error.to_string(),
            }
        }
        Err(error) => state.message = error.to_string(),
    }
    None
}

fn handle_toggle_preview(state: &mut State) -> Option<Task<Message>> {
    state.show_preview = !state.show_preview;
    state.message = if state.show_preview {
        "preview shown".to_owned()
    } else {
        "preview hidden".to_owned()
    };
    state.focus_status = "focus: source editor".to_owned();
    Some(operation::focus(FocusTarget::Editor.id()))
}

fn handle_search_notes(state: &mut State) -> Option<Task<Message>> {
    let Some(vault) = state.vault.clone() else {
        state.search_message = "no workspace is open".to_owned();
        return Some(Task::none());
    };
    match vault.search_notes(&state.note_filter, SEARCH_RESULT_LIMIT) {
        Ok(search) => {
            let bounded = if search.exhaustive {
                String::new()
            } else {
                " · bounded, may be incomplete".to_owned()
            };
            state.search_message = format!(
                "{} matches · scanned {} notes · {} skipped{bounded}",
                search.hits.len(),
                search.scanned,
                search.skipped.len()
            );
            state.search = Some(search);
        }
        Err(error) => {
            state.search = None;
            state.search_message = error.to_string();
        }
    }
    None
}

fn handle_edit(state: &mut State, action: text_editor::Action) {
    state.editor.perform(action);
    let mut is_refresh = false;
    if let Some(controller) = state.controller.as_mut() {
        match controller.set_draft(state.editor.text()) {
            Ok(()) => is_refresh = true,
            Err(error) => state.message = error.to_string(),
        }
    }
    if is_refresh {
        state.refresh_preview();
    }
}

fn handle_save(state: &mut State) {
    let mut is_reload = false;
    if let Some(controller) = state.controller.as_mut() {
        match controller.apply(UiIntent::SaveDraft) {
            Ok(Some(outcome)) => {
                state.message = format!(
                    "committed revision {} generation {}; publication {}",
                    outcome.revision, outcome.generation, outcome.publication
                );
                state.editor = text_editor::Content::with_text(&controller.state().source);
                is_reload = true;
            }
            Ok(None) => state.message = "save returned no outcome".to_owned(),
            Err(error) => {
                state.message = error.to_string();
                reset_editor_if_unavailable(
                    &mut state.editor,
                    controller.state().unavailable.is_some(),
                );
            }
        }
    }
    if is_reload {
        refresh_after_mutation(state);
    }
}

fn handle_refresh(state: &mut State) {
    let mut is_reload = false;
    if let Some(controller) = state.controller.as_mut() {
        match controller.apply(UiIntent::Refresh) {
            Ok(_) => {
                state.message = "refreshed canonical state".to_owned();
                state.editor = text_editor::Content::with_text(controller.draft_source());
                is_reload = true;
            }
            Err(error) => {
                state.message = error.to_string();
                reset_editor_if_unavailable(
                    &mut state.editor,
                    controller.state().unavailable.is_some(),
                );
            }
        }
    }
    if is_reload {
        refresh_after_mutation(state);
    }
}

fn handle_revalidate(state: &mut State) {
    let mut is_reload = false;
    if let Some(controller) = state.controller.as_mut() {
        let state_generation = controller.state().generation;
        let state_revision = controller.state().revision;
        match controller.view_metadata() {
            Ok(metadata)
                if metadata.generation != state_generation
                    || metadata.revision != state_revision =>
            {
                is_reload = refresh_after_metadata_change(
                    &mut state.editor,
                    &mut state.message,
                    controller,
                );
            }
            Ok(_) => {}
            Err(error) => state.message = error.to_string(),
        }
    }
    if is_reload {
        refresh_after_mutation(state);
    }
}

fn handle_commit_property(state: &mut State) -> Option<Task<Message>> {
    let mut is_reload = false;
    let Some(selection) = state.selection() else {
        state.message = "document has no bound entity".to_owned();
        return Some(Task::none());
    };
    let Some(controller) = state.controller.as_mut() else {
        state.message = "no workspace is open".to_owned();
        return Some(Task::none());
    };
    if state.property_name.trim().is_empty() {
        state.message = "property name is required".to_owned();
        return Some(Task::none());
    }
    match controller.apply(UiIntent::EditProperty {
        selection,
        name: state.property_name.trim().to_owned(),
        value: Value::string(state.property_value.clone()),
    }) {
        Ok(Some(outcome)) => {
            state.message = format!(
                "{} at revision {} generation {}",
                outcome.status, outcome.revision, outcome.generation
            );
            let entity_id = controller.state().entity;
            if let Some(entity) = controller
                .state()
                .cached_rows
                .iter()
                .find(|entity| Some(entity.canonical) == entity_id)
                && let Some(property) = entity.editable_properties.first()
            {
                state.property_name = property.name.clone();
                state.property_value = mneme_core::text::render(&property.value);
            }
            is_reload = true;
        }
        Ok(None) => state.message = "property edit returned no outcome".to_owned(),
        Err(error) => state.message = error.to_string(),
    }
    // String controls are explicit; a future typed editor can pass other Values.
    if is_reload {
        refresh_after_mutation(state);
    }
    None
}

fn handle_clear_binding(state: &mut State) -> Option<Task<Message>> {
    let mut is_reload = false;
    let Some(selection) = state.selection() else {
        state.message = "document has no bound entity".to_owned();
        return Some(Task::none());
    };
    let Some(controller) = state.controller.as_mut() else {
        state.message = "no workspace is open".to_owned();
        return Some(Task::none());
    };
    match controller.apply(UiIntent::ChangeBinding {
        selection,
        entity: None,
    }) {
        Ok(Some(outcome)) => {
            state.message = format!("binding cleared at revision {}", outcome.revision);
            is_reload = true;
        }
        Ok(None) => state.message = "binding returned no outcome".to_owned(),
        Err(error) => state.message = error.to_string(),
    }
    if is_reload {
        refresh_after_mutation(state);
    }
    None
}

fn handle_table_filter(state: &mut State, text: String) {
    state.table_filter = text;
    state.table_offset = 0;
    state.table_selection = None;
    reload_table(state);
}

fn handle_table_sort(state: &mut State, column: String) {
    state.table_sort = Some(match &state.table_sort {
        Some(sort) if sort.column == column => TableSort {
            column,
            descending: !sort.descending,
        },
        _ => TableSort {
            column,
            descending: false,
        },
    });
    state.table_offset = 0;
    state.table_selection = None;
    reload_table(state);
}

fn handle_table_prev(state: &mut State) {
    state.table_offset = state.table_offset.saturating_sub(state.table_limit);
    state.table_selection = None;
    reload_table(state);
}

fn handle_table_next(state: &mut State) {
    if let Some(page) = state.table.as_ref()
        && page.offset + page.rows.len() < page.total_matching
    {
        state.table_offset = state.table_offset.saturating_add(page.limit);
        state.table_selection = None;
        reload_table(state);
    }
}

fn handle_table_cell(state: &mut State, row: RecordId, column: String) {
    state.table_selection = Some((row, column.clone()));
    state.table_value.clear();
    if let Some(cell) = state
        .table
        .as_ref()
        .and_then(|page| page.cell(row, &column))
        .cloned()
    {
        state.table_message = if cell.mapping.is_some() {
            state.table_value = cell.display;
            "authored cell selected; edit the typed cell value".to_owned()
        } else {
            cell.explanation
                .unwrap_or_else(|| "cell is read-only".to_owned())
        };
    }
}

fn handle_commit_table_cell(state: &mut State) -> Option<Task<Message>> {
    let Some(page) = state.table.clone() else {
        state.table_message = "no table page is loaded".to_owned();
        return Some(Task::none());
    };
    let Some((row, column)) = state.table_selection.clone() else {
        state.table_message = "select a table cell first".to_owned();
        return Some(Task::none());
    };
    let value = match page.cell(row, &column) {
        Some(cell) => match cell.value_from_text(&state.table_value) {
            Ok(value) => value,
            Err(error) => {
                state.table_message = error.to_string();
                return Some(Task::none());
            }
        },
        None => {
            state.table_message = "selected cell is not on this page".to_owned();
            return Some(Task::none());
        }
    };
    let Some(controller) = state.controller.as_mut() else {
        state.table_message = "no workspace is open".to_owned();
        return Some(Task::none());
    };
    let result = controller.edit_table_cell(&page, row, &column, value);
    match result {
        Ok(outcome) => {
            state.table_message = format!(
                "{} at revision {} generation {}",
                outcome.status, outcome.revision, outcome.generation
            );
            reload_panels(state);
        }
        Err(error) => state.table_message = error.to_string(),
    }
    None
}

fn handle_graph_node(state: &mut State, node: RecordId) {
    state.graph_selection = Some(GraphSelection::Node(node));
    state.graph_message =
        "entity selected; associated documents and evidence are shown below".to_owned();
}

fn handle_graph_edge(state: &mut State, edge: RecordId) {
    state.graph_selection = Some(GraphSelection::Edge(edge));
    state.graph_message =
        "edge selected; available canonical relation provenance is shown below".to_owned();
}

fn handle_inspect_claim(state: &mut State, claim: RecordId) {
    let result = state
        .controller
        .as_ref()
        .map(|controller| controller.claim_inspector(claim));
    match result {
        Some(Ok(inspector)) => {
            state.claim_inspector = Some(inspector);
            state.claim_message.clear();
            state.proposal_message.clear();
            state.proposal_rationale.clear();
            state.focus_return = Some(FocusTarget::GraphFilter);
        }
        Some(Err(error)) => {
            state.claim_inspector = None;
            state.claim_message = error.to_string();
        }
        None => state.claim_message = "no workspace is open".to_owned(),
    }
}

fn handle_inspect_evidence(state: &mut State, evidence: RecordId) {
    let result = state
        .controller
        .as_ref()
        .map(|controller| controller.evidence_inspector(evidence));
    match result {
        Some(Ok(inspector)) => {
            state.claim_inspector = Some(inspector);
            state.claim_message.clear();
            state.proposal_message.clear();
            state.proposal_rationale.clear();
            state.focus_return = Some(FocusTarget::GraphFilter);
        }
        Some(Err(error)) => {
            state.claim_inspector = None;
            state.claim_message = error.to_string();
        }
        None => state.claim_message = "no workspace is open".to_owned(),
    }
}

fn handle_inspect_checkpoint(state: &mut State, checkpoint: RecordId) {
    let result = state
        .controller
        .as_ref()
        .map(|controller| controller.checkpoint_inspector(checkpoint));
    match result {
        Some(Ok(inspection)) => {
            state.checkpoint = Some(inspection);
            state.checkpoint_message.clear();
        }
        Some(Err(error)) => {
            state.checkpoint = None;
            state.checkpoint_message = error.to_string();
        }
        None => state.checkpoint_message = "no workspace is open".to_owned(),
    }
}

fn handle_run_recall(state: &mut State) -> Option<Task<Message>> {
    let Some(runner) = state.recall_runner.clone() else {
        state.recall_message = "no workspace is open".to_owned();
        return Some(Task::none());
    };
    let query = state.recall_query.trim().to_owned();
    if query.is_empty() {
        state.recall_message = "enter a recall query".to_owned();
        return Some(Task::none());
    }
    let (query_id, cancellation) = state.recall.begin(query.clone());
    state.recall_message = format!("query {query_id} running");
    let task_query = query.clone();
    Some(Task::perform(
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

fn handle_cancel_recall(state: &mut State) {
    if state.recall.cancel() {
        state.recall_message = "cancellation requested".to_owned();
    } else {
        state.recall_message = "no recall query is running".to_owned();
    }
}

fn handle_recall_finished(
    state: &mut State,
    query_id: u64,
    query: String,
    result: Box<Result<RecallResponse, String>>,
) {
    let is_accepted = state
        .recall
        .finish(query_id, query, (*result).map_err(UiError::State));
    if is_accepted {
        state.recall_message = format!("query {query_id} finished");
    } else {
        state.recall_message =
            format!("query {query_id} was superseded and did not replace the active view");
    }
}

fn view(state: &State) -> Element<'_, Message> {
    container(
        column![
            header_bar(state),
            row![sidebar(state), main_pane(state), context_pane(state)]
                .spacing(design::SPACE_MD)
                .height(Length::Fill),
        ]
        .spacing(design::SPACE_MD)
        .padding(design::SPACE_MD),
    )
    .width(Length::Fill)
    .height(Length::Fill)
    .style(design::canvas)
    .into()
}

fn header_bar(state: &State) -> Element<'_, Message> {
    let scope = state
        .vault
        .as_ref()
        .map(|vault| vault.scope().to_string())
        .unwrap_or_default();
    let theme_label = if state.dark {
        "Light mode"
    } else {
        "Dark mode"
    };
    container(
        row![
            container(space())
                .width(10)
                .height(10)
                .style(design::brand_dot),
            text("Mneme").size(design::TEXT_LG).font(bold_font()),
            text(scope).size(design::TEXT_SM).style(design::muted_text),
            text(footer(state))
                .size(design::TEXT_SM)
                .width(Length::Fill)
                .style(design::muted_text),
            text("Ctrl+P filter · Ctrl+N note · Ctrl+S save · Ctrl+E preview")
                .size(design::TEXT_XS)
                .style(design::faint_text),
            button(text(theme_label).size(design::TEXT_SM))
                .padding([5, 10])
                .style(design::secondary_button)
                .on_press(Message::ToggleTheme),
        ]
        .spacing(design::SPACE_MD)
        .align_y(iced::Alignment::Center),
    )
    .padding([10, 14])
    .style(design::header)
    .into()
}

fn bold_font() -> Font {
    Font {
        weight: iced::font::Weight::Bold,
        ..Font::DEFAULT
    }
}

fn italic_font() -> Font {
    Font {
        style: iced::font::Style::Italic,
        ..Font::DEFAULT
    }
}

#[allow(unknown_lints)] // Octet structural exception: cohesive state-machine code; split tracked separately
fn sidebar(state: &State) -> Element<'_, Message> {
    let archived_label = if state.show_archived {
        format!("Hide is_archived {}", state.archived_count)
    } else {
        format!("Archived {}", state.archived_count)
    };
    let summary = if state.notes_truncated {
        format!(
            "Showing {} of {} notes",
            state.notes.len(),
            state.notes_total
        )
    } else {
        format!("{} notes", state.notes_total)
    };
    container(
        column![
            text("Notes").size(design::TEXT_MD).font(bold_font()),
            text_input("Filter notes (Ctrl+P)", &state.note_filter)
                .id(FOCUS_NOTE_FILTER)
                .on_input(Message::NoteFilter)
                .on_submit(Message::SearchNotes)
                .style(design::text_input_style),
            row![
                button(text("Search").size(design::TEXT_SM))
                    .padding([5, 9])
                    .style(design::ghost_button)
                    .on_press(Message::SearchNotes),
                sidebar_archive_button(state, archived_label),
            ]
            .spacing(design::SPACE_XS),
            scrollable(sidebar_listing(state))
                .style(design::scrollable_style)
                .height(Length::Fill),
            text(summary)
                .size(design::TEXT_SM)
                .style(design::faint_text),
            sidebar_new_note(state),
        ]
        .spacing(design::SPACE_SM)
        .padding(design::SPACE_MD),
    )
    .width(264)
    .height(Length::Fill)
    .style(design::card)
    .into()
}

fn sidebar_archive_button(state: &State, label: String) -> Element<'static, Message> {
    button(text(label).size(design::TEXT_SM))
        .padding([5, 9])
        .style(design::selectable(if state.show_archived {
            design::Selected::Yes
        } else {
            design::Selected::No
        }))
        .on_press(Message::ToggleArchived)
        .into()
}

fn sidebar_listing(state: &State) -> Element<'_, Message> {
    let mut listing = column![sidebar_note_rows(state)].spacing(6);
    if let Some(search) = state.search.as_ref() {
        listing = listing.push(search_results(search));
    }
    if !state.search_message.is_empty() {
        listing = listing.push(text(&state.search_message).size(11));
    }
    listing.into()
}

fn sidebar_note_rows(state: &State) -> Element<'_, Message> {
    let filter = state.note_filter.to_lowercase();
    let mut note_rows = column![].spacing(2);
    let mut visible = 0;
    for note in &state.notes {
        let is_active = state
            .controller
            .as_ref()
            .is_some_and(|controller| controller.state().document == note.document);
        let is_archived = is_archived_path(&note.path);
        if is_archived && !state.show_archived && !is_active {
            continue;
        }
        if !filter.is_empty()
            && !note.title.to_lowercase().contains(&filter)
            && !note.path.to_lowercase().contains(&filter)
        {
            continue;
        }
        visible += 1;
        let label = if is_active {
            format!("▸ {}", note.title)
        } else {
            note.title.clone()
        };
        let label = if note.pending_draft {
            format!("{label} · draft")
        } else {
            label
        };
        let label = if is_archived {
            format!("{label} · is_archived")
        } else {
            label
        };
        note_rows = note_rows.push(
            button(text(label).size(design::TEXT_BODY))
                .width(Length::Fill)
                .padding([6, 8])
                .style(design::selectable(if is_active {
                    design::Selected::Yes
                } else {
                    design::Selected::No
                }))
                .on_press(Message::OpenNote(note.document)),
        );
    }
    if visible == 0 {
        note_rows = note_rows.push(
            text("No notes match.")
                .size(design::TEXT_SM)
                .style(design::faint_text),
        );
    }
    note_rows.into()
}

fn sidebar_new_note(state: &State) -> Element<'_, Message> {
    column![
        text_input("New note title (Ctrl+N)", &state.new_note_title)
            .id(FOCUS_NEW_NOTE)
            .on_input(Message::NewNoteTitle)
            .on_submit(Message::CreateNote)
            .style(design::text_input_style),
        button(container(text("Create note")).center_x(Length::Fill))
            .width(Length::Fill)
            .padding([7, 12])
            .style(design::primary_button)
            .on_press(Message::CreateNote),
        text(&state.notes_message)
            .size(design::TEXT_SM)
            .style(design::faint_text),
    ]
    .spacing(design::SPACE_SM)
    .into()
}

fn search_results(search: &NoteSearch) -> Element<'_, Message> {
    let mut results = column![
        text("Content search")
            .size(design::TEXT_SM)
            .style(design::muted_text)
    ]
    .spacing(design::SPACE_XS);
    if search.hits.is_empty() {
        results = results.push(
            text("No matches under the search bounds.")
                .size(design::TEXT_SM)
                .style(design::faint_text),
        );
    }
    for hit in &search.hits {
        let mut entry = column![
            text(hit.note.title.clone()).size(design::TEXT_BODY),
            text(format!("{} · {} match(es)", hit.kind.label(), hit.matches))
                .size(design::TEXT_XS)
                .style(design::faint_text),
        ]
        .spacing(1);
        if let Some(snippet) = &hit.snippet {
            entry = entry.push(
                text(snippet.clone())
                    .size(design::TEXT_XS)
                    .style(design::muted_text),
            );
        }
        if is_archived_path(&hit.note.path) {
            entry = entry.push(
                text(hit.note.path.clone())
                    .size(design::TEXT_XS)
                    .style(design::faint_text),
            );
        }
        results = results.push(
            button(entry)
                .width(Length::Fill)
                .padding([5, 7])
                .style(design::selectable(design::Selected::No))
                .on_press(Message::OpenNote(hit.note.document)),
        );
    }
    if !search.exhaustive {
        results = results.push(
            text("Bounded search: results may be incomplete.")
                .size(design::TEXT_XS)
                .style(design::faint_text),
        );
    }
    for skipped in &search.skipped {
        results = results.push(
            text(skipped.clone())
                .size(design::TEXT_XS)
                .style(design::faint_text),
        );
    }
    results.into()
}

#[allow(unknown_lints)] // Octet structural exception: cohesive state-machine code; split tracked separately
fn main_pane(state: &State) -> Element<'_, Message> {
    if state.context_tab == ContextTab::Memory {
        return memory_pane(state);
    }
    note_pane(state)
}

fn memory_pane(state: &State) -> Element<'_, Message> {
    container(
        column![
            row![
                column![
                    text("Memory workbench")
                        .size(design::TEXT_XL)
                        .font(bold_font()),
                    text("Bounded tables, graphs, evidence, checkpoints, and recall")
                        .size(design::TEXT_SM)
                        .style(design::muted_text),
                ]
                .spacing(2)
                .width(Length::Fill),
                button("Back to note")
                    .padding([5, 10])
                    .style(design::secondary_button)
                    .on_press(Message::SetContextTab(ContextTab::Links)),
            ]
            .spacing(design::SPACE_MD)
            .align_y(iced::Alignment::Center),
            scrollable(memory_section(state))
                .style(design::scrollable_style)
                .height(Length::Fill),
        ]
        .spacing(design::SPACE_MD)
        .padding(design::SPACE_LG),
    )
    .width(Length::Fill)
    .height(Length::Fill)
    .style(design::card)
    .into()
}

fn note_pane(state: &State) -> Element<'_, Message> {
    let mut content = column![].spacing(10);
    if let Some(document) = state
        .controller
        .as_ref()
        .map(|controller| controller.state())
    {
        content = content.push(note_path_revision(state));
        content = content.push(
            text(document.title.clone())
                .size(design::TEXT_TITLE)
                .font(bold_font()),
        );
        content = content.push(active_note_actions(state));
        if let Some(reason) = &document.unavailable {
            content = content.push(
                text("Unavailable · current access and erasure policy suppress this view")
                    .size(design::TEXT_MD)
                    .style(design::danger_text),
            );
            content = content.push(
                text(reason.clone())
                    .size(design::TEXT_BASE)
                    .style(design::muted_text),
            );
            content = content.push(
                button("Refresh canonical")
                    .style(design::secondary_button)
                    .on_press(Message::Refresh),
            );
        } else {
            content = content.push(note_editor_body(state));
            if !document.diagnostics.is_empty() {
                content = content.push(
                    text(format!("Diagnostics: {}", document.diagnostics.join("; ")))
                        .size(design::TEXT_SM)
                        .style(design::danger_text),
                );
            }
        }
    } else {
        content = content.push(empty_note_content(state));
    }
    if state.controller.is_some() {
        content = content.push(
            text(footer(state))
                .size(design::TEXT_SM)
                .style(design::faint_text),
        );
    }
    container(content.padding(design::SPACE_LG))
        .width(Length::Fill)
        .height(Length::Fill)
        .style(design::card)
        .into()
}

fn note_path_revision(state: &State) -> Element<'_, Message> {
    let document = state
        .controller
        .as_ref()
        .map(|controller| controller.state());
    let Some(document) = document else {
        return column![].into();
    };
    row![
        text(document.path.clone())
            .size(design::TEXT_SM)
            .style(design::muted_text),
        text(format!("· revision {}", document.revision))
            .size(design::TEXT_SM)
            .style(design::faint_text),
    ]
    .spacing(design::SPACE_XS + 2.0)
    .into()
}

fn active_note_actions(state: &State) -> Element<'static, Message> {
    let document = state
        .controller
        .as_ref()
        .map(|controller| controller.state());
    let is_draft = document.is_some_and(|document| document.draft.is_some());
    let is_archived = document.is_some_and(|document| is_archived_path(&document.path));
    let mut actions = row![
        button("Save")
            .padding([6, 14])
            .style(design::primary_button)
            .on_press(Message::Save),
        button(if state.show_preview {
            "Hide preview"
        } else {
            "Show preview"
        })
        .padding([6, 12])
        .style(design::secondary_button)
        .on_press(Message::TogglePreview),
        button("Refresh")
            .padding([6, 12])
            .style(design::secondary_button)
            .on_press(Message::Refresh),
        design::badge(
            if is_draft { "DRAFT" } else { "COMMITTED" },
            if is_draft {
                design::Role::Warning
            } else {
                design::Role::Success
            },
        ),
    ]
    .spacing(design::SPACE_SM)
    .align_y(iced::Alignment::Center);
    if is_archived {
        actions = actions.push(design::badge("ARCHIVED", design::Role::Neutral));
    }
    actions.into()
}

fn note_editor_body(state: &State) -> Element<'_, Message> {
    let editor = column![
        text("Source")
            .size(design::TEXT_SM)
            .style(design::muted_text),
        text_editor(&state.editor)
            .id(FOCUS_EDITOR)
            .placeholder("AsciiDoc source")
            .on_action(Message::Edit)
            .style(design::editor_style)
            .padding(10)
            .height(Length::Fill),
    ]
    .spacing(design::SPACE_XS)
    .height(Length::Fill);
    if state.show_preview {
        row![
            editor.width(Length::FillPortion(1)),
            column![
                text("Preview")
                    .size(design::TEXT_SM)
                    .style(design::muted_text),
                container(scrollable(preview_content(state)).style(design::scrollable_style))
                    .padding(design::SPACE_SM)
                    .height(Length::Fill)
                    .width(Length::Fill)
                    .style(design::raised_surface),
            ]
            .spacing(design::SPACE_XS)
            .height(Length::Fill)
            .width(Length::FillPortion(1)),
        ]
        .spacing(design::SPACE_MD)
        .height(Length::Fill)
        .into()
    } else {
        row![editor.width(Length::Fill)].height(Length::Fill).into()
    }
}

fn empty_note_content(state: &State) -> Element<'_, Message> {
    let title = if state.vault_created && state.notes.is_empty() {
        "Your vault is ready"
    } else {
        "No note is open"
    };
    let mut content = column![text(title).size(design::TEXT_XL).font(bold_font())].spacing(10);
    if state.vault.is_none() {
        content = content.push(
            text(state.message.clone())
                .size(design::TEXT_BASE)
                .style(design::danger_text),
        );
    } else {
        content = content.push(
            text(if state.notes.is_empty() {
                "Create your first note in the sidebar."
            } else {
                "Choose a note from the sidebar, or create one with a title."
            })
            .size(design::TEXT_BASE)
            .style(design::muted_text),
        );
    }
    if let Some(vault) = state.vault.as_ref() {
        content = content.push(
            text(format!("Vault: {}", vault.root().display()))
                .size(design::TEXT_XS)
                .style(design::faint_text),
        );
        content = content.push(
            text("Press Ctrl+N to start writing, or use the new-note field.")
                .size(design::TEXT_SM)
                .style(design::faint_text),
        );
    }
    content.into()
}

fn footer(state: &State) -> String {
    match (state.message.is_empty(), state.focus_status.is_empty()) {
        (true, true) => String::new(),
        (true, false) => state.focus_status.clone(),
        (false, true) => state.message.clone(),
        (false, false) => format!("{} · {}", state.message, state.focus_status),
    }
}

fn tab_button(
    label: &'static str,
    tab: ContextTab,
    current: ContextTab,
) -> Element<'static, Message> {
    let marker = if tab == current { "▸ " } else { "" };
    button(text(format!("{marker}{label}")).size(design::TEXT_SM))
        .padding([5, 10])
        .style(design::selectable(if tab == current {
            design::Selected::Yes
        } else {
            design::Selected::No
        }))
        .on_press(Message::SetContextTab(tab))
        .into()
}

fn context_pane(state: &State) -> Element<'_, Message> {
    let content = match state.context_tab {
        ContextTab::Links => links_section(state),
        ContextTab::Properties => properties_section(state),
        ContextTab::Memory => memory_hint(state),
    };
    container(
        column![
            row![
                tab_button("Links", ContextTab::Links, state.context_tab),
                tab_button("Properties", ContextTab::Properties, state.context_tab),
                tab_button("Memory", ContextTab::Memory, state.context_tab),
            ]
            .spacing(4),
            scrollable(content)
                .style(design::scrollable_style)
                .height(Length::Fill),
        ]
        .spacing(design::SPACE_SM)
        .padding(design::SPACE_MD),
    )
    .width(380)
    .height(Length::Fill)
    .style(design::card)
    .into()
}

fn memory_hint(state: &State) -> Element<'_, Message> {
    column![
        text("Memory workbench")
            .size(design::TEXT_MD)
            .font(bold_font()),
        text(
            "The bounded table, graph, claim/evidence inspector, checkpoint context, and recall execution open in the main pane at full width."
        )
        .size(design::TEXT_SM)
        .style(design::muted_text),
        text(format!(
            "Scope {} · revision {}",
            state
                .vault
                .as_ref()
                .map(|vault| vault.scope().to_string())
                .unwrap_or_default(),
            state
                .controller
                .as_ref()
                .map(|controller| controller.state().revision.to_string())
                .unwrap_or_else(|| "none".to_owned()),
        ))
        .size(design::TEXT_XS)
        .style(design::faint_text),
    ]
    .spacing(design::SPACE_SM)
    .into()
}

fn links_section(state: &State) -> Element<'_, Message> {
    let mut content = column![].spacing(8);
    match state.links.as_ref() {
        Some(links) => {
            content = content.push(text("Outgoing links").size(14));
            if links.outgoing.is_empty() {
                content = content.push(text("No [[wiki links]] in this note.").size(12));
            }
            for link in &links.outgoing {
                content = content.push(link_row(link));
            }
            content = content.push(text(format!("Backlinks · {}", links.backlinks.len())).size(14));
            if links.backlinks.is_empty() {
                content = content.push(text("No committed note links here.").size(12));
            }
            for note in &links.backlinks {
                content = content.push(
                    button(
                        column![
                            text(note.title.clone()).size(design::TEXT_BODY),
                            text(note.path.clone())
                                .size(design::TEXT_XS)
                                .style(design::faint_text),
                        ]
                        .spacing(1),
                    )
                    .width(Length::Fill)
                    .padding([5, 7])
                    .style(design::selectable(design::Selected::No))
                    .on_press(Message::OpenNote(note.document)),
                );
            }
            content = content.push(text(format!("Scanned {} notes", links.scanned)).size(11));
            if links.truncated {
                content = content.push(
                    text("Backlink scan limit reached; this list may be incomplete").size(11),
                );
            }
            for skipped in &links.skipped {
                content = content.push(text(skipped.clone()).size(11));
            }
        }
        None => {
            content = content.push(
                text(if state.controller.is_none() {
                    "Open or create a note to see links."
                } else {
                    "Links unavailable."
                })
                .size(design::TEXT_SM)
                .style(design::muted_text),
            );
        }
    }
    content = content.push(text(state.links_message.clone()).size(11));
    content.into()
}

fn link_row(link: &NoteLink) -> Element<'_, Message> {
    let status = match (&link.resolved, &link.problem) {
        (Some(document), _) => format!("resolved · {document}"),
        (None, Some(LinkProblem::Ambiguous)) => "ambiguous target".to_owned(),
        _ => "unresolved".to_owned(),
    };
    let mut entry = button(
        column![
            text(format!("[[{}]]", link.target)).size(design::TEXT_BODY),
            text(status).size(design::TEXT_XS).style(design::faint_text),
        ]
        .spacing(1),
    )
    .width(Length::Fill)
    .padding([5, 7])
    .style(design::selectable(design::Selected::No));
    if let Some(document) = link.resolved {
        entry = entry.on_press(Message::OpenNote(document));
    }
    entry.into()
}

#[allow(unknown_lints)] // Octet structural exception: cohesive state-machine code; split tracked separately
fn properties_section(state: &State) -> Element<'_, Message> {
    if state.controller.is_none() {
        return column![text("No note is open.").size(12)].spacing(8).into();
    }
    let mut content = column![property_settings_section(state)].spacing(8);
    if let Some(metadata) = property_metadata_section(state) {
        content = content.push(metadata);
    }
    if let Some(values) = property_entity_values(state) {
        content = content.push(values);
    }
    content = content.push(property_edit_form(state));
    if let Some(selection) = property_selection_label(state) {
        content = content.push(selection);
    }
    content.into()
}

fn property_settings_section(state: &State) -> Element<'_, Message> {
    let Some(document) = state
        .controller
        .as_ref()
        .map(|controller| controller.state())
    else {
        return column![].into();
    };
    let is_archived = is_archived_path(&document.path);
    let mut content = column![
        text("Note settings")
            .size(design::TEXT_MD)
            .font(bold_font()),
        text("Title")
            .size(design::TEXT_SM)
            .style(design::muted_text),
        text_input("note title", &state.rename_title)
            .on_input(Message::RenameTitle)
            .style(design::text_input_style)
            .width(Length::Fill),
        text("Path").size(design::TEXT_SM).style(design::muted_text),
        text_input("notes/name.adoc", &state.rename_path)
            .on_input(Message::RenamePath)
            .style(design::text_input_style)
            .width(Length::Fill),
        row![
            button("Rename")
                .padding([5, 10])
                .style(design::primary_button)
                .on_press(Message::RenameNote),
            if is_archived {
                button("Restore")
                    .padding([5, 10])
                    .style(design::primary_button)
                    .on_press(Message::RestoreNote)
            } else {
                button("Archive")
                    .padding([5, 10])
                    .style(design::secondary_button)
                    .on_press(Message::ArchiveNote)
            },
        ]
        .spacing(design::SPACE_XS),
    ]
    .spacing(8);
    if document.draft.is_some() {
        content = content.push(
            text("Save or discard the draft before renaming or archiving.")
                .size(design::TEXT_SM)
                .style(design::danger_text),
        );
    }
    if !state.settings_message.is_empty() {
        content = content.push(
            text(&state.settings_message)
                .size(design::TEXT_SM)
                .style(design::muted_text),
        );
    }
    content.into()
}

fn property_metadata_section(state: &State) -> Option<Element<'_, Message>> {
    let document = state
        .controller
        .as_ref()
        .map(|controller| controller.state())?;
    let mut content = column![].spacing(8);
    let source_title = document
        .source
        .lines()
        .next()
        .and_then(|line| line.strip_prefix("= "))
        .map(str::trim)
        .unwrap_or_default();
    let has_source_title = !source_title.is_empty() && source_title != document.title;
    if has_source_title {
        content = content.push(
            text(format!(
                "Source title line is \"= {source_title}\"; rename changes the note title, not source bytes."
            ))
            .size(design::TEXT_SM)
            .style(design::faint_text),
        );
    }
    let has_entity = document.entity.is_some();
    if let Some(entity) = document.entity {
        content = content.push(
            text(format!("Bound entity: {entity}"))
                .size(design::TEXT_SM)
                .style(design::muted_text),
        );
    }
    if has_source_title || has_entity {
        Some(content.into())
    } else {
        None
    }
}

fn property_entity_values(state: &State) -> Option<Element<'_, Message>> {
    let document = state
        .controller
        .as_ref()
        .map(|controller| controller.state())?;
    let entity = document
        .cached_rows
        .iter()
        .find(|entity| Some(entity.canonical) == document.entity)?;
    if entity.editable_properties.is_empty() {
        return None;
    }
    let mut values = column![].spacing(8);
    for property in &entity.editable_properties {
        values = values.push(property_row(property));
    }
    Some(values.into())
}

fn property_edit_form(state: &State) -> Element<'_, Message> {
    column![
        text("Property name")
            .size(design::TEXT_SM)
            .style(design::muted_text),
        text_input("property name", &state.property_name)
            .id(FOCUS_PROPERTY_NAME)
            .on_input(Message::PropertyName)
            .style(design::text_input_style),
        text("Property value")
            .size(design::TEXT_SM)
            .style(design::muted_text),
        text_input("typed string value", &state.property_value)
            .id(FOCUS_PROPERTY_VALUE)
            .on_input(Message::PropertyValue)
            .style(design::text_input_style),
        button(container(text("Commit string property")).center_x(Length::Fill))
            .width(Length::Fill)
            .padding([6, 10])
            .style(design::primary_button)
            .on_press(Message::CommitProperty),
        button(container(text("Clear binding")).center_x(Length::Fill))
            .width(Length::Fill)
            .padding([6, 10])
            .style(design::secondary_button)
            .on_press(Message::ClearBinding),
    ]
    .spacing(8)
    .into()
}

fn property_selection_label(state: &State) -> Option<Element<'_, Message>> {
    let selection = state.selection()?;
    Some(
        text(selection_label(&selection))
            .size(design::TEXT_XS)
            .style(design::faint_text)
            .into(),
    )
}

fn memory_section(state: &State) -> Element<'_, Message> {
    column![
        table_section(state),
        graph_section(state),
        inspector_section(state),
        checkpoint_section(state),
        recall_section(state),
    ]
    .spacing(16)
    .into()
}

fn preview_content(state: &State) -> Element<'_, Message> {
    let mut content = column![].spacing(10);
    if state.preview_limited {
        content = content.push(
            text(format!(
                "Preview disabled: source exceeds {PREVIEW_SOURCE_LIMIT} bytes"
            ))
            .size(design::TEXT_SM)
            .style(design::danger_text),
        );
    } else if state.preview.is_empty() {
        content = content.push(
            text("Nothing to render yet.")
                .size(design::TEXT_SM)
                .style(design::faint_text),
        );
    } else {
        // The note title is already the pane heading; a leading AsciiDoc
        // document title would duplicate it.
        let blocks = match state.preview.first() {
            Some(Block::Heading { level: 1, .. }) => &state.preview[1..],
            _ => state.preview.as_slice(),
        };
        for block in blocks {
            content = content.push(preview_block(block));
        }
    }
    content.into()
}

fn preview_block(block: &Block) -> Element<'_, Message> {
    match block {
        Block::Heading {
            level,
            text: heading,
        } => text(heading.clone())
            .size(match level {
                1 => design::TEXT_XL,
                2 => design::TEXT_LG,
                3 => design::TEXT_MD,
                _ => design::TEXT_BODY,
            })
            .font(if *level <= 3 {
                bold_font()
            } else {
                Font::DEFAULT
            })
            .into(),
        Block::Paragraph(spans) => rich_spans(spans),
        Block::List { kind, items } => {
            let mut list = column![].spacing(design::SPACE_XS);
            for (index, item) in items.iter().enumerate() {
                let marker = match kind {
                    ListKind::Bullets => "•".to_owned(),
                    ListKind::Ordered => format!("{}.", index + 1),
                };
                list = list.push(
                    row![
                        space().width(Length::Fixed(item.depth as f32 * 18.0)),
                        text(marker)
                            .size(design::TEXT_BODY)
                            .style(design::muted_text),
                        rich_spans(&item.spans),
                    ]
                    .spacing(design::SPACE_XS + 2.0),
                );
            }
            list.into()
        }
        Block::Code { language, lines } => code_block(language.as_ref(), lines),
        Block::Quote(lines) => quote_block(lines),
        Block::Admonition { kind, spans } => container(
            column![
                text(admonition_label(*kind))
                    .size(design::TEXT_SM)
                    .font(bold_font())
                    .style(design::accent_text),
                rich_spans(spans),
            ]
            .spacing(2),
        )
        .padding(design::SPACE_SM)
        .width(Length::Fill)
        .style(design::admonition)
        .into(),
        Block::Rule => container(space())
            .height(Length::Fixed(1.0))
            .width(Length::Fill)
            .style(design::rule)
            .into(),
    }
}

fn code_block<'a>(language: Option<&'a String>, lines: &'a [String]) -> Element<'a, Message> {
    let mut body = column![].spacing(2);
    if let Some(language) = language {
        body = body.push(
            text(language.clone())
                .size(design::TEXT_XS)
                .style(design::faint_text),
        );
    }
    body = body.push(
        text(lines.join("\n"))
            .size(design::TEXT_BODY)
            .font(Font::MONOSPACE),
    );
    container(body)
        .padding(design::SPACE_SM)
        .width(Length::Fill)
        .style(design::raised_surface)
        .into()
}

fn quote_block<'a>(lines: &'a [Vec<Span>]) -> Element<'a, Message> {
    let mut body = column![].spacing(4);
    for line in lines {
        body = body.push(rich_spans(line));
    }
    container(body)
        .padding([design::SPACE_XS, design::SPACE_MD])
        .width(Length::Fill)
        .style(design::quote)
        .into()
}

fn admonition_label(kind: AdmonitionKind) -> &'static str {
    kind.label()
}

fn rich_spans(spans: &[Span]) -> Element<'static, Message> {
    let mut converted: Vec<iced::widget::text::Span<'static, String>> =
        Vec::with_capacity(spans.len());
    for span in spans {
        converted.push(match span {
            Span::Text(value) => iced::widget::text::Span::new(value.clone()),
            Span::Strong(value) => iced::widget::text::Span::new(value.clone()).font(bold_font()),
            Span::Emphasis(value) => {
                iced::widget::text::Span::new(value.clone()).font(italic_font())
            }
            Span::Code(value) => iced::widget::text::Span::new(value.clone()).font(Font::MONOSPACE),
            Span::Link { label, target, .. } => iced::widget::text::Span::new(label.clone())
                .link(target.clone())
                .underline(true),
            Span::LineBreak => iced::widget::text::Span::new("\n"),
        });
    }
    rich_text(converted)
        .width(Length::Fill)
        .on_link_click(Message::OpenLink)
        .into()
}

#[allow(unknown_lints)] // Octet structural exception: cohesive state-machine code; split tracked separately
fn table_section(state: &State) -> Element<'_, Message> {
    let mut section = column![table_controls(state)].spacing(6);
    let Some(page) = state.table.as_ref() else {
        section = section.push(text(if state.table_message.is_empty() {
            "No table page loaded."
        } else {
            &state.table_message
        }));
        return section.into();
    };
    section = section.push(text(page.coverage_label()));
    section = section.push(text(format!(
        "table revision {} · scope {} · schema {} · rules {} · index {}",
        page.metadata.revision,
        page.metadata.scope,
        page.metadata.schema_version,
        page.metadata.rule_version,
        page.metadata.index_version
    )));
    section = section.push(table_rows(state, page));
    if let Some(selection) = table_selection(state, page) {
        section = section.push(selection);
    }
    if !state.table_message.is_empty() {
        section = section.push(text(&state.table_message));
    }
    section.into()
}

fn table_controls(state: &State) -> Element<'_, Message> {
    column![
        text("Entity table").size(design::TEXT_MD).font(bold_font()),
        text("Bounded typed table; authored cells map to explicit property commands."),
        row![
            text("Table filter"),
            text_input("filter label or cell text", &state.table_filter)
                .id(FOCUS_TABLE_FILTER)
                .on_input(Message::TableFilter)
                .style(design::text_input_style)
                .width(320.0),
            button("Previous")
                .padding([4, 8])
                .style(design::secondary_button)
                .on_press(Message::TablePrev),
            button("Next")
                .padding([4, 8])
                .style(design::secondary_button)
                .on_press(Message::TableNext),
        ]
        .spacing(8),
    ]
    .spacing(6)
    .into()
}

fn table_rows(state: &State, page: &TablePage) -> Element<'static, Message> {
    let mut header = row![text("Row").width(220.0)];
    for column in &page.columns {
        let marker = match &state.table_sort {
            Some(sort) if sort.column == column.id && sort.descending => " ↓",
            Some(sort) if sort.column == column.id => " ↑",
            _ => "",
        };
        header = header.push(
            button(text(format!("{}{marker}", column.label)).size(design::TEXT_SM))
                .padding([3, 6])
                .style(design::ghost_button)
                .on_press(Message::TableSort(column.id.clone())),
        );
    }
    let mut rows = column![header].spacing(6);
    for table_row in &page.rows {
        let mut line =
            row![text(format!("{} · {}", table_row.label, table_row.canonical)).width(220.0)];
        for cell in &table_row.cells {
            let column_label = page
                .columns
                .iter()
                .find(|column| column.id == cell.column)
                .map_or(cell.column.as_str(), |column| column.label.as_str());
            let label = if cell.mapping.is_some() {
                format!("{column_label}: {}", cell.display)
            } else {
                format!("{column_label}: {} [read-only]", cell.display)
            };
            line = line.push(
                button(text(label).size(design::TEXT_SM))
                    .padding([3, 6])
                    .style(design::selectable(design::Selected::No))
                    .on_press(Message::TableCell {
                        row: table_row.canonical,
                        column: cell.column.clone(),
                    }),
            );
        }
        rows = rows.push(line);
    }
    rows.into()
}

fn table_selection<'a>(state: &'a State, page: &'a TablePage) -> Option<Element<'a, Message>> {
    if let Some((row, column)) = &state.table_selection
        && let Some(cell) = page.cell(*row, column)
    {
        let mut selection = column![text(format!("Selected column {column}"))].spacing(6);
        if let Some(explanation) = &cell.explanation {
            selection = selection.push(text(explanation));
        }
        if cell.mapping.is_some() {
            selection = selection.push(
                row![
                    text_input("typed string cell value", &state.table_value)
                        .on_input(Message::TableValue)
                        .style(design::text_input_style)
                        .width(320.0),
                    button("Commit cell")
                        .padding([4, 8])
                        .style(design::primary_button)
                        .on_press(Message::CommitTableCell),
                ]
                .spacing(8),
            );
        }
        Some(selection.into())
    } else {
        None
    }
}

#[allow(unknown_lints)] // Octet structural exception: cohesive state-machine code; split tracked separately
fn graph_section(state: &State) -> Element<'_, Message> {
    let mut section = column![graph_intro()].spacing(6);
    let Some(graph) = state.graph.as_ref() else {
        section = section.push(text(if state.graph_message.is_empty() {
            "No graph page loaded."
        } else {
            &state.graph_message
        }));
        return section.into();
    };
    section = section.push(text(graph.coverage_label()));
    section = section.push(text(format!(
        "graph revision {} · scope {} · schema {} · rules {} · index {}",
        graph.metadata.revision,
        graph.metadata.scope,
        graph.metadata.schema_version,
        graph.metadata.rule_version,
        graph.metadata.index_version
    )));
    section = section.push(graph_filter_control(state));
    let graph_filter = state.graph_filter.trim().to_lowercase();
    section = section.push(graph_nodes(graph, &graph_filter));
    section = section.push(graph_edges(graph, &graph_filter));
    if let Some(selection) = graph_selection_detail(state, graph) {
        section = section.push(selection);
    }
    if !state.graph_message.is_empty() {
        section = section.push(text(&state.graph_message));
    }
    section.into()
}

fn graph_intro() -> Element<'static, Message> {
    column![
        text("Bounded graph")
            .size(design::TEXT_MD)
            .font(bold_font()),
        text("Entity-only canonical relation view; omitted nodes or edges are not negative facts."),
    ]
    .spacing(6)
    .into()
}

fn graph_filter_control(state: &State) -> Element<'_, Message> {
    column![
        text("Graph filter"),
        text_input("filter node or edge labels", &state.graph_filter)
            .id(FOCUS_GRAPH_FILTER)
            .on_input(Message::GraphFilter)
            .style(design::text_input_style)
            .width(320.0),
    ]
    .spacing(6)
    .into()
}

fn graph_nodes(graph: &GraphPage, filter: &str) -> Element<'static, Message> {
    let mut nodes = column![text("Nodes (select to inspect entity and evidence)")].spacing(6);
    for node in &graph.nodes {
        if !filter.is_empty()
            && !format!("{} {}", node.label, node.canonical)
                .to_lowercase()
                .contains(filter)
        {
            continue;
        }
        nodes = nodes.push(
            button(
                text(format!(
                    "{} · {} · depth {}",
                    node.label, node.canonical, node.depth
                ))
                .size(design::TEXT_SM),
            )
            .width(Length::Fill)
            .padding([3, 6])
            .style(design::selectable(design::Selected::No))
            .on_press(Message::GraphNode(node.canonical)),
        );
    }
    nodes.into()
}

fn graph_edges(graph: &GraphPage, filter: &str) -> Element<'static, Message> {
    let mut edges = column![text("Edges (select to inspect provenance)")].spacing(6);
    for edge in &graph.edges {
        if !filter.is_empty()
            && !format!(
                "{} {} {} {}",
                edge.provenance.relation_type, edge.canonical, edge.from, edge.to
            )
            .to_lowercase()
            .contains(filter)
        {
            continue;
        }
        let from = graph
            .nodes
            .iter()
            .find(|node| node.canonical == edge.from)
            .map_or_else(|| edge.from.to_string(), |node| node.label.clone());
        let to = graph
            .nodes
            .iter()
            .find(|node| node.canonical == edge.to)
            .map_or_else(|| edge.to.to_string(), |node| node.label.clone());
        edges = edges.push(
            button(
                text(format!(
                    "{from} --{}--> {to} · {}",
                    edge.provenance.relation_type, edge.canonical
                ))
                .size(design::TEXT_SM),
            )
            .width(Length::Fill)
            .padding([3, 6])
            .style(design::selectable(design::Selected::No))
            .on_press(Message::GraphEdge(edge.canonical)),
        );
    }
    edges.into()
}

fn graph_selection_detail<'a>(state: &State, graph: &'a GraphPage) -> Option<Element<'a, Message>> {
    match &state.graph_selection {
        Some(GraphSelection::Node(id)) => graph_node_detail(graph, *id),
        Some(GraphSelection::Edge(id)) => graph_edge_detail(graph, *id),
        None => None,
    }
}

fn graph_node_detail(graph: &GraphPage, id: RecordId) -> Option<Element<'_, Message>> {
    let node = graph.nodes.iter().find(|node| node.canonical == id)?;
    let mut detail = column![text(format!(
        "Entity {} · {} · depth {}",
        node.label, node.canonical, node.depth
    ))]
    .spacing(6);
    for property in &node.properties {
        detail = detail.push(property_row(property));
    }
    detail = detail.push(text(format!(
        "Bound documents: {}",
        if node.documents.is_empty() {
            "none in this bounded view".to_owned()
        } else {
            node.documents
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join(", ")
        }
    )));
    detail = detail.push(text("Claims (select to inspect)"));
    if node.assertions.is_empty() {
        detail = detail.push(text("none in this bounded view"));
    }
    for assertion in &node.assertions {
        detail = detail.push(
            button(text(format!("Inspect claim {assertion}")).size(design::TEXT_SM))
                .style(design::secondary_button)
                .on_press(Message::InspectClaim(*assertion)),
        );
    }
    detail = detail.push(text("Evidence (select to inspect)"));
    if node.evidence.is_empty() {
        detail = detail.push(text("none in this bounded view"));
    }
    for evidence in &node.evidence {
        detail = detail.push(
            button(text(format!("Inspect evidence {evidence}")).size(design::TEXT_SM))
                .style(design::secondary_button)
                .on_press(Message::InspectEvidence(*evidence)),
        );
    }
    Some(detail.into())
}

fn graph_edge_detail(graph: &GraphPage, id: RecordId) -> Option<Element<'_, Message>> {
    let edge = graph.edges.iter().find(|edge| edge.canonical == id)?;
    Some(
        column![
            text(format!(
                "Relation {} · {} · revision {}",
                edge.canonical, edge.provenance.relation_type, edge.provenance.revision
            )),
            text(format!(
                "Recorded {} order {} · scope {}",
                edge.provenance.recorded.at(),
                edge.provenance.recorded.revision_order(),
                edge.provenance.scope
            )),
            text(format!(
                "Properties: {}",
                mneme_core::text::render(&edge.provenance.properties)
            )),
            text(&edge.provenance.explanation),
        ]
        .spacing(6)
        .into(),
    )
}

#[allow(unknown_lints)] // Octet structural exception: cohesive state-machine code; split tracked separately
fn inspector_section(state: &State) -> Element<'_, Message> {
    let mut section = column![inspector_heading()].spacing(6);
    let Some(inspector) = state.claim_inspector.as_ref() else {
        if !state.claim_message.is_empty() {
            section = section.push(text(&state.claim_message));
        }
        if !state.proposal_message.is_empty() {
            section = section.push(text(&state.proposal_message));
        }
        return section.into();
    };
    section = section.push(
        row![
            button("Return to result (Alt+Left)")
                .style(design::secondary_button)
                .on_press(Message::ReturnToResult),
            text("Focus returns to the graph filter that opened this inspector."),
        ]
        .spacing(8),
    );
    match inspector {
        ClaimInspector::Unavailable { target, reason, .. } => {
            section = section.push(text(format!("Unavailable target {target}: {reason}")));
        }
        ClaimInspector::Available { .. } => {
            section = section.push(inspector_available_content(state, inspector));
        }
    }
    if !state.claim_message.is_empty() {
        section = section.push(text(&state.claim_message));
    }
    if !state.proposal_message.is_empty() {
        section = section.push(text(&state.proposal_message));
    }
    section.into()
}

fn inspector_heading() -> Element<'static, Message> {
    column![
        text("Claim and evidence inspector").size(design::TEXT_MD).font(bold_font()),
        text(
            "Valid time and recorded time are distinct. Exact bytes appear only when retained; unavailable sources are stated explicitly."
        ),
    ]
    .spacing(6)
    .into()
}

fn inspector_available_content<'a>(
    state: &'a State,
    inspector: &'a ClaimInspector,
) -> Element<'a, Message> {
    let ClaimInspector::Available { explanation, .. } = inspector else {
        return column![].into();
    };
    let mut content = column![inspector_claim_summary(inspector)].spacing(6);
    if explanation.assertion.lifecycle == mneme_core::Lifecycle::Proposed
        && let Some(proposal) = inspector_proposal_controls(state, inspector)
    {
        content = content.push(proposal);
    }
    content = content.push(inspector_evidence_section(inspector));
    content = content.push(inspector_ancestry_section(inspector));
    content = content.push(inspector_derivation_section(inspector));
    content.into()
}

fn inspector_claim_summary(inspector: &ClaimInspector) -> Element<'_, Message> {
    let ClaimInspector::Available { explanation, .. } = inspector else {
        return column![].into();
    };
    let assertion = &explanation.assertion;
    let stance = match assertion.stance {
        mneme_memory::Stance::Affirm => "affirm",
        mneme_memory::Stance::Deny => "deny",
        mneme_memory::Stance::Hypothesis => "hypothesis",
    };
    let mut summary = column![
        text(format!(
            "Claim {} · revision {} · lifecycle {} · stance {} · origin {}",
            assertion.record.record_id,
            assertion.record.revision_id,
            assertion.lifecycle.symbol(),
            stance,
            assertion.origin.symbol()
        )),
        text(format!(
            "Subject {} · predicate {} · value {}",
            assertion.subject,
            assertion.predicate,
            mneme_core::text::render(&assertion.value)
        )),
        text(format!(
            "Valid time: {} · Recorded time: {} order {} · asserted by {}",
            valid_time_label(&assertion.valid_time),
            assertion.record.recorded.at(),
            assertion.record.recorded.revision_order(),
            assertion.asserted_by
        )),
    ]
    .spacing(6);
    if let Some(superseded_by) = assertion.superseded_by {
        summary = summary.push(text(format!("Superseded by {superseded_by}")));
    }
    summary = summary.push(text("Decisions"));
    if explanation.decisions.is_empty() {
        summary = summary.push(text("none recorded"));
    }
    for decision in &explanation.decisions {
        summary = summary.push(text(format!(
            "{} · {} · by {} · {}",
            decision.decision_kind.name(),
            decision.outcome,
            decision.actor,
            decision.rationale
        )));
    }
    summary.into()
}

fn inspector_proposal_controls<'a>(
    state: &'a State,
    inspector: &ClaimInspector,
) -> Option<Element<'a, Message>> {
    let ClaimInspector::Available {
        metadata,
        explanation,
        ..
    } = inspector
    else {
        return None;
    };
    let assertion = &explanation.assertion;
    if assertion.lifecycle != mneme_core::Lifecycle::Proposed {
        return None;
    }
    Some(
        column![
            text(format!(
                "Proposal base revision {} · affected entity {}",
                metadata.revision, assertion.subject
            )),
            text(inspector_proposal_validation(inspector)),
            text_input("decision rationale", &state.proposal_rationale)
                .on_input(Message::ProposalRationale)
                .style(design::text_input_style)
                .width(Length::Fill),
            row![
                button("Accept proposal")
                    .style(design::primary_button)
                    .on_press(Message::AcceptProposal),
                button("Reject proposal")
                    .style(design::secondary_button)
                    .on_press(Message::RejectProposal),
            ]
            .spacing(8),
        ]
        .spacing(6)
        .into(),
    )
}

fn inspector_proposal_validation(inspector: &ClaimInspector) -> String {
    let ClaimInspector::Available {
        explanation,
        evidence,
        ..
    } = inspector
    else {
        return String::new();
    };
    let mut validation = Vec::with_capacity(evidence.len());
    if evidence.is_empty() {
        validation.push("no supporting evidence records".to_owned());
    }
    for item in evidence {
        if !item.explanation.eligible || item.explanation.withdrawn {
            validation.push(format!(
                "evidence {} is not eligible to support the proposal",
                item.evidence
            ));
        }
        if item.explanation.availability.name() != "retained" {
            validation.push(format!(
                "source {} is {}",
                item.explanation.source,
                item.explanation.availability.name()
            ));
        }
    }
    if explanation.truncated {
        validation.push("explanation is truncated; validation context is incomplete".to_owned());
    }
    if validation.is_empty() {
        "Validation: no issues detected in the bounded proposal context".to_owned()
    } else {
        format!("Validation issues: {}", validation.join("; "))
    }
}

fn inspector_evidence_section(inspector: &ClaimInspector) -> Element<'_, Message> {
    let ClaimInspector::Available { evidence, .. } = inspector else {
        return column![].into();
    };
    let mut section = column![text("Evidence and exact sources")].spacing(6);
    if evidence.is_empty() {
        section = section.push(text("no evidence records in the explanation"));
    }
    for item in evidence {
        let detail = &item.explanation;
        section = section.push(text(format!(
            "Evidence {} · {} · origin {} · source {} revision {} · availability {}",
            item.evidence,
            item.relation,
            item.origin,
            detail.source,
            detail.source_revision,
            detail.availability.name()
        )));
        section = section.push(match (detail.span_start, detail.span_end) {
            (Some(start), Some(end)) => text(format!("Exact span: bytes {start}..={end}")),
            _ => text("Exact span: not recorded"),
        });
        if let Some(excerpt) = &detail.excerpt {
            let text_value = String::from_utf8(excerpt.bytes.clone()).unwrap_or_else(|_| {
                format!(
                    "[{} exact bytes; the excerpt is not valid UTF-8]",
                    excerpt.bytes.len()
                )
            });
            section = section.push(text(format!(
                "Exact excerpt{}:\n{text_value}",
                if excerpt.truncated {
                    " (truncated)"
                } else {
                    ""
                }
            )));
        } else {
            section = section.push(text(
                "No exact excerpt is available for this evidence state.",
            ));
        }
        section = section.push(text(format!(
            "withdrawn {} · eligible {} · ancestry roots {}",
            detail.withdrawn,
            detail.eligible,
            detail.ancestry_roots.len()
        )));
    }
    section.into()
}

fn inspector_ancestry_section(inspector: &ClaimInspector) -> Element<'_, Message> {
    let ClaimInspector::Available {
        explanation,
        ancestry_roots,
        ..
    } = inspector
    else {
        return column![].into();
    };
    let mut section = column![text("Deduplicated ancestry roots")].spacing(6);
    if ancestry_roots.is_empty() {
        section = section.push(text("none recorded"));
    }
    for (source, revision) in ancestry_roots {
        section = section.push(text(format!("{source}@{revision}")));
    }
    section = section.push(text(format!(
        "Corroboration: {} independent supports · shared ancestry {}",
        explanation.corroboration.independent_supports, explanation.corroboration.shared_ancestry
    )));
    for (source, revision) in &explanation.corroboration.roots {
        section = section.push(text(format!("root {source}@{revision}")));
    }
    section.into()
}

fn inspector_derivation_section(inspector: &ClaimInspector) -> Element<'_, Message> {
    let ClaimInspector::Available { explanation, .. } = inspector else {
        return column![].into();
    };
    let mut section = column![text("Derivation support")].spacing(6);
    if explanation.derivations.is_empty() {
        section = section.push(text("none recorded"));
    }
    for derivation in &explanation.derivations {
        section = section.push(text(format!(
            "rule {} version {} · eligible {} · {}",
            derivation.rule_id,
            derivation.rule_version,
            derivation.eligible,
            derivation.reasons.join("; ")
        )));
    }
    if explanation.truncated {
        section = section.push(text(
            "Explanation is truncated at the configured node/excerpt limit.",
        ));
    }
    section.into()
}

fn valid_time_label(valid: &ValidTime) -> String {
    match valid {
        ValidTime::Unknown => "unknown".to_owned(),
        ValidTime::Bounded {
            start: None,
            end: None,
        } => "always".to_owned(),
        ValidTime::Bounded { start, end } => format!(
            "{}..{}",
            start
                .as_ref()
                .map_or_else(|| "open".to_owned(), ToString::to_string),
            end.as_ref()
                .map_or_else(|| "open".to_owned(), ToString::to_string)
        ),
    }
}

#[allow(unknown_lints)] // Octet structural exception: cohesive state-machine code; split tracked separately
fn checkpoint_section(state: &State) -> Element<'_, Message> {
    let mut section = column![checkpoint_heading(), checkpoint_list(state)].spacing(6);
    if let Some(detail) = checkpoint_detail(state) {
        section = section.push(detail);
    }
    section.into()
}

fn checkpoint_heading() -> Element<'static, Message> {
    column![
        text("Checkpoint / resume context")
            .size(design::TEXT_MD)
            .font(bold_font()),
        text("Opening a checkpoint is read-only; resume never executes an action."),
    ]
    .spacing(6)
    .into()
}

fn checkpoint_list(state: &State) -> Element<'_, Message> {
    let mut list = column![].spacing(6);
    if state.checkpoints.is_empty() {
        list = list.push(text("No checkpoints in the current authorized scope."));
    }
    for summary in &state.checkpoints {
        list = list.push(
            button(
                text(format!(
                    "{} · {} · {}",
                    summary.goal, summary.state, summary.checkpoint
                ))
                .size(design::TEXT_SM),
            )
            .width(Length::Fill)
            .padding([3, 6])
            .style(design::selectable(design::Selected::No))
            .on_press(Message::InspectCheckpoint(summary.checkpoint)),
        );
    }
    list.into()
}

fn checkpoint_detail(state: &State) -> Option<Element<'_, Message>> {
    let Some(checkpoint) = state.checkpoint.as_ref() else {
        return if state.checkpoint_message.is_empty() {
            None
        } else {
            Some(text(&state.checkpoint_message).into())
        };
    };
    let mut detail = column![
        checkpoint_snapshot(checkpoint),
        checkpoint_episodes(checkpoint),
        checkpoint_outcomes(checkpoint),
    ]
    .spacing(6);
    if !state.checkpoint_message.is_empty() {
        detail = detail.push(text(&state.checkpoint_message));
    }
    Some(detail.into())
}

fn checkpoint_snapshot(checkpoint: &CheckpointInspection) -> Element<'_, Message> {
    let mut snapshot = column![text(format!(
        "Task {} · state {} · checkpoint revision {} · current revision {}",
        checkpoint.goal,
        checkpoint.state,
        checkpoint.checkpoint_revision,
        checkpoint.current_revision
    ))]
    .spacing(6);
    if checkpoint.revision_changed {
        snapshot = snapshot.push(text(
            "Revision changed since this checkpoint; preconditions require review.",
        ));
    }
    if let Some(note) = &checkpoint.note {
        snapshot = snapshot.push(text(format!("Note: {note}")));
    }
    if checkpoint.has_unresolved_attempts() {
        snapshot = snapshot.push(text(format!(
            "Uncertain attempts (no verified outcome): {}",
            checkpoint
                .unresolved_attempts
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join(", ")
        )));
        snapshot = snapshot.push(text(
            "Resume displays this uncertainty only; the uncertain action is not rerun.",
        ));
    }
    snapshot.into()
}

fn checkpoint_episodes(checkpoint: &CheckpointInspection) -> Element<'_, Message> {
    let mut episodes_view = column![].spacing(6);
    for (label, episodes) in [
        ("Planned / intent", &checkpoint.planned),
        ("Attempted", &checkpoint.attempts),
        ("Observed", &checkpoint.observations),
        ("Outcomes", &checkpoint.outcomes),
        ("Other episodes", &checkpoint.other),
    ] {
        episodes_view = episodes_view.push(text(label));
        if episodes.is_empty() {
            episodes_view = episodes_view.push(text("none in this checkpoint"));
        }
        for episode in episodes {
            episodes_view = episodes_view.push(text(format!(
                "{} · {} · occurred {} · recorded {} order {} · {} · verified {}",
                episode.record,
                episode.episode_type,
                valid_time_label(&episode.occurred),
                episode.recorded.at(),
                episode.recorded.revision_order(),
                episode.summary,
                episode.verified
            )));
            if let Some(source) = episode.source {
                episodes_view = episodes_view.push(text(format!("source {source}")));
            }
            if !episode.related.is_empty() {
                episodes_view = episodes_view.push(text(format!(
                    "related {}",
                    episode
                        .related
                        .iter()
                        .map(ToString::to_string)
                        .collect::<Vec<_>>()
                        .join(", ")
                )));
            }
        }
    }
    episodes_view.into()
}

fn checkpoint_outcomes(checkpoint: &CheckpointInspection) -> Element<'_, Message> {
    text(format!(
        "Verified outcomes: {}",
        if checkpoint.verified_outcomes.is_empty() {
            "none".to_owned()
        } else {
            checkpoint
                .verified_outcomes
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join(", ")
        }
    ))
    .into()
}

#[allow(unknown_lints)] // Octet structural exception: cohesive state-machine code; split tracked separately
fn recall_section(state: &State) -> Element<'_, Message> {
    let mut section = column![recall_controls(state)].spacing(6);
    if let Some(active) = recall_active_execution(state) {
        section = section.push(active);
    }
    if let Some(current) = recall_current_execution(state) {
        section = section.push(current);
    }
    if let Some(superseded) = recall_superseded_responses(state) {
        section = section.push(superseded);
    }
    if !state.recall_message.is_empty() {
        section = section.push(text(&state.recall_message));
    }
    section.into()
}

fn recall_controls(state: &State) -> Element<'_, Message> {
    column![
        text("Recall execution").size(design::TEXT_MD).font(bold_font()),
        text("Execution status is separate from ranked result coverage; a top-k result never establishes absence."),
        row![
            text("Recall query"),
            text_input("recall query", &state.recall_query)
                .id(FOCUS_RECALL_QUERY)
                .on_input(Message::RecallQuery)
                .on_submit(Message::RunRecall)
                .style(design::text_input_style)
                .width(Length::Fill),
            button("Run recall")
                .style(design::primary_button)
                .on_press(Message::RunRecall),
            button("Cancel")
                .style(design::secondary_button)
                .on_press(Message::CancelRecall),
        ]
        .spacing(8),
    ]
    .spacing(6)
    .into()
}

fn recall_active_execution(state: &State) -> Option<Element<'_, Message>> {
    state.recall.active_query().map(|(query_id, query)| {
        text(format!(
            "Execution: running · query {query_id} · {query} · cancellation available"
        ))
        .into()
    })
}

fn recall_current_execution(state: &State) -> Option<Element<'_, Message>> {
    let outcome = state.recall.current()?;
    let mut current = column![text(format!(
        "Execution status: {} · query {} · {}",
        outcome.status.name(),
        outcome.query_id,
        outcome.query
    ))]
    .spacing(6);
    if let Some(error) = &outcome.error {
        current = current.push(text(format!("Failure: {error}")));
    }
    if let Some(response) = &outcome.response {
        current = current.push(recall_response(response));
    }
    Some(current.into())
}

fn recall_response(response: &RecallResponse) -> Element<'_, Message> {
    let mut details = column![text(format!(
        "Coverage: served revision {} · exhaustive {} · absence established {} · truncated {} · omissions {}",
        response.context.served_revision,
        response.exhaustive,
        response.absence_established,
        response.truncated,
        response.omissions.len()
    ))]
    .spacing(6);
    let modes = response
        .modes
        .iter()
        .map(|mode| format!("{}:{}", mode.mode.name(), mode.status.name()))
        .collect::<Vec<_>>()
        .join(", ");
    if !modes.is_empty() {
        details = details.push(text(format!("Modes: {modes}")));
    }
    for candidate in response.candidates.iter().take(5) {
        let text_value = candidate.text.chars().take(240).collect::<String>();
        details = details.push(text(format!(
            "{} · score {:.3} · independent {} · truncated {} · {}",
            candidate.content_kind.name(),
            candidate.score,
            candidate.independent_support,
            candidate.text_truncated,
            text_value
        )));
    }
    if response.exhaustive {
        details = details.push(text(
            "The query reports exhaustive results; this is still a ranked recall response.",
        ));
    } else {
        details = details.push(text("Coverage is ranked top-k, not all matching facts."));
    }
    details.into()
}

fn recall_superseded_responses(state: &State) -> Option<Element<'_, Message>> {
    if state.recall.superseded().is_empty() {
        return None;
    }
    let mut section = column![text(
        "Superseded responses retained (not displayed as current)",
    )]
    .spacing(6);
    for outcome in state.recall.superseded() {
        let coverage = outcome.response.as_ref().map_or_else(
            || "no response".to_owned(),
            |response| {
                format!(
                    "revision {} · exhaustive {} · truncated {}",
                    response.context.served_revision, response.exhaustive, response.truncated
                )
            },
        );
        section = section.push(text(format!(
            "query {} · {} · status {} · {coverage}",
            outcome.query_id,
            outcome.query,
            outcome.status.name()
        )));
    }
    Some(section.into())
}

fn property_row(property: &PropertyControl) -> Element<'static, Message> {
    let status = if property.editable {
        "editable"
    } else {
        "read-only"
    };
    text(format!(
        "{}: {} · {}{}",
        property.name,
        property_text(&property.value),
        status,
        property
            .reason
            .as_ref()
            .map(|reason| format!(" · {reason}"))
            .unwrap_or_default()
    ))
    .into()
}

fn parse_document(text: &str) -> Result<RecordId, String> {
    RecordId::from_hex(text).map_err(|message| message.to_owned())
}

fn parse_scope(text: &str) -> Result<ScopeId, String> {
    let (class, local) = text
        .split_once(':')
        .ok_or_else(|| "scope must be class:local".to_owned())?;
    let class = ScopeClass::parse(class).ok_or_else(|| "unknown scope class".to_owned())?;
    ScopeId::new(class, local).map_err(|message| message.to_owned())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::expect_used)]

    use super::*;
    use iced::Color;
    use iced::keyboard::{
        Event, Key, Location, Modifiers,
        key::{Code, Named, Physical},
    };
    use iced_widgets::headless::HeadlessSurface;
    use mneme_core::{Symbol, Timestamp};
    use mneme_desktop::model::{
        CheckpointEpisode, CheckpointInspection, CheckpointSummary, GraphCoverage, GraphEdge,
        GraphEdgeProvenance, GraphNode, OrderingCoverage, ProjectionId, TableCell,
        TableCellMapping, TableColumn, TableColumnKind, TableRow, ViewMetadata,
    };
    use mneme_memory::{AssertionView, Corroboration, Explanation};
    use mneme_recall::{
        DataBoundary, RecallContext, RecallExecution, RecallResponse, TemporalMode,
    };

    #[test]
    fn table_panel_renders_bounded_rows_and_computed_cells() {
        let scope = parse_scope("project:cedar").expect("scope");
        let row_id = RecordId::from_bytes([7; 16]);
        let page = TablePage {
            metadata: ViewMetadata {
                revision: mneme_core::WorkspaceRevisionId::from_bytes([1; 16]),
                generation: 2,
                scope,
                schema_version: 1,
                rule_version: "none".to_owned(),
                index_version: "direct-workspace".to_owned(),
            },
            columns: vec![
                TableColumn {
                    id: "property:owner".to_owned(),
                    label: "owner".to_owned(),
                    kind: TableColumnKind::AuthoredProperty,
                },
                TableColumn {
                    id: "computed:bound-documents".to_owned(),
                    label: "Bound documents".to_owned(),
                    kind: TableColumnKind::BoundDocuments,
                },
            ],
            rows: vec![TableRow {
                projection: ProjectionId("component.7".to_owned()),
                canonical: row_id,
                label: "Cedar".to_owned(),
                cells: vec![
                    TableCell {
                        column: "property:owner".to_owned(),
                        display: "alice".to_owned(),
                        typed: Some(Value::string("alice")),
                        mapping: Some(TableCellMapping {
                            entity: row_id,
                            property: "owner".to_owned(),
                        }),
                        explanation: None,
                    },
                    TableCell {
                        column: "computed:bound-documents".to_owned(),
                        display: "1".to_owned(),
                        typed: Some(Value::integer(1)),
                        mapping: None,
                        explanation: Some("computed from document bindings".to_owned()),
                    },
                ],
            }],
            total_matching: 1,
            offset: 0,
            limit: 10,
            ordering: OrderingCoverage::LoadedPage,
        };
        let state = State {
            table: Some(page),
            table_filter: "alice".to_owned(),
            table_sort: Some(TableSort {
                column: "property:owner".to_owned(),
                descending: false,
            }),
            table_selection: Some((row_id, "property:owner".to_owned())),
            table_value: "alice".to_owned(),
            table_message: "authored cell selected".to_owned(),
            message: "ready".to_owned(),
            ..State::default()
        };
        let mut surface = HeadlessSurface::new(900, 500, Color::WHITE).expect("headless surface");
        let capture = surface.render::<()>(table_section(&state).map(|_| ()), &iced::Theme::Light);
        assert_eq!(capture.width(), 900);
        assert_eq!(capture.height(), 500);
        assert!(capture.rgba().iter().any(|byte| *byte != 255));
        assert!(!capture.blake3().is_empty());
    }

    #[test]
    fn graph_panel_renders_nodes_edges_and_coverage() {
        let scope = parse_scope("project:cedar").expect("scope");
        let root = RecordId::from_bytes([7; 16]);
        let beta = RecordId::from_bytes([8; 16]);
        let relation = RecordId::from_bytes([9; 16]);
        let metadata = ViewMetadata {
            revision: mneme_core::WorkspaceRevisionId::from_bytes([1; 16]),
            generation: 2,
            scope: scope.clone(),
            schema_version: 1,
            rule_version: "none".to_owned(),
            index_version: "direct-workspace".to_owned(),
        };
        let graph = GraphPage {
            metadata,
            nodes: vec![
                GraphNode {
                    projection: ProjectionId("component.7".to_owned()),
                    canonical: root,
                    label: "Cedar".to_owned(),
                    depth: 0,
                    properties: Vec::new(),
                    documents: vec![RecordId::from_bytes([0x30; 16])],
                    assertions: Vec::new(),
                    evidence: Vec::new(),
                },
                GraphNode {
                    projection: ProjectionId("component.8".to_owned()),
                    canonical: beta,
                    label: "Beta".to_owned(),
                    depth: 1,
                    properties: Vec::new(),
                    documents: Vec::new(),
                    assertions: Vec::new(),
                    evidence: Vec::new(),
                },
            ],
            edges: vec![GraphEdge {
                projection: ProjectionId("edge.9".to_owned()),
                canonical: relation,
                from: root,
                to: beta,
                provenance: GraphEdgeProvenance {
                    relation,
                    revision: mneme_core::RevisionId::from_bytes([9; 16]),
                    recorded: mneme_core::RecordedTime::new(Timestamp::from_nanos(9), 9),
                    scope,
                    relation_type: "depends-on".to_owned(),
                    properties: Value::symbol_dictionary([(
                        Symbol::from("weight"),
                        Value::integer(1),
                    )]),
                    explanation: "canonical relation provenance".to_owned(),
                },
            }],
            max_nodes: 2,
            max_edges: 4,
            max_depth: 2,
            coverage: GraphCoverage {
                node_limit_reached: true,
                edge_limit_reached: false,
                depth_limit_reached: false,
                ignored_non_entity_relations: 0,
            },
        };
        let state = State {
            graph: Some(graph),
            graph_selection: Some(GraphSelection::Edge(relation)),
            graph_message: "edge selected".to_owned(),
            message: "ready".to_owned(),
            ..State::default()
        };
        let mut surface = HeadlessSurface::new(900, 600, Color::WHITE).expect("headless surface");
        let capture = surface.render::<()>(graph_section(&state).map(|_| ()), &iced::Theme::Light);
        assert_eq!(capture.width(), 900);
        assert_eq!(capture.height(), 600);
        assert!(capture.rgba().iter().any(|byte| *byte != 255));
        assert!(!capture.blake3().is_empty());
    }

    #[test]
    fn inspector_panel_renders_times_status_and_corroboration() {
        let scope = parse_scope("project:cedar").expect("scope");
        let metadata = ViewMetadata {
            revision: mneme_core::WorkspaceRevisionId::from_bytes([1; 16]),
            generation: 2,
            scope: scope.clone(),
            schema_version: 1,
            rule_version: "none".to_owned(),
            index_version: "direct-workspace".to_owned(),
        };
        let assertion =
            AssertionView::parse(mneme_core::fixtures::proposed_assertion()).expect("assertion");
        let explanation = Explanation {
            assertion,
            workspace_revision: metadata.revision,
            decisions: Vec::new(),
            evidence: Vec::new(),
            derivations: Vec::new(),
            corroboration: Corroboration {
                roots: std::collections::BTreeSet::new(),
                independent_supports: 0,
                shared_ancestry: false,
            },
            truncated: false,
        };
        let state = State {
            claim_inspector: Some(ClaimInspector::Available {
                metadata,
                explanation: Box::new(explanation),
                evidence: Vec::new(),
                ancestry_roots: Vec::new(),
            }),
            message: "ready".to_owned(),
            ..State::default()
        };
        let mut surface = HeadlessSurface::new(900, 500, Color::WHITE).expect("headless surface");
        let capture =
            surface.render::<()>(inspector_section(&state).map(|_| ()), &iced::Theme::Light);
        assert_eq!(capture.width(), 900);
        assert_eq!(capture.height(), 500);
        assert!(capture.rgba().iter().any(|byte| *byte != 255));
        assert!(!capture.blake3().is_empty());
    }

    #[test]
    fn checkpoint_panel_renders_uncertain_attempts_without_execution() {
        let scope = parse_scope("project:cedar").expect("scope");
        let checkpoint = RecordId::from_bytes([0x70; 16]);
        let attempt = RecordId::from_bytes([0x71; 16]);
        let metadata = ViewMetadata {
            revision: mneme_core::WorkspaceRevisionId::from_bytes([1; 16]),
            generation: 2,
            scope: scope.clone(),
            schema_version: 1,
            rule_version: "none".to_owned(),
            index_version: "direct-workspace".to_owned(),
        };
        let inspection = CheckpointInspection {
            metadata,
            checkpoint,
            goal: "resume external task".to_owned(),
            state: "paused".to_owned(),
            note: Some("read-only".to_owned()),
            checkpoint_revision: mneme_core::WorkspaceRevisionId::from_bytes([1; 16]),
            current_revision: mneme_core::WorkspaceRevisionId::from_bytes([2; 16]),
            revision_changed: true,
            planned: Vec::new(),
            attempts: vec![CheckpointEpisode {
                record: attempt,
                episode_type: "attempt".to_owned(),
                actor: "ui-test".to_owned(),
                occurred: ValidTime::since(Timestamp::from_nanos(20)),
                recorded: mneme_core::RecordedTime::new(Timestamp::from_nanos(21), 21),
                summary: "attempted external step".to_owned(),
                source: None,
                related: Vec::new(),
                verified: false,
            }],
            observations: Vec::new(),
            outcomes: Vec::new(),
            other: Vec::new(),
            verified_outcomes: Vec::new(),
            unresolved_attempts: vec![attempt],
        };
        let state = State {
            checkpoints: vec![CheckpointSummary {
                checkpoint,
                goal: "resume external task".to_owned(),
                state: "paused".to_owned(),
            }],
            checkpoint: Some(inspection),
            message: "ready".to_owned(),
            ..State::default()
        };
        let mut surface = HeadlessSurface::new(900, 600, Color::WHITE).expect("headless surface");
        let capture =
            surface.render::<()>(checkpoint_section(&state).map(|_| ()), &iced::Theme::Light);
        assert_eq!(capture.width(), 900);
        assert_eq!(capture.height(), 600);
        assert!(capture.rgba().iter().any(|byte| *byte != 255));
        assert!(!capture.blake3().is_empty());
    }

    #[test]
    fn recall_panel_renders_timeout_and_coverage_separately() {
        let scope = parse_scope("project:cedar").expect("scope");
        let revision = mneme_core::WorkspaceRevisionId::from_bytes([1; 16]);
        let response = RecallResponse {
            context: RecallContext {
                schema_version: 1,
                scope,
                requested_revision: revision,
                served_revision: revision,
                eligibility_generation: 1,
                temporal: TemporalMode::Current,
                index_versions: std::collections::BTreeMap::new(),
                fusion_policy: "synthetic".to_owned(),
            },
            status: RecallExecution::Timeout,
            modes: Vec::new(),
            candidates: Vec::new(),
            exhaustive: false,
            absence_established: false,
            truncated: true,
            omissions: Vec::new(),
            reason: Some("synthetic timeout".to_owned()),
            boundary: DataBoundary::default(),
        };
        let mut session = RecallSession::new();
        let (query_id, _) = session.begin("timeout query");
        assert!(session.finish(query_id, "timeout query", Ok(response)));
        let state = State {
            recall: session,
            recall_query: "timeout query".to_owned(),
            message: "ready".to_owned(),
            ..State::default()
        };
        let mut surface = HeadlessSurface::new(900, 500, Color::WHITE).expect("headless surface");
        let capture = surface.render::<()>(recall_section(&state).map(|_| ()), &iced::Theme::Light);
        assert_eq!(capture.width(), 900);
        assert_eq!(capture.height(), 500);
        assert!(capture.rgba().iter().any(|byte| *byte != 255));
        assert!(!capture.blake3().is_empty());
    }

    fn key_event(key: Key, modifiers: Modifiers) -> Event {
        Event::KeyPressed {
            key: key.clone(),
            modified_key: key,
            physical_key: Physical::Code(Code::KeyS),
            location: Location::Standard,
            modifiers,
            text: None,
            repeat: false,
        }
    }

    #[test]
    fn keyboard_shortcuts_cover_focus_save_recall_and_return() {
        assert!(matches!(
            shortcut_for(&key_event(Key::Character("s".into()), Modifiers::CTRL)),
            Some(Message::Save)
        ));
        assert!(matches!(
            shortcut_for(&key_event(Key::Character("2".into()), Modifiers::CTRL)),
            Some(Message::Focus(FocusTarget::PropertyName))
        ));
        assert!(matches!(
            shortcut_for(&key_event(Key::Named(Named::Enter), Modifiers::CTRL)),
            Some(Message::RunRecall)
        ));
        assert!(matches!(
            shortcut_for(&key_event(Key::Named(Named::ArrowLeft), Modifiers::ALT)),
            Some(Message::ReturnToResult)
        ));
        assert!(matches!(
            shortcut_for(&key_event(Key::Character("j".into()), Modifiers::ALT)),
            Some(Message::GraphNextNode)
        ));
        assert!(matches!(
            shortcut_for(&key_event(Key::Named(Named::Enter), Modifiers::ALT)),
            Some(Message::InspectSelectedResult)
        ));
        assert!(matches!(
            shortcut_for(&key_event(Key::Character("a".into()), Modifiers::ALT)),
            Some(Message::AcceptProposal)
        ));
        assert!(shortcut_for(&key_event(Key::Character("x".into()), Modifiers::NONE)).is_none());
    }

    #[test]
    fn return_to_result_clears_evidence_and_sets_focus_target() {
        let scope = parse_scope("project:cedar").expect("scope");
        let metadata = ViewMetadata {
            revision: mneme_core::WorkspaceRevisionId::from_bytes([1; 16]),
            generation: 1,
            scope,
            schema_version: 1,
            rule_version: "none".to_owned(),
            index_version: "direct-workspace".to_owned(),
        };
        let mut state = State {
            focus_return: Some(FocusTarget::GraphFilter),
            claim_inspector: Some(ClaimInspector::Unavailable {
                metadata,
                target: RecordId::from_bytes([0x71; 16]),
                reason: "unavailable".to_owned(),
            }),
            message: "ready".to_owned(),
            ..State::default()
        };
        let _ = update(&mut state, Message::ReturnToResult);
        assert!(state.claim_inspector.is_none());
        assert_eq!(state.focus_status, "focus: graph filter");
        assert_eq!(state.claim_message, "returned to the originating result");
    }

    fn demo_state() -> (tempfile::TempDir, State) {
        let temp = tempfile::tempdir().expect("temp");
        mneme_store::Workspace::create(
            temp.path(),
            mneme_store::WorkspaceConfig::new(
                Box::new(mneme_store::SystemClock),
                Box::new(mneme_store::NoFaults),
            ),
        )
        .expect("workspace");
        let vault = Vault::open(
            temp.path(),
            "ui-test",
            parse_scope("project:cedar").expect("scope"),
        );
        vault.create_note("Alpha").expect("alpha");
        vault.create_note("Beta").expect("beta");
        let state = State::new(Config {
            workspace: temp.path().to_path_buf(),
            scope: parse_scope("project:cedar").expect("scope"),
            document: None,
        });
        (temp, state)
    }

    #[test]
    fn shell_creates_and_opens_a_note() {
        let (_temp, mut state) = demo_state();
        assert_eq!(state.notes.len(), 2);
        assert_eq!(
            state.controller.as_ref().expect("controller").state().title,
            "Alpha"
        );
        state.new_note_title = "Reading list".to_owned();
        let _ = update(&mut state, Message::CreateNote);
        assert_eq!(state.notes.len(), 3);
        assert!(state.notes.iter().any(|note| note.title == "Reading list"));
        let controller = state.controller.as_ref().expect("controller");
        assert_eq!(controller.state().title, "Reading list");
        assert!(state.editor.text().contains("= Reading list"));
        assert!(!state.preview_limited);
        assert!(!state.preview.is_empty());
    }

    #[test]
    fn shell_refuses_empty_and_duplicate_titles() {
        let (_temp, mut state) = demo_state();
        let _ = update(&mut state, Message::CreateNote);
        assert_eq!(state.notes.len(), 2);
        assert!(state.message.contains("title is required"));
        state.new_note_title = "Alpha".to_owned();
        let _ = update(&mut state, Message::CreateNote);
        assert_eq!(state.notes.len(), 2);
        assert!(state.message.contains("already exists"));
    }

    #[test]
    fn save_conflict_keeps_the_draft_and_rendered_preview() {
        let (_temp, mut state) = demo_state();
        let alpha = state
            .notes
            .iter()
            .find(|note| note.title == "Alpha")
            .expect("alpha note")
            .document;
        let _ = update(&mut state, Message::OpenNote(alpha));
        let external = state.vault.clone().expect("vault");
        let mut controller = external.open_note(alpha).expect("external controller");
        controller
            .set_draft("= Alpha\n\nexternal revision\n")
            .expect("external draft");
        controller.save_draft().expect("external save");

        state.editor = text_editor::Content::with_text("= Alpha\n\nlocal words\n");
        state
            .controller
            .as_mut()
            .expect("controller")
            .set_draft("= Alpha\n\nlocal words\n")
            .expect("local draft");
        state.refresh_preview();
        let _ = update(&mut state, Message::Save);

        assert!(state.message.contains("conflict"));
        assert!(state.editor.text().contains("local words"));
        assert!(!state.preview.is_empty());
        let canonical = external.open_note(alpha).expect("canonical");
        assert!(canonical.state().source.contains("external revision"));
    }

    #[test]
    fn preview_link_opens_the_resolved_note() {
        let (_temp, mut state) = demo_state();
        let beta = state
            .notes
            .iter()
            .find(|note| note.title == "Beta")
            .expect("beta note")
            .document;
        let alpha = state
            .notes
            .iter()
            .find(|note| note.title == "Alpha")
            .expect("alpha note")
            .document;
        let _ = update(&mut state, Message::OpenNote(beta));
        state.editor = text_editor::Content::with_text("= Beta\n\nSee [[Alpha]].\n");
        state
            .controller
            .as_mut()
            .expect("controller")
            .set_draft("= Beta\n\nSee [[Alpha]].\n")
            .expect("draft");
        state.refresh_preview();
        let _ = update(&mut state, Message::Save);
        assert!(state.links.is_some());
        let _ = update(&mut state, Message::OpenLink("Alpha".to_owned()));
        assert_eq!(
            state
                .controller
                .as_ref()
                .expect("controller")
                .state()
                .document,
            alpha
        );
    }

    #[test]
    fn unsaved_draft_link_still_opens_a_committed_note() {
        let (_temp, mut state) = demo_state();
        let beta = state
            .notes
            .iter()
            .find(|note| note.title == "Beta")
            .expect("beta note")
            .document;
        let alpha = state
            .notes
            .iter()
            .find(|note| note.title == "Alpha")
            .expect("alpha note")
            .document;
        let _ = update(&mut state, Message::OpenNote(beta));
        state.editor = text_editor::Content::with_text("= Beta\n\nDraft [[Alpha]].\n");
        state
            .controller
            .as_mut()
            .expect("controller")
            .set_draft("= Beta\n\nDraft [[Alpha]].\n")
            .expect("draft");
        state.refresh_preview();
        assert!(state.links.as_ref().expect("links").outgoing.is_empty());
        let _ = update(&mut state, Message::OpenLink("Alpha".to_owned()));
        assert_eq!(
            state
                .controller
                .as_ref()
                .expect("controller")
                .state()
                .document,
            alpha
        );
    }

    #[test]
    fn notes_shell_renders_sidebar_editor_and_context() {
        let (_temp, state) = demo_state();
        let mut surface = HeadlessSurface::new(1200, 800, Color::WHITE).expect("headless surface");
        let capture = surface.render::<()>(
            view(&state).map(|_| ()),
            &design::theme(if state.dark {
                design::ThemeMode::Dark
            } else {
                design::ThemeMode::Light
            }),
        );
        assert_eq!(capture.width(), 1200);
        assert_eq!(capture.height(), 800);
        assert!(capture.rgba().iter().any(|byte| *byte != 255));
        assert!(!capture.blake3().is_empty());
    }

    #[test]
    fn notes_shell_renders_in_both_themes() {
        let (_temp, state) = demo_state();
        let mut dark = HeadlessSurface::new(1200, 800, Color::WHITE).expect("headless surface");
        let dark_capture = dark.render::<()>(
            view(&state).map(|_| ()),
            &design::theme(design::ThemeMode::Dark),
        );
        let mut light = HeadlessSurface::new(1200, 800, Color::WHITE).expect("headless surface");
        let light_capture = light.render::<()>(
            view(&state).map(|_| ()),
            &design::theme(design::ThemeMode::Light),
        );
        assert!(dark_capture.rgba().iter().any(|byte| *byte != 255));
        assert!(light_capture.rgba().iter().any(|byte| *byte != 255));
        assert_ne!(dark_capture.blake3(), light_capture.blake3());
    }

    #[test]
    fn theme_toggle_preserves_note_draft_and_projection() {
        let (_temp, mut state) = demo_state();
        let alpha = state
            .notes
            .iter()
            .find(|note| note.title == "Alpha")
            .expect("alpha")
            .document;
        let _ = update(&mut state, Message::OpenNote(alpha));
        state
            .controller
            .as_mut()
            .expect("controller")
            .set_draft("= Alpha\n\nunsaved theme draft\n")
            .expect("draft");
        state.editor = text_editor::Content::with_text("= Alpha\n\nunsaved theme draft\n");
        state.refresh_preview();
        let before = state
            .controller
            .as_ref()
            .expect("controller")
            .state()
            .clone();
        let _ = update(&mut state, Message::ToggleTheme);
        assert!(!state.dark);
        let after = state.controller.as_ref().expect("controller").state();
        assert_eq!(after.document, before.document);
        assert_eq!(after.revision, before.revision);
        assert_eq!(after.draft, before.draft);
        assert_eq!(state.editor.text(), "= Alpha\n\nunsaved theme draft\n");
        let _ = update(&mut state, Message::ToggleTheme);
        assert!(state.dark);
    }

    #[test]
    fn shell_rename_updates_title_path_and_identity() {
        let (_temp, mut state) = demo_state();
        let alpha = state
            .notes
            .iter()
            .find(|note| note.title == "Alpha")
            .expect("alpha")
            .document;
        let _ = update(&mut state, Message::OpenNote(alpha));
        state.rename_title = "Renamed Alpha".to_owned();
        state.rename_path = "notes/renamed-alpha.adoc".to_owned();
        let _ = update(&mut state, Message::RenameNote);
        let controller = state.controller.as_ref().expect("controller");
        assert_eq!(controller.state().document, alpha);
        assert_eq!(controller.state().title, "Renamed Alpha");
        assert_eq!(controller.state().path, "notes/renamed-alpha.adoc");
        let note = state
            .notes
            .iter()
            .find(|note| note.document == alpha)
            .expect("renamed note");
        assert_eq!(note.path, "notes/renamed-alpha.adoc");
        assert!(state.message.contains("renamed"));
    }

    #[test]
    fn shell_refuses_rename_or_archive_with_a_draft() {
        let (_temp, mut state) = demo_state();
        let alpha = state
            .notes
            .iter()
            .find(|note| note.title == "Alpha")
            .expect("alpha")
            .document;
        let _ = update(&mut state, Message::OpenNote(alpha));
        state
            .controller
            .as_mut()
            .expect("controller")
            .set_draft("= Alpha\n\nunsaved\n")
            .expect("draft");
        state.refresh_preview();
        state.rename_title = "Renamed".to_owned();
        let _ = update(&mut state, Message::RenameNote);
        assert!(state.settings_message.contains("Save or discard"));
        let _ = update(&mut state, Message::ArchiveNote);
        assert!(state.settings_message.contains("Save or discard"));
        let note = state
            .notes
            .iter()
            .find(|note| note.document == alpha)
            .expect("alpha note");
        assert_eq!(note.path, "alpha.adoc");
    }

    #[test]
    fn shell_archive_and_restore_move_the_note_path() {
        let (_temp, mut state) = demo_state();
        let alpha = state
            .notes
            .iter()
            .find(|note| note.title == "Alpha")
            .expect("alpha")
            .document;
        let _ = update(&mut state, Message::OpenNote(alpha));
        let _ = update(&mut state, Message::ArchiveNote);
        assert_eq!(
            state.controller.as_ref().expect("controller").state().path,
            "archive/alpha.adoc"
        );
        assert_eq!(state.archived_count, 1);
        assert!(!state.show_archived);
        let _ = update(&mut state, Message::ToggleArchived);
        assert!(state.show_archived);
        let _ = update(&mut state, Message::RestoreNote);
        assert_eq!(
            state.controller.as_ref().expect("controller").state().path,
            "alpha.adoc"
        );
        assert_eq!(state.archived_count, 0);
    }

    #[test]
    fn shell_content_search_opens_a_hit() {
        let (_temp, mut state) = demo_state();
        let alpha = state
            .notes
            .iter()
            .find(|note| note.title == "Alpha")
            .expect("alpha")
            .document;
        let beta = state
            .notes
            .iter()
            .find(|note| note.title == "Beta")
            .expect("beta")
            .document;
        let _ = update(&mut state, Message::OpenNote(alpha));
        state
            .controller
            .as_mut()
            .expect("controller")
            .set_draft("= Alpha\n\nthe quick brown fox\n")
            .expect("draft");
        state.refresh_preview();
        let _ = update(&mut state, Message::Save);
        let _ = update(&mut state, Message::OpenNote(beta));
        state.note_filter = "quick brown".to_owned();
        let _ = update(&mut state, Message::SearchNotes);
        let hit = {
            let search = state.search.as_ref().expect("search");
            assert_eq!(search.hits.len(), 1);
            assert_eq!(search.hits[0].note.document, alpha);
            assert!(search.hits[0].snippet.is_some());
            search.hits[0].note.document
        };
        let _ = update(&mut state, Message::OpenNote(hit));
        assert_eq!(
            state
                .controller
                .as_ref()
                .expect("controller")
                .state()
                .document,
            alpha
        );
    }
}
