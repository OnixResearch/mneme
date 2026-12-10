//! Interactive graph & cluster explorer panel for the desktop shell.
//!
//! Backed by `mneme_desktop::model::cluster` (SQLite metadata projection +
//! targeted single-record provenance reads). Respects `LoadDispatch::Inline`
//! for deterministic tests and `LoadDispatch::Background` for non-blocking UI.

use super::*;

mod view;
pub(super) use view::view;
pub(super) use view::*;

/// Delay after typing in the cluster filter before reloading the SQLite graph.
pub(super) const FILTER_DEBOUNCE: std::time::Duration = std::time::Duration::from_millis(180);
/// Timer cadence while a debounced cluster filter reload is waiting.
pub(super) const FILTER_TICK: std::time::Duration = std::time::Duration::from_millis(45);

#[derive(Default)]
pub(super) struct Panel {
    pub(super) query: mneme_desktop::model::cluster::surface::ExplorerQuery,
    pub(super) graph: Option<mneme_desktop::model::cluster::surface::ExplorerGraph>,
    pub(super) selection: Option<mneme_desktop::notes::cluster::CanvasTarget>,
    pub(super) hover: Option<mneme_desktop::notes::cluster::CanvasTarget>,
    pub(super) node_inspector: Option<mneme_desktop::model::cluster::review::NodeInspector>,
    pub(super) edge_inspector: Option<mneme_desktop::model::cluster::review::EdgeInspector>,
    pub(super) rationale: String,
    pub(super) blocker_id: String,
    pub(super) message: String,
    pub(super) graph_loading: bool,
    pub(super) commit_in_flight: bool,
    pub(super) graph_serial: u64,
    pub(super) inspect_serial: u64,
    pub(super) commit_serial: u64,
    pub(super) filter_serial: u64,
    pub(super) filter_pending: Option<(u64, Option<std::time::Instant>)>,
}

impl Panel {
    pub(super) fn is_filter_waiting(&self) -> bool {
        self.filter_pending.is_some()
    }
}

#[derive(Clone, Debug)]
// Every cluster action must select an explicit message transition.
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub(in crate::shell::desktop) enum Action {
    Open,
    Reload,
    SetMode(mneme_desktop::model::cluster::surface::ExplorerMode),
    SetGrouping(mneme_desktop::model::cluster::ExplorerGrouping),
    SetEpistemic(mneme_desktop::model::cluster::EpistemicFilter),
    SetDepth(u32),
    FilterText(String),
    FilterTick(std::time::Instant),
    RelationType(Option<String>),
    ToggleClusterFilter(String),
    ToggleCoverageOverlay,
    ClearFilters,
    SelectNode(mneme_core::RecordId),
    SelectEdge(mneme_core::RecordId),
    ClearSelection,
    CenterOnNode(mneme_core::RecordId),
    Hover(Option<mneme_desktop::notes::cluster::CanvasTarget>),
    JumpToDocument(mneme_core::RecordId),
    Rationale(String),
    BlockerId(String),
    AcceptEdge,
    RejectEdge,
    StepSelection(bool),
    Loaded(
        u64,
        Delivery<Result<mneme_desktop::model::cluster::surface::ExplorerGraph, String>>,
    ),
    NodeInspected(
        u64,
        Delivery<Result<mneme_desktop::model::cluster::review::NodeInspector, String>>,
    ),
    EdgeInspected(
        u64,
        Delivery<Result<mneme_desktop::model::cluster::review::EdgeInspector, String>>,
    ),
    DecisionCommitted(
        u64,
        Delivery<Result<mneme_desktop::model::cluster::review::EdgeDecisionOutcome, String>>,
    ),
}

