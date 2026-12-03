//! Interactive graph & cluster explorer panel for the desktop shell.
//!
//! Backed by `mneme_desktop::model::cluster` (SQLite metadata projection +
//! targeted single-record provenance reads). Respects `LoadDispatch::Inline`
//! for deterministic tests and `LoadDispatch::Background` for non-blocking UI.

use super::*;

/// Delay after typing in the cluster filter before reloading the SQLite graph.
pub(super) const FILTER_DEBOUNCE: std::time::Duration = std::time::Duration::from_millis(180);
/// Timer cadence while a debounced cluster filter reload is waiting.
pub(super) const FILTER_TICK: std::time::Duration = std::time::Duration::from_millis(45);

#[derive(Default)]
pub(super) struct Panel {
    pub(super) query: mneme_desktop::model::cluster::ClusterQuery,
    pub(super) graph: Option<mneme_desktop::model::cluster::ClusterGraph>,
    pub(super) selection: Option<mneme_desktop::notes::cluster::CanvasTarget>,
    pub(super) hover: Option<mneme_desktop::notes::cluster::CanvasTarget>,
    pub(super) node_inspector: Option<mneme_desktop::model::cluster::ClusterNodeInspector>,
    pub(super) edge_inspector: Option<mneme_desktop::model::cluster::ClusterEdgeInspector>,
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
pub(in crate::shell::desktop) enum Action {
    Open,
    Reload,
    SetMode(mneme_desktop::model::cluster::ClusterMode),
    SetGrouping(mneme_desktop::model::cluster::ClusterGrouping),
    SetEpistemic(mneme_desktop::model::cluster::EpistemicFilter),
    SetDepth(u32),
    FilterText(String),
    FilterTick(std::time::Instant),
    RelationType(Option<String>),
    ToggleClusterFilter(String),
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
        Delivery<Result<mneme_desktop::model::cluster::ClusterGraph, String>>,
    ),
    NodeInspected(
        u64,
        Delivery<Result<mneme_desktop::model::cluster::ClusterNodeInspector, String>>,
    ),
    EdgeInspected(
        u64,
        Delivery<Result<mneme_desktop::model::cluster::ClusterEdgeInspector, String>>,
    ),
    DecisionCommitted(
        u64,
        Delivery<Result<mneme_desktop::model::cluster::EdgeDecisionOutcome, String>>,
    ),
}

