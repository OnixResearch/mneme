//! Mneme native workspace shell.
//!
//! The application owns drafts and presentation. Canonical source and entity
//! state remain in the Mneme workspace coordinator.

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
    Engine,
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
            mneme_desktop::design::theme(if state.dark {
                mneme_desktop::design::ThemeMode::Dark
            } else {
                mneme_desktop::design::ThemeMode::Light
            })
        })
        .window_size((1360.0, 860.0))
        .subscription(subscription)
        .run()
}

#[allow(unknown_lints, ambient_env)] // process argument boundary for the launcher
fn parse_args() -> Result<Startup, String> {
    let mut workspace: Option<std::path::PathBuf> = None;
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
            "--workspace" => workspace = Some(std::path::PathBuf::from(take_value("--workspace")?)),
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
        iced::time::every(std::time::Duration::from_secs(2)).map(|_| Message::Revalidate),
        iced::keyboard::listen().map(Message::Keyboard),
    ])
}

#[derive(Clone, Debug)]
struct Config {
    workspace: std::path::PathBuf,
    scope: mneme_core::ScopeId,
    document: Option<mneme_core::RecordId>,
}

struct State {
    dark: bool,
    vault_created: bool,
    vault: Option<mneme_desktop::notes::Vault>,
    notes: Vec<mneme_desktop::notes::NoteSummary>,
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
    search: Option<mneme_desktop::notes::NoteSearch>,
    search_message: String,
    controller: Option<mneme_desktop::model::WorkspaceController>,
    editor: iced::widget::text_editor::Content,
    preview: Vec<mneme_desktop::preview::Block>,
    preview_limited: bool,
    show_preview: bool,
    links: Option<mneme_desktop::notes::NoteLinks>,
    links_message: String,
    context_tab: ContextTab,
    property_name: String,
    property_value: String,
    table: Option<mneme_desktop::model::TablePage>,
    table_filter: String,
    table_sort: Option<mneme_desktop::model::TableSort>,
    table_offset: usize,
    table_limit: usize,
    table_selection: Option<(mneme_core::RecordId, String)>,
    table_value: String,
    table_message: String,
    graph: Option<mneme_desktop::model::GraphPage>,
    graph_selection: Option<GraphSelection>,
    graph_message: String,
    graph_filter: String,
    focus_status: String,
    focus_return: Option<FocusTarget>,
    claim_inspector: Option<mneme_desktop::model::ClaimInspector>,
    claim_message: String,
    proposal_rationale: String,
    proposal_message: String,
    checkpoints: Vec<mneme_desktop::model::CheckpointSummary>,
    checkpoint: Option<mneme_desktop::model::CheckpointInspection>,
    checkpoint_message: String,
    recall: mneme_desktop::model::RecallSession,
    recall_runner: Option<mneme_desktop::model::RecallRunner>,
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
            editor: iced::widget::text_editor::Content::new(),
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
            table_limit: mneme_desktop::model::TABLE_DEFAULT_LIMIT,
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
            recall: mneme_desktop::model::RecallSession::new(),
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
        let vault = match mneme_desktop::notes::Vault::ensure(&root, "desktop-user", config.scope) {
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
                    .filter(|note| mneme_desktop::notes::is_archived_path(&note.path))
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

    fn load_note(
        &mut self,
        document: mneme_core::RecordId,
    ) -> Result<(), mneme_desktop::model::UiError> {
        let vault = self
            .vault
            .clone()
            .ok_or_else(|| mneme_desktop::model::UiError::State("no vault is open".to_owned()))?;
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
        self.editor = iced::widget::text_editor::Content::with_text(controller.draft_source());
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
        if source.len() > mneme_desktop::preview::PREVIEW_SOURCE_LIMIT {
            self.preview.clear();
            self.preview_limited = true;
            return;
        }
        self.preview = mneme_desktop::preview::parse(source);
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

    fn resolve_link(&self, target: &str) -> Result<mneme_core::RecordId, String> {
        let normalized = mneme_desktop::notes::normalize_link_target(target);
        if let Some(link) = self.links.as_ref().and_then(|links| {
            links.outgoing.iter().find(|link| {
                mneme_desktop::notes::normalize_link_target(&link.target) == normalized
            })
        }) {
            return match (&link.resolved, &link.problem) {
                (Some(document), _) => Ok(*document),
                (None, Some(mneme_desktop::notes::LinkProblem::Ambiguous)) => Err(format!(
                    "link \"{target}\" is ambiguous between more than one note"
                )),
                _ => Err(format!("link \"{target}\" does not resolve to a note")),
            };
        }
        // The draft may contain links that are not committed yet. Navigation
        // resolves them against the current vault inventory; backlinks remain
        // committed-only.
        match mneme_desktop::notes::resolve_note(&self.notes, target) {
            Ok(document) => Ok(document),
            Err(mneme_desktop::notes::LinkProblem::Ambiguous) => Err(format!(
                "link \"{target}\" is ambiguous between more than one note"
            )),
            Err(mneme_desktop::notes::LinkProblem::Unresolved) => {
                Err(format!("link \"{target}\" does not resolve to a note"))
            }
        }
    }

    fn selection(&self) -> Option<mneme_desktop::model::Selection> {
        let controller = self.controller.as_ref()?;
        let state = controller.state();
        let projection = controller.projection().ok()?;
        let entity = projection
            .entities
            .iter()
            .find(|entity| Some(entity.canonical) == state.entity)?;
        Some(mneme_desktop::model::Selection {
            projection: entity.projection.clone(),
            canonical: entity.canonical,
            revision: projection.revision,
            generation: projection.generation,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum GraphSelection {
    Node(mneme_core::RecordId),
    Edge(mneme_core::RecordId),
}

#[derive(Debug, Clone)]
enum Message {
    NoteFilter(String),
    NewNoteTitle(String),
    CreateNote,
    OpenNote(mneme_core::RecordId),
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
    Edit(iced::widget::text_editor::Action),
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
        row: mneme_core::RecordId,
        column: String,
    },
    TableValue(String),
    CommitTableCell,
    GraphNode(mneme_core::RecordId),
    GraphEdge(mneme_core::RecordId),
    InspectClaim(mneme_core::RecordId),
    InspectEvidence(mneme_core::RecordId),
    InspectCheckpoint(mneme_core::RecordId),
    RecallQuery(String),
    RunRecall,
    CancelRecall,
    RecallFinished {
        query_id: u64,
        query: String,
        result: Box<Result<mneme_recall::Response, String>>,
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
        Some(mneme_desktop::model::TableFilter {
            text: state.table_filter.clone(),
        })
    };
    let query = mneme_desktop::model::TableQuery {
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
    let query = mneme_desktop::model::GraphQuery::new(
        root,
        mneme_desktop::model::GRAPH_DEFAULT_NODES,
        mneme_desktop::model::GRAPH_DEFAULT_EDGES,
        mneme_desktop::model::GRAPH_DEFAULT_DEPTH,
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
    editor: &mut iced::widget::text_editor::Content,
    message: &mut String,
    controller: &mut mneme_desktop::model::WorkspaceController,
) -> bool {
    match controller.refresh() {
        Ok(()) => {
            *message = "refreshed after revision/erasure policy change".to_owned();
            *editor = iced::widget::text_editor::Content::with_text(controller.draft_source());
            true
        }
        Err(error) => {
            *message = error.to_string();
            if controller.state().unavailable.is_some() {
                *editor = iced::widget::text_editor::Content::new();
            }
            false
        }
    }
}

fn reset_editor_if_unavailable(editor: &mut iced::widget::text_editor::Content, unavailable: bool) {
    if unavailable {
        *editor = iced::widget::text_editor::Content::new();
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

fn update(state: &mut State, message: Message) -> iced::Task<Message> {
    match message {
        Message::Keyboard(event) => handle_keyboard(state, event).unwrap_or_else(iced::Task::none),
        Message::Focus(target) => {
            handle_focus_target(state, target).unwrap_or_else(iced::Task::none)
        }
        Message::FocusNext(forward) => {
            handle_focus_next(state, forward).unwrap_or_else(iced::Task::none)
        }
        Message::ReturnToResult => handle_return_to_result(state).unwrap_or_else(iced::Task::none),
        Message::GraphFilter(filter) => {
            state.graph_filter = filter;
            iced::Task::none()
        }
        Message::GraphNextNode => {
            select_graph_node(state, true);
            iced::Task::none()
        }
        Message::GraphPrevNode => {
            select_graph_node(state, false);
            iced::Task::none()
        }
        Message::TableNextCell => {
            move_table_cell(state, true);
            iced::Task::none()
        }
        Message::TablePrevCell => {
            move_table_cell(state, false);
            iced::Task::none()
        }
        Message::InspectSelectedResult => {
            handle_inspect_selected(state).unwrap_or_else(iced::Task::none)
        }
        Message::NoteFilter(text) => {
            handle_note_filter(state, text);
            iced::Task::none()
        }
        Message::NewNoteTitle(title) => {
            state.new_note_title = title;
            iced::Task::none()
        }
        Message::CreateNote => handle_create_note(state).unwrap_or_else(iced::Task::none),
        Message::OpenNote(document) => open_note(state, document),
        Message::OpenLink(target) => open_link(state, target),
        Message::TogglePreview => handle_toggle_preview(state).unwrap_or_else(iced::Task::none),
        Message::SetContextTab(tab) => {
            state.context_tab = tab;
            iced::Task::none()
        }
        Message::ToggleArchived => {
            state.show_archived = !state.show_archived;
            iced::Task::none()
        }
        Message::ToggleTheme => {
            state.dark = !state.dark;
            iced::Task::none()
        }
        Message::SearchNotes => handle_search_notes(state).unwrap_or_else(iced::Task::none),
        _ => update_middle(state, message),
    }
}

fn update_middle(state: &mut State, message: Message) -> iced::Task<Message> {
    match message {
        Message::RenameTitle(title) => {
            state.rename_title = title;
            iced::Task::none()
        }
        Message::RenamePath(path) => {
            state.rename_path = path;
            iced::Task::none()
        }
        Message::RenameNote => {
            apply_note_settings(state, NoteSettingsAction::Rename);
            iced::Task::none()
        }
        Message::ArchiveNote => {
            apply_note_settings(state, NoteSettingsAction::Archive);
            iced::Task::none()
        }
        Message::RestoreNote => {
            apply_note_settings(state, NoteSettingsAction::Restore);
            iced::Task::none()
        }
        Message::Edit(action) => {
            handle_edit(state, action);
            iced::Task::none()
        }
        Message::Save => {
            handle_save(state);
            iced::Task::none()
        }
        Message::Refresh => {
            handle_refresh(state);
            iced::Task::none()
        }
        Message::Revalidate => {
            handle_revalidate(state);
            iced::Task::none()
        }
        Message::PropertyName(name) => {
            state.property_name = name;
            iced::Task::none()
        }
        Message::PropertyValue(value) => {
            state.property_value = value;
            iced::Task::none()
        }
        Message::CommitProperty => handle_commit_property(state).unwrap_or_else(iced::Task::none),
        Message::ClearBinding => handle_clear_binding(state).unwrap_or_else(iced::Task::none),
        Message::TableFilter(text) => {
            handle_table_filter(state, text);
            iced::Task::none()
        }
        Message::TableSort(column) => {
            handle_table_sort(state, column);
            iced::Task::none()
        }
        Message::TablePrev => {
            handle_table_prev(state);
            iced::Task::none()
        }
        Message::TableNext => {
            handle_table_next(state);
            iced::Task::none()
        }
        Message::TableCell { row, column } => {
            handle_table_cell(state, row, column);
            iced::Task::none()
        }
        _ => update_tail(state, message),
    }
}

fn update_tail(state: &mut State, message: Message) -> iced::Task<Message> {
    match message {
        Message::TableValue(value) => {
            state.table_value = value;
            iced::Task::none()
        }
        Message::CommitTableCell => {
            handle_commit_table_cell(state).unwrap_or_else(iced::Task::none)
        }
        Message::GraphNode(node) => {
            handle_graph_node(state, node);
            iced::Task::none()
        }
        Message::GraphEdge(edge) => {
            handle_graph_edge(state, edge);
            iced::Task::none()
        }
        Message::InspectClaim(claim) => {
            handle_inspect_claim(state, claim);
            iced::Task::none()
        }
        Message::InspectEvidence(evidence) => {
            handle_inspect_evidence(state, evidence);
            iced::Task::none()
        }
        Message::InspectCheckpoint(checkpoint) => {
            handle_inspect_checkpoint(state, checkpoint);
            iced::Task::none()
        }
        Message::RecallQuery(query) => {
            state.recall_query = query;
            iced::Task::none()
        }
        Message::RunRecall => handle_run_recall(state).unwrap_or_else(iced::Task::none),
        Message::CancelRecall => {
            handle_cancel_recall(state);
            iced::Task::none()
        }
        Message::RecallFinished {
            query_id,
            query,
            result,
        } => {
            handle_recall_finished(state, query_id, query, result);
            iced::Task::none()
        }
        Message::ProposalRationale(rationale) => {
            state.proposal_rationale = rationale;
            iced::Task::none()
        }
        Message::AcceptProposal => {
            decide_proposal(state, true);
            iced::Task::none()
        }
        Message::RejectProposal => {
            decide_proposal(state, false);
            iced::Task::none()
        }
        _ => iced::Task::none(),
    }
}

fn open_note(state: &mut State, document: mneme_core::RecordId) -> iced::Task<Message> {
    match state.load_note(document) {
        Ok(()) => {
            let title = state
                .controller
                .as_ref()
                .map(|controller| controller.state().title.clone())
                .unwrap_or_else(|| document.to_hex());
            state.message = format!("opened \"{title}\"");
            state.focus_status = "focus: source editor".to_owned();
            iced::widget::operation::focus(FocusTarget::Editor.id())
        }
        Err(error) => {
            state.message = error.to_string();
            iced::Task::none()
        }
    }
}

fn open_link(state: &mut State, target: String) -> iced::Task<Message> {
    match state.resolve_link(&target) {
        Ok(document) => open_note(state, document),
        Err(message) => {
            state.message = message;
            iced::Task::none()
        }
    }
}

fn handle_keyboard(state: &mut State, event: iced::keyboard::Event) -> Option<iced::Task<Message>> {
    if let Some(shortcut) = shortcut_for(&event) {
        return Some(update(state, shortcut));
    }
    None
}

fn handle_focus_target(state: &mut State, target: FocusTarget) -> Option<iced::Task<Message>> {
    state.focus_status = format!("focus: {}", target.label());
    Some(iced::widget::operation::focus(target.id()))
}

fn handle_focus_next(state: &mut State, forward: bool) -> Option<iced::Task<Message>> {
    state.focus_status = if forward {
        "focus: next control".to_owned()
    } else {
        "focus: previous control".to_owned()
    };
    Some(if forward {
        iced::widget::operation::focus_next()
    } else {
        iced::widget::operation::focus_previous()
    })
}

fn handle_return_to_result(state: &mut State) -> Option<iced::Task<Message>> {
    let target = state.focus_return.unwrap_or(FocusTarget::GraphFilter);
    state.claim_inspector = None;
    state.claim_message = "returned to the originating result".to_owned();
    state.focus_status = format!("focus: {}", target.label());
    Some(iced::widget::operation::focus(target.id()))
}

fn handle_inspect_selected(state: &mut State) -> Option<iced::Task<Message>> {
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

fn handle_note_filter(state: &mut State, text: String) {
    state.note_filter = text;
    state.search = None;
    state.search_message.clear();
}

fn handle_create_note(state: &mut State) -> Option<iced::Task<Message>> {
    let Some(vault) = state.vault.clone() else {
        state.message = "no workspace is open".to_owned();
        return Some(iced::Task::none());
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
                    return Some(iced::widget::operation::focus(FocusTarget::Editor.id()));
                }
                Err(error) => state.message = error.to_string(),
            }
        }
        Err(error) => state.message = error.to_string(),
    }
    None
}

fn handle_toggle_preview(state: &mut State) -> Option<iced::Task<Message>> {
    state.show_preview = !state.show_preview;
    state.message = if state.show_preview {
        "preview shown".to_owned()
    } else {
        "preview hidden".to_owned()
    };
    state.focus_status = "focus: source editor".to_owned();
    Some(iced::widget::operation::focus(FocusTarget::Editor.id()))
}

fn handle_search_notes(state: &mut State) -> Option<iced::Task<Message>> {
    let Some(vault) = state.vault.clone() else {
        state.search_message = "no workspace is open".to_owned();
        return Some(iced::Task::none());
    };
    match vault.search_notes(
        &state.note_filter,
        mneme_desktop::notes::SEARCH_RESULT_LIMIT,
    ) {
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

fn handle_edit(state: &mut State, action: iced::widget::text_editor::Action) {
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
        match controller.apply(mneme_desktop::model::UiIntent::SaveDraft) {
            Ok(Some(outcome)) => {
                state.message = format!(
                    "committed revision {} generation {}; publication {}",
                    outcome.revision, outcome.generation, outcome.publication
                );
                state.editor =
                    iced::widget::text_editor::Content::with_text(&controller.state().source);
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
        match controller.apply(mneme_desktop::model::UiIntent::Refresh) {
            Ok(_) => {
                state.message = "refreshed canonical state".to_owned();
                state.editor =
                    iced::widget::text_editor::Content::with_text(controller.draft_source());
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

fn handle_commit_property(state: &mut State) -> Option<iced::Task<Message>> {
    let mut is_reload = false;
    let Some(selection) = state.selection() else {
        state.message = "document has no bound entity".to_owned();
        return Some(iced::Task::none());
    };
    let Some(controller) = state.controller.as_mut() else {
        state.message = "no workspace is open".to_owned();
        return Some(iced::Task::none());
    };
    if state.property_name.trim().is_empty() {
        state.message = "property name is required".to_owned();
        return Some(iced::Task::none());
    }
    match controller.apply(mneme_desktop::model::UiIntent::EditProperty {
        selection,
        name: state.property_name.trim().to_owned(),
        value: mneme_core::Value::string(state.property_value.clone()),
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

fn handle_clear_binding(state: &mut State) -> Option<iced::Task<Message>> {
    let mut is_reload = false;
    let Some(selection) = state.selection() else {
        state.message = "document has no bound entity".to_owned();
        return Some(iced::Task::none());
    };
    let Some(controller) = state.controller.as_mut() else {
        state.message = "no workspace is open".to_owned();
        return Some(iced::Task::none());
    };
    match controller.apply(mneme_desktop::model::UiIntent::ChangeBinding {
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
        Some(sort) if sort.column == column => mneme_desktop::model::TableSort {
            column,
            descending: !sort.descending,
        },
        _ => mneme_desktop::model::TableSort {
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

fn handle_table_cell(state: &mut State, row: mneme_core::RecordId, column: String) {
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

fn handle_commit_table_cell(state: &mut State) -> Option<iced::Task<Message>> {
    let Some(page) = state.table.clone() else {
        state.table_message = "no table page is loaded".to_owned();
        return Some(iced::Task::none());
    };
    let Some((row, column)) = state.table_selection.clone() else {
        state.table_message = "select a table cell first".to_owned();
        return Some(iced::Task::none());
    };
    let value = match page.cell(row, &column) {
        Some(cell) => match cell.value_from_text(&state.table_value) {
            Ok(value) => value,
            Err(error) => {
                state.table_message = error.to_string();
                return Some(iced::Task::none());
            }
        },
        None => {
            state.table_message = "selected cell is not on this page".to_owned();
            return Some(iced::Task::none());
        }
    };
    let Some(controller) = state.controller.as_mut() else {
        state.table_message = "no workspace is open".to_owned();
        return Some(iced::Task::none());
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

fn handle_graph_node(state: &mut State, node: mneme_core::RecordId) {
    state.graph_selection = Some(GraphSelection::Node(node));
    state.graph_message =
        "entity selected; associated documents and evidence are shown below".to_owned();
}

fn handle_graph_edge(state: &mut State, edge: mneme_core::RecordId) {
    state.graph_selection = Some(GraphSelection::Edge(edge));
    state.graph_message =
        "edge selected; available canonical relation provenance is shown below".to_owned();
}

fn handle_inspect_claim(state: &mut State, claim: mneme_core::RecordId) {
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

fn handle_inspect_evidence(state: &mut State, evidence: mneme_core::RecordId) {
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

fn handle_inspect_checkpoint(state: &mut State, checkpoint: mneme_core::RecordId) {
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

fn handle_run_recall(state: &mut State) -> Option<iced::Task<Message>> {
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

fn view(state: &State) -> iced::Element<'_, Message> {
    iced::widget::container(
        iced::widget::column![
            header_bar(state),
            iced::widget::row![sidebar(state), main_pane(state), context_pane(state)]
                .spacing(mneme_desktop::design::SPACE_MD)
                .height(iced::Length::Fill),
        ]
        .spacing(mneme_desktop::design::SPACE_MD)
        .padding(mneme_desktop::design::SPACE_MD),
    )
    .width(iced::Length::Fill)
    .height(iced::Length::Fill)
    .style(mneme_desktop::design::canvas)
    .into()
}

fn header_bar(state: &State) -> iced::Element<'_, Message> {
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
    iced::widget::container(
        iced::widget::row![
            iced::widget::container(iced::widget::space())
                .width(10)
                .height(10)
                .style(mneme_desktop::design::brand_dot),
            iced::widget::text("Mneme")
                .size(mneme_desktop::design::TEXT_LG)
                .font(bold_font()),
            iced::widget::text(scope)
                .size(mneme_desktop::design::TEXT_SM)
                .style(mneme_desktop::design::muted_text),
            iced::widget::text(footer(state))
                .size(mneme_desktop::design::TEXT_SM)
                .width(iced::Length::Fill)
                .style(mneme_desktop::design::muted_text),
            iced::widget::text("Ctrl+P filter · Ctrl+N note · Ctrl+S save · Ctrl+E preview")
                .size(mneme_desktop::design::TEXT_XS)
                .style(mneme_desktop::design::faint_text),
            iced::widget::button(
                iced::widget::text(theme_label).size(mneme_desktop::design::TEXT_SM)
            )
            .padding([5, 10])
            .style(mneme_desktop::design::secondary_button)
            .on_press(Message::ToggleTheme),
        ]
        .spacing(mneme_desktop::design::SPACE_MD)
        .align_y(iced::Alignment::Center),
    )
    .padding([10, 14])
    .style(mneme_desktop::design::header)
    .into()
}

fn bold_font() -> iced::Font {
    iced::Font {
        weight: iced::font::Weight::Bold,
        ..iced::Font::DEFAULT
    }
}

fn italic_font() -> iced::Font {
    iced::Font {
        style: iced::font::Style::Italic,
        ..iced::Font::DEFAULT
    }
}

#[allow(unknown_lints)] // Octet structural exception: cohesive state-machine code; split tracked separately
fn sidebar(state: &State) -> iced::Element<'_, Message> {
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
    iced::widget::container(
        iced::widget::column![
            iced::widget::text("Notes")
                .size(mneme_desktop::design::TEXT_MD)
                .font(bold_font()),
            iced::widget::text_input("Filter notes (Ctrl+P)", &state.note_filter)
                .id(FOCUS_NOTE_FILTER)
                .on_input(Message::NoteFilter)
                .on_submit(Message::SearchNotes)
                .style(mneme_desktop::design::text_input_style),
            iced::widget::row![
                iced::widget::button(
                    iced::widget::text("Search").size(mneme_desktop::design::TEXT_SM)
                )
                .padding([5, 9])
                .style(mneme_desktop::design::ghost_button)
                .on_press(Message::SearchNotes),
                sidebar_archive_button(state, archived_label),
            ]
            .spacing(mneme_desktop::design::SPACE_XS),
            iced::widget::scrollable(sidebar_listing(state))
                .style(mneme_desktop::design::scrollable_style)
                .height(iced::Length::Fill),
            iced::widget::text(summary)
                .size(mneme_desktop::design::TEXT_SM)
                .style(mneme_desktop::design::faint_text),
            sidebar_new_note(state),
        ]
        .spacing(mneme_desktop::design::SPACE_SM)
        .padding(mneme_desktop::design::SPACE_MD),
    )
    .width(264)
    .height(iced::Length::Fill)
    .style(mneme_desktop::design::card)
    .into()
}

fn sidebar_archive_button(state: &State, label: String) -> iced::Element<'static, Message> {
    iced::widget::button(iced::widget::text(label).size(mneme_desktop::design::TEXT_SM))
        .padding([5, 9])
        .style(mneme_desktop::design::selectable(if state.show_archived {
            mneme_desktop::design::Selected::Yes
        } else {
            mneme_desktop::design::Selected::No
        }))
        .on_press(Message::ToggleArchived)
        .into()
}

fn sidebar_listing(state: &State) -> iced::Element<'_, Message> {
    let mut listing = iced::widget::column![sidebar_note_rows(state)].spacing(6);
    if let Some(search) = state.search.as_ref() {
        listing = listing.push(search_results(search));
    }
    if !state.search_message.is_empty() {
        listing = listing.push(iced::widget::text(&state.search_message).size(11));
    }
    listing.into()
}

fn sidebar_note_rows(state: &State) -> iced::Element<'_, Message> {
    let filter = state.note_filter.to_lowercase();
    let mut note_rows = iced::widget::column![].spacing(2);
    let mut visible = 0;
    for note in &state.notes {
        let is_active = state
            .controller
            .as_ref()
            .is_some_and(|controller| controller.state().document == note.document);
        let is_archived = mneme_desktop::notes::is_archived_path(&note.path);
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
            iced::widget::button(iced::widget::text(label).size(mneme_desktop::design::TEXT_BODY))
                .width(iced::Length::Fill)
                .padding([6, 8])
                .style(mneme_desktop::design::selectable(if is_active {
                    mneme_desktop::design::Selected::Yes
                } else {
                    mneme_desktop::design::Selected::No
                }))
                .on_press(Message::OpenNote(note.document)),
        );
    }
    if visible == 0 {
        note_rows = note_rows.push(
            iced::widget::text("No notes match.")
                .size(mneme_desktop::design::TEXT_SM)
                .style(mneme_desktop::design::faint_text),
        );
    }
    note_rows.into()
}

fn sidebar_new_note(state: &State) -> iced::Element<'_, Message> {
    iced::widget::column![
        iced::widget::text_input("New note title (Ctrl+N)", &state.new_note_title)
            .id(FOCUS_NEW_NOTE)
            .on_input(Message::NewNoteTitle)
            .on_submit(Message::CreateNote)
            .style(mneme_desktop::design::text_input_style),
        iced::widget::button(
            iced::widget::container(iced::widget::text("Create note")).center_x(iced::Length::Fill)
        )
        .width(iced::Length::Fill)
        .padding([7, 12])
        .style(mneme_desktop::design::primary_button)
        .on_press(Message::CreateNote),
        iced::widget::text(&state.notes_message)
            .size(mneme_desktop::design::TEXT_SM)
            .style(mneme_desktop::design::faint_text),
    ]
    .spacing(mneme_desktop::design::SPACE_SM)
    .into()
}

fn search_results(search: &mneme_desktop::notes::NoteSearch) -> iced::Element<'_, Message> {
    let mut results = iced::widget::column![
        iced::widget::text("Content search")
            .size(mneme_desktop::design::TEXT_SM)
            .style(mneme_desktop::design::muted_text)
    ]
    .spacing(mneme_desktop::design::SPACE_XS);
    if search.hits.is_empty() {
        results = results.push(
            iced::widget::text("No matches under the search bounds.")
                .size(mneme_desktop::design::TEXT_SM)
                .style(mneme_desktop::design::faint_text),
        );
    }
    for hit in &search.hits {
        let mut entry = iced::widget::column![
            iced::widget::text(hit.note.title.clone()).size(mneme_desktop::design::TEXT_BODY),
            iced::widget::text(format!("{} · {} match(es)", hit.kind.label(), hit.matches))
                .size(mneme_desktop::design::TEXT_XS)
                .style(mneme_desktop::design::faint_text),
        ]
        .spacing(1);
        if let Some(snippet) = &hit.snippet {
            entry = entry.push(
                iced::widget::text(snippet.clone())
                    .size(mneme_desktop::design::TEXT_XS)
                    .style(mneme_desktop::design::muted_text),
            );
        }
        if mneme_desktop::notes::is_archived_path(&hit.note.path) {
            entry = entry.push(
                iced::widget::text(hit.note.path.clone())
                    .size(mneme_desktop::design::TEXT_XS)
                    .style(mneme_desktop::design::faint_text),
            );
        }
        results = results.push(
            iced::widget::button(entry)
                .width(iced::Length::Fill)
                .padding([5, 7])
                .style(mneme_desktop::design::selectable(
                    mneme_desktop::design::Selected::No,
                ))
                .on_press(Message::OpenNote(hit.note.document)),
        );
    }
    if !search.exhaustive {
        results = results.push(
            iced::widget::text("Bounded search: results may be incomplete.")
                .size(mneme_desktop::design::TEXT_XS)
                .style(mneme_desktop::design::faint_text),
        );
    }
    for skipped in &search.skipped {
        results = results.push(
            iced::widget::text(skipped.clone())
                .size(mneme_desktop::design::TEXT_XS)
                .style(mneme_desktop::design::faint_text),
        );
    }
    results.into()
}

#[allow(unknown_lints)] // Octet structural exception: cohesive state-machine code; split tracked separately
fn main_pane(state: &State) -> iced::Element<'_, Message> {
    if state.context_tab == ContextTab::Engine {
        return memory_pane(state);
    }
    note_pane(state)
}

fn memory_pane(state: &State) -> iced::Element<'_, Message> {
    iced::widget::container(
        iced::widget::column![
            iced::widget::row![
                iced::widget::column![
                    iced::widget::text("Engine workbench")
                        .size(mneme_desktop::design::TEXT_XL)
                        .font(bold_font()),
                    iced::widget::text("Bounded tables, graphs, evidence, checkpoints, and recall")
                        .size(mneme_desktop::design::TEXT_SM)
                        .style(mneme_desktop::design::muted_text),
                ]
                .spacing(2)
                .width(iced::Length::Fill),
                iced::widget::button("Back to note")
                    .padding([5, 10])
                    .style(mneme_desktop::design::secondary_button)
                    .on_press(Message::SetContextTab(ContextTab::Links)),
            ]
            .spacing(mneme_desktop::design::SPACE_MD)
            .align_y(iced::Alignment::Center),
            iced::widget::scrollable(memory_section(state))
                .style(mneme_desktop::design::scrollable_style)
                .height(iced::Length::Fill),
        ]
        .spacing(mneme_desktop::design::SPACE_MD)
        .padding(mneme_desktop::design::SPACE_LG),
    )
    .width(iced::Length::Fill)
    .height(iced::Length::Fill)
    .style(mneme_desktop::design::card)
    .into()
}

fn note_pane(state: &State) -> iced::Element<'_, Message> {
    let mut content = iced::widget::column![].spacing(10);
    if let Some(document) = state
        .controller
        .as_ref()
        .map(|controller| controller.state())
    {
        content = content.push(note_path_revision(state));
        content = content.push(
            iced::widget::text(document.title.clone())
                .size(mneme_desktop::design::TEXT_TITLE)
                .font(bold_font()),
        );
        content = content.push(active_note_actions(state));
        if let Some(reason) = &document.unavailable {
            content = content.push(
                iced::widget::text(
                    "Unavailable · current access and erasure policy suppress this view",
                )
                .size(mneme_desktop::design::TEXT_MD)
                .style(mneme_desktop::design::danger_text),
            );
            content = content.push(
                iced::widget::text(reason.clone())
                    .size(mneme_desktop::design::TEXT_BASE)
                    .style(mneme_desktop::design::muted_text),
            );
            content = content.push(
                iced::widget::button("Refresh canonical")
                    .style(mneme_desktop::design::secondary_button)
                    .on_press(Message::Refresh),
            );
        } else {
            content = content.push(note_editor_body(state));
            if !document.diagnostics.is_empty() {
                content = content.push(
                    iced::widget::text(format!("Diagnostics: {}", document.diagnostics.join("; ")))
                        .size(mneme_desktop::design::TEXT_SM)
                        .style(mneme_desktop::design::danger_text),
                );
            }
        }
    } else {
        content = content.push(empty_note_content(state));
    }
    if state.controller.is_some() {
        content = content.push(
            iced::widget::text(footer(state))
                .size(mneme_desktop::design::TEXT_SM)
                .style(mneme_desktop::design::faint_text),
        );
    }
    iced::widget::container(content.padding(mneme_desktop::design::SPACE_LG))
        .width(iced::Length::Fill)
        .height(iced::Length::Fill)
        .style(mneme_desktop::design::card)
        .into()
}

fn note_path_revision(state: &State) -> iced::Element<'_, Message> {
    let document = state
        .controller
        .as_ref()
        .map(|controller| controller.state());
    let Some(document) = document else {
        return iced::widget::column![].into();
    };
    iced::widget::row![
        iced::widget::text(document.path.clone())
            .size(mneme_desktop::design::TEXT_SM)
            .style(mneme_desktop::design::muted_text),
        iced::widget::text(format!("· revision {}", document.revision))
            .size(mneme_desktop::design::TEXT_SM)
            .style(mneme_desktop::design::faint_text),
    ]
    .spacing(mneme_desktop::design::SPACE_XS + 2.0)
    .into()
}

fn active_note_actions(state: &State) -> iced::Element<'static, Message> {
    let document = state
        .controller
        .as_ref()
        .map(|controller| controller.state());
    let is_draft = document.is_some_and(|document| document.draft.is_some());
    let is_archived =
        document.is_some_and(|document| mneme_desktop::notes::is_archived_path(&document.path));
    let mut actions = iced::widget::row![
        iced::widget::button("Save")
            .padding([6, 14])
            .style(mneme_desktop::design::primary_button)
            .on_press(Message::Save),
        iced::widget::button(if state.show_preview {
            "Hide preview"
        } else {
            "Show preview"
        })
        .padding([6, 12])
        .style(mneme_desktop::design::secondary_button)
        .on_press(Message::TogglePreview),
        iced::widget::button("Refresh")
            .padding([6, 12])
            .style(mneme_desktop::design::secondary_button)
            .on_press(Message::Refresh),
        mneme_desktop::design::badge(
            if is_draft { "DRAFT" } else { "COMMITTED" },
            if is_draft {
                mneme_desktop::design::Role::Warning
            } else {
                mneme_desktop::design::Role::Success
            },
        ),
    ]
    .spacing(mneme_desktop::design::SPACE_SM)
    .align_y(iced::Alignment::Center);
    if is_archived {
        actions = actions.push(mneme_desktop::design::badge(
            "ARCHIVED",
            mneme_desktop::design::Role::Neutral,
        ));
    }
    actions.into()
}

fn note_editor_body(state: &State) -> iced::Element<'_, Message> {
    let editor = iced::widget::column![
        iced::widget::text("Source")
            .size(mneme_desktop::design::TEXT_SM)
            .style(mneme_desktop::design::muted_text),
        iced::widget::text_editor(&state.editor)
            .id(FOCUS_EDITOR)
            .placeholder("AsciiDoc source")
            .on_action(Message::Edit)
            .style(mneme_desktop::design::editor_style)
            .padding(10)
            .height(iced::Length::Fill),
    ]
    .spacing(mneme_desktop::design::SPACE_XS)
    .height(iced::Length::Fill);
    if state.show_preview {
        iced::widget::row![
            editor.width(iced::Length::FillPortion(1)),
            iced::widget::column![
                iced::widget::text("Preview")
                    .size(mneme_desktop::design::TEXT_SM)
                    .style(mneme_desktop::design::muted_text),
                iced::widget::container(
                    iced::widget::scrollable(preview_content(state))
                        .style(mneme_desktop::design::scrollable_style)
                )
                .padding(mneme_desktop::design::SPACE_SM)
                .height(iced::Length::Fill)
                .width(iced::Length::Fill)
                .style(mneme_desktop::design::raised_surface),
            ]
            .spacing(mneme_desktop::design::SPACE_XS)
            .height(iced::Length::Fill)
            .width(iced::Length::FillPortion(1)),
        ]
        .spacing(mneme_desktop::design::SPACE_MD)
        .height(iced::Length::Fill)
        .into()
    } else {
        iced::widget::row![editor.width(iced::Length::Fill)]
            .height(iced::Length::Fill)
            .into()
    }
}

fn empty_note_content(state: &State) -> iced::Element<'_, Message> {
    let title = if state.vault_created && state.notes.is_empty() {
        "Your vault is ready"
    } else {
        "No note is open"
    };
    let mut content = iced::widget::column![
        iced::widget::text(title)
            .size(mneme_desktop::design::TEXT_XL)
            .font(bold_font())
    ]
    .spacing(10);
    if state.vault.is_none() {
        content = content.push(
            iced::widget::text(state.message.clone())
                .size(mneme_desktop::design::TEXT_BASE)
                .style(mneme_desktop::design::danger_text),
        );
    } else {
        content = content.push(
            iced::widget::text(if state.notes.is_empty() {
                "Create your first note in the sidebar."
            } else {
                "Choose a note from the sidebar, or create one with a title."
            })
            .size(mneme_desktop::design::TEXT_BASE)
            .style(mneme_desktop::design::muted_text),
        );
    }
    if let Some(vault) = state.vault.as_ref() {
        content = content.push(
            iced::widget::text(format!("Vault: {}", vault.root().display()))
                .size(mneme_desktop::design::TEXT_XS)
                .style(mneme_desktop::design::faint_text),
        );
        content = content.push(
            iced::widget::text("Press Ctrl+N to start writing, or use the new-note field.")
                .size(mneme_desktop::design::TEXT_SM)
                .style(mneme_desktop::design::faint_text),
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
) -> iced::Element<'static, Message> {
    let marker = if tab == current { "▸ " } else { "" };
    iced::widget::button(
        iced::widget::text(format!("{marker}{label}")).size(mneme_desktop::design::TEXT_SM),
    )
    .padding([5, 10])
    .style(mneme_desktop::design::selectable(if tab == current {
        mneme_desktop::design::Selected::Yes
    } else {
        mneme_desktop::design::Selected::No
    }))
    .on_press(Message::SetContextTab(tab))
    .into()
}

fn context_pane(state: &State) -> iced::Element<'_, Message> {
    let content = match state.context_tab {
        ContextTab::Links => links_section(state),
        ContextTab::Properties => properties_section(state),
        ContextTab::Engine => memory_hint(state),
    };
    iced::widget::container(
        iced::widget::column![
            iced::widget::row![
                tab_button("Links", ContextTab::Links, state.context_tab),
                tab_button("Properties", ContextTab::Properties, state.context_tab),
                tab_button("Engine", ContextTab::Engine, state.context_tab),
            ]
            .spacing(4),
            iced::widget::scrollable(content)
                .style(mneme_desktop::design::scrollable_style)
                .height(iced::Length::Fill),
        ]
        .spacing(mneme_desktop::design::SPACE_SM)
        .padding(mneme_desktop::design::SPACE_MD),
    )
    .width(380)
    .height(iced::Length::Fill)
    .style(mneme_desktop::design::card)
    .into()
}

fn memory_hint(state: &State) -> iced::Element<'_, Message> {
    iced::widget::column![
        iced::widget::text("Engine workbench")
            .size(mneme_desktop::design::TEXT_MD)
            .font(bold_font()),
        iced::widget::text(
            "The bounded table, graph, claim/evidence inspector, checkpoint context, and recall execution open in the main pane at full width."
        )
        .size(mneme_desktop::design::TEXT_SM)
        .style(mneme_desktop::design::muted_text),
        iced::widget::text(format!(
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
        .size(mneme_desktop::design::TEXT_XS)
        .style(mneme_desktop::design::faint_text),
    ]
    .spacing(mneme_desktop::design::SPACE_SM)
    .into()
}

fn links_section(state: &State) -> iced::Element<'_, Message> {
    let mut content = iced::widget::column![].spacing(8);
    match state.links.as_ref() {
        Some(links) => {
            content = content.push(iced::widget::text("Outgoing links").size(14));
            if links.outgoing.is_empty() {
                content =
                    content.push(iced::widget::text("No [[wiki links]] in this note.").size(12));
            }
            for link in &links.outgoing {
                content = content.push(link_row(link));
            }
            content = content.push(
                iced::widget::text(format!("Backlinks · {}", links.backlinks.len())).size(14),
            );
            if links.backlinks.is_empty() {
                content =
                    content.push(iced::widget::text("No committed note links here.").size(12));
            }
            for note in &links.backlinks {
                content = content.push(
                    iced::widget::button(
                        iced::widget::column![
                            iced::widget::text(note.title.clone())
                                .size(mneme_desktop::design::TEXT_BODY),
                            iced::widget::text(note.path.clone())
                                .size(mneme_desktop::design::TEXT_XS)
                                .style(mneme_desktop::design::faint_text),
                        ]
                        .spacing(1),
                    )
                    .width(iced::Length::Fill)
                    .padding([5, 7])
                    .style(mneme_desktop::design::selectable(
                        mneme_desktop::design::Selected::No,
                    ))
                    .on_press(Message::OpenNote(note.document)),
                );
            }
            content = content
                .push(iced::widget::text(format!("Scanned {} notes", links.scanned)).size(11));
            if links.truncated {
                content = content.push(
                    iced::widget::text("Backlink scan limit reached; this list may be incomplete")
                        .size(11),
                );
            }
            for skipped in &links.skipped {
                content = content.push(iced::widget::text(skipped.clone()).size(11));
            }
        }
        None => {
            content = content.push(
                iced::widget::text(if state.controller.is_none() {
                    "Open or create a note to see links."
                } else {
                    "Links unavailable."
                })
                .size(mneme_desktop::design::TEXT_SM)
                .style(mneme_desktop::design::muted_text),
            );
        }
    }
    content = content.push(iced::widget::text(state.links_message.clone()).size(11));
    content.into()
}

fn link_row(link: &mneme_desktop::notes::NoteLink) -> iced::Element<'_, Message> {
    let status = match (&link.resolved, &link.problem) {
        (Some(document), _) => format!("resolved · {document}"),
        (None, Some(mneme_desktop::notes::LinkProblem::Ambiguous)) => "ambiguous target".to_owned(),
        _ => "unresolved".to_owned(),
    };
    let mut entry = iced::widget::button(
        iced::widget::column![
            iced::widget::text(format!("[[{}]]", link.target))
                .size(mneme_desktop::design::TEXT_BODY),
            iced::widget::text(status)
                .size(mneme_desktop::design::TEXT_XS)
                .style(mneme_desktop::design::faint_text),
        ]
        .spacing(1),
    )
    .width(iced::Length::Fill)
    .padding([5, 7])
    .style(mneme_desktop::design::selectable(
        mneme_desktop::design::Selected::No,
    ));
    if let Some(document) = link.resolved {
        entry = entry.on_press(Message::OpenNote(document));
    }
    entry.into()
}

#[allow(unknown_lints)] // Octet structural exception: cohesive state-machine code; split tracked separately
fn properties_section(state: &State) -> iced::Element<'_, Message> {
    if state.controller.is_none() {
        return iced::widget::column![iced::widget::text("No note is open.").size(12)]
            .spacing(8)
            .into();
    }
    let mut content = iced::widget::column![property_settings_section(state)].spacing(8);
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

fn property_settings_section(state: &State) -> iced::Element<'_, Message> {
    let Some(document) = state
        .controller
        .as_ref()
        .map(|controller| controller.state())
    else {
        return iced::widget::column![].into();
    };
    let is_archived = mneme_desktop::notes::is_archived_path(&document.path);
    let mut content = iced::widget::column![
        iced::widget::text("Note settings")
            .size(mneme_desktop::design::TEXT_MD)
            .font(bold_font()),
        iced::widget::text("Title")
            .size(mneme_desktop::design::TEXT_SM)
            .style(mneme_desktop::design::muted_text),
        iced::widget::text_input("note title", &state.rename_title)
            .on_input(Message::RenameTitle)
            .style(mneme_desktop::design::text_input_style)
            .width(iced::Length::Fill),
        iced::widget::text("Path")
            .size(mneme_desktop::design::TEXT_SM)
            .style(mneme_desktop::design::muted_text),
        iced::widget::text_input("notes/name.adoc", &state.rename_path)
            .on_input(Message::RenamePath)
            .style(mneme_desktop::design::text_input_style)
            .width(iced::Length::Fill),
        iced::widget::row![
            iced::widget::button("Rename")
                .padding([5, 10])
                .style(mneme_desktop::design::primary_button)
                .on_press(Message::RenameNote),
            if is_archived {
                iced::widget::button("Restore")
                    .padding([5, 10])
                    .style(mneme_desktop::design::primary_button)
                    .on_press(Message::RestoreNote)
            } else {
                iced::widget::button("Archive")
                    .padding([5, 10])
                    .style(mneme_desktop::design::secondary_button)
                    .on_press(Message::ArchiveNote)
            },
        ]
        .spacing(mneme_desktop::design::SPACE_XS),
    ]
    .spacing(8);
    if document.draft.is_some() {
        content = content.push(
            iced::widget::text("Save or discard the draft before renaming or archiving.")
                .size(mneme_desktop::design::TEXT_SM)
                .style(mneme_desktop::design::danger_text),
        );
    }
    if !state.settings_message.is_empty() {
        content = content.push(
            iced::widget::text(&state.settings_message)
                .size(mneme_desktop::design::TEXT_SM)
                .style(mneme_desktop::design::muted_text),
        );
    }
    content.into()
}

fn property_metadata_section(state: &State) -> Option<iced::Element<'_, Message>> {
    let document = state
        .controller
        .as_ref()
        .map(|controller| controller.state())?;
    let mut content = iced::widget::column![].spacing(8);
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
            iced::widget::text(format!(
                "Source title line is \"= {source_title}\"; rename changes the note title, not source bytes."
            ))
            .size(mneme_desktop::design::TEXT_SM)
            .style(mneme_desktop::design::faint_text),
        );
    }
    let has_entity = document.entity.is_some();
    if let Some(entity) = document.entity {
        content = content.push(
            iced::widget::text(format!("Bound entity: {entity}"))
                .size(mneme_desktop::design::TEXT_SM)
                .style(mneme_desktop::design::muted_text),
        );
    }
    if has_source_title || has_entity {
        Some(content.into())
    } else {
        None
    }
}

fn property_entity_values(state: &State) -> Option<iced::Element<'_, Message>> {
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
    let mut values = iced::widget::column![].spacing(8);
    for property in &entity.editable_properties {
        values = values.push(property_row(property));
    }
    Some(values.into())
}

fn property_edit_form(state: &State) -> iced::Element<'_, Message> {
    iced::widget::column![
        iced::widget::text("Property name")
            .size(mneme_desktop::design::TEXT_SM)
            .style(mneme_desktop::design::muted_text),
        iced::widget::text_input("property name", &state.property_name)
            .id(FOCUS_PROPERTY_NAME)
            .on_input(Message::PropertyName)
            .style(mneme_desktop::design::text_input_style),
        iced::widget::text("Property value")
            .size(mneme_desktop::design::TEXT_SM)
            .style(mneme_desktop::design::muted_text),
        iced::widget::text_input("typed string value", &state.property_value)
            .id(FOCUS_PROPERTY_VALUE)
            .on_input(Message::PropertyValue)
            .style(mneme_desktop::design::text_input_style),
        iced::widget::button(
            iced::widget::container(iced::widget::text("Commit string property"))
                .center_x(iced::Length::Fill)
        )
        .width(iced::Length::Fill)
        .padding([6, 10])
        .style(mneme_desktop::design::primary_button)
        .on_press(Message::CommitProperty),
        iced::widget::button(
            iced::widget::container(iced::widget::text("Clear binding"))
                .center_x(iced::Length::Fill)
        )
        .width(iced::Length::Fill)
        .padding([6, 10])
        .style(mneme_desktop::design::secondary_button)
        .on_press(Message::ClearBinding),
    ]
    .spacing(8)
    .into()
}

fn property_selection_label(state: &State) -> Option<iced::Element<'_, Message>> {
    let selection = state.selection()?;
    Some(
        iced::widget::text(mneme_desktop::model::selection_label(&selection))
            .size(mneme_desktop::design::TEXT_XS)
            .style(mneme_desktop::design::faint_text)
            .into(),
    )
}

fn memory_section(state: &State) -> iced::Element<'_, Message> {
    iced::widget::column![
        table_section(state),
        graph_section(state),
        inspector_section(state),
        checkpoint_section(state),
        recall_section(state),
    ]
    .spacing(16)
    .into()
}

fn preview_content(state: &State) -> iced::Element<'_, Message> {
    let mut content = iced::widget::column![].spacing(10);
    if state.preview_limited {
        content = content.push(
            iced::widget::text(format!(
                "Preview disabled: source exceeds {} bytes",
                mneme_desktop::preview::PREVIEW_SOURCE_LIMIT
            ))
            .size(mneme_desktop::design::TEXT_SM)
            .style(mneme_desktop::design::danger_text),
        );
    } else if state.preview.is_empty() {
        content = content.push(
            iced::widget::text("Nothing to render yet.")
                .size(mneme_desktop::design::TEXT_SM)
                .style(mneme_desktop::design::faint_text),
        );
    } else {
        // The note title is already the pane heading; a leading AsciiDoc
        // document title would duplicate it.
        let blocks = match state.preview.first() {
            Some(mneme_desktop::preview::Block::Heading { level: 1, .. }) => &state.preview[1..],
            _ => state.preview.as_slice(),
        };
        for block in blocks {
            content = content.push(preview_block(block));
        }
    }
    content.into()
}

fn preview_block(block: &mneme_desktop::preview::Block) -> iced::Element<'_, Message> {
    match block {
        mneme_desktop::preview::Block::Heading {
            level,
            text: heading,
        } => iced::widget::text(heading.clone())
            .size(match level {
                1 => mneme_desktop::design::TEXT_XL,
                2 => mneme_desktop::design::TEXT_LG,
                3 => mneme_desktop::design::TEXT_MD,
                _ => mneme_desktop::design::TEXT_BODY,
            })
            .font(if *level <= 3 {
                bold_font()
            } else {
                iced::Font::DEFAULT
            })
            .into(),
        mneme_desktop::preview::Block::Paragraph(spans) => rich_spans(spans),
        mneme_desktop::preview::Block::List { kind, items } => {
            let mut list = iced::widget::column![].spacing(mneme_desktop::design::SPACE_XS);
            for (index, item) in items.iter().enumerate() {
                let marker = match kind {
                    mneme_desktop::preview::ListKind::Bullets => "•".to_owned(),
                    mneme_desktop::preview::ListKind::Ordered => format!("{}.", index + 1),
                };
                list = list.push(
                    iced::widget::row![
                        iced::widget::space().width(iced::Length::Fixed(item.depth as f32 * 18.0)),
                        iced::widget::text(marker)
                            .size(mneme_desktop::design::TEXT_BODY)
                            .style(mneme_desktop::design::muted_text),
                        rich_spans(&item.spans),
                    ]
                    .spacing(mneme_desktop::design::SPACE_XS + 2.0),
                );
            }
            list.into()
        }
        mneme_desktop::preview::Block::Code { language, lines } => {
            code_block(language.as_ref(), lines)
        }
        mneme_desktop::preview::Block::Quote(lines) => quote_block(lines),
        mneme_desktop::preview::Block::Admonition { kind, spans } => iced::widget::container(
            iced::widget::column![
                iced::widget::text(admonition_label(*kind))
                    .size(mneme_desktop::design::TEXT_SM)
                    .font(bold_font())
                    .style(mneme_desktop::design::accent_text),
                rich_spans(spans),
            ]
            .spacing(2),
        )
        .padding(mneme_desktop::design::SPACE_SM)
        .width(iced::Length::Fill)
        .style(mneme_desktop::design::admonition)
        .into(),
        mneme_desktop::preview::Block::Rule => iced::widget::container(iced::widget::space())
            .height(iced::Length::Fixed(1.0))
            .width(iced::Length::Fill)
            .style(mneme_desktop::design::rule)
            .into(),
    }
}

fn code_block<'a>(language: Option<&'a String>, lines: &'a [String]) -> iced::Element<'a, Message> {
    let mut body = iced::widget::column![].spacing(2);
    if let Some(language) = language {
        body = body.push(
            iced::widget::text(language.clone())
                .size(mneme_desktop::design::TEXT_XS)
                .style(mneme_desktop::design::faint_text),
        );
    }
    body = body.push(
        iced::widget::text(lines.join("\n"))
            .size(mneme_desktop::design::TEXT_BODY)
            .font(iced::Font::MONOSPACE),
    );
    iced::widget::container(body)
        .padding(mneme_desktop::design::SPACE_SM)
        .width(iced::Length::Fill)
        .style(mneme_desktop::design::raised_surface)
        .into()
}

fn quote_block<'a>(lines: &'a [Vec<mneme_desktop::preview::Span>]) -> iced::Element<'a, Message> {
    let mut body = iced::widget::column![].spacing(4);
    for line in lines {
        body = body.push(rich_spans(line));
    }
    iced::widget::container(body)
        .padding([
            mneme_desktop::design::SPACE_XS,
            mneme_desktop::design::SPACE_MD,
        ])
        .width(iced::Length::Fill)
        .style(mneme_desktop::design::quote)
        .into()
}