pub(super) fn update(state: &mut State, action: Action) -> iced::Task<Message> {
    match action {
        Action::Open => open(state),
        Action::Reload => load_graph(state),
        Action::SetMode(mode) => reload_query(state, |query| query.mode = mode),
        Action::SetGrouping(grouping) => reload_query(state, |query| query.grouping = grouping),
        Action::SetEpistemic(epistemic) => reload_query(state, |query| query.epistemic = epistemic),
        Action::SetDepth(depth) => reload_query(state, |query| {
            query.depth = depth.clamp(1, mneme_desktop::model::cluster::CLUSTER_MAX_DEPTH);
        }),
        Action::FilterText(text) => filter_text(state, text),
        Action::FilterTick(now) => filter_tick(state, now),
        Action::RelationType(relation) => reload_query(state, |query| {
            query.relation_type = relation;
        }),
        Action::ToggleClusterFilter(name) => toggle_group_filter(state, name),
        Action::ToggleCoverageOverlay => toggle_coverage_overlay(state),
        Action::ClearFilters => clear_filters(state),
        Action::SelectNode(node_id) => select_node(state, node_id),
        Action::SelectEdge(edge_id) => select_edge(state, edge_id),
        Action::ClearSelection => clear_selection(state),
        Action::CenterOnNode(node_id) => center_on_node(state, node_id),
        Action::Hover(target) => {
            state.cluster.hover = target;
            iced::Task::none()
        }
        Action::JumpToDocument(document) => jump_to_document(state, document),
        Action::Rationale(text) => {
            state.cluster.rationale = text;
            iced::Task::none()
        }
        Action::BlockerId(text) => {
            state.cluster.blocker_id = text;
            iced::Task::none()
        }
        Action::AcceptEdge => commit_edge_decision(
            state,
            mneme_desktop::model::cluster::review::EdgeDecisionKind::Accept,
        ),
        Action::RejectEdge => commit_edge_decision(
            state,
            mneme_desktop::model::cluster::review::EdgeDecisionKind::Reject,
        ),
        Action::StepSelection(forward) => step_selection(state, forward),
        Action::Loaded(serial, result) => apply_loaded(state, serial, result),
        Action::NodeInspected(serial, result) => apply_node_inspected(state, serial, result),
        Action::EdgeInspected(serial, result) => apply_edge_inspected(state, serial, result),
        Action::DecisionCommitted(serial, result) => {
            apply_decision_committed(state, serial, result)
        }
    }
}

fn open(state: &mut State) -> iced::Task<Message> {
    state.navigation.link_graph = Some(navigation::GraphScope::Cluster);
    state.navigation.is_inbox_open = false;
    state.navigation.picker = None;
    load_graph(state)
}

/// Change one query field and reload the bounded projection.
fn reload_query(
    state: &mut State,
    apply: impl FnOnce(&mut mneme_desktop::model::cluster::surface::ExplorerQuery),
) -> iced::Task<Message> {
    apply(&mut state.cluster.query);
    load_graph(state)
}

fn filter_text(state: &mut State, text: String) -> iced::Task<Message> {
    state.cluster.query.filter_text = text;
    state.cluster.filter_serial = state.cluster.filter_serial.saturating_add(1);
    let serial = state.cluster.filter_serial;
    state.cluster.filter_pending = Some((serial, None));
    iced::Task::none()
}

fn filter_tick(state: &mut State, now: std::time::Instant) -> iced::Task<Message> {
    let Some((serial, since)) = state.cluster.filter_pending.as_mut() else {
        return iced::Task::none();
    };
    let serial = *serial;
    let Some(started) = *since else {
        *since = Some(now);
        return iced::Task::none();
    };
    if now.saturating_duration_since(started) < FILTER_DEBOUNCE {
        return iced::Task::none();
    }
    state.cluster.filter_pending = None;
    if serial != state.cluster.filter_serial {
        return iced::Task::none();
    }
    load_graph(state)
}

fn toggle_group_filter(state: &mut State, name: String) -> iced::Task<Message> {
    if state.cluster.query.cluster_filter.as_deref() == Some(name.as_str()) {
        state.cluster.query.cluster_filter = None;
    } else {
        state.cluster.query.cluster_filter = Some(name);
    }
    load_graph(state)
}

fn toggle_coverage_overlay(state: &mut State) -> iced::Task<Message> {
    state.navigation.link_graph = Some(navigation::GraphScope::Cluster);
    state.navigation.is_inbox_open = false;
    state.navigation.picker = None;
    state.research.is_open = false;
    state.cluster.query.show_coverage_overlay = !state.cluster.query.show_coverage_overlay;
    load_graph(state)
}

fn clear_filters(state: &mut State) -> iced::Task<Message> {
    let mode = state.cluster.query.mode;
    let grouping = state.cluster.query.grouping;
    let show_coverage_overlay = state.cluster.query.show_coverage_overlay;
    state.cluster.query = mneme_desktop::model::cluster::surface::ExplorerQuery {
        mode,
        grouping,
        show_coverage_overlay,
        ..Default::default()
    };
    load_graph(state)
}

fn clear_selection(state: &mut State) -> iced::Task<Message> {
    forget_inspectors(state);
    state.cluster.selection = None;
    iced::Task::none()
}