pub(super) fn update(state: &mut State, action: Action) -> iced::Task<Message> {
    match action {
        Action::Open => {
            state.navigation.link_graph = Some(navigation::GraphScope::Cluster);
            state.navigation.is_inbox_open = false;
            state.navigation.picker = None;
            load_graph(state)
        }
        Action::Reload => load_graph(state),
        Action::SetMode(mode) => {
            state.cluster.query.mode = mode;
            load_graph(state)
        }
        Action::SetGrouping(grouping) => {
            state.cluster.query.grouping = grouping;
            load_graph(state)
        }
        Action::SetEpistemic(epistemic) => {
            state.cluster.query.epistemic = epistemic;
            load_graph(state)
        }
        Action::SetDepth(depth) => {
            state.cluster.query.depth =
                depth.clamp(1, mneme_desktop::model::cluster::CLUSTER_MAX_DEPTH);
            load_graph(state)
        }
        Action::FilterText(text) => {
            state.cluster.query.filter_text = text;
            state.cluster.filter_serial = state.cluster.filter_serial.saturating_add(1);
            let serial = state.cluster.filter_serial;
            state.cluster.filter_pending = Some((serial, None));
            iced::Task::none()
        }
        Action::FilterTick(now) => {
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
        Action::RelationType(rel) => {
            state.cluster.query.relation_type = rel;
            load_graph(state)
        }
        Action::ToggleClusterFilter(name) => {
            if state.cluster.query.cluster_filter.as_deref() == Some(name.as_str()) {
                state.cluster.query.cluster_filter = None;
            } else {
                state.cluster.query.cluster_filter = Some(name);
            }
            load_graph(state)
        }
        Action::ClearFilters => {
            let mode = state.cluster.query.mode;
            let grouping = state.cluster.query.grouping;
            state.cluster.query = mneme_desktop::model::cluster::ClusterQuery {
                mode,
                grouping,
                ..Default::default()
            };
            load_graph(state)
        }
        Action::SelectNode(node_id) => select_node(state, node_id),
        Action::SelectEdge(edge_id) => select_edge(state, edge_id),
        Action::ClearSelection => {
            let _ = next_inspect_serial(&mut state.cluster);
            state.cluster.selection = None;
            state.cluster.node_inspector = None;
            state.cluster.edge_inspector = None;
            iced::Task::none()
        }
        Action::CenterOnNode(node_id) => {
            state.cluster.query.center = Some(node_id);
            state.cluster.query.mode = mneme_desktop::model::cluster::ClusterMode::Neighborhood;
            load_graph(state)
        }
        Action::Hover(target) => {
            state.cluster.hover = target;
            iced::Task::none()
        }
        Action::JumpToDocument(document) => {
            state.navigation.link_graph = None;
            open_note(state, document)
        }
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
            mneme_desktop::model::cluster::EdgeDecisionKind::Accept,
        ),
        Action::RejectEdge => commit_edge_decision(
            state,
            mneme_desktop::model::cluster::EdgeDecisionKind::Reject,
        ),
        Action::StepSelection(forward) => step_selection(state, forward),
        Action::Loaded(serial, result) => {
            if serial != state.cluster.graph_serial {
                return iced::Task::none();
            }
            state.cluster.graph_loading = false;
            let Some(outcome) = result.take() else {
                return iced::Task::none();
            };
            match outcome {
                Ok(graph) => {
                    let selection = state.cluster.selection.filter(|target| match target {
                        mneme_desktop::notes::cluster::CanvasTarget::Node(id) => {
                            graph.nodes.iter().any(|node| node.canonical == *id)
                        }
                        mneme_desktop::notes::cluster::CanvasTarget::Edge(id) => {
                            graph.edges.iter().any(|edge| edge.canonical == *id)
                        }
                    });
                    state.cluster.selection = selection;
                    if selection.is_none() {
                        let _ = next_inspect_serial(&mut state.cluster);
                        state.cluster.node_inspector = None;
                        state.cluster.edge_inspector = None;
                    }
                    state.cluster.graph = Some(graph);
                    state.cluster.message.clear();
                    match selection {
                        Some(mneme_desktop::notes::cluster::CanvasTarget::Node(id)) => {
                            return select_node(state, id);
                        }
                        Some(mneme_desktop::notes::cluster::CanvasTarget::Edge(id)) => {
                            return select_edge(state, id);
                        }
                        None => {}
                    }
                }
                Err(error) => {
                    let _ = next_inspect_serial(&mut state.cluster);
                    state.cluster.graph = None;
                    state.cluster.selection = None;
                    state.cluster.node_inspector = None;
                    state.cluster.edge_inspector = None;
                    state.cluster.message = error;
                }
            }
            iced::Task::none()
        }
        Action::NodeInspected(serial, result) => {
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
                Err(error) => {
                    state.cluster.message = error;
                }
            }
            iced::Task::none()
        }
        Action::EdgeInspected(serial, result) => {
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
                Err(error) => {
                    state.cluster.message = error;
                }
            }
            iced::Task::none()
        }
        Action::DecisionCommitted(serial, result) => {
            if serial != state.cluster.commit_serial {
                return iced::Task::none();
            }
            state.cluster.commit_in_flight = false;
            let Some(outcome) = result.take() else {
                return iced::Task::none();
            };
            match outcome {
                Ok(outcome) => {
                    state.cluster.rationale.clear();
                    state.cluster.blocker_id.clear();
                    state.cluster.message = outcome.status_message.clone();
                    state.message = outcome.status_message;
                    return load_graph(state);
                }
                Err(error) => {
                    state.cluster.message = error;
                }
            }
            iced::Task::none()
        }
    }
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
    let Some(vault) = state.vault.clone() else {
        state.cluster.message = "open a workspace to explore the cluster graph".to_owned();
        return iced::Task::none();
    };
    let serial = next_graph_serial(&mut state.cluster);
    let query = state.cluster.query.clone();
    state.cluster.graph_loading = true;
    match state.work.dispatch {
        LoadDispatch::Inline => {
            let outcome = vault.cluster_graph(&query).map_err(|err| err.to_string());
            update(state, Action::Loaded(serial, Delivery::new(outcome)))
        }
        LoadDispatch::Background => iced::Task::perform(
            async move { vault.cluster_graph(&query).map_err(|err| err.to_string()) },
            move |outcome| Message::Cluster(Action::Loaded(serial, Delivery::new(outcome))),
        ),
    }
}

fn select_node(state: &mut State, node_id: mneme_core::RecordId) -> iced::Task<Message> {
    let (Some(vault), Some(graph)) = (state.vault.clone(), state.cluster.graph.clone()) else {
        return iced::Task::none();
    };
    state.cluster.selection = Some(mneme_desktop::notes::cluster::CanvasTarget::Node(node_id));
    let serial = next_inspect_serial(&mut state.cluster);
    match state.work.dispatch {
        LoadDispatch::Inline => {
            let outcome = vault
                .inspect_cluster_node(&graph, node_id)
                .map_err(|err| err.to_string());
            update(state, Action::NodeInspected(serial, Delivery::new(outcome)))
        }
        LoadDispatch::Background => iced::Task::perform(
            async move {
                vault
                    .inspect_cluster_node(&graph, node_id)
                    .map_err(|err| err.to_string())
            },
            move |outcome| Message::Cluster(Action::NodeInspected(serial, Delivery::new(outcome))),
        ),
    }
}