fn admonition_label(kind: mneme_desktop::preview::AdmonitionKind) -> &'static str {
    kind.label()
}

fn rich_spans(spans: &[mneme_desktop::preview::Span]) -> iced::Element<'static, Message> {
    let mut converted: Vec<iced::widget::text::Span<'static, String>> =
        Vec::with_capacity(spans.len());
    for span in spans {
        converted.push(match span {
            mneme_desktop::preview::Span::Text(value) => {
                iced::widget::text::Span::new(value.clone())
            }
            mneme_desktop::preview::Span::Strong(value) => {
                iced::widget::text::Span::new(value.clone()).font(bold_font())
            }
            mneme_desktop::preview::Span::Emphasis(value) => {
                iced::widget::text::Span::new(value.clone()).font(italic_font())
            }
            mneme_desktop::preview::Span::Code(value) => {
                iced::widget::text::Span::new(value.clone()).font(iced::Font::MONOSPACE)
            }
            mneme_desktop::preview::Span::Link { label, target, .. } => {
                iced::widget::text::Span::new(label.clone())
                    .link(target.clone())
                    .underline(true)
            }
            mneme_desktop::preview::Span::LineBreak => iced::widget::text::Span::new("\n"),
        });
    }
    iced::widget::rich_text(converted)
        .width(iced::Length::Fill)
        .on_link_click(Message::OpenLink)
        .into()
}