fn forget_inspectors(state: &mut State) {
    let _ = next_inspect_serial(&mut state.cluster);
    state.cluster.node_inspector = None;
    state.cluster.edge_inspector = None;
}

fn center_on_node(state: &mut State, node_id: mneme_core::RecordId) -> iced::Task<Message> {
    state.cluster.query.center = Some(node_id);
    state.cluster.query.mode = mneme_desktop::model::cluster::surface::ExplorerMode::Neighborhood;
    load_graph(state)
}

fn jump_to_document(state: &mut State, document: mneme_core::RecordId) -> iced::Task<Message> {
    state.navigation.link_graph = None;
    open_note(state, document)
}

fn apply_loaded(
    state: &mut State,
    serial: u64,
    result: Delivery<Result<mneme_desktop::model::cluster::surface::ExplorerGraph, String>>,
) -> iced::Task<Message> {
    if serial != state.cluster.graph_serial {
        return iced::Task::none();
    }
    state.cluster.graph_loading = false;
    let Some(outcome) = result.take() else {
        return iced::Task::none();
    };
    match outcome {
        Ok(graph) => apply_loaded_graph(state, graph),
        Err(error) => apply_load_error(state, error),
    }
}

fn apply_loaded_graph(
    state: &mut State,
    graph: mneme_desktop::model::cluster::surface::ExplorerGraph,
) -> iced::Task<Message> {
    // The loaded graph honors the declared caps its coverage line advertises.
    debug_assert!(u32::try_from(graph.nodes.len()).is_ok_and(|count| count <= graph.max_nodes));
    debug_assert!(u32::try_from(graph.edges.len()).is_ok_and(|count| count <= graph.max_edges));
    let present = |target: &mneme_desktop::notes::cluster::CanvasTarget| match *target {
        mneme_desktop::notes::cluster::CanvasTarget::Node(id) => {
            graph.nodes.iter().any(|node| node.canonical == id)
        }
        mneme_desktop::notes::cluster::CanvasTarget::Edge(id) => {
            graph.edges.iter().any(|edge| edge.canonical == id)
        }
    };
    let selection = state.cluster.selection.filter(present);
    state.cluster.selection = selection;
    if selection.is_none() {
        forget_inspectors(state);
    }
    state.cluster.graph = Some(graph);
    state.cluster.message.clear();
    match selection {
        Some(mneme_desktop::notes::cluster::CanvasTarget::Node(id)) => select_node(state, id),
        Some(mneme_desktop::notes::cluster::CanvasTarget::Edge(id)) => select_edge(state, id),
        None => iced::Task::none(),
    }
}

fn apply_load_error(state: &mut State, error: String) -> iced::Task<Message> {
    forget_inspectors(state);
    state.cluster.graph = None;
    state.cluster.selection = None;
    state.cluster.message = error;
    iced::Task::none()
}

fn apply_node_inspected(
    state: &mut State,
    serial: u64,
    result: Delivery<Result<mneme_desktop::model::cluster::review::NodeInspector, String>>,
) -> iced::Task<Message> {
    if serial != state.cluster.inspect_serial {
        return iced::Task::none();
    }
    let Some(outcome) = result.take() else {
        return iced::Task::none();
    };
    match outcome {
        Ok(inspector) => {
            state.cluster.node_inspector = Some(inspector);
            state.cluster.edge_inspector = None;
        }
        Err(error) => state.cluster.message = error,
    }
    iced::Task::none()
}

fn apply_edge_inspected(
    state: &mut State,
    serial: u64,
    result: Delivery<Result<mneme_desktop::model::cluster::review::EdgeInspector, String>>,
) -> iced::Task<Message> {
    if serial != state.cluster.inspect_serial {
        return iced::Task::none();
    }
    let Some(outcome) = result.take() else {
        return iced::Task::none();
    };
    match outcome {
        Ok(inspector) => {
            state.cluster.edge_inspector = Some(inspector);
            state.cluster.node_inspector = None;
        }
        Err(error) => state.cluster.message = error,
    }
    iced::Task::none()
}

fn apply_decision_committed(
    state: &mut State,
    serial: u64,
    result: Delivery<Result<mneme_desktop::model::cluster::review::EdgeDecisionOutcome, String>>,
) -> iced::Task<Message> {
    if serial != state.cluster.commit_serial {
        return iced::Task::none();
    }
    state.cluster.commit_in_flight = false;
    let Some(outcome) = result.take() else {
        return iced::Task::none();
    };
    match outcome {
        Ok(outcome) => apply_decision_outcome(state, outcome),
        Err(error) => {
            state.cluster.message = error;
            iced::Task::none()
        }
    }
}

