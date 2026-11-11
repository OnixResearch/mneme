//! Mneme native workspace shell.
//!
//! The application owns drafts and presentation. Canonical source and entity
//! state remain in the Mneme workspace coordinator.

use std::path::PathBuf;
use std::time::Duration;

use iced::widget::{button, column, operation, row, scrollable, text, text_editor, text_input};
use iced::{Element, Task};
use mneme_core::{RecordId, ScopeClass, ScopeId, ValidTime, Value, text as value_text};
use mneme_desktop::model::{
    CheckpointInspection, CheckpointSummary, ClaimInspector, GRAPH_DEFAULT_DEPTH,
    GRAPH_DEFAULT_EDGES, GRAPH_DEFAULT_NODES, GraphPage, GraphQuery, PropertyControl, RecallRunner,
    RecallSession, Selection, TABLE_DEFAULT_LIMIT, TableFilter, TablePage, TableQuery, TableSort,
    UiError, UiIntent, WorkspaceController, preview_label, property_text, selection_label,
};
use mneme_recall::RecallResponse;

const FOCUS_EDITOR: &str = "mneme.focus.editor";
const FOCUS_PROPERTY_NAME: &str = "mneme.focus.property-name";
const FOCUS_PROPERTY_VALUE: &str = "mneme.focus.property-value";
const FOCUS_TABLE_FILTER: &str = "mneme.focus.table-filter";
const FOCUS_GRAPH_FILTER: &str = "mneme.focus.graph-filter";
const FOCUS_RECALL_QUERY: &str = "mneme.focus.recall-query";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FocusTarget {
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
            FocusTarget::Editor => "source editor",
            FocusTarget::PropertyName => "property name",
            FocusTarget::PropertyValue => "property value",
            FocusTarget::TableFilter => "table filter",
            FocusTarget::GraphFilter => "graph filter",
            FocusTarget::RecallQuery => "recall query",
        }
    }
}

fn main() -> iced::Result {
    let config = Config::from_args();
    iced::application(move || State::new(config.clone()), update, view)
        .title("Mneme")
        .window_size((1100.0, 760.0))
        .subscription(subscription)
        .run()
}

fn subscription(_state: &State) -> iced::Subscription<Message> {
    iced::Subscription::batch([
        iced::time::every(Duration::from_secs(2)).map(|_| Message::Revalidate),
        iced::keyboard::listen().map(Message::Keyboard),
    ])
}

#[derive(Clone, Debug)]
struct Config {
    workspace: Option<PathBuf>,
    scope: String,
    document: Option<String>,
}

impl Config {
    fn from_args() -> Self {
        let mut config = Config {
            workspace: None,
            scope: "project:cedar".to_owned(),
            document: None,
        };
        let mut arguments = std::env::args().skip(1);
        while let Some(argument) = arguments.next() {
            match argument.as_str() {
                "--workspace" => config.workspace = arguments.next().map(PathBuf::from),
                "--scope" => {
                    if let Some(scope) = arguments.next() {
                        config.scope = scope;
                    }
                }
                "--document" => config.document = arguments.next(),
                _ => {}
            }
        }
        config
    }
}

struct State {
    controller: Option<WorkspaceController>,
    editor: text_editor::Content,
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
    themes: usize,
}