#[allow(unknown_lints)] // Octet structural exception: cohesive state-machine code; split tracked separately
fn table_section(state: &State) -> iced::Element<'_, Message> {
    let mut section = iced::widget::column![table_controls(state)].spacing(6);
    let Some(page) = state.table.as_ref() else {
        section = section.push(iced::widget::text(if state.table_message.is_empty() {
            "No table page loaded."
        } else {
            &state.table_message
        }));
        return section.into();
    };
    section = section.push(iced::widget::text(page.coverage_label()));
    section = section.push(iced::widget::text(format!(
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
        section = section.push(iced::widget::text(&state.table_message));
    }
    section.into()
}

fn table_controls(state: &State) -> iced::Element<'_, Message> {
    iced::widget::column![
        iced::widget::text("Entity table")
            .size(mneme_desktop::design::TEXT_MD)
            .font(bold_font()),
        iced::widget::text(
            "Bounded typed table; authored cells map to explicit property commands."
        ),
        iced::widget::row![
            iced::widget::text("Table filter"),
            iced::widget::text_input("filter label or cell text", &state.table_filter)
                .id(FOCUS_TABLE_FILTER)
                .on_input(Message::TableFilter)
                .style(mneme_desktop::design::text_input_style)
                .width(320.0),
            iced::widget::button("Previous")
                .padding([4, 8])
                .style(mneme_desktop::design::secondary_button)
                .on_press(Message::TablePrev),
            iced::widget::button("Next")
                .padding([4, 8])
                .style(mneme_desktop::design::secondary_button)
                .on_press(Message::TableNext),
        ]
        .spacing(8),
    ]
    .spacing(6)
    .into()
}