fn apply_decision_outcome(
    state: &mut State,
    outcome: mneme_desktop::model::cluster::review::EdgeDecisionOutcome,
) -> iced::Task<Message> {
    state.cluster.rationale.clear();
    state.cluster.blocker_id.clear();
    state.cluster.message = outcome.status_message.clone();
    state.message = outcome.status_message;
    load_graph(state)
}

fn next_graph_serial(panel: &mut Panel) -> u64 {
    panel.graph_serial = panel.graph_serial.saturating_add(1);
    panel.graph_serial
}

fn next_inspect_serial(panel: &mut Panel) -> u64 {
    panel.inspect_serial = panel.inspect_serial.saturating_add(1);
    panel.inspect_serial
}

fn next_commit_serial(panel: &mut Panel) -> u64 {
    panel.commit_serial = panel.commit_serial.saturating_add(1);
    panel.commit_serial
}

fn load_graph(state: &mut State) -> iced::Task<Message> {
    state.cluster.filter_pending = None;
    if state.vault.is_none() {
        state.cluster.message = "open a workspace to explore the cluster graph".to_owned();
        return iced::Task::none();
    }
    let serial = next_graph_serial(&mut state.cluster);
    state.cluster.graph_loading = true;
    let dispatch = state.work.dispatch;
    dispatch.dispatch_with(state, serial, load_graph_inline, load_graph_background)
}

fn load_graph_inline(state: &mut State, serial: u64) -> iced::Task<Message> {
    let Some(vault) = state.vault.as_ref() else {
        return iced::Task::none();
    };
    let outcome = vault
        .cluster_graph(&state.cluster.query)
        .map_err(|err| err.to_string());
    update(state, Action::Loaded(serial, Delivery::new(outcome)))
}

fn load_graph_background(state: &mut State, serial: u64) -> iced::Task<Message> {
    let Some(vault) = state.vault.clone() else {
        return iced::Task::none();
    };
    let query = state.cluster.query.clone();
    iced::Task::perform(
        async move { vault.cluster_graph(&query).map_err(|err| err.to_string()) },
        move |outcome| Message::Cluster(Action::Loaded(serial, Delivery::new(outcome))),
    )
}

fn select_node(state: &mut State, node_id: mneme_core::RecordId) -> iced::Task<Message> {
    if state.vault.is_none() || state.cluster.graph.is_none() {
        return iced::Task::none();
    }
    state.cluster.selection = Some(mneme_desktop::notes::cluster::CanvasTarget::Node(node_id));
    let serial = next_inspect_serial(&mut state.cluster);
    inspect_node(state, serial, node_id)
}

fn inspect_node(
    state: &mut State,
    serial: u64,
    node_id: mneme_core::RecordId,
) -> iced::Task<Message> {
    let dispatch = state.work.dispatch;
    dispatch.dispatch_with(
        state,
        (serial, node_id),
        |state, capture| inspect_node_inline(state, capture.0, capture.1),
        |state, capture| inspect_node_background(state, capture.0, capture.1),
    )
}

fn inspect_node_inline(
    state: &mut State,
    serial: u64,
    node_id: mneme_core::RecordId,
) -> iced::Task<Message> {
    let Some(vault) = state.vault.as_ref() else {
        return iced::Task::none();
    };
    let Some(graph) = state.cluster.graph.as_ref() else {
        return iced::Task::none();
    };
    let outcome = vault
        .inspect_cluster_node(graph, node_id)
        .map_err(|err| err.to_string());
    update(state, Action::NodeInspected(serial, Delivery::new(outcome)))
}

fn inspect_node_background(
    state: &mut State,
    serial: u64,
    node_id: mneme_core::RecordId,
) -> iced::Task<Message> {
    let Some(vault) = state.vault.clone() else {
        return iced::Task::none();
    };
    let Some(graph) = state.cluster.graph.clone() else {
        return iced::Task::none();
    };
    iced::Task::perform(
        async move {
            vault
                .inspect_cluster_node(&graph, node_id)
                .map_err(|err| err.to_string())
        },
        move |outcome| Message::Cluster(Action::NodeInspected(serial, Delivery::new(outcome))),
    )
}

fn select_edge(state: &mut State, edge_id: mneme_core::RecordId) -> iced::Task<Message> {
    if state.vault.is_none() || state.cluster.graph.is_none() {
        return iced::Task::none();
    }
    state.cluster.selection = Some(mneme_desktop::notes::cluster::CanvasTarget::Edge(edge_id));
    let serial = next_inspect_serial(&mut state.cluster);
    inspect_edge(state, serial, edge_id)
}