fn select_edge(state: &mut State, edge_id: mneme_core::RecordId) -> iced::Task<Message> {
    let (Some(vault), Some(graph)) = (state.vault.clone(), state.cluster.graph.clone()) else {
        return iced::Task::none();
    };
    state.cluster.selection = Some(mneme_desktop::notes::cluster::CanvasTarget::Edge(edge_id));
    let serial = next_inspect_serial(&mut state.cluster);
    match state.work.dispatch {
        LoadDispatch::Inline => {
            let outcome = vault
                .inspect_cluster_edge(&graph, edge_id)
                .map_err(|err| err.to_string());
            update(state, Action::EdgeInspected(serial, Delivery::new(outcome)))
        }
        LoadDispatch::Background => iced::Task::perform(
            async move {
                vault
                    .inspect_cluster_edge(&graph, edge_id)
                    .map_err(|err| err.to_string())
            },
            move |outcome| Message::Cluster(Action::EdgeInspected(serial, Delivery::new(outcome))),
        ),
    }
}

fn commit_edge_decision(
    state: &mut State,
    decision: mneme_desktop::model::cluster::EdgeDecisionKind,
) -> iced::Task<Message> {
    if state.cluster.commit_in_flight {
        state.cluster.message = "wait for the current edge decision to finish".to_owned();
        return iced::Task::none();
    }
    let Some(vault) = state.vault.clone() else {
        state.cluster.message = "no workspace is open".to_owned();
        return iced::Task::none();
    };
    let Some(inspector) = state.cluster.edge_inspector.as_ref() else {
        state.cluster.message = "select a proposed edge before deciding".to_owned();
        return iced::Task::none();
    };
    if inspector.edge.status != mneme_desktop::model::cluster::EdgeEpistemicStatus::Proposed {
        state.cluster.message = "only proposed edges can be accepted or rejected".to_owned();
        return iced::Task::none();
    }
    let request = mneme_desktop::model::cluster::EdgeDecisionRequest {
        edge: inspector.edge.canonical,
        expected_revision: inspector.edge.revision,
        base: inspector.metadata.clone(),
        decision,
        rationale: state.cluster.rationale.clone(),
        blocker_id: Some(state.cluster.blocker_id.clone()),
    };
    let serial = next_commit_serial(&mut state.cluster);
    state.cluster.commit_in_flight = true;
    match state.work.dispatch {
        LoadDispatch::Inline => {
            let outcome = vault
                .decide_cluster_edge(&request)
                .map_err(|err| err.to_string());
            update(
                state,
                Action::DecisionCommitted(serial, Delivery::new(outcome)),
            )
        }
        LoadDispatch::Background => iced::Task::perform(
            async move {
                vault
                    .decide_cluster_edge(&request)
                    .map_err(|err| err.to_string())
            },
            move |outcome| {
                Message::Cluster(Action::DecisionCommitted(serial, Delivery::new(outcome)))
            },
        ),
    }
}

fn step_selection(state: &mut State, forward: bool) -> iced::Task<Message> {
    let Some(graph) = state.cluster.graph.as_ref() else {
        state.cluster.message = "no cluster graph loaded".to_owned();
        return iced::Task::none();
    };
    if state.cluster.query.mode == mneme_desktop::model::cluster::ClusterMode::Proposals {
        let proposed_edges: Vec<mneme_core::RecordId> = graph
            .edges
            .iter()
            .filter(|edge| {
                edge.status == mneme_desktop::model::cluster::EdgeEpistemicStatus::Proposed
            })
            .map(|edge| edge.canonical)
            .collect();
        if !proposed_edges.is_empty() {
            let current_idx = match state.cluster.selection {
                Some(mneme_desktop::notes::cluster::CanvasTarget::Edge(id)) => {
                    proposed_edges.iter().position(|candidate| *candidate == id)
                }
                _ => None,
            };
            let next_idx = match (current_idx, forward) {
                (Some(idx), true) => idx.saturating_add(1).rem_euclid(proposed_edges.len()),
                (Some(idx), false) => idx
                    .saturating_add(proposed_edges.len())
                    .saturating_sub(1)
                    .rem_euclid(proposed_edges.len()),
                (None, true) => 0,
                (None, false) => proposed_edges.len().saturating_sub(1),
            };
            let edge_id = proposed_edges[next_idx];
            return select_edge(state, edge_id);
        }
    }
    if graph.nodes.is_empty() {
        return iced::Task::none();
    }
    let current_idx = match state.cluster.selection {
        Some(mneme_desktop::notes::cluster::CanvasTarget::Node(id)) => {
            graph.nodes.iter().position(|node| node.canonical == id)
        }
        _ => None,
    };
    let next_idx = match (current_idx, forward) {
        (Some(idx), true) => idx.saturating_add(1).rem_euclid(graph.nodes.len()),
        (Some(idx), false) => idx
            .saturating_add(graph.nodes.len())
            .saturating_sub(1)
            .rem_euclid(graph.nodes.len()),
        (None, true) => 0,
        (None, false) => graph.nodes.len().saturating_sub(1),
    };
    let node_id = graph.nodes[next_idx].canonical;
    select_node(state, node_id)
}