fn table_rows(
    state: &State,
    page: &mneme_desktop::model::TablePage,
) -> iced::Element<'static, Message> {
    let mut header = iced::widget::row![iced::widget::text("Row").width(220.0)];
    for column in &page.columns {
        let marker = match &state.table_sort {
            Some(sort) if sort.column == column.id && sort.descending => " ↓",
            Some(sort) if sort.column == column.id => " ↑",
            _ => "",
        };
        header = header.push(
            iced::widget::button(
                iced::widget::text(format!("{}{marker}", column.label))
                    .size(mneme_desktop::design::TEXT_SM),
            )
            .padding([3, 6])
            .style(mneme_desktop::design::ghost_button)
            .on_press(Message::TableSort(column.id.clone())),
        );
    }
    let mut rows = iced::widget::column![header].spacing(6);
    for table_row in &page.rows {
        let mut line = iced::widget::row![
            iced::widget::text(format!("{} · {}", table_row.label, table_row.canonical))
                .width(220.0)
        ];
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
                iced::widget::button(
                    iced::widget::text(label).size(mneme_desktop::design::TEXT_SM),
                )
                .padding([3, 6])
                .style(mneme_desktop::design::selectable(
                    mneme_desktop::design::Selected::No,
                ))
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

fn table_selection<'a>(
    state: &'a State,
    page: &'a mneme_desktop::model::TablePage,
) -> Option<iced::Element<'a, Message>> {
    if let Some((row, column)) = &state.table_selection
        && let Some(cell) = page.cell(*row, column)
    {
        let mut selection =
            iced::widget::column![iced::widget::text(format!("Selected column {column}"))]
                .spacing(6);
        if let Some(explanation) = &cell.explanation {
            selection = selection.push(iced::widget::text(explanation));
        }
        if cell.mapping.is_some() {
            selection = selection.push(
                iced::widget::row![
                    iced::widget::text_input("typed string cell value", &state.table_value)
                        .on_input(Message::TableValue)
                        .style(mneme_desktop::design::text_input_style)
                        .width(320.0),
                    iced::widget::button("Commit cell")
                        .padding([4, 8])
                        .style(mneme_desktop::design::primary_button)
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
fn graph_section(state: &State) -> iced::Element<'_, Message> {
    let mut section = iced::widget::column![graph_intro()].spacing(6);
    let Some(graph) = state.graph.as_ref() else {
        section = section.push(iced::widget::text(if state.graph_message.is_empty() {
            "No graph page loaded."
        } else {
            &state.graph_message
        }));
        return section.into();
    };
    section = section.push(iced::widget::text(graph.coverage_label()));
    section = section.push(iced::widget::text(format!(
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
        section = section.push(iced::widget::text(&state.graph_message));
    }
    section.into()
}

fn graph_intro() -> iced::Element<'static, Message> {
    iced::widget::column![
        iced::widget::text("Bounded graph")
            .size(mneme_desktop::design::TEXT_MD)
            .font(bold_font()),
        iced::widget::text(
            "Entity-only canonical relation view; omitted nodes or edges are not negative facts."
        ),
    ]
    .spacing(6)
    .into()
}

fn graph_filter_control(state: &State) -> iced::Element<'_, Message> {
    iced::widget::column![
        iced::widget::text("Graph filter"),
        iced::widget::text_input("filter node or edge labels", &state.graph_filter)
            .id(FOCUS_GRAPH_FILTER)
            .on_input(Message::GraphFilter)
            .style(mneme_desktop::design::text_input_style)
            .width(320.0),
    ]
    .spacing(6)
    .into()
}

fn graph_nodes(
    graph: &mneme_desktop::model::GraphPage,
    filter: &str,
) -> iced::Element<'static, Message> {
    let mut nodes = iced::widget::column![iced::widget::text(
        "Nodes (select to inspect entity and evidence)"
    )]
    .spacing(6);
    for node in &graph.nodes {
        if !filter.is_empty()
            && !format!("{} {}", node.label, node.canonical)
                .to_lowercase()
                .contains(filter)
        {
            continue;
        }
        nodes = nodes.push(
            iced::widget::button(
                iced::widget::text(format!(
                    "{} · {} · depth {}",
                    node.label, node.canonical, node.depth
                ))
                .size(mneme_desktop::design::TEXT_SM),
            )
            .width(iced::Length::Fill)
            .padding([3, 6])
            .style(mneme_desktop::design::selectable(
                mneme_desktop::design::Selected::No,
            ))
            .on_press(Message::GraphNode(node.canonical)),
        );
    }
    nodes.into()
}

fn graph_edges(
    graph: &mneme_desktop::model::GraphPage,
    filter: &str,
) -> iced::Element<'static, Message> {
    let mut edges =
        iced::widget::column![iced::widget::text("Edges (select to inspect provenance)")]
            .spacing(6);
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
            iced::widget::button(
                iced::widget::text(format!(
                    "{from} --{}--> {to} · {}",
                    edge.provenance.relation_type, edge.canonical
                ))
                .size(mneme_desktop::design::TEXT_SM),
            )
            .width(iced::Length::Fill)
            .padding([3, 6])
            .style(mneme_desktop::design::selectable(
                mneme_desktop::design::Selected::No,
            ))
            .on_press(Message::GraphEdge(edge.canonical)),
        );
    }
    edges.into()
}