impl State {
    fn new(config: Config) -> Self {
        let themes = iced_widgets::theme::built_in_iced_themes()
            .map(|themes| themes.len())
            .unwrap_or(0);
        let controller = match (config.workspace, config.document) {
            (Some(root), Some(document)) => parse_document(&document)
                .and_then(|document| {
                    let scope = parse_scope(&config.scope)?;
                    WorkspaceController::open(&root, "desktop-user", scope, document)
                        .map_err(|error| error.to_string())
                })
                .ok(),
            _ => None,
        };
        let (editor, property_name, property_value, message) = match &controller {
            Some(controller) => {
                let source = controller.draft_source();
                let property = controller
                    .state()
                    .cached_rows
                    .iter()
                    .find(|entity| {
                        entity.canonical == controller.state().entity.unwrap_or(entity.canonical)
                    })
                    .and_then(|entity| {
                        entity.editable_properties.first().map(|property| {
                            (property.name.clone(), value_text::render(&property.value))
                        })
                    })
                    .unwrap_or_else(|| (String::new(), String::new()));
                (
                    text_editor::Content::with_text(source),
                    property.0,
                    property.1,
                    "ready".to_owned(),
                )
            }
            None => (
                text_editor::Content::new(),
                String::new(),
                String::new(),
                "Open with --workspace DIR --document RECORD_ID --scope project:cedar".to_owned(),
            ),
        };
        let recall_runner = controller.as_ref().map(WorkspaceController::recall_runner);
        let mut state = State {
            controller,
            editor,
            property_name,
            property_value,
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
            recall: RecallSession::default(),
            recall_runner,
            recall_query: String::new(),
            recall_message: String::new(),
            message,
            themes,
        };
        reload_panels(&mut state);
        state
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
            let selection_is_present = match &state.graph_selection {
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
            if !selection_is_present {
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
        (Some(index), true) => (index + 1) % graph.nodes.len(),
        (Some(index), false) => (index + graph.nodes.len() - 1) % graph.nodes.len(),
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
        (Some(index), true) => (index + 1) % cells.len(),
        (Some(index), false) => (index + cells.len() - 1) % cells.len(),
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

fn update(state: &mut State, message: Message) -> Task<Message> {
    match message {
        Message::Keyboard(event) => {
            if let Some(shortcut) = shortcut_for(&event) {
                return update(state, shortcut);
            }
        }
        Message::Focus(target) => {
            state.focus_status = format!("focus: {}", target.label());
            return operation::focus(target.id());
        }
        Message::FocusNext(forward) => {
            state.focus_status = if forward {
                "focus: next control".to_owned()
            } else {
                "focus: previous control".to_owned()
            };
            return if forward {
                operation::focus_next()
            } else {
                operation::focus_previous()
            };
        }
        Message::ReturnToResult => {
            let target = state.focus_return.unwrap_or(FocusTarget::GraphFilter);
            state.claim_inspector = None;
            state.claim_message = "returned to the originating result".to_owned();
            state.focus_status = format!("focus: {}", target.label());
            return operation::focus(target.id());
        }
        Message::GraphFilter(filter) => state.graph_filter = filter,
        Message::GraphNextNode => select_graph_node(state, true),
        Message::GraphPrevNode => select_graph_node(state, false),
        Message::TableNextCell => move_table_cell(state, true),
        Message::TablePrevCell => move_table_cell(state, false),
        Message::InspectSelectedResult => {
            let Some(graph) = state.graph.as_ref() else {
                state.graph_message = "no graph page is loaded".to_owned();
                return Task::none();
            };
            let Some(GraphSelection::Node(node_id)) = &state.graph_selection else {
                state.graph_message =
                    "select a graph node before opening its claim/evidence".to_owned();
                return Task::none();
            };
            let Some(node) = graph.nodes.iter().find(|node| node.canonical == *node_id) else {
                state.graph_message = "selected graph node is no longer loaded".to_owned();
                return Task::none();
            };
            if let Some(claim) = node.assertions.first() {
                return update(state, Message::InspectClaim(*claim));
            }
            if let Some(evidence) = node.evidence.first() {
                return update(state, Message::InspectEvidence(*evidence));
            }
            state.graph_message = "selected graph node has no linked claim or evidence".to_owned();
        }
        Message::Edit(action) => {
            state.editor.perform(action);
            if let Some(controller) = state.controller.as_mut()
                && let Err(error) = controller.set_draft(state.editor.text())
            {
                state.message = error.to_string();
            }
        }
        Message::Save => {
            let mut reload = false;
            if let Some(controller) = state.controller.as_mut() {
                match controller.apply(UiIntent::SaveDraft) {
                    Ok(Some(outcome)) => {
                        state.message = format!(
                            "committed revision {} generation {}; publication {}",
                            outcome.revision, outcome.generation, outcome.publication
                        );
                        state.editor = text_editor::Content::with_text(&controller.state().source);
                        reload = true;
                    }
                    Ok(None) => state.message = "save returned no outcome".to_owned(),
                    Err(error) => {
                        state.message = error.to_string();
                        if controller.state().unavailable.is_some() {
                            state.editor = text_editor::Content::new();
                        }
                    }
                }
            }
            if reload {
                reload_panels(state);
            }
        }
        Message::Refresh => {
            let mut reload = false;
            if let Some(controller) = state.controller.as_mut() {
                match controller.apply(UiIntent::Refresh) {
                    Ok(_) => {
                        state.message = "refreshed canonical state".to_owned();
                        state.editor = text_editor::Content::with_text(controller.draft_source());
                        reload = true;
                    }
                    Err(error) => {
                        state.message = error.to_string();
                        if controller.state().unavailable.is_some() {
                            state.editor = text_editor::Content::new();
                        }
                    }
                }
            }
            if reload {
                reload_panels(state);
            }
        }
        Message::Revalidate => {
            let mut reload = false;
            if let Some(controller) = state.controller.as_mut() {
                let state_generation = controller.state().generation;
                let state_revision = controller.state().revision;
                match controller.view_metadata() {
                    Ok(metadata)
                        if metadata.generation != state_generation
                            || metadata.revision != state_revision =>
                    {
                        match controller.refresh() {
                            Ok(()) => {
                                state.message =
                                    "refreshed after revision/erasure policy change".to_owned();
                                state.editor =
                                    text_editor::Content::with_text(controller.draft_source());
                                reload = true;
                            }
                            Err(error) => {
                                state.message = error.to_string();
                                if controller.state().unavailable.is_some() {
                                    state.editor = text_editor::Content::new();
                                }
                            }
                        }
                    }
                    Ok(_) => {}
                    Err(error) => state.message = error.to_string(),
                }
            }
            if reload {
                reload_panels(state);
            }
        }
        Message::PropertyName(name) => state.property_name = name,
        Message::PropertyValue(value) => state.property_value = value,
        Message::CommitProperty => {
            let mut reload = false;
            let Some(selection) = state.selection() else {
                state.message = "document has no bound entity".to_owned();
                return Task::none();
            };
            let Some(controller) = state.controller.as_mut() else {
                state.message = "no workspace is open".to_owned();
                return Task::none();
            };
            if state.property_name.trim().is_empty() {
                state.message = "property name is required".to_owned();
                return Task::none();
            }
            // String controls are explicit; a future typed editor can pass other Values.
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
                        state.property_value = value_text::render(&property.value);
                    }
                    reload = true;
                }
                Ok(None) => state.message = "property edit returned no outcome".to_owned(),
                Err(error) => state.message = error.to_string(),
            }
            if reload {
                reload_panels(state);
            }
        }
        Message::ClearBinding => {
            let mut reload = false;
            let Some(selection) = state.selection() else {
                state.message = "document has no bound entity".to_owned();
                return Task::none();
            };
            let Some(controller) = state.controller.as_mut() else {
                state.message = "no workspace is open".to_owned();
                return Task::none();
            };
            match controller.apply(UiIntent::ChangeBinding {
                selection,
                entity: None,
            }) {
                Ok(Some(outcome)) => {
                    state.message = format!("binding cleared at revision {}", outcome.revision);
                    reload = true;
                }
                Ok(None) => state.message = "binding returned no outcome".to_owned(),
                Err(error) => state.message = error.to_string(),
            }
            if reload {
                reload_panels(state);
            }
        }
        Message::TableFilter(text) => {
            state.table_filter = text;
            state.table_offset = 0;
            state.table_selection = None;
            reload_table(state);
        }
        Message::TableSort(column) => {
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
        Message::TablePrev => {
            state.table_offset = state.table_offset.saturating_sub(state.table_limit);
            state.table_selection = None;
            reload_table(state);
        }
        Message::TableNext => {
            if let Some(page) = state.table.as_ref()
                && page.offset + page.rows.len() < page.total_matching
            {
                state.table_offset = state.table_offset.saturating_add(page.limit);
                state.table_selection = None;
                reload_table(state);
            }
        }
        Message::TableCell { row, column } => {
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
        Message::TableValue(value) => state.table_value = value,
        Message::CommitTableCell => {
            let Some(page) = state.table.clone() else {
                state.table_message = "no table page is loaded".to_owned();
                return Task::none();
            };
            let Some((row, column)) = state.table_selection.clone() else {
                state.table_message = "select a table cell first".to_owned();
                return Task::none();
            };
            let value = match page.cell(row, &column) {
                Some(cell) => match cell.value_from_text(&state.table_value) {
                    Ok(value) => value,
                    Err(error) => {
                        state.table_message = error.to_string();
                        return Task::none();
                    }
                },
                None => {
                    state.table_message = "selected cell is not on this page".to_owned();
                    return Task::none();
                }
            };
            let Some(controller) = state.controller.as_mut() else {
                state.table_message = "no workspace is open".to_owned();
                return Task::none();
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
        }
        Message::GraphNode(node) => {
            state.graph_selection = Some(GraphSelection::Node(node));
            state.graph_message =
                "entity selected; associated documents and evidence are shown below".to_owned();
        }
        Message::GraphEdge(edge) => {
            state.graph_selection = Some(GraphSelection::Edge(edge));
            state.graph_message =
                "edge selected; available canonical relation provenance is shown below".to_owned();
        }
        Message::InspectClaim(claim) => {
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
        Message::InspectEvidence(evidence) => {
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
        Message::InspectCheckpoint(checkpoint) => {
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
        Message::RecallQuery(query) => state.recall_query = query,
        Message::RunRecall => {
            let Some(runner) = state.recall_runner.clone() else {
                state.recall_message = "no workspace is open".to_owned();
                return Task::none();
            };
            let query = state.recall_query.trim().to_owned();
            if query.is_empty() {
                state.recall_message = "enter a recall query".to_owned();
                return Task::none();
            }
            let (query_id, cancellation) = state.recall.begin(query.clone());
            state.recall_message = format!("query {query_id} running");
            let task_query = query.clone();
            return Task::perform(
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
            );
        }
        Message::CancelRecall => {
            if state.recall.cancel() {
                state.recall_message = "cancellation requested".to_owned();
            } else {
                state.recall_message = "no recall query is running".to_owned();
            }
        }
        Message::RecallFinished {
            query_id,
            query,
            result,
        } => {
            let accepted = state
                .recall
                .finish(query_id, query, (*result).map_err(UiError::State));
            if accepted {
                state.recall_message = format!("query {query_id} finished");
            } else {
                state.recall_message =
                    format!("query {query_id} was superseded and did not replace the active view");
            }
        }
        Message::ProposalRationale(rationale) => state.proposal_rationale = rationale,
        Message::AcceptProposal => decide_proposal(state, true),
        Message::RejectProposal => decide_proposal(state, false),
    }
    Task::none()
}

fn view(state: &State) -> Element<'_, Message> {
    let themes = state.themes;
    let mut content = column![
        text("Mneme workspace").size(28),
        text(format!(
            "Rats theme projections: {themes} · {}",
            state.message
        )),
    ]
    .spacing(10)
    .padding(16);
    content = content.push(text(format!(
        "Keyboard focus: {}",
        if state.focus_status.is_empty() {
            "none (Ctrl+1 editor, Ctrl+2 property name, Ctrl+3 property value, Ctrl+4 table filter, Ctrl+5 graph filter, Ctrl+6 recall)"
        } else {
            &state.focus_status
        }
    )));
    content = content.push(text(
        "Shortcuts: Ctrl+S save · Ctrl+Shift+R refresh · Ctrl+Enter recall · Ctrl+Tab/Shift+Tab focus · Alt+J/K graph node · Alt+C/V table cell · Alt+Enter open selected result · Alt+A/R proposal decision · Alt+N/P table pages · Alt+Left/Escape return to result. Text status cues are used instead of color alone.",
    ));
    if let Some(controller) = state.controller.as_ref() {
        let document = controller.state();
        content = content.push(text(format!(
            "{} · document {} · source bytes {} · workspace {} · generation {} · scope {} · schema {} · rules {} · index {}",
            document.title,
            document.document,
            document.source.len(),
            document.revision,
            document.generation,
            document.scope,
            document.schema_version,
            document.rule_version,
            document.index_version
        )));
        if let Some(reason) = &document.unavailable {
            content = content.push(text(
                "Unavailable · current access and erasure policy suppress this view",
            ));
            content = content.push(text(reason));
            content = content.push(button("Refresh canonical").on_press(Message::Refresh));
        } else {
            if let Some(entity) = document.entity {
                content = content.push(text(format!("Bound entity: {entity}")));
            }
            if !document.diagnostics.is_empty() {
                content = content.push(text(format!(
                    "Diagnostics: {}",
                    document.diagnostics.join("; ")
                )));
            }
            content = content.push(
                row![
                    button("Save draft").on_press(Message::Save),
                    button("Refresh canonical").on_press(Message::Refresh),
                    button("Clear binding").on_press(Message::ClearBinding),
                    text(if document.draft.is_some() {
                        "DRAFT"
                    } else {
                        "COMMITTED"
                    }),
                ]
                .spacing(8),
            );
            content = content.push(
                row![
                    column![
                        text("Source editor").size(18),
                        text_editor(&state.editor)
                            .id(FOCUS_EDITOR)
                            .placeholder("AsciiDoc source")
                            .on_action(Message::Edit)
                            .height(260.0),
                    ]
                    .spacing(6)
                    .width(iced::Length::FillPortion(1)),
                    column![
                        text("Sanitized preview (plain text)").size(18),
                        scrollable(text(preview_label(document))).height(260.0),
                    ]
                    .spacing(6)
                    .width(iced::Length::FillPortion(1)),
                ]
                .spacing(12),
            );
            content = content.push(text("Typed properties").size(18));
            if let Some(entity) = document
                .cached_rows
                .iter()
                .find(|entity| Some(entity.canonical) == document.entity)
            {
                for property in &entity.editable_properties {
                    content = content.push(property_row(property));
                }
            }
            content = content.push(
                row![
                    text("Property name"),
                    text_input("property name", &state.property_name)
                        .id(FOCUS_PROPERTY_NAME)
                        .on_input(Message::PropertyName)
                        .width(180.0),
                    text("Property value"),
                    text_input("typed string value", &state.property_value)
                        .id(FOCUS_PROPERTY_VALUE)
                        .on_input(Message::PropertyValue)
                        .width(280.0),
                    button("Commit string property").on_press(Message::CommitProperty),
                ]
                .spacing(8),
            );
            if let Some(selection) = state.selection() {
                content = content.push(text(selection_label(&selection)));
            }
            content = content.push(table_section(state));
            content = content.push(graph_section(state));
            content = content.push(inspector_section(state));
            content = content.push(checkpoint_section(state));
            content = content.push(recall_section(state));
        }
        let _ = UiIntent::SaveDraft;
    } else {
        content = content.push(text(
            "Run with --workspace DIR --document RECORD_ID --scope project:cedar",
        ));
    }
    scrollable(content).into()
}

fn table_section(state: &State) -> Element<'_, Message> {
    let mut section = column![
        text("Entity table").size(18),
        text("Bounded typed table; authored cells map to explicit property commands."),
        row![
            text("Table filter"),
            text_input("filter label or cell text", &state.table_filter)
                .id(FOCUS_TABLE_FILTER)
                .on_input(Message::TableFilter)
                .width(320.0),
            button("Previous").on_press(Message::TablePrev),
            button("Next").on_press(Message::TableNext),
        ]
        .spacing(8),
    ]
    .spacing(6);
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
    let mut header = row![text("Row").width(220.0)];
    for column in &page.columns {
        let marker = match &state.table_sort {
            Some(sort) if sort.column == column.id && sort.descending => " ↓",
            Some(sort) if sort.column == column.id => " ↑",
            _ => "",
        };
        header = header.push(
            button(text(format!("{}{marker}", column.label)))
                .on_press(Message::TableSort(column.id.clone())),
        );
    }
    section = section.push(header);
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
            line = line.push(button(text(label)).on_press(Message::TableCell {
                row: table_row.canonical,
                column: cell.column.clone(),
            }));
        }
        section = section.push(line);
    }
    if let Some((row, column)) = &state.table_selection
        && let Some(cell) = page.cell(*row, column)
    {
        section = section.push(text(format!("Selected column {column}")));
        if let Some(explanation) = &cell.explanation {
            section = section.push(text(explanation));
        }
        if cell.mapping.is_some() {
            section = section.push(
                row![
                    text_input("typed string cell value", &state.table_value)
                        .on_input(Message::TableValue)
                        .width(320.0),
                    button("Commit cell").on_press(Message::CommitTableCell),
                ]
                .spacing(8),
            );
        }
    }
    if !state.table_message.is_empty() {
        section = section.push(text(&state.table_message));
    }
    section.into()
}

fn graph_section(state: &State) -> Element<'_, Message> {
    let mut section = column![
        text("Bounded graph").size(18),
        text("Entity-only canonical relation view; omitted nodes or edges are not negative facts."),
    ]
    .spacing(6);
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
    section = section.push(text("Graph filter"));
    section = section.push(
        text_input("filter node or edge labels", &state.graph_filter)
            .id(FOCUS_GRAPH_FILTER)
            .on_input(Message::GraphFilter)
            .width(320.0),
    );
    let graph_filter = state.graph_filter.trim().to_lowercase();
    section = section.push(text("Nodes (select to inspect entity and evidence)"));
    for node in &graph.nodes {
        if !graph_filter.is_empty()
            && !format!("{} {}", node.label, node.canonical)
                .to_lowercase()
                .contains(&graph_filter)
        {
            continue;
        }
        section = section.push(
            button(text(format!(
                "{} · {} · depth {}",
                node.label, node.canonical, node.depth
            )))
            .on_press(Message::GraphNode(node.canonical)),
        );
    }
    section = section.push(text("Edges (select to inspect provenance)"));
    for edge in &graph.edges {
        if !graph_filter.is_empty()
            && !format!(
                "{} {} {} {}",
                edge.provenance.relation_type, edge.canonical, edge.from, edge.to
            )
            .to_lowercase()
            .contains(&graph_filter)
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
        section = section.push(
            button(text(format!(
                "{from} --{}--> {to} · {}",
                edge.provenance.relation_type, edge.canonical
            )))
            .on_press(Message::GraphEdge(edge.canonical)),
        );
    }
    match &state.graph_selection {
        Some(GraphSelection::Node(id)) => {
            if let Some(node) = graph.nodes.iter().find(|node| node.canonical == *id) {
                section = section.push(text(format!(
                    "Entity {} · {} · depth {}",
                    node.label, node.canonical, node.depth
                )));
                for property in &node.properties {
                    section = section.push(property_row(property));
                }
                section = section.push(text(format!(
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
                section = section.push(text("Claims (select to inspect)"));
                if node.assertions.is_empty() {
                    section = section.push(text("none in this bounded view"));
                }
                for assertion in &node.assertions {
                    section = section.push(
                        button(text(format!("Inspect claim {assertion}")))
                            .on_press(Message::InspectClaim(*assertion)),
                    );
                }
                section = section.push(text("Evidence (select to inspect)"));
                if node.evidence.is_empty() {
                    section = section.push(text("none in this bounded view"));
                }
                for evidence in &node.evidence {
                    section = section.push(
                        button(text(format!("Inspect evidence {evidence}")))
                            .on_press(Message::InspectEvidence(*evidence)),
                    );
                }
            }
        }
        Some(GraphSelection::Edge(id)) => {
            if let Some(edge) = graph.edges.iter().find(|edge| edge.canonical == *id) {
                section = section.push(text(format!(
                    "Relation {} · {} · revision {}",
                    edge.canonical, edge.provenance.relation_type, edge.provenance.revision
                )));
                section = section.push(text(format!(
                    "Recorded {} order {} · scope {}",
                    edge.provenance.recorded.at(),
                    edge.provenance.recorded.revision_order(),
                    edge.provenance.scope
                )));
                section = section.push(text(format!(
                    "Properties: {}",
                    value_text::render(&edge.provenance.properties)
                )));
                section = section.push(text(&edge.provenance.explanation));
            }
        }
        None => {}
    }
    if !state.graph_message.is_empty() {
        section = section.push(text(&state.graph_message));
    }
    section.into()
}

fn inspector_section(state: &State) -> Element<'_, Message> {
    let mut section = column![
        text("Claim and evidence inspector").size(18),
        text(
            "Valid time and recorded time are distinct. Exact bytes appear only when retained; unavailable sources are stated explicitly."
        ),
    ]
    .spacing(6);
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
            button("Return to result (Alt+Left)").on_press(Message::ReturnToResult),
            text("Focus returns to the graph filter that opened this inspector."),
        ]
        .spacing(8),
    );
    match inspector {
        ClaimInspector::Unavailable { target, reason, .. } => {
            section = section.push(text(format!("Unavailable target {target}: {reason}")));
        }
        ClaimInspector::Available {
            metadata,
            explanation,
            evidence,
            ancestry_roots,
        } => {
            let assertion = &explanation.assertion;
            let stance = match assertion.stance {
                mneme_memory::Stance::Affirm => "affirm",
                mneme_memory::Stance::Deny => "deny",
                mneme_memory::Stance::Hypothesis => "hypothesis",
            };
            section = section.push(text(format!(
                "Claim {} · revision {} · lifecycle {} · stance {} · origin {}",
                assertion.record.record_id,
                assertion.record.revision_id,
                assertion.lifecycle.symbol(),
                stance,
                assertion.origin.symbol()
            )));
            section = section.push(text(format!(
                "Subject {} · predicate {} · value {}",
                assertion.subject,
                assertion.predicate,
                value_text::render(&assertion.value)
            )));
            section = section.push(text(format!(
                "Valid time: {} · Recorded time: {} order {} · asserted by {}",
                valid_time_label(&assertion.valid_time),
                assertion.record.recorded.at(),
                assertion.record.recorded.revision_order(),
                assertion.asserted_by
            )));
            if let Some(superseded_by) = assertion.superseded_by {
                section = section.push(text(format!("Superseded by {superseded_by}")));
            }
            section = section.push(text("Decisions"));
            if explanation.decisions.is_empty() {
                section = section.push(text("none recorded"));
            }
            for decision in &explanation.decisions {
                section = section.push(text(format!(
                    "{} · {} · by {} · {}",
                    decision.decision_kind.name(),
                    decision.outcome,
                    decision.actor,
                    decision.rationale
                )));
            }
            if assertion.lifecycle == mneme_core::Lifecycle::Proposed {
                section = section.push(text(format!(
                    "Proposal base revision {} · affected entity {}",
                    metadata.revision, assertion.subject
                )));
                let mut validation = Vec::new();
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
                    validation.push(
                        "explanation is truncated; validation context is incomplete".to_owned(),
                    );
                }
                section = section.push(text(if validation.is_empty() {
                    "Validation: no issues detected in the bounded proposal context".to_owned()
                } else {
                    format!("Validation issues: {}", validation.join("; "))
                }));
                section = section.push(
                    text_input("decision rationale", &state.proposal_rationale)
                        .on_input(Message::ProposalRationale)
                        .width(420.0),
                );
                section = section.push(
                    row![
                        button("Accept proposal").on_press(Message::AcceptProposal),
                        button("Reject proposal").on_press(Message::RejectProposal),
                    ]
                    .spacing(8),
                );
            }
            section = section.push(text("Evidence and exact sources"));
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
                match (detail.span_start, detail.span_end) {
                    (Some(start), Some(end)) => {
                        section = section.push(text(format!("Exact span: bytes {start}..={end}")));
                    }
                    _ => {
                        section = section.push(text("Exact span: not recorded"));
                    }
                }
                if let Some(excerpt) = &detail.excerpt {
                    let text_value =
                        String::from_utf8(excerpt.bytes.clone()).unwrap_or_else(|_| {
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
            section = section.push(text("Deduplicated ancestry roots"));
            if ancestry_roots.is_empty() {
                section = section.push(text("none recorded"));
            }
            for (source, revision) in ancestry_roots {
                section = section.push(text(format!("{source}@{revision}")));
            }
            section = section.push(text(format!(
                "Corroboration: {} independent supports · shared ancestry {}",
                explanation.corroboration.independent_supports,
                explanation.corroboration.shared_ancestry
            )));
            for (source, revision) in &explanation.corroboration.roots {
                section = section.push(text(format!("root {source}@{revision}")));
            }
            section = section.push(text("Derivation support"));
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

fn checkpoint_section(state: &State) -> Element<'_, Message> {
    let mut section = column![
        text("Checkpoint / resume context").size(18),
        text("Opening a checkpoint is read-only; resume never executes an action."),
    ]
    .spacing(6);
    if state.checkpoints.is_empty() {
        section = section.push(text("No checkpoints in the current authorized scope."));
    }
    for summary in &state.checkpoints {
        section = section.push(
            button(text(format!(
                "{} · {} · {}",
                summary.goal, summary.state, summary.checkpoint
            )))
            .on_press(Message::InspectCheckpoint(summary.checkpoint)),
        );
    }
    let Some(checkpoint) = state.checkpoint.as_ref() else {
        if !state.checkpoint_message.is_empty() {
            section = section.push(text(&state.checkpoint_message));
        }
        return section.into();
    };
    section = section.push(text(format!(
        "Task {} · state {} · checkpoint revision {} · current revision {}",
        checkpoint.goal,
        checkpoint.state,
        checkpoint.checkpoint_revision,
        checkpoint.current_revision
    )));
    if checkpoint.revision_changed {
        section = section.push(text(
            "Revision changed since this checkpoint; preconditions require review.",
        ));
    }
    if let Some(note) = &checkpoint.note {
        section = section.push(text(format!("Note: {note}")));
    }
    if checkpoint.has_unresolved_attempts() {
        section = section.push(text(format!(
            "Uncertain attempts (no verified outcome): {}",
            checkpoint
                .unresolved_attempts
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join(", ")
        )));
        section = section.push(text(
            "Resume displays this uncertainty only; the uncertain action is not rerun.",
        ));
    }
    for (label, episodes) in [
        ("Planned / intent", &checkpoint.planned),
        ("Attempted", &checkpoint.attempts),
        ("Observed", &checkpoint.observations),
        ("Outcomes", &checkpoint.outcomes),
        ("Other episodes", &checkpoint.other),
    ] {
        section = section.push(text(label));
        if episodes.is_empty() {
            section = section.push(text("none in this checkpoint"));
        }
        for episode in episodes {
            section = section.push(text(format!(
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
                section = section.push(text(format!("source {source}")));
            }
            if !episode.related.is_empty() {
                section = section.push(text(format!(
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
    section = section.push(text(format!(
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
    )));
    if !state.checkpoint_message.is_empty() {
        section = section.push(text(&state.checkpoint_message));
    }
    section.into()
}

fn recall_section(state: &State) -> Element<'_, Message> {
    let mut section = column![
        text("Recall execution").size(18),
        text("Execution status is separate from ranked result coverage; a top-k result never establishes absence."),
        row![
            text("Recall query"),
            text_input("recall query", &state.recall_query)
                .id(FOCUS_RECALL_QUERY)
                .on_input(Message::RecallQuery)
                .on_submit(Message::RunRecall)
                .width(420.0),
            button("Run recall").on_press(Message::RunRecall),
            button("Cancel").on_press(Message::CancelRecall),
        ]
        .spacing(8),
    ]
    .spacing(6);
    if let Some((query_id, query)) = state.recall.active_query() {
        section = section.push(text(format!(
            "Execution: running · query {query_id} · {query} · cancellation available"
        )));
    }
    if let Some(outcome) = state.recall.current() {
        section = section.push(text(format!(
            "Execution status: {} · query {} · {}",
            outcome.status.name(),
            outcome.query_id,
            outcome.query
        )));
        if let Some(error) = &outcome.error {
            section = section.push(text(format!("Failure: {error}")));
        }
        if let Some(response) = &outcome.response {
            section = section.push(text(format!(
                "Coverage: served revision {} · exhaustive {} · absence established {} · truncated {} · omissions {}",
                response.context.served_revision,
                response.exhaustive,
                response.absence_established,
                response.truncated,
                response.omissions.len()
            )));
            let modes = response
                .modes
                .iter()
                .map(|mode| format!("{}:{}", mode.mode.name(), mode.status.name()))
                .collect::<Vec<_>>()
                .join(", ");
            if !modes.is_empty() {
                section = section.push(text(format!("Modes: {modes}")));
            }
            for candidate in response.candidates.iter().take(5) {
                let text_value = candidate.text.chars().take(240).collect::<String>();
                section = section.push(text(format!(
                    "{} · score {:.3} · independent {} · truncated {} · {}",
                    candidate.content_kind.name(),
                    candidate.score,
                    candidate.independent_support,
                    candidate.text_truncated,
                    text_value
                )));
            }
            if response.exhaustive {
                section = section.push(text(
                    "The query reports exhaustive results; this is still a ranked recall response.",
                ));
            } else {
                section = section.push(text("Coverage is ranked top-k, not all matching facts."));
            }
        }
    }
    if !state.recall.superseded().is_empty() {
        section = section.push(text(
            "Superseded responses retained (not displayed as current)",
        ));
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
    }
    if !state.recall_message.is_empty() {
        section = section.push(text(&state.recall_message));
    }
    section.into()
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
            controller: None,
            editor: text_editor::Content::new(),
            property_name: String::new(),
            property_value: String::new(),
            table: Some(page),
            table_filter: "alice".to_owned(),
            table_sort: Some(TableSort {
                column: "property:owner".to_owned(),
                descending: false,
            }),
            table_offset: 0,
            table_limit: 10,
            table_selection: Some((row_id, "property:owner".to_owned())),
            table_value: "alice".to_owned(),
            table_message: "authored cell selected".to_owned(),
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
            recall: RecallSession::default(),
            recall_runner: None,
            recall_query: String::new(),
            recall_message: String::new(),
            message: "ready".to_owned(),
            themes: 0,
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
            controller: None,
            editor: text_editor::Content::new(),
            property_name: String::new(),
            property_value: String::new(),
            table: None,
            table_filter: String::new(),
            table_sort: None,
            table_offset: 0,
            table_limit: 10,
            table_selection: None,
            table_value: String::new(),
            table_message: String::new(),
            graph: Some(graph),
            graph_selection: Some(GraphSelection::Edge(relation)),
            graph_message: "edge selected".to_owned(),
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
            recall: RecallSession::default(),
            recall_runner: None,
            recall_query: String::new(),
            recall_message: String::new(),
            message: "ready".to_owned(),
            themes: 0,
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
            controller: None,
            editor: text_editor::Content::new(),
            property_name: String::new(),
            property_value: String::new(),
            table: None,
            table_filter: String::new(),
            table_sort: None,
            table_offset: 0,
            table_limit: 10,
            table_selection: None,
            table_value: String::new(),
            table_message: String::new(),
            graph: None,
            graph_selection: None,
            graph_message: String::new(),
            graph_filter: String::new(),
            focus_status: String::new(),
            focus_return: None,
            claim_inspector: Some(ClaimInspector::Available {
                metadata,
                explanation: Box::new(explanation),
                evidence: Vec::new(),
                ancestry_roots: Vec::new(),
            }),
            claim_message: String::new(),
            proposal_rationale: String::new(),
            proposal_message: String::new(),
            checkpoints: Vec::new(),
            checkpoint: None,
            checkpoint_message: String::new(),
            recall: RecallSession::default(),
            recall_runner: None,
            recall_query: String::new(),
            recall_message: String::new(),
            message: "ready".to_owned(),
            themes: 0,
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
            controller: None,
            editor: text_editor::Content::new(),
            property_name: String::new(),
            property_value: String::new(),
            table: None,
            table_filter: String::new(),
            table_sort: None,
            table_offset: 0,
            table_limit: 10,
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
            checkpoints: vec![CheckpointSummary {
                checkpoint,
                goal: "resume external task".to_owned(),
                state: "paused".to_owned(),
            }],
            checkpoint: Some(inspection),
            checkpoint_message: String::new(),
            recall: RecallSession::default(),
            recall_runner: None,
            recall_query: String::new(),
            recall_message: String::new(),
            message: "ready".to_owned(),
            themes: 0,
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
        let mut session = RecallSession::default();
        let (query_id, _) = session.begin("timeout query");
        assert!(session.finish(query_id, "timeout query", Ok(response)));
        let state = State {
            controller: None,
            editor: text_editor::Content::new(),
            property_name: String::new(),
            property_value: String::new(),
            table: None,
            table_filter: String::new(),
            table_sort: None,
            table_offset: 0,
            table_limit: 10,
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
            recall: session,
            recall_runner: None,
            recall_query: "timeout query".to_owned(),
            recall_message: String::new(),
            message: "ready".to_owned(),
            themes: 0,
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
            controller: None,
            editor: text_editor::Content::new(),
            property_name: String::new(),
            property_value: String::new(),
            table: None,
            table_filter: String::new(),
            table_sort: None,
            table_offset: 0,
            table_limit: 10,
            table_selection: None,
            table_value: String::new(),
            table_message: String::new(),
            graph: None,
            graph_selection: None,
            graph_message: String::new(),
            graph_filter: String::new(),
            focus_status: String::new(),
            focus_return: Some(FocusTarget::GraphFilter),
            claim_inspector: Some(ClaimInspector::Unavailable {
                metadata,
                target: RecordId::from_bytes([0x71; 16]),
                reason: "unavailable".to_owned(),
            }),
            claim_message: String::new(),
            proposal_rationale: String::new(),
            proposal_message: String::new(),
            checkpoints: Vec::new(),
            checkpoint: None,
            checkpoint_message: String::new(),
            recall: RecallSession::default(),
            recall_runner: None,
            recall_query: String::new(),
            recall_message: String::new(),
            message: "ready".to_owned(),
            themes: 0,
        };
        let _ = update(&mut state, Message::ReturnToResult);
        assert!(state.claim_inspector.is_none());
        assert_eq!(state.focus_status, "focus: graph filter");
        assert_eq!(state.claim_message, "returned to the originating result");
    }
}