/// Render the interactive graph & cluster explorer body inside `graph_pane`.
pub(super) fn view(state: &State) -> iced::Element<'_, Message> {
    let controls = controls_panel(state);
    let body = match state.cluster.graph.as_ref() {
        Some(graph) if !graph.nodes.is_empty() => workspace_body(state, graph),
        Some(_) => iced::widget::text("No entities or relations match the current filter.")
            .size(mneme_desktop::design::TEXT_SM)
            .style(mneme_desktop::design::muted_text)
            .into(),
        None => iced::widget::text(if state.cluster.message.is_empty() {
            "Loading bounded metadata projection …"
        } else {
            &state.cluster.message
        })
        .size(mneme_desktop::design::TEXT_SM)
        .style(mneme_desktop::design::muted_text)
        .into(),
    };
    iced::widget::column![controls, body]
        .spacing(mneme_desktop::design::SPACE_SM)
        .height(iced::Length::Fill)
        .into()
}

pub(super) fn summary_text(state: &State) -> String {
    match state.cluster.graph.as_ref() {
        Some(graph) if state.cluster.commit_in_flight => {
            format!("{} · committing decision …", graph.coverage_label())
        }
        Some(graph) if state.cluster.graph_loading => {
            format!("{} · reloading …", graph.coverage_label())
        }
        Some(graph) => graph.coverage_label(),
        None if state.cluster.graph_loading => "Querying SQLite metadata projection …".to_owned(),
        None => "Bounded SQLite metadata projection".to_owned(),
    }
}

fn controls_panel(state: &State) -> iced::Element<'_, Message> {
    let query = &state.cluster.query;
    let choice = |label: String, is_chosen: bool, action: Action| {
        iced::widget::button(iced::widget::text(label).size(mneme_desktop::design::TEXT_XS))
            .padding([3, 8])
            .style(mneme_desktop::design::selectable(if is_chosen {
                mneme_desktop::design::Selected::Yes
            } else {
                mneme_desktop::design::Selected::No
            }))
            .on_press(Message::Cluster(action))
    };

    let mut row = iced::widget::row![
        iced::widget::text_input(
            "Search: label, type:paper, rel:lexically_similar, status:proposed",
            &query.filter_text,
        )
        .id(FOCUS_CLUSTER_FILTER)
        .on_input(|val| Message::Cluster(Action::FilterText(val)))
        .on_submit(Message::Cluster(Action::Reload))
        .size(mneme_desktop::design::TEXT_SM)
        .style(mneme_desktop::design::text_input_style)
        .width(iced::Length::Fixed(270.0)),
    ]
    .spacing(mneme_desktop::design::SPACE_XS)
    .align_y(iced::Alignment::Center);

    for (label, mode) in [
        (
            "Clusters",
            mneme_desktop::model::cluster::ClusterMode::Clusters,
        ),
        (
            "Neighborhood",
            mneme_desktop::model::cluster::ClusterMode::Neighborhood,
        ),
        (
            "Proposals",
            mneme_desktop::model::cluster::ClusterMode::Proposals,
        ),
    ] {
        row = row.push(choice(
            label.to_owned(),
            query.mode == mode,
            Action::SetMode(mode),
        ));
    }

    for (label, grouping) in [
        (
            "Group: cluster",
            mneme_desktop::model::cluster::ClusterGrouping::Component,
        ),
        (
            "Group: type",
            mneme_desktop::model::cluster::ClusterGrouping::EntityType,
        ),
        (
            "Group: relation",
            mneme_desktop::model::cluster::ClusterGrouping::RelationKind,
        ),
    ] {
        row = row.push(choice(
            label.to_owned(),
            query.grouping == grouping,
            Action::SetGrouping(grouping),
        ));
    }

    for (label, filter) in [
        (
            "All active",
            mneme_desktop::model::cluster::EpistemicFilter::AllActive,
        ),
        (
            "Proposed only",
            mneme_desktop::model::cluster::EpistemicFilter::ProposedOnly,
        ),
        (
            "Accepted only",
            mneme_desktop::model::cluster::EpistemicFilter::AcceptedOnly,
        ),
        (
            "+ Rejected",
            mneme_desktop::model::cluster::EpistemicFilter::IncludeRejected,
        ),
    ] {
        row = row.push(choice(
            label.to_owned(),
            query.epistemic == filter,
            Action::SetEpistemic(filter),
        ));
    }

    if query.mode == mneme_desktop::model::cluster::ClusterMode::Neighborhood {
        for depth in 1..=4_u32 {
            row = row.push(choice(
                format!("{depth} hop{}", if depth == 1 { "" } else { "s" }),
                query.depth == depth,
                Action::SetDepth(depth),
            ));
        }
    }

    row = row.push(
        iced::widget::button(iced::widget::text("Clear").size(mneme_desktop::design::TEXT_XS))
            .padding([3, 8])
            .style(mneme_desktop::design::ghost_button)
            .on_press(Message::Cluster(Action::ClearFilters)),
    );

    let mut col = iced::widget::column![row.wrap()].spacing(mneme_desktop::design::SPACE_XS);
    if let Some(graph) = state.cluster.graph.as_ref() {
        if !graph.available_relation_types.is_empty() {
            let mut rel_row = iced::widget::row![choice(
                "All relations".to_owned(),
                query.relation_type.is_none(),
                Action::RelationType(None),
            )]
            .spacing(mneme_desktop::design::SPACE_XS);
            for rel_type in graph.available_relation_types.iter().take(10) {
                rel_row = rel_row.push(choice(
                    rel_type.clone(),
                    query.relation_type.as_deref() == Some(rel_type.as_str()),
                    Action::RelationType(Some(rel_type.clone())),
                ));
            }
            col = col.push(rel_row.wrap());
        }
        if let Some(legend) = legend_panel(state, graph) {
            col = col.push(legend);
        }
    }
    if !state.cluster.message.is_empty() {
        col = col.push(
            iced::widget::text(&state.cluster.message)
                .size(mneme_desktop::design::TEXT_XS)
                .style(mneme_desktop::design::muted_text),
        );
    }
    col.into()
}