fn graph_selection_detail<'a>(
    state: &State,
    graph: &'a mneme_desktop::model::GraphPage,
) -> Option<iced::Element<'a, Message>> {
    match &state.graph_selection {
        Some(GraphSelection::Node(id)) => graph_node_detail(graph, *id),
        Some(GraphSelection::Edge(id)) => graph_edge_detail(graph, *id),
        None => None,
    }
}

fn graph_node_detail(
    graph: &mneme_desktop::model::GraphPage,
    id: mneme_core::RecordId,
) -> Option<iced::Element<'_, Message>> {
    let node = graph.nodes.iter().find(|node| node.canonical == id)?;
    let mut detail = iced::widget::column![iced::widget::text(format!(
        "Entity {} · {} · depth {}",
        node.label, node.canonical, node.depth
    ))]
    .spacing(6);
    for property in &node.properties {
        detail = detail.push(property_row(property));
    }
    detail = detail.push(iced::widget::text(format!(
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
    detail = detail.push(iced::widget::text("Claims (select to inspect)"));
    if node.assertions.is_empty() {
        detail = detail.push(iced::widget::text("none in this bounded view"));
    }
    for assertion in &node.assertions {
        detail = detail.push(
            iced::widget::button(
                iced::widget::text(format!("Inspect claim {assertion}"))
                    .size(mneme_desktop::design::TEXT_SM),
            )
            .style(mneme_desktop::design::secondary_button)
            .on_press(Message::InspectClaim(*assertion)),
        );
    }
    detail = detail.push(iced::widget::text("Evidence (select to inspect)"));
    if node.evidence.is_empty() {
        detail = detail.push(iced::widget::text("none in this bounded view"));
    }
    for evidence in &node.evidence {
        detail = detail.push(
            iced::widget::button(
                iced::widget::text(format!("Inspect evidence {evidence}"))
                    .size(mneme_desktop::design::TEXT_SM),
            )
            .style(mneme_desktop::design::secondary_button)
            .on_press(Message::InspectEvidence(*evidence)),
        );
    }
    Some(detail.into())
}

fn graph_edge_detail(
    graph: &mneme_desktop::model::GraphPage,
    id: mneme_core::RecordId,
) -> Option<iced::Element<'_, Message>> {
    let edge = graph.edges.iter().find(|edge| edge.canonical == id)?;
    Some(
        iced::widget::column![
            iced::widget::text(format!(
                "Relation {} · {} · revision {}",
                edge.canonical, edge.provenance.relation_type, edge.provenance.revision
            )),
            iced::widget::text(format!(
                "Recorded {} order {} · scope {}",
                edge.provenance.recorded.at(),
                edge.provenance.recorded.revision_order(),
                edge.provenance.scope
            )),
            iced::widget::text(format!(
                "Properties: {}",
                mneme_core::text::render(&edge.provenance.properties)
            )),
            iced::widget::text(&edge.provenance.explanation),
        ]
        .spacing(6)
        .into(),
    )
}

#[allow(unknown_lints)] // Octet structural exception: cohesive state-machine code; split tracked separately
fn inspector_section(state: &State) -> iced::Element<'_, Message> {
    let mut section = iced::widget::column![inspector_heading()].spacing(6);
    let Some(inspector) = state.claim_inspector.as_ref() else {
        if !state.claim_message.is_empty() {
            section = section.push(iced::widget::text(&state.claim_message));
        }
        if !state.proposal_message.is_empty() {
            section = section.push(iced::widget::text(&state.proposal_message));
        }
        return section.into();
    };
    section = section.push(
        iced::widget::row![
            iced::widget::button("Return to result (Alt+Left)")
                .style(mneme_desktop::design::secondary_button)
                .on_press(Message::ReturnToResult),
            iced::widget::text("Focus returns to the graph filter that opened this inspector."),
        ]
        .spacing(8),
    );
    match inspector {
        mneme_desktop::model::ClaimInspector::Unavailable { target, reason, .. } => {
            section = section.push(iced::widget::text(format!(
                "Unavailable target {target}: {reason}"
            )));
        }
        mneme_desktop::model::ClaimInspector::Available { .. } => {
            section = section.push(inspector_available_content(state, inspector));
        }
    }
    if !state.claim_message.is_empty() {
        section = section.push(iced::widget::text(&state.claim_message));
    }
    if !state.proposal_message.is_empty() {
        section = section.push(iced::widget::text(&state.proposal_message));
    }
    section.into()
}