fn inspect_edge(
    state: &mut State,
    serial: u64,
    edge_id: mneme_core::RecordId,
) -> iced::Task<Message> {
    let dispatch = state.work.dispatch;
    dispatch.dispatch_with(
        state,
        (serial, edge_id),
        |state, capture| inspect_edge_inline(state, capture.0, capture.1),
        |state, capture| inspect_edge_background(state, capture.0, capture.1),
    )
}

fn inspect_edge_inline(
    state: &mut State,
    serial: u64,
    edge_id: mneme_core::RecordId,
) -> iced::Task<Message> {
    let Some(vault) = state.vault.as_ref() else {
        return iced::Task::none();
    };
    let Some(graph) = state.cluster.graph.as_ref() else {
        return iced::Task::none();
    };
    let outcome = vault
        .inspect_cluster_edge(graph, edge_id)
        .map_err(|err| err.to_string());
    update(state, Action::EdgeInspected(serial, Delivery::new(outcome)))
}

fn inspect_edge_background(
    state: &mut State,
    serial: u64,
    edge_id: mneme_core::RecordId,
) -> iced::Task<Message> {
    let Some(vault) = state.vault.clone() else {
        return iced::Task::none();
    };
    let Some(graph) = state.cluster.graph.clone() else {
        return iced::Task::none();
    };
    iced::Task::perform(
        async move {
            vault
                .inspect_cluster_edge(&graph, edge_id)
                .map_err(|err| err.to_string())
        },
        move |outcome| Message::Cluster(Action::EdgeInspected(serial, Delivery::new(outcome))),
    )
}

fn commit_edge_decision(
    state: &mut State,
    decision: mneme_desktop::model::cluster::review::EdgeDecisionKind,
) -> iced::Task<Message> {
    if state.cluster.commit_in_flight {
        state.cluster.message = "wait for the current edge decision to finish".to_owned();
        return iced::Task::none();
    }
    if state.vault.is_none() {
        state.cluster.message = "no workspace is open".to_owned();
        return iced::Task::none();
    }
    let request = match edge_decision_request(state, decision) {
        Ok(request) => request,
        Err(message) => {
            state.cluster.message = message.to_owned();
            return iced::Task::none();
        }
    };
    // Dispatch requires an idle commit slot and carries the requested decision.
    debug_assert!(!state.cluster.commit_in_flight);
    debug_assert_eq!(request.decision, decision);
    let serial = next_commit_serial(&mut state.cluster);
    state.cluster.commit_in_flight = true;
    dispatch_decision(state, serial, request)
}

fn edge_decision_request(
    state: &State,
    decision: mneme_desktop::model::cluster::review::EdgeDecisionKind,
) -> Result<mneme_desktop::model::cluster::review::EdgeDecisionRequest, &'static str> {
    let Some(inspector) = state.cluster.edge_inspector.as_ref() else {
        return Err("select a proposed edge before deciding");
    };
    if inspector.edge.status != mneme_desktop::model::cluster::EdgeEpistemicStatus::Proposed {
        return Err("only proposed edges can be accepted or rejected");
    }
    Ok(mneme_desktop::model::cluster::review::EdgeDecisionRequest {
        edge: inspector.edge.canonical,
        expected_revision: inspector.edge.revision,
        base: inspector.metadata.clone(),
        decision,
        rationale: state.cluster.rationale.clone(),
        blocker_id: Some(state.cluster.blocker_id.clone()),
    })
}

fn dispatch_decision(
    state: &mut State,
    serial: u64,
    request: mneme_desktop::model::cluster::review::EdgeDecisionRequest,
) -> iced::Task<Message> {
    let dispatch = state.work.dispatch;
    dispatch.dispatch_with(
        state,
        request,
        |state, request| commit_decision_inline(state, serial, request),
        |state, request| commit_decision_background(state, serial, request),
    )
}

fn commit_decision_inline(
    state: &mut State,
    serial: u64,
    request: mneme_desktop::model::cluster::review::EdgeDecisionRequest,
) -> iced::Task<Message> {
    let Some(vault) = state.vault.as_ref() else {
        return iced::Task::none();
    };
    let outcome = vault
        .decide_cluster_edge(&request)
        .map_err(|err| err.to_string());
    update(
        state,
        Action::DecisionCommitted(serial, Delivery::new(outcome)),
    )
}