fn legend_panel<'a>(
    state: &'a State,
    graph: &'a mneme_desktop::model::cluster::ClusterGraph,
) -> Option<iced::Element<'a, Message>> {
    let entries = mneme_desktop::notes::cluster::legend(graph);
    if entries.is_empty() {
        return None;
    }
    let mut row = iced::widget::row![
        iced::widget::text("Solid = accepted · Dashed = proposed")
            .size(mneme_desktop::design::TEXT_XS)
            .style(mneme_desktop::design::faint_text),
    ]
    .spacing(mneme_desktop::design::SPACE_SM)
    .align_y(iced::Alignment::Center);

    for (name, color, nodes, proposed, _) in entries.iter().take(10) {
        let is_active = state.cluster.query.cluster_filter.as_deref() == Some(name.as_str());
        let label = if *proposed > 0 {
            format!("{name} ({nodes}, {proposed}p)")
        } else {
            format!("{name} ({nodes})")
        };
        row = row.push(
            iced::widget::button(
                iced::widget::rich_text([
                    iced::widget::text::Span::<'static, String>::new("● ").color(*color),
                    iced::widget::text::Span::new(label),
                ])
                .size(mneme_desktop::design::TEXT_XS),
            )
            .padding([2, 6])
            .style(mneme_desktop::design::selectable(if is_active {
                mneme_desktop::design::Selected::Yes
            } else {
                mneme_desktop::design::Selected::No
            }))
            .on_press(Message::Cluster(Action::ToggleClusterFilter(name.clone()))),
        );
    }
    Some(row.wrap().into())
}

fn workspace_body<'a>(
    state: &'a State,
    graph: &'a mneme_desktop::model::cluster::ClusterGraph,
) -> iced::Element<'a, Message> {
    let canvas: iced::Element<'a, Message> = iced::widget::canvas(
        mneme_desktop::notes::cluster::Canvas::new(
            graph,
            state.cluster.selection,
            |id| Message::Cluster(Action::SelectNode(id)),
            |id| Message::Cluster(Action::SelectEdge(id)),
        )
        .on_hover(|target| Message::Cluster(Action::Hover(target))),
    )
    .width(iced::Length::Fill)
    .height(iced::Length::Fill)
    .into();

    let hover_badge: iced::Element<'a, Message> = match state.cluster.hover {
        Some(mneme_desktop::notes::cluster::CanvasTarget::Node(id)) => {
            if let Some(node) = graph.nodes.iter().find(|n| n.canonical == id) {
                iced::widget::container(
                    iced::widget::text(format!(
                        "{} · {} · {}",
                        node.label, node.entity_type, node.cluster
                    ))
                    .size(mneme_desktop::design::TEXT_XS),
                )
                .padding([6, 10])
                .style(mneme_desktop::design::card)
                .into()
            } else {
                iced::widget::space().into()
            }
        }
        Some(mneme_desktop::notes::cluster::CanvasTarget::Edge(id)) => {
            if let Some(edge) = graph.edges.iter().find(|e| e.canonical == id) {
                iced::widget::container(
                    iced::widget::text(format!(
                        "{} · {} · {}",
                        edge.relation_type,
                        edge.status.label(),
                        edge.summary
                    ))
                    .size(mneme_desktop::design::TEXT_XS),
                )
                .padding([6, 10])
                .style(mneme_desktop::design::card)
                .into()
            } else {
                iced::widget::space().into()
            }
        }
        None => iced::widget::space().into(),
    };

    let corner = iced::widget::container(hover_badge)
        .width(iced::Length::Fill)
        .align_x(iced::alignment::Horizontal::Right)
        .padding(mneme_desktop::design::SPACE_SM);

    let canvas_stack = iced::widget::stack![canvas, corner]
        .width(iced::Length::Fill)
        .height(iced::Length::Fill);

    let inspector = side_inspector(state, graph);
    iced::widget::row![canvas_stack, inspector]
        .spacing(mneme_desktop::design::SPACE_MD)
        .height(iced::Length::Fill)
        .into()
}