fn inspector_heading() -> iced::Element<'static, Message> {
    iced::widget::column![
        iced::widget::text("Claim and evidence inspector").size(mneme_desktop::design::TEXT_MD).font(bold_font()),
        iced::widget::text(
            "Valid time and recorded time are distinct. Exact bytes appear only when retained; unavailable sources are stated explicitly."
        ),
    ]
    .spacing(6)
    .into()
}

fn inspector_available_content<'a>(
    state: &'a State,
    inspector: &'a mneme_desktop::model::ClaimInspector,
) -> iced::Element<'a, Message> {
    let mneme_desktop::model::ClaimInspector::Available { explanation, .. } = inspector else {
        return iced::widget::column![].into();
    };
    let mut content = iced::widget::column![inspector_claim_summary(inspector)].spacing(6);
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

fn inspector_claim_summary(
    inspector: &mneme_desktop::model::ClaimInspector,
) -> iced::Element<'_, Message> {
    let mneme_desktop::model::ClaimInspector::Available { explanation, .. } = inspector else {
        return iced::widget::column![].into();
    };
    let assertion = &explanation.assertion;
    let stance = match assertion.stance {
        mneme_memory::Stance::Affirm => "affirm",
        mneme_memory::Stance::Deny => "deny",
        mneme_memory::Stance::Hypothesis => "hypothesis",
    };
    let mut summary = iced::widget::column![
        iced::widget::text(format!(
            "Claim {} · revision {} · lifecycle {} · stance {} · origin {}",
            assertion.record.record_id,
            assertion.record.revision_id,
            assertion.lifecycle.symbol(),
            stance,
            assertion.origin.symbol()
        )),
        iced::widget::text(format!(
            "Subject {} · predicate {} · value {}",
            assertion.subject,
            assertion.predicate,
            mneme_core::text::render(&assertion.value)
        )),
        iced::widget::text(format!(
            "Valid time: {} · Recorded time: {} order {} · asserted by {}",
            valid_time_label(&assertion.valid_time),
            assertion.record.recorded.at(),
            assertion.record.recorded.revision_order(),
            assertion.asserted_by
        )),
    ]
    .spacing(6);
    if let Some(superseded_by) = assertion.superseded_by {
        summary = summary.push(iced::widget::text(format!("Superseded by {superseded_by}")));
    }
    summary = summary.push(iced::widget::text("Decisions"));
    if explanation.decisions.is_empty() {
        summary = summary.push(iced::widget::text("none recorded"));
    }
    for decision in &explanation.decisions {
        summary = summary.push(iced::widget::text(format!(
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
    inspector: &mneme_desktop::model::ClaimInspector,
) -> Option<iced::Element<'a, Message>> {
    let mneme_desktop::model::ClaimInspector::Available {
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
        iced::widget::column![
            iced::widget::text(format!(
                "Proposal base revision {} · affected entity {}",
                metadata.revision, assertion.subject
            )),
            iced::widget::text(inspector_proposal_validation(inspector)),
            iced::widget::text_input("decision rationale", &state.proposal_rationale)
                .on_input(Message::ProposalRationale)
                .style(mneme_desktop::design::text_input_style)
                .width(iced::Length::Fill),
            iced::widget::row![
                iced::widget::button("Accept proposal")
                    .style(mneme_desktop::design::primary_button)
                    .on_press(Message::AcceptProposal),
                iced::widget::button("Reject proposal")
                    .style(mneme_desktop::design::secondary_button)
                    .on_press(Message::RejectProposal),
            ]
            .spacing(8),
        ]
        .spacing(6)
        .into(),
    )
}

fn inspector_proposal_validation(inspector: &mneme_desktop::model::ClaimInspector) -> String {
    let mneme_desktop::model::ClaimInspector::Available {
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

fn inspector_evidence_section(
    inspector: &mneme_desktop::model::ClaimInspector,
) -> iced::Element<'_, Message> {
    let mneme_desktop::model::ClaimInspector::Available { evidence, .. } = inspector else {
        return iced::widget::column![].into();
    };
    let mut section =
        iced::widget::column![iced::widget::text("Evidence and exact sources")].spacing(6);
    if evidence.is_empty() {
        section = section.push(iced::widget::text("no evidence records in the explanation"));
    }
    for item in evidence {
        let detail = &item.explanation;
        section = section.push(iced::widget::text(format!(
            "Evidence {} · {} · origin {} · source {} revision {} · availability {}",
            item.evidence,
            item.relation,
            item.origin,
            detail.source,
            detail.source_revision,
            detail.availability.name()
        )));
        section = section.push(match (detail.span_start, detail.span_end) {
            (Some(start), Some(end)) => {
                iced::widget::text(format!("Exact span: bytes {start}..={end}"))
            }
            _ => iced::widget::text("Exact span: not recorded"),
        });
        if let Some(excerpt) = &detail.excerpt {
            let text_value = String::from_utf8(excerpt.bytes.clone()).unwrap_or_else(|_| {
                format!(
                    "[{} exact bytes; the excerpt is not valid UTF-8]",
                    excerpt.bytes.len()
                )
            });
            section = section.push(iced::widget::text(format!(
                "Exact excerpt{}:\n{text_value}",
                if excerpt.truncated {
                    " (truncated)"
                } else {
                    ""
                }
            )));
        } else {
            section = section.push(iced::widget::text(
                "No exact excerpt is available for this evidence state.",
            ));
        }
        section = section.push(iced::widget::text(format!(
            "withdrawn {} · eligible {} · ancestry roots {}",
            detail.withdrawn,
            detail.eligible,
            detail.ancestry_roots.len()
        )));
    }
    section.into()
}

fn inspector_ancestry_section(
    inspector: &mneme_desktop::model::ClaimInspector,
) -> iced::Element<'_, Message> {
    let mneme_desktop::model::ClaimInspector::Available {
        explanation,
        ancestry_roots,
        ..
    } = inspector
    else {
        return iced::widget::column![].into();
    };
    let mut section =
        iced::widget::column![iced::widget::text("Deduplicated ancestry roots")].spacing(6);
    if ancestry_roots.is_empty() {
        section = section.push(iced::widget::text("none recorded"));
    }
    for (source, revision) in ancestry_roots {
        section = section.push(iced::widget::text(format!("{source}@{revision}")));
    }
    section = section.push(iced::widget::text(format!(
        "Corroboration: {} independent supports · shared ancestry {}",
        explanation.corroboration.independent_supports, explanation.corroboration.shared_ancestry
    )));
    for (source, revision) in &explanation.corroboration.roots {
        section = section.push(iced::widget::text(format!("root {source}@{revision}")));
    }
    section.into()
}

fn inspector_derivation_section(
    inspector: &mneme_desktop::model::ClaimInspector,
) -> iced::Element<'_, Message> {
    let mneme_desktop::model::ClaimInspector::Available { explanation, .. } = inspector else {
        return iced::widget::column![].into();
    };
    let mut section = iced::widget::column![iced::widget::text("Derivation support")].spacing(6);
    if explanation.derivations.is_empty() {
        section = section.push(iced::widget::text("none recorded"));
    }
    for derivation in &explanation.derivations {
        section = section.push(iced::widget::text(format!(
            "rule {} version {} · eligible {} · {}",
            derivation.rule_id,
            derivation.rule_version,
            derivation.eligible,
            derivation.reasons.join("; ")
        )));
    }
    if explanation.truncated {
        section = section.push(iced::widget::text(
            "Explanation is truncated at the configured node/excerpt limit.",
        ));
    }
    section.into()
}

fn valid_time_label(valid: &mneme_core::ValidTime) -> String {
    match valid {
        mneme_core::ValidTime::Unknown => "unknown".to_owned(),
        mneme_core::ValidTime::Bounded {
            start: None,
            end: None,
        } => "always".to_owned(),
        mneme_core::ValidTime::Bounded { start, end } => format!(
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
fn checkpoint_section(state: &State) -> iced::Element<'_, Message> {
    let mut section =
        iced::widget::column![checkpoint_heading(), checkpoint_list(state)].spacing(6);
    if let Some(detail) = checkpoint_detail(state) {
        section = section.push(detail);
    }
    section.into()
}

fn checkpoint_heading() -> iced::Element<'static, Message> {
    iced::widget::column![
        iced::widget::text("Checkpoint / resume context")
            .size(mneme_desktop::design::TEXT_MD)
            .font(bold_font()),
        iced::widget::text("Opening a checkpoint is read-only; resume never executes an action."),
    ]
    .spacing(6)
    .into()
}

fn checkpoint_list(state: &State) -> iced::Element<'_, Message> {
    let mut list = iced::widget::column![].spacing(6);
    if state.checkpoints.is_empty() {
        list = list.push(iced::widget::text(
            "No checkpoints in the current authorized scope.",
        ));
    }
    for summary in &state.checkpoints {
        list = list.push(
            iced::widget::button(
                iced::widget::text(format!(
                    "{} · {} · {}",
                    summary.goal, summary.state, summary.checkpoint
                ))
                .size(mneme_desktop::design::TEXT_SM),
            )
            .width(iced::Length::Fill)
            .padding([3, 6])
            .style(mneme_desktop::design::selectable(
                mneme_desktop::design::Selected::No,
            ))
            .on_press(Message::InspectCheckpoint(summary.checkpoint)),
        );
    }
    list.into()
}

fn checkpoint_detail(state: &State) -> Option<iced::Element<'_, Message>> {
    let Some(checkpoint) = state.checkpoint.as_ref() else {
        return if state.checkpoint_message.is_empty() {
            None
        } else {
            Some(iced::widget::text(&state.checkpoint_message).into())
        };
    };
    let mut detail = iced::widget::column![
        checkpoint_snapshot(checkpoint),
        checkpoint_episodes(checkpoint),
        checkpoint_outcomes(checkpoint),
    ]
    .spacing(6);
    if !state.checkpoint_message.is_empty() {
        detail = detail.push(iced::widget::text(&state.checkpoint_message));
    }
    Some(detail.into())
}