fn commit_decision_background(
    state: &mut State,
    serial: u64,
    request: mneme_desktop::model::cluster::review::EdgeDecisionRequest,
) -> iced::Task<Message> {
    let Some(vault) = state.vault.clone() else {
        return iced::Task::none();
    };
    iced::Task::perform(
        async move {
            vault
                .decide_cluster_edge(&request)
                .map_err(|err| err.to_string())
        },
        move |outcome| Message::Cluster(Action::DecisionCommitted(serial, Delivery::new(outcome))),
    )
}

fn step_selection(state: &mut State, forward: bool) -> iced::Task<Message> {
    let Some(graph) = state.cluster.graph.as_ref() else {
        state.cluster.message = "no cluster graph loaded".to_owned();
        return iced::Task::none();
    };
    if state.cluster.query.mode == mneme_desktop::model::cluster::surface::ExplorerMode::Proposals
        && let Some(edge_id) = stepped_proposed_edge(graph, state.cluster.selection, forward)
    {
        return select_edge(state, edge_id);
    }
    let Some(node_id) = stepped_node(graph, state.cluster.selection, forward) else {
        return iced::Task::none();
    };
    select_node(state, node_id)
}

fn stepped_proposed_edge(
    graph: &mneme_desktop::model::cluster::surface::ExplorerGraph,
    selection: Option<mneme_desktop::notes::cluster::CanvasTarget>,
    forward: bool,
) -> Option<mneme_core::RecordId> {
    let current = match selection {
        Some(mneme_desktop::notes::cluster::CanvasTarget::Edge(id)) => Some(id),
        _ => None,
    };
    step_proposal(
        proposed_edges(graph).map(|edge| edge.canonical),
        current,
        forward,
    )
}

fn step_proposal(
    mut ids: impl Iterator<Item = mneme_core::RecordId>,
    current: Option<mneme_core::RecordId>,
    forward: bool,
) -> Option<mneme_core::RecordId> {
    let first = ids.next()?;
    if forward {
        if current.is_some_and(|selected| first == selected || ids.any(|id| id == selected)) {
            return ids.next().or(Some(first));
        }
        return Some(first);
    }
    // A selection of the first proposal wraps to the last, even if its ID recurs.
    let current = current.filter(|id| *id != first);
    let mut previous = first;
    for id in ids {
        if Some(id) == current {
            break;
        }
        previous = id;
    }
    Some(previous)
}

#[cfg(test)]
#[test]
fn proposal_step_preserves_wraparound_and_first_matching_id() {
    let first = mneme_core::RecordId::from_bytes([1; 16]);
    let second = mneme_core::RecordId::from_bytes([2; 16]);
    let third = mneme_core::RecordId::from_bytes([3; 16]);
    let missing = mneme_core::RecordId::from_bytes([4; 16]);
    let ids = [first, second, first, third];
    for (cursor, next, previous) in [
        (None, first, third),
        (Some(missing), first, third),
        (Some(first), second, third),
        (Some(second), first, first),
        (Some(third), first, first),
    ] {
        assert_eq!(step_proposal(ids.into_iter(), cursor, true), Some(next));
        assert_eq!(
            step_proposal(ids.into_iter(), cursor, false),
            Some(previous)
        );
    }
    assert_eq!(step_proposal(std::iter::empty(), None, true), None);
    assert_eq!(step_proposal(std::iter::empty(), None, false), None);
}

fn stepped_node(
    graph: &mneme_desktop::model::cluster::surface::ExplorerGraph,
    selection: Option<mneme_desktop::notes::cluster::CanvasTarget>,
    forward: bool,
) -> Option<mneme_core::RecordId> {
    let current = match selection {
        Some(mneme_desktop::notes::cluster::CanvasTarget::Node(id)) => {
            graph.nodes.iter().position(|node| node.canonical == id)
        }
        _ => None,
    };
    let next = stepped_index(current, graph.nodes.len(), forward)?;
    graph.nodes.get(next).map(|node| node.canonical)
}

fn stepped_index(current: Option<usize>, count: usize, forward: bool) -> Option<usize> {
    if count == 0 {
        return None;
    }
    match (current, forward) {
        (Some(index), true) => Some(index.saturating_add(1).rem_euclid(count)),
        (Some(index), false) => Some(
            index
                .saturating_add(count)
                .saturating_sub(1)
                .rem_euclid(count),
        ),
        (None, true) => Some(0),
        (None, false) => Some(count.saturating_sub(1)),
    }
}