fn side_inspector<'a>(
    state: &'a State,
    graph: &'a mneme_desktop::model::cluster::ClusterGraph,
) -> iced::Element<'a, Message> {
    let inner: iced::Element<'a, Message> =
        if let Some(edge_insp) = state.cluster.edge_inspector.as_ref() {
            edge_inspector_view(state, edge_insp)
        } else if let Some(node_insp) = state.cluster.node_inspector.as_ref() {
            node_inspector_view(node_insp)
        } else {
            queue_overview(graph)
        };

    iced::widget::container(
        iced::widget::scrollable(inner)
            .style(mneme_desktop::design::scrollable_style)
            .height(iced::Length::Fill),
    )
    .width(iced::Length::Fixed(340.0))
    .height(iced::Length::Fill)
    .padding(mneme_desktop::design::SPACE_MD)
    .style(mneme_desktop::design::card)
    .into()
}

fn queue_overview(
    graph: &mneme_desktop::model::cluster::ClusterGraph,
) -> iced::Element<'_, Message> {
    let proposed: Vec<&mneme_desktop::model::cluster::ClusterEdge> = graph
        .edges
        .iter()
        .filter(|edge| edge.status == mneme_desktop::model::cluster::EdgeEpistemicStatus::Proposed)
        .collect();
    let label_of = |id: mneme_core::RecordId| -> String {
        graph
            .nodes
            .iter()
            .find(|n| n.canonical == id)
            .map_or_else(|| id.to_string(), |n| n.label.clone())
    };
    let mut col = iced::widget::column![
        iced::widget::text("Inspector")
            .size(mneme_desktop::design::TEXT_MD)
            .font(views::bold_font()),
        iced::widget::text(
            "Click any node or edge on the canvas. Dashed edges are proposed and require explicit review.",
        )
        .size(mneme_desktop::design::TEXT_XS)
        .style(mneme_desktop::design::muted_text),
    ]
    .spacing(mneme_desktop::design::SPACE_SM);

    if proposed.is_empty() {
        col = col.push(
            iced::widget::text("No proposed edges in this bounded view.")
                .size(mneme_desktop::design::TEXT_SM)
                .style(mneme_desktop::design::faint_text),
        );
    } else {
        col = col.push(
            iced::widget::text(format!("Proposed edges ({})", proposed.len()))
                .size(mneme_desktop::design::TEXT_SM)
                .font(views::bold_font()),
        );
        for edge in proposed.iter().take(24) {
            let text = format!(
                "{} —[{}]→ {} ({})",
                label_of(edge.from),
                edge.relation_type,
                label_of(edge.to),
                edge.summary
            );
            col = col.push(
                iced::widget::button(iced::widget::text(text).size(mneme_desktop::design::TEXT_XS))
                    .width(iced::Length::Fill)
                    .padding([4, 8])
                    .style(mneme_desktop::design::secondary_button)
                    .on_press(Message::Cluster(Action::SelectEdge(edge.canonical))),
            );
        }
    }
    col.into()
}