fn checkpoint_snapshot(
    checkpoint: &mneme_desktop::model::CheckpointInspection,
) -> iced::Element<'_, Message> {
    let mut snapshot = iced::widget::column![iced::widget::text(format!(
        "Task {} · state {} · checkpoint revision {} · current revision {}",
        checkpoint.goal,
        checkpoint.state,
        checkpoint.checkpoint_revision,
        checkpoint.current_revision
    ))]
    .spacing(6);
    if checkpoint.revision_changed {
        snapshot = snapshot.push(iced::widget::text(
            "Revision changed since this checkpoint; preconditions require review.",
        ));
    }
    if let Some(note) = &checkpoint.note {
        snapshot = snapshot.push(iced::widget::text(format!("Note: {note}")));
    }
    if checkpoint.has_unresolved_attempts() {
        snapshot = snapshot.push(iced::widget::text(format!(
            "Uncertain attempts (no verified outcome): {}",
            checkpoint
                .unresolved_attempts
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join(", ")
        )));
        snapshot = snapshot.push(iced::widget::text(
            "Resume displays this uncertainty only; the uncertain action is not rerun.",
        ));
    }
    snapshot.into()
}

fn checkpoint_episodes(
    checkpoint: &mneme_desktop::model::CheckpointInspection,
) -> iced::Element<'_, Message> {
    let mut episodes_view = iced::widget::column![].spacing(6);
    for (label, episodes) in [
        ("Planned / intent", &checkpoint.planned),
        ("Attempted", &checkpoint.attempts),
        ("Observed", &checkpoint.observations),
        ("Outcomes", &checkpoint.outcomes),
        ("Other episodes", &checkpoint.other),
    ] {
        episodes_view = episodes_view.push(iced::widget::text(label));
        if episodes.is_empty() {
            episodes_view = episodes_view.push(iced::widget::text("none in this checkpoint"));
        }
        for episode in episodes {
            episodes_view = episodes_view.push(iced::widget::text(format!(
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
                episodes_view = episodes_view.push(iced::widget::text(format!("source {source}")));
            }
            if !episode.related.is_empty() {
                episodes_view = episodes_view.push(iced::widget::text(format!(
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

fn checkpoint_outcomes(
    checkpoint: &mneme_desktop::model::CheckpointInspection,
) -> iced::Element<'_, Message> {
    iced::widget::text(format!(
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
fn recall_section(state: &State) -> iced::Element<'_, Message> {
    let mut section = iced::widget::column![recall_controls(state)].spacing(6);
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
        section = section.push(iced::widget::text(&state.recall_message));
    }
    section.into()
}

fn recall_controls(state: &State) -> iced::Element<'_, Message> {
    iced::widget::column![
        iced::widget::text("Recall execution").size(mneme_desktop::design::TEXT_MD).font(bold_font()),
        iced::widget::text("Execution status is separate from ranked result coverage; a top-k result never establishes absence."),
        iced::widget::row![
            iced::widget::text("Recall query"),
            iced::widget::text_input("recall query", &state.recall_query)
                .id(FOCUS_RECALL_QUERY)
                .on_input(Message::RecallQuery)
                .on_submit(Message::RunRecall)
                .style(mneme_desktop::design::text_input_style)
                .width(iced::Length::Fill),
            iced::widget::button("Run recall")
                .style(mneme_desktop::design::primary_button)
                .on_press(Message::RunRecall),
            iced::widget::button("Cancel")
                .style(mneme_desktop::design::secondary_button)
                .on_press(Message::CancelRecall),
        ]
        .spacing(8),
    ]
    .spacing(6)
    .into()
}

fn recall_active_execution(state: &State) -> Option<iced::Element<'_, Message>> {
    state.recall.active_query().map(|(query_id, query)| {
        iced::widget::text(format!(
            "Execution: running · query {query_id} · {query} · cancellation available"
        ))
        .into()
    })
}

fn recall_current_execution(state: &State) -> Option<iced::Element<'_, Message>> {
    let outcome = state.recall.current()?;
    let mut current = iced::widget::column![iced::widget::text(format!(
        "Execution status: {} · query {} · {}",
        outcome.status.name(),
        outcome.query_id,
        outcome.query
    ))]
    .spacing(6);
    if let Some(error) = &outcome.error {
        current = current.push(iced::widget::text(format!("Failure: {error}")));
    }
    if let Some(response) = &outcome.response {
        current = current.push(recall_response(response));
    }
    Some(current.into())
}

fn recall_response(response: &mneme_recall::Response) -> iced::Element<'_, Message> {
    let mut details = iced::widget::column![iced::widget::text(format!(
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
        details = details.push(iced::widget::text(format!("Modes: {modes}")));
    }
    for candidate in response.candidates.iter().take(5) {
        let text_value = candidate.text.chars().take(240).collect::<String>();
        details = details.push(iced::widget::text(format!(
            "{} · score {:.3} · independent {} · truncated {} · {}",
            candidate.content_kind.name(),
            candidate.score,
            candidate.independent_support,
            candidate.text_truncated,
            text_value
        )));
    }
    if response.exhaustive {
        details = details.push(iced::widget::text(
            "The query reports exhaustive results; this is still a ranked recall response.",
        ));
    } else {
        details = details.push(iced::widget::text(
            "Coverage is ranked top-k, not all matching facts.",
        ));
    }
    details.into()
}

fn recall_superseded_responses(state: &State) -> Option<iced::Element<'_, Message>> {
    if state.recall.superseded().is_empty() {
        return None;
    }
    let mut section = iced::widget::column![iced::widget::text(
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
        section = section.push(iced::widget::text(format!(
            "query {} · {} · status {} · {coverage}",
            outcome.query_id,
            outcome.query,
            outcome.status.name()
        )));
    }
    Some(section.into())
}

fn property_row(
    property: &mneme_desktop::model::PropertyControl,
) -> iced::Element<'static, Message> {
    let status = if property.editable {
        "editable"
    } else {
        "read-only"
    };
    iced::widget::text(format!(
        "{}: {} · {}{}",
        property.name,
        mneme_desktop::model::property_text(&property.value),
        status,
        property
            .reason
            .as_ref()
            .map(|reason| format!(" · {reason}"))
            .unwrap_or_default()
    ))
    .into()
}

fn parse_document(text: &str) -> Result<mneme_core::RecordId, String> {
    mneme_core::RecordId::from_hex(text).map_err(|message| message.to_owned())
}

fn parse_scope(text: &str) -> Result<mneme_core::ScopeId, String> {
    let (class, local) = text
        .split_once(':')
        .ok_or_else(|| "scope must be class:local".to_owned())?;
    let class =
        mneme_core::ScopeClass::parse(class).ok_or_else(|| "unknown scope class".to_owned())?;
    mneme_core::ScopeId::new(class, local).map_err(|message| message.to_owned())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::expect_used)]

    use super::*;

    #[test]
    fn table_panel_renders_bounded_rows_and_computed_cells() {
        let scope = parse_scope("project:cedar").expect("scope");
        let row_id = mneme_core::RecordId::from_bytes([7; 16]);
        let page = mneme_desktop::model::TablePage {
            metadata: mneme_desktop::model::ViewMetadata {
                revision: mneme_core::WorkspaceRevisionId::from_bytes([1; 16]),
                generation: 2,
                scope,
                schema_version: 1,
                rule_version: "none".to_owned(),
                index_version: "direct-workspace".to_owned(),
            },
            columns: vec![
                mneme_desktop::model::TableColumn {
                    id: "property:owner".to_owned(),
                    label: "owner".to_owned(),
                    kind: mneme_desktop::model::TableColumnKind::AuthoredProperty,
                },
                mneme_desktop::model::TableColumn {
                    id: "computed:bound-documents".to_owned(),
                    label: "Bound documents".to_owned(),
                    kind: mneme_desktop::model::TableColumnKind::BoundDocuments,
                },
            ],
            rows: vec![mneme_desktop::model::TableRow {
                projection: mneme_desktop::model::ProjectionId("component.7".to_owned()),
                canonical: row_id,
                label: "Cedar".to_owned(),
                cells: vec![
                    mneme_desktop::model::TableCell {
                        column: "property:owner".to_owned(),
                        display: "alice".to_owned(),
                        typed: Some(mneme_core::Value::string("alice")),
                        mapping: Some(mneme_desktop::model::TableCellMapping {
                            entity: row_id,
                            property: "owner".to_owned(),
                        }),
                        explanation: None,
                    },
                    mneme_desktop::model::TableCell {
                        column: "computed:bound-documents".to_owned(),
                        display: "1".to_owned(),
                        typed: Some(mneme_core::Value::integer(1)),
                        mapping: None,
                        explanation: Some("computed from document bindings".to_owned()),
                    },
                ],
            }],
            total_matching: 1,
            offset: 0,
            limit: 10,
            ordering: mneme_desktop::model::OrderingCoverage::LoadedPage,
        };
        let state = State {
            table: Some(page),
            table_filter: "alice".to_owned(),
            table_sort: Some(mneme_desktop::model::TableSort {
                column: "property:owner".to_owned(),
                descending: false,
            }),
            table_selection: Some((row_id, "property:owner".to_owned())),
            table_value: "alice".to_owned(),
            table_message: "authored cell selected".to_owned(),
            message: "ready".to_owned(),
            ..State::default()
        };
        let mut surface =
            iced_widgets::headless::HeadlessSurface::new(900, 500, iced::Color::WHITE)
                .expect("headless surface");
        let capture = surface.render::<()>(table_section(&state).map(|_| ()), &iced::Theme::Light);
        assert_eq!(capture.width(), 900);
        assert_eq!(capture.height(), 500);
        assert!(capture.rgba().iter().any(|byte| *byte != 255));
        assert!(!capture.blake3().is_empty());
    }

    #[test]
    fn graph_panel_renders_nodes_edges_and_coverage() {
        let scope = parse_scope("project:cedar").expect("scope");
        let root = mneme_core::RecordId::from_bytes([7; 16]);
        let beta = mneme_core::RecordId::from_bytes([8; 16]);
        let relation = mneme_core::RecordId::from_bytes([9; 16]);
        let metadata = mneme_desktop::model::ViewMetadata {
            revision: mneme_core::WorkspaceRevisionId::from_bytes([1; 16]),
            generation: 2,
            scope: scope.clone(),
            schema_version: 1,
            rule_version: "none".to_owned(),
            index_version: "direct-workspace".to_owned(),
        };
        let graph = mneme_desktop::model::GraphPage {
            metadata,
            nodes: vec![
                mneme_desktop::model::GraphNode {
                    projection: mneme_desktop::model::ProjectionId("component.7".to_owned()),
                    canonical: root,
                    label: "Cedar".to_owned(),
                    depth: 0,
                    properties: Vec::new(),
                    documents: vec![mneme_core::RecordId::from_bytes([0x30; 16])],
                    assertions: Vec::new(),
                    evidence: Vec::new(),
                },
                mneme_desktop::model::GraphNode {
                    projection: mneme_desktop::model::ProjectionId("component.8".to_owned()),
                    canonical: beta,
                    label: "Beta".to_owned(),
                    depth: 1,
                    properties: Vec::new(),
                    documents: Vec::new(),
                    assertions: Vec::new(),
                    evidence: Vec::new(),
                },
            ],
            edges: vec![mneme_desktop::model::GraphEdge {
                projection: mneme_desktop::model::ProjectionId("edge.9".to_owned()),
                canonical: relation,
                from: root,
                to: beta,
                provenance: mneme_desktop::model::GraphEdgeProvenance {
                    relation,
                    revision: mneme_core::RevisionId::from_bytes([9; 16]),
                    recorded: mneme_core::RecordedTime::new(
                        mneme_core::Timestamp::from_nanos(9),
                        9,
                    ),
                    scope,
                    relation_type: "depends-on".to_owned(),
                    properties: mneme_core::Value::symbol_dictionary([(
                        mneme_core::Symbol::from("weight"),
                        mneme_core::Value::integer(1),
                    )]),
                    explanation: "canonical relation provenance".to_owned(),
                },
            }],
            max_nodes: 2,
            max_edges: 4,
            max_depth: 2,
            coverage: mneme_desktop::model::GraphCoverage {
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
        let mut surface =
            iced_widgets::headless::HeadlessSurface::new(900, 600, iced::Color::WHITE)
                .expect("headless surface");
        let capture = surface.render::<()>(graph_section(&state).map(|_| ()), &iced::Theme::Light);
        assert_eq!(capture.width(), 900);
        assert_eq!(capture.height(), 600);
        assert!(capture.rgba().iter().any(|byte| *byte != 255));
        assert!(!capture.blake3().is_empty());
    }

    #[test]
    fn inspector_panel_renders_times_status_and_corroboration() {
        let scope = parse_scope("project:cedar").expect("scope");
        let metadata = mneme_desktop::model::ViewMetadata {
            revision: mneme_core::WorkspaceRevisionId::from_bytes([1; 16]),
            generation: 2,
            scope: scope.clone(),
            schema_version: 1,
            rule_version: "none".to_owned(),
            index_version: "direct-workspace".to_owned(),
        };
        let assertion =
            mneme_memory::AssertionView::parse(mneme_core::fixtures::proposed_assertion())
                .expect("assertion");
        let explanation = mneme_memory::Explanation {
            assertion,
            workspace_revision: metadata.revision,
            decisions: Vec::new(),
            evidence: Vec::new(),
            derivations: Vec::new(),
            corroboration: mneme_memory::Corroboration {
                roots: std::collections::BTreeSet::new(),
                independent_supports: 0,
                shared_ancestry: false,
            },
            truncated: false,
        };
        let state = State {
            claim_inspector: Some(mneme_desktop::model::ClaimInspector::Available {
                metadata,
                explanation: Box::new(explanation),
                evidence: Vec::new(),
                ancestry_roots: Vec::new(),
            }),
            message: "ready".to_owned(),
            ..State::default()
        };
        let mut surface =
            iced_widgets::headless::HeadlessSurface::new(900, 500, iced::Color::WHITE)
                .expect("headless surface");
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
        let checkpoint = mneme_core::RecordId::from_bytes([0x70; 16]);
        let attempt = mneme_core::RecordId::from_bytes([0x71; 16]);
        let metadata = mneme_desktop::model::ViewMetadata {
            revision: mneme_core::WorkspaceRevisionId::from_bytes([1; 16]),
            generation: 2,
            scope: scope.clone(),
            schema_version: 1,
            rule_version: "none".to_owned(),
            index_version: "direct-workspace".to_owned(),
        };
        let inspection = mneme_desktop::model::CheckpointInspection {
            metadata,
            checkpoint,
            goal: "resume external task".to_owned(),
            state: "paused".to_owned(),
            note: Some("read-only".to_owned()),
            checkpoint_revision: mneme_core::WorkspaceRevisionId::from_bytes([1; 16]),
            current_revision: mneme_core::WorkspaceRevisionId::from_bytes([2; 16]),
            revision_changed: true,
            planned: Vec::new(),
            attempts: vec![mneme_desktop::model::CheckpointEpisode {
                record: attempt,
                episode_type: "attempt".to_owned(),
                actor: "ui-test".to_owned(),
                occurred: mneme_core::ValidTime::since(mneme_core::Timestamp::from_nanos(20)),
                recorded: mneme_core::RecordedTime::new(mneme_core::Timestamp::from_nanos(21), 21),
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
            checkpoints: vec![mneme_desktop::model::CheckpointSummary {
                checkpoint,
                goal: "resume external task".to_owned(),
                state: "paused".to_owned(),
            }],
            checkpoint: Some(inspection),
            message: "ready".to_owned(),
            ..State::default()
        };
        let mut surface =
            iced_widgets::headless::HeadlessSurface::new(900, 600, iced::Color::WHITE)
                .expect("headless surface");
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
        let response = mneme_recall::Response {
            context: mneme_recall::Context {
                schema_version: 1,
                scope,
                requested_revision: revision,
                served_revision: revision,
                eligibility_generation: 1,
                temporal: mneme_recall::TemporalMode::Current,
                index_versions: std::collections::BTreeMap::new(),
                fusion_policy: "synthetic".to_owned(),
            },
            status: mneme_recall::Execution::Timeout,
            modes: Vec::new(),
            candidates: Vec::new(),
            exhaustive: false,
            absence_established: false,
            truncated: true,
            omissions: Vec::new(),
            reason: Some("synthetic timeout".to_owned()),
            boundary: mneme_recall::DataBoundary::default(),
        };
        let mut session = mneme_desktop::model::RecallSession::new();
        let (query_id, _) = session.begin("timeout query");
        assert!(session.finish(query_id, "timeout query", Ok(response)));
        let state = State {
            recall: session,
            recall_query: "timeout query".to_owned(),
            message: "ready".to_owned(),
            ..State::default()
        };
        let mut surface =
            iced_widgets::headless::HeadlessSurface::new(900, 500, iced::Color::WHITE)
                .expect("headless surface");
        let capture = surface.render::<()>(recall_section(&state).map(|_| ()), &iced::Theme::Light);
        assert_eq!(capture.width(), 900);
        assert_eq!(capture.height(), 500);
        assert!(capture.rgba().iter().any(|byte| *byte != 255));
        assert!(!capture.blake3().is_empty());
    }

    fn key_event(
        key: iced::keyboard::Key,
        modifiers: iced::keyboard::Modifiers,
    ) -> iced::keyboard::Event {
        iced::keyboard::Event::KeyPressed {
            key: key.clone(),
            modified_key: key,
            physical_key: iced::keyboard::key::Physical::Code(iced::keyboard::key::Code::KeyS),
            location: iced::keyboard::Location::Standard,
            modifiers,
            text: None,
            repeat: false,
        }
    }

    #[test]
    fn keyboard_shortcuts_cover_focus_save_recall_and_return() {
        assert!(matches!(
            shortcut_for(&key_event(
                iced::keyboard::Key::Character("s".into()),
                iced::keyboard::Modifiers::CTRL
            )),
            Some(Message::Save)
        ));
        assert!(matches!(
            shortcut_for(&key_event(
                iced::keyboard::Key::Character("2".into()),
                iced::keyboard::Modifiers::CTRL
            )),
            Some(Message::Focus(FocusTarget::PropertyName))
        ));
        assert!(matches!(
            shortcut_for(&key_event(
                iced::keyboard::Key::Named(iced::keyboard::key::Named::Enter),
                iced::keyboard::Modifiers::CTRL
            )),
            Some(Message::RunRecall)
        ));
        assert!(matches!(
            shortcut_for(&key_event(
                iced::keyboard::Key::Named(iced::keyboard::key::Named::ArrowLeft),
                iced::keyboard::Modifiers::ALT
            )),
            Some(Message::ReturnToResult)
        ));
        assert!(matches!(
            shortcut_for(&key_event(
                iced::keyboard::Key::Character("j".into()),
                iced::keyboard::Modifiers::ALT
            )),
            Some(Message::GraphNextNode)
        ));
        assert!(matches!(
            shortcut_for(&key_event(
                iced::keyboard::Key::Named(iced::keyboard::key::Named::Enter),
                iced::keyboard::Modifiers::ALT
            )),
            Some(Message::InspectSelectedResult)
        ));
        assert!(matches!(
            shortcut_for(&key_event(
                iced::keyboard::Key::Character("a".into()),
                iced::keyboard::Modifiers::ALT
            )),
            Some(Message::AcceptProposal)
        ));
        assert!(
            shortcut_for(&key_event(
                iced::keyboard::Key::Character("x".into()),
                iced::keyboard::Modifiers::NONE
            ))
            .is_none()
        );
    }

    #[test]
    fn return_to_result_clears_evidence_and_sets_focus_target() {
        let scope = parse_scope("project:cedar").expect("scope");
        let metadata = mneme_desktop::model::ViewMetadata {
            revision: mneme_core::WorkspaceRevisionId::from_bytes([1; 16]),
            generation: 1,
            scope,
            schema_version: 1,
            rule_version: "none".to_owned(),
            index_version: "direct-workspace".to_owned(),
        };
        let mut state = State {
            focus_return: Some(FocusTarget::GraphFilter),
            claim_inspector: Some(mneme_desktop::model::ClaimInspector::Unavailable {
                metadata,
                target: mneme_core::RecordId::from_bytes([0x71; 16]),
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
        let vault = mneme_desktop::notes::Vault::open(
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

        state.editor = iced::widget::text_editor::Content::with_text("= Alpha\n\nlocal words\n");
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
        state.editor = iced::widget::text_editor::Content::with_text("= Beta\n\nSee [[Alpha]].\n");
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
        state.editor =
            iced::widget::text_editor::Content::with_text("= Beta\n\nDraft [[Alpha]].\n");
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
        let mut surface =
            iced_widgets::headless::HeadlessSurface::new(1200, 800, iced::Color::WHITE)
                .expect("headless surface");
        let capture = surface.render::<()>(
            view(&state).map(|_| ()),
            &mneme_desktop::design::theme(if state.dark {
                mneme_desktop::design::ThemeMode::Dark
            } else {
                mneme_desktop::design::ThemeMode::Light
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
        let mut dark = iced_widgets::headless::HeadlessSurface::new(1200, 800, iced::Color::WHITE)
            .expect("headless surface");
        let dark_capture = dark.render::<()>(
            view(&state).map(|_| ()),
            &mneme_desktop::design::theme(mneme_desktop::design::ThemeMode::Dark),
        );
        let mut light = iced_widgets::headless::HeadlessSurface::new(1200, 800, iced::Color::WHITE)
            .expect("headless surface");
        let light_capture = light.render::<()>(
            view(&state).map(|_| ()),
            &mneme_desktop::design::theme(mneme_desktop::design::ThemeMode::Light),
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
        state.editor =
            iced::widget::text_editor::Content::with_text("= Alpha\n\nunsaved theme draft\n");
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