fn node_inspector_view(
    insp: &mneme_desktop::model::cluster::ClusterNodeInspector,
) -> iced::Element<'_, Message> {
    let mut col = iced::widget::column![
        iced::widget::row![
            iced::widget::text(&insp.node.label)
                .size(mneme_desktop::design::TEXT_MD)
                .font(views::bold_font())
                .width(iced::Length::Fill),
            iced::widget::button(iced::widget::text("Close").size(mneme_desktop::design::TEXT_XS),)
                .padding([2, 6])
                .style(mneme_desktop::design::ghost_button)
                .on_press(Message::Cluster(Action::ClearSelection)),
        ]
        .align_y(iced::Alignment::Center),
        iced::widget::text(format!(
            "type {} · cluster {} · degree {} ({} proposed)",
            insp.node.entity_type, insp.node.cluster, insp.node.degree, insp.node.proposed_degree
        ))
        .size(mneme_desktop::design::TEXT_XS)
        .style(mneme_desktop::design::muted_text),
        iced::widget::text(format!("id {}", insp.node.canonical))
            .size(mneme_desktop::design::TEXT_XS)
            .style(mneme_desktop::design::faint_text),
        iced::widget::button(
            iced::widget::text("Center neighborhood here").size(mneme_desktop::design::TEXT_SM),
        )
        .padding([4, 8])
        .style(mneme_desktop::design::secondary_button)
        .on_press(Message::Cluster(Action::CenterOnNode(insp.node.canonical))),
    ]
    .spacing(mneme_desktop::design::SPACE_SM);

    if let Some(ext) = &insp.node.external_id {
        col = col.push(
            iced::widget::text(format!("external-id: {ext}")).size(mneme_desktop::design::TEXT_XS),
        );
    }

    if !insp.documents.is_empty() {
        col = col.push(
            iced::widget::text("Documents")
                .size(mneme_desktop::design::TEXT_SM)
                .font(views::bold_font()),
        );
        for doc in &insp.documents {
            col = col.push(
                iced::widget::button(
                    iced::widget::text(format!("Open document: {}", doc.title))
                        .size(mneme_desktop::design::TEXT_XS),
                )
                .width(iced::Length::Fill)
                .padding([4, 8])
                .style(mneme_desktop::design::secondary_button)
                .on_press(Message::Cluster(Action::JumpToDocument(doc.record_id))),
            );
        }
    }

    if !insp.properties.is_empty() {
        col = col.push(
            iced::widget::text("Properties")
                .size(mneme_desktop::design::TEXT_SM)
                .font(views::bold_font()),
        );
        for prop in &insp.properties {
            col = col.push(
                iced::widget::text(format!(
                    "{}: {}",
                    prop.name,
                    mneme_core::text::render(&prop.value)
                ))
                .size(mneme_desktop::design::TEXT_XS),
            );
        }
    }

    if !insp.incident_edges.is_empty() {
        col = col.push(
            iced::widget::text(format!("Incident edges ({})", insp.incident_edges.len()))
                .size(mneme_desktop::design::TEXT_SM)
                .font(views::bold_font()),
        );
        for edge in insp.incident_edges.iter().take(24) {
            col = col.push(
                iced::widget::button(
                    iced::widget::text(format!(
                        "{} [{}] · {}",
                        edge.relation_type,
                        edge.status.label(),
                        edge.summary
                    ))
                    .size(mneme_desktop::design::TEXT_XS),
                )
                .width(iced::Length::Fill)
                .padding([3, 6])
                .style(mneme_desktop::design::secondary_button)
                .on_press(Message::Cluster(Action::SelectEdge(edge.canonical))),
            );
        }
    }

    col.into()
}

fn edge_inspector_view<'a>(
    state: &'a State,
    insp: &'a mneme_desktop::model::cluster::ClusterEdgeInspector,
) -> iced::Element<'a, Message> {
    let mut col = iced::widget::column![
        iced::widget::row![
            iced::widget::text(format!(
                "{} [{}]",
                insp.edge.relation_type,
                insp.edge.status.label()
            ))
            .size(mneme_desktop::design::TEXT_MD)
            .font(views::bold_font())
            .width(iced::Length::Fill),
            iced::widget::button(iced::widget::text("Close").size(mneme_desktop::design::TEXT_XS),)
                .padding([2, 6])
                .style(mneme_desktop::design::ghost_button)
                .on_press(Message::Cluster(Action::ClearSelection)),
        ]
        .align_y(iced::Alignment::Center),
        iced::widget::row![
            iced::widget::button(
                iced::widget::text(&insp.from_label).size(mneme_desktop::design::TEXT_XS),
            )
            .padding([3, 6])
            .style(mneme_desktop::design::secondary_button)
            .on_press(Message::Cluster(Action::SelectNode(insp.edge.from))),
            iced::widget::text("→").size(mneme_desktop::design::TEXT_SM),
            iced::widget::button(
                iced::widget::text(&insp.to_label).size(mneme_desktop::design::TEXT_XS),
            )
            .padding([3, 6])
            .style(mneme_desktop::design::secondary_button)
            .on_press(Message::Cluster(Action::SelectNode(insp.edge.to))),
        ]
        .spacing(mneme_desktop::design::SPACE_XS)
        .wrap(),
        iced::widget::text(format!(
            "relation {} · rev {} · recorded {}",
            insp.edge.canonical,
            insp.edge.revision,
            insp.recorded.at()
        ))
        .size(mneme_desktop::design::TEXT_XS)
        .style(mneme_desktop::design::faint_text),
    ]
    .spacing(mneme_desktop::design::SPACE_SM);

    if let Some(doc) = &insp.source_document {
        col = col.push(
            iced::widget::button(
                iced::widget::text(format!("Jump to document: {}", doc.title))
                    .size(mneme_desktop::design::TEXT_XS),
            )
            .width(iced::Length::Fill)
            .padding([4, 8])
            .style(mneme_desktop::design::secondary_button)
            .on_press(Message::Cluster(Action::JumpToDocument(doc.record_id))),
        );
    }

    if let Some(src_rev) = insp.source_revision {
        col = col.push(
            iced::widget::text(format!("source-revision: {src_rev}"))
                .size(mneme_desktop::design::TEXT_XS),
        );
    }
    if let Some((start, end)) = insp.span {
        col = col.push(
            iced::widget::text(format!("span: bytes {start}..{end}"))
                .size(mneme_desktop::design::TEXT_XS),
        );
    }
    col = col.push(
        iced::widget::text(&insp.availability_note)
            .size(mneme_desktop::design::TEXT_XS)
            .style(mneme_desktop::design::muted_text),
    );
    if let Some(quote) = &insp.quote {
        col = col.push(
            iced::widget::container(
                iced::widget::text(format!("\"{quote}\"")).size(mneme_desktop::design::TEXT_XS),
            )
            .padding(mneme_desktop::design::SPACE_XS)
            .style(mneme_desktop::design::card),
        );
    }
    if let Some(cosine) = &insp.cosine {
        col = col.push(
            iced::widget::text(format!("cosine: {cosine}")).size(mneme_desktop::design::TEXT_XS),
        );
    }
    if !insp.shared_terms.is_empty() {
        col = col.push(
            iced::widget::text(format!("shared terms: {}", insp.shared_terms.join(", ")))
                .size(mneme_desktop::design::TEXT_XS),
        );
    }
    if !insp.datalog_supports.is_empty() {
        col = col.push(
            iced::widget::text("Datalog supports")
                .size(mneme_desktop::design::TEXT_SM)
                .font(views::bold_font()),
        );
        for item in &insp.datalog_supports {
            col = col
                .push(iced::widget::text(format!("• {item}")).size(mneme_desktop::design::TEXT_XS));
        }
    }
    if let Some(blocker) = &insp.blocker_id {
        col = col.push(
            iced::widget::text(format!("blocker-id: {blocker}"))
                .size(mneme_desktop::design::TEXT_XS),
        );
    }
    if let Some(by) = &insp.decided_by {
        col = col.push(
            iced::widget::text(format!(
                "decided by: {by}{}",
                insp.decision_rationale
                    .as_deref()
                    .map_or_else(String::new, |r| format!(" ({r})"))
            ))
            .size(mneme_desktop::design::TEXT_XS),
        );
    }

    if insp.edge.status == mneme_desktop::model::cluster::EdgeEpistemicStatus::Proposed {
        col = col.push(
            iced::widget::text("Review proposal")
                .size(mneme_desktop::design::TEXT_SM)
                .font(views::bold_font()),
        );
        col = col.push(
            iced::widget::text_input("Rationale (optional)", &state.cluster.rationale)
                .on_input(|val| Message::Cluster(Action::Rationale(val)))
                .size(mneme_desktop::design::TEXT_XS)
                .style(mneme_desktop::design::text_input_style),
        );
        col = col.push(
            iced::widget::text_input("BlockerId for reject (optional)", &state.cluster.blocker_id)
                .on_input(|val| Message::Cluster(Action::BlockerId(val)))
                .size(mneme_desktop::design::TEXT_XS)
                .style(mneme_desktop::design::text_input_style),
        );
        let accept_action =
            (!state.cluster.commit_in_flight).then_some(Message::Cluster(Action::AcceptEdge));
        let reject_action =
            (!state.cluster.commit_in_flight).then_some(Message::Cluster(Action::RejectEdge));
        col = col.push(
            iced::widget::row![
                iced::widget::button(
                    iced::widget::text(if state.cluster.commit_in_flight {
                        "Committing …"
                    } else {
                        "Accept edge"
                    })
                    .size(mneme_desktop::design::TEXT_SM),
                )
                .padding([5, 10])
                .style(mneme_desktop::design::primary_button)
                .on_press_maybe(accept_action),
                iced::widget::button(
                    iced::widget::text("Reject edge").size(mneme_desktop::design::TEXT_SM),
                )
                .padding([5, 10])
                .style(mneme_desktop::design::secondary_button)
                .on_press_maybe(reject_action),
            ]
            .spacing(mneme_desktop::design::SPACE_SM),
        );
    }

    col.into()
}
