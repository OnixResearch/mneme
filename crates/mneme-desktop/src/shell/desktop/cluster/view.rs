//! Cluster Explorer controls, canvas, inspector, and summary widgets.

use super::*;

/// Render the interactive graph & cluster explorer body inside `graph_pane`.
pub(in crate::shell::desktop) fn view(state: &State) -> iced::Element<'_, Message> {
    let controls = controls_panel(state);
    iced::widget::column![controls, view_body(state)]
        .spacing(mneme_desktop::design::SPACE_SM)
        .height(iced::Length::Fill)
        .into()
}

pub(super) fn view_body(state: &State) -> iced::Element<'_, Message> {
    match state.cluster.graph.as_ref() {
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
    }
}

pub(in crate::shell::desktop) fn summary_text(state: &State) -> String {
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

pub(super) fn controls_panel(state: &State) -> iced::Element<'_, Message> {
    let query = &state.cluster.query;
    let row = filter_input(query);
    let row = mode_buttons(row, query);
    let row = grouping_buttons(row, query);
    let row = epistemic_buttons(row, query);
    let row = depth_buttons(row, query)
        .push(coverage_overlay_button(query))
        .push(clear_button());
    let col = iced::widget::column![row.wrap()].spacing(mneme_desktop::design::SPACE_XS);
    let col = graph_filters(state, col);
    if let Some(message) = message_row(state) {
        return col.push(message).into();
    }
    col.into()
}

pub(super) fn filter_input<'a>(
    query: &'a mneme_desktop::model::cluster::surface::ExplorerQuery,
) -> iced::widget::Row<'a, Message> {
    iced::widget::row![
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
    .align_y(iced::Alignment::Center)
}

pub(super) fn choice<'a>(
    label: String,
    is_chosen: bool,
    action: Action,
) -> iced::Element<'a, Message> {
    iced::widget::button(iced::widget::text(label).size(mneme_desktop::design::TEXT_XS))
        .padding([3, 8])
        .style(mneme_desktop::design::selectable(selected(is_chosen)))
        .on_press(Message::Cluster(action))
        .into()
}

pub(super) fn selected(is_chosen: bool) -> mneme_desktop::design::Selected {
    if is_chosen {
        mneme_desktop::design::Selected::Yes
    } else {
        mneme_desktop::design::Selected::No
    }
}

pub(super) fn mode_buttons<'a>(
    mut row: iced::widget::Row<'a, Message>,
    query: &mneme_desktop::model::cluster::surface::ExplorerQuery,
) -> iced::widget::Row<'a, Message> {
    let modes = [
        (
            "Clusters",
            mneme_desktop::model::cluster::surface::ExplorerMode::Clusters,
        ),
        (
            "Neighborhood",
            mneme_desktop::model::cluster::surface::ExplorerMode::Neighborhood,
        ),
        (
            "Proposals",
            mneme_desktop::model::cluster::surface::ExplorerMode::Proposals,
        ),
    ];
    // Every mode has exactly one chip and the active mode is always lit.
    debug_assert_eq!(
        modes.iter().filter(|(_, mode)| query.mode == *mode).count(),
        1
    );
    debug_assert!(modes.iter().all(|(label, _)| !label.is_empty()));
    for (label, mode) in modes {
        row = row.push(choice(
            label.to_owned(),
            query.mode == mode,
            Action::SetMode(mode),
        ));
    }
    row
}

pub(super) fn grouping_buttons<'a>(
    mut row: iced::widget::Row<'a, Message>,
    query: &mneme_desktop::model::cluster::surface::ExplorerQuery,
) -> iced::widget::Row<'a, Message> {
    let groupings = [
        (
            "Group: cluster",
            mneme_desktop::model::cluster::ExplorerGrouping::Component,
        ),
        (
            "Group: type",
            mneme_desktop::model::cluster::ExplorerGrouping::EntityType,
        ),
        (
            "Group: relation",
            mneme_desktop::model::cluster::ExplorerGrouping::RelationKind,
        ),
    ];
    // Every rendered chip names one distinct grouping.
    debug_assert!(groupings.iter().all(|(label, _)| !label.is_empty()));
    debug_assert!(groupings.iter().enumerate().all(|(index, (_, grouping))| {
        !groupings[..index]
            .iter()
            .any(|(_, prior)| prior == grouping)
    }));
    for (label, grouping) in groupings {
        row = row.push(choice(
            label.to_owned(),
            query.grouping == grouping,
            Action::SetGrouping(grouping),
        ));
    }
    row
}

pub(super) fn epistemic_buttons<'a>(
    mut row: iced::widget::Row<'a, Message>,
    query: &mneme_desktop::model::cluster::surface::ExplorerQuery,
) -> iced::widget::Row<'a, Message> {
    let filters = [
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
    ];
    // Every filter has exactly one chip and the active filter is always lit.
    debug_assert_eq!(
        filters
            .iter()
            .filter(|(_, filter)| query.epistemic == *filter)
            .count(),
        1
    );
    debug_assert!(filters.iter().all(|(label, _)| !label.is_empty()));
    for (label, filter) in filters {
        row = row.push(choice(
            label.to_owned(),
            query.epistemic == filter,
            Action::SetEpistemic(filter),
        ));
    }
    row
}

pub(super) fn depth_buttons<'a>(
    mut row: iced::widget::Row<'a, Message>,
    query: &mneme_desktop::model::cluster::surface::ExplorerQuery,
) -> iced::widget::Row<'a, Message> {
    if query.mode == mneme_desktop::model::cluster::surface::ExplorerMode::Neighborhood {
        for depth in 1..=4_u32 {
            row = row.push(choice(
                format!("{depth} hop{}", if depth == 1 { "" } else { "s" }),
                query.depth == depth,
                Action::SetDepth(depth),
            ));
        }
    }
    row
}

pub(super) fn coverage_overlay_button<'a>(
    query: &mneme_desktop::model::cluster::surface::ExplorerQuery,
) -> iced::Element<'a, Message> {
    let label = if query.show_coverage_overlay {
        "Coverage: On"
    } else {
        "Coverage overlay"
    };
    choice(
        label.to_owned(),
        query.show_coverage_overlay,
        Action::ToggleCoverageOverlay,
    )
}

pub(super) fn clear_button<'a>() -> iced::Element<'a, Message> {
    iced::widget::button(iced::widget::text("Clear").size(mneme_desktop::design::TEXT_XS))
        .padding([3, 8])
        .style(mneme_desktop::design::ghost_button)
        .on_press(Message::Cluster(Action::ClearFilters))
        .into()
}

pub(super) fn graph_filters<'a>(
    state: &'a State,
    mut col: iced::widget::Column<'a, Message>,
) -> iced::widget::Column<'a, Message> {
    let Some(graph) = state.cluster.graph.as_ref() else {
        return col;
    };
    if let Some(summary) = graph.coverage_overlay.as_ref() {
        col = col.push(coverage_summary_strip(summary));
    }
    if !graph.available_relation_types.is_empty() {
        col = col
            .push(relation_buttons(&state.cluster.query, &graph.available_relation_types).wrap());
    }
    if let Some(legend) = legend_panel(state, graph) {
        col = col.push(legend);
    }
    col
}

pub(super) fn coverage_summary_strip<'a>(
    summary: &mneme_desktop::model::cluster::surface::CoverageOverlaySummary,
) -> iced::Element<'a, Message> {
    let role = if summary.stale_findings > 0 || !summary.is_complete {
        mneme_desktop::design::Role::Warning
    } else if summary.uncovered_assets == 0 && summary.covered_assets > 0 {
        mneme_desktop::design::Role::Success
    } else {
        mneme_desktop::design::Role::Accent
    };
    let strip = iced::widget::row![
        mneme_desktop::design::badge(summary.summary_line(), role),
        iced::widget::text(format!(
            "Goals: {} proven · {} unproven",
            summary.proven_goals, summary.unproven_goals
        ))
        .size(mneme_desktop::design::TEXT_XS)
        .style(mneme_desktop::design::muted_text),
    ]
    .spacing(mneme_desktop::design::SPACE_SM)
    .align_y(iced::Alignment::Center);
    strip.wrap().into()
}

pub(super) fn relation_buttons<'a>(
    query: &mneme_desktop::model::cluster::surface::ExplorerQuery,
    relation_types: &[String],
) -> iced::widget::Row<'a, Message> {
    let mut row = iced::widget::row![choice(
        "All relations".to_owned(),
        query.relation_type.is_none(),
        Action::RelationType(None),
    )]
    .spacing(mneme_desktop::design::SPACE_XS);
    for rel_type in relation_types.iter().take(10) {
        row = row.push(choice(
            rel_type.clone(),
            query.relation_type.as_deref() == Some(rel_type.as_str()),
            Action::RelationType(Some(rel_type.clone())),
        ));
    }
    row
}

pub(super) fn message_row(state: &State) -> Option<iced::Element<'_, Message>> {
    if state.cluster.message.is_empty() {
        return None;
    }
    Some(
        iced::widget::text(&state.cluster.message)
            .size(mneme_desktop::design::TEXT_XS)
            .style(mneme_desktop::design::muted_text)
            .into(),
    )
}

pub(super) fn legend_panel<'a>(
    state: &'a State,
    graph: &'a mneme_desktop::model::cluster::surface::ExplorerGraph,
) -> Option<iced::Element<'a, Message>> {
    let entries = mneme_desktop::notes::cluster::legend(graph);
    if entries.is_empty() {
        return None;
    }
    let mut row = legend_heading();
    for entry in entries.iter().take(10) {
        row = row.push(legend_button(state, entry));
    }
    Some(row.wrap().into())
}

pub(super) fn legend_heading<'a>() -> iced::widget::Row<'a, Message> {
    iced::widget::row![
        iced::widget::text("Solid = accepted · Dashed = proposed")
            .size(mneme_desktop::design::TEXT_XS)
            .style(mneme_desktop::design::faint_text),
    ]
    .spacing(mneme_desktop::design::SPACE_SM)
    .align_y(iced::Alignment::Center)
}

pub(super) fn legend_button<'a>(
    state: &'a State,
    entry: &(String, iced::Color, u32, u32, u32),
) -> iced::Element<'a, Message> {
    let (name, color, nodes, proposed, _) = entry;
    // A legend entry always shows a visible swatch over at least one node.
    debug_assert!(color.a > 0.0);
    debug_assert!(*nodes > 0);
    let is_active = state.cluster.query.cluster_filter.as_deref() == Some(name.as_str());
    let label = if *proposed > 0 {
        format!("{name} ({nodes}, {proposed}p)")
    } else {
        format!("{name} ({nodes})")
    };
    iced::widget::button(
        iced::widget::rich_text([
            iced::widget::text::Span::<'static, String>::new("● ").color(*color),
            iced::widget::text::Span::new(label),
        ])
        .size(mneme_desktop::design::TEXT_XS),
    )
    .padding([2, 6])
    .style(mneme_desktop::design::selectable(selected(is_active)))
    .on_press(Message::Cluster(Action::ToggleClusterFilter(name.clone())))
    .into()
}

pub(super) fn workspace_body<'a>(
    state: &'a State,
    graph: &'a mneme_desktop::model::cluster::surface::ExplorerGraph,
) -> iced::Element<'a, Message> {
    let canvas = canvas_stack(state, graph);
    let inspector = side_inspector(state, graph);
    iced::widget::row![canvas, inspector]
        .spacing(mneme_desktop::design::SPACE_MD)
        .height(iced::Length::Fill)
        .into()
}

pub(super) fn canvas_stack<'a>(
    state: &'a State,
    graph: &'a mneme_desktop::model::cluster::surface::ExplorerGraph,
) -> iced::Element<'a, Message> {
    // The canvas stacks the live panel graph, and callers only reach it with
    // a populated, laid-out graph.
    debug_assert!(!graph.nodes.is_empty());
    debug_assert!(
        graph
            .nodes
            .iter()
            .all(|node| node.x.is_finite() && node.y.is_finite())
    );
    let canvas = iced::widget::canvas(
        mneme_desktop::notes::cluster::Canvas::new(
            graph,
            state.cluster.selection,
            |id| Message::Cluster(Action::SelectNode(id)),
            |id| Message::Cluster(Action::SelectEdge(id)),
        )
        .on_hover(|target| Message::Cluster(Action::Hover(target))),
    )
    .width(iced::Length::Fill)
    .height(iced::Length::Fill);
    let corner = iced::widget::container(hover_badge(state.cluster.hover, graph))
        .width(iced::Length::Fill)
        .align_x(iced::alignment::Horizontal::Right)
        .padding(mneme_desktop::design::SPACE_SM);
    iced::widget::stack![canvas, corner]
        .width(iced::Length::Fill)
        .height(iced::Length::Fill)
        .into()
}

pub(super) fn hover_badge<'a>(
    hover: Option<mneme_desktop::notes::cluster::CanvasTarget>,
    graph: &'a mneme_desktop::model::cluster::surface::ExplorerGraph,
) -> iced::Element<'a, Message> {
    match hover {
        Some(mneme_desktop::notes::cluster::CanvasTarget::Node(id)) => graph
            .nodes
            .iter()
            .find(|node| node.canonical == id)
            .map_or_else(empty_badge, node_badge),
        Some(mneme_desktop::notes::cluster::CanvasTarget::Edge(id)) => graph
            .edges
            .iter()
            .find(|edge| edge.canonical == id)
            .map_or_else(empty_badge, edge_badge),
        None => empty_badge(),
    }
}

pub(super) fn empty_badge<'a>() -> iced::Element<'a, Message> {
    iced::widget::space().into()
}

pub(super) fn node_badge(
    node: &mneme_desktop::model::cluster::surface::ExplorerNode,
) -> iced::Element<'_, Message> {
    let text = match node.coverage_role {
        Some(role) => format!(
            "{} · {} · {} · {}",
            node.label,
            node.entity_type,
            node.cluster,
            role.label()
        ),
        None => format!("{} · {} · {}", node.label, node.entity_type, node.cluster),
    };
    iced::widget::container(iced::widget::text(text).size(mneme_desktop::design::TEXT_XS))
        .padding([6, 10])
        .style(mneme_desktop::design::card)
        .into()
}

pub(super) fn edge_badge(
    edge: &mneme_desktop::model::cluster::surface::ExplorerEdge,
) -> iced::Element<'_, Message> {
    let text = if edge.is_anchor_edge {
        format!(
            "{} · {} · anchor · {}",
            edge.relation_type,
            edge.status.label(),
            edge.summary
        )
    } else {
        format!(
            "{} · {} · {}",
            edge.relation_type,
            edge.status.label(),
            edge.summary
        )
    };
    iced::widget::container(iced::widget::text(text).size(mneme_desktop::design::TEXT_XS))
        .padding([6, 10])
        .style(mneme_desktop::design::card)
        .into()
}

pub(super) fn side_inspector<'a>(
    state: &'a State,
    graph: &'a mneme_desktop::model::cluster::surface::ExplorerGraph,
) -> iced::Element<'a, Message> {
    iced::widget::container(
        iced::widget::scrollable(inspector_body(state, graph))
            .style(mneme_desktop::design::scrollable_style)
            .height(iced::Length::Fill),
    )
    .width(iced::Length::Fixed(340.0))
    .height(iced::Length::Fill)
    .padding(mneme_desktop::design::SPACE_MD)
    .style(mneme_desktop::design::card)
    .into()
}

pub(super) fn inspector_body<'a>(
    state: &'a State,
    graph: &'a mneme_desktop::model::cluster::surface::ExplorerGraph,
) -> iced::Element<'a, Message> {
    if let Some(edge) = state.cluster.edge_inspector.as_ref() {
        edge_inspector_view(state, edge)
    } else if let Some(node) = state.cluster.node_inspector.as_ref() {
        node_inspector_view(node)
    } else {
        queue_overview(graph)
    }
}

pub(super) fn queue_overview(
    graph: &mneme_desktop::model::cluster::surface::ExplorerGraph,
) -> iced::Element<'_, Message> {
    let proposed_count = proposed_edges(graph).count();
    let mut col = queue_heading();
    if proposed_count == 0 {
        col = col.push(
            iced::widget::text("No proposed edges in this bounded view.")
                .size(mneme_desktop::design::TEXT_SM)
                .style(mneme_desktop::design::faint_text),
        );
    } else {
        col = col.push(queue_count(proposed_count));
        for edge in proposed_edges(graph).take(24) {
            col = col.push(proposed_edge_button(graph, edge));
        }
    }
    col.into()
}

pub(super) fn proposed_edges(
    graph: &mneme_desktop::model::cluster::surface::ExplorerGraph,
) -> impl Iterator<Item = &mneme_desktop::model::cluster::surface::ExplorerEdge> {
    graph
        .edges
        .iter()
        .filter(|edge| edge.status == mneme_desktop::model::cluster::EdgeEpistemicStatus::Proposed)
}

pub(super) fn queue_heading<'a>() -> iced::widget::Column<'a, Message> {
    iced::widget::column![
        iced::widget::text("Inspector")
            .size(mneme_desktop::design::TEXT_MD)
            .font(views::bold_font()),
        iced::widget::text(
            "Click any node or edge on the canvas. Dashed edges are proposed and require explicit review.",
        )
        .size(mneme_desktop::design::TEXT_XS)
        .style(mneme_desktop::design::muted_text),
    ]
    .spacing(mneme_desktop::design::SPACE_SM)
}

pub(super) fn queue_count<'a>(count: usize) -> iced::Element<'a, Message> {
    iced::widget::text(format!("Proposed edges ({count})"))
        .size(mneme_desktop::design::TEXT_SM)
        .font(views::bold_font())
        .into()
}

pub(super) fn proposed_edge_button<'a>(
    graph: &'a mneme_desktop::model::cluster::surface::ExplorerGraph,
    edge: &'a mneme_desktop::model::cluster::surface::ExplorerEdge,
) -> iced::Element<'a, Message> {
    iced::widget::button(
        iced::widget::text(format!(
            "{} —[{}]→ {} ({})",
            edge_label(graph, edge.from),
            edge.relation_type,
            edge_label(graph, edge.to),
            edge.summary
        ))
        .size(mneme_desktop::design::TEXT_XS),
    )
    .width(iced::Length::Fill)
    .padding([4, 8])
    .style(mneme_desktop::design::secondary_button)
    .on_press(Message::Cluster(Action::SelectEdge(edge.canonical)))
    .into()
}

pub(super) fn edge_label(
    graph: &mneme_desktop::model::cluster::surface::ExplorerGraph,
    id: mneme_core::RecordId,
) -> String {
    graph
        .nodes
        .iter()
        .find(|node| node.canonical == id)
        .map_or_else(|| id.to_string(), |node| node.label.clone())
}

pub(super) fn node_inspector_view(
    insp: &mneme_desktop::model::cluster::review::NodeInspector,
) -> iced::Element<'_, Message> {
    let mut col = node_inspector_header(insp);
    if let Some(external) = external_id_line(insp) {
        col = col.push(external);
    }
    if let Some(section) = node_documents(insp) {
        col = col.push(section);
    }
    if let Some(section) = node_properties(insp) {
        col = col.push(section);
    }
    if let Some(section) = node_incident_edges(insp) {
        col = col.push(section);
    }
    col.into()
}

pub(super) fn node_inspector_header<'a>(
    insp: &'a mneme_desktop::model::cluster::review::NodeInspector,
) -> iced::widget::Column<'a, Message> {
    iced::widget::column![
        node_title_row(insp),
        node_summary(insp),
        node_id_line(insp),
        node_center_button(insp),
    ]
    .spacing(mneme_desktop::design::SPACE_SM)
}

pub(super) fn node_title_row<'a>(
    insp: &'a mneme_desktop::model::cluster::review::NodeInspector,
) -> iced::Element<'a, Message> {
    iced::widget::row![
        iced::widget::text(&insp.node.label)
            .size(mneme_desktop::design::TEXT_MD)
            .font(views::bold_font())
            .width(iced::Length::Fill),
        iced::widget::button(iced::widget::text("Close").size(mneme_desktop::design::TEXT_XS))
            .padding([2, 6])
            .style(mneme_desktop::design::ghost_button)
            .on_press(Message::Cluster(Action::ClearSelection)),
    ]
    .align_y(iced::Alignment::Center)
    .into()
}

pub(super) fn node_summary<'a>(
    insp: &'a mneme_desktop::model::cluster::review::NodeInspector,
) -> iced::Element<'a, Message> {
    iced::widget::text(format!(
        "type {} · cluster {} · degree {} ({} proposed)",
        insp.node.entity_type, insp.node.cluster, insp.node.degree, insp.node.proposed_degree
    ))
    .size(mneme_desktop::design::TEXT_XS)
    .style(mneme_desktop::design::muted_text)
    .into()
}

pub(super) fn node_id_line<'a>(
    insp: &'a mneme_desktop::model::cluster::review::NodeInspector,
) -> iced::Element<'a, Message> {
    iced::widget::text(format!("id {}", insp.node.canonical))
        .size(mneme_desktop::design::TEXT_XS)
        .style(mneme_desktop::design::faint_text)
        .into()
}

pub(super) fn node_center_button<'a>(
    insp: &'a mneme_desktop::model::cluster::review::NodeInspector,
) -> iced::Element<'a, Message> {
    iced::widget::button(
        iced::widget::text("Center neighborhood here").size(mneme_desktop::design::TEXT_SM),
    )
    .padding([4, 8])
    .style(mneme_desktop::design::secondary_button)
    .on_press(Message::Cluster(Action::CenterOnNode(insp.node.canonical)))
    .into()
}

pub(super) fn external_id_line<'a>(
    insp: &'a mneme_desktop::model::cluster::review::NodeInspector,
) -> Option<iced::Element<'a, Message>> {
    let external = insp.node.external_id.as_ref()?;
    Some(
        iced::widget::text(format!("external-id: {external}"))
            .size(mneme_desktop::design::TEXT_XS)
            .into(),
    )
}

pub(super) fn node_documents<'a>(
    insp: &'a mneme_desktop::model::cluster::review::NodeInspector,
) -> Option<iced::Element<'a, Message>> {
    if insp.documents.is_empty() {
        return None;
    }
    let mut col =
        iced::widget::column![section_title("Documents")].spacing(mneme_desktop::design::SPACE_SM);
    for doc in &insp.documents {
        col = col.push(document_button(doc));
    }
    Some(col.into())
}

pub(super) fn document_button(
    doc: &mneme_desktop::model::cluster::review::DocumentLink,
) -> iced::Element<'_, Message> {
    iced::widget::button(
        iced::widget::text(format!("Open document: {}", doc.title))
            .size(mneme_desktop::design::TEXT_XS),
    )
    .width(iced::Length::Fill)
    .padding([4, 8])
    .style(mneme_desktop::design::secondary_button)
    .on_press(Message::Cluster(Action::JumpToDocument(doc.record_id)))
    .into()
}

pub(super) fn section_title<'a>(title: impl Into<String>) -> iced::Element<'a, Message> {
    iced::widget::text(title.into())
        .size(mneme_desktop::design::TEXT_SM)
        .font(views::bold_font())
        .into()
}

pub(super) fn small_text<'a>(content: impl Into<String>) -> iced::Element<'a, Message> {
    iced::widget::text(content.into())
        .size(mneme_desktop::design::TEXT_XS)
        .into()
}

pub(super) fn node_properties<'a>(
    insp: &'a mneme_desktop::model::cluster::review::NodeInspector,
) -> Option<iced::Element<'a, Message>> {
    if insp.properties.is_empty() {
        return None;
    }
    let mut col =
        iced::widget::column![section_title("Properties")].spacing(mneme_desktop::design::SPACE_SM);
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
    Some(col.into())
}

pub(super) fn node_incident_edges<'a>(
    insp: &'a mneme_desktop::model::cluster::review::NodeInspector,
) -> Option<iced::Element<'a, Message>> {
    if insp.incident_edges.is_empty() {
        return None;
    }
    let mut col = iced::widget::column![section_title(format!(
        "Incident edges ({})",
        insp.incident_edges.len()
    ))]
    .spacing(mneme_desktop::design::SPACE_SM);
    for edge in insp.incident_edges.iter().take(24) {
        col = col.push(incident_edge_button(edge));
    }
    Some(col.into())
}

pub(super) fn incident_edge_button(
    edge: &mneme_desktop::model::cluster::surface::ExplorerEdge,
) -> iced::Element<'_, Message> {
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
    .on_press(Message::Cluster(Action::SelectEdge(edge.canonical)))
    .into()
}

pub(super) fn edge_inspector_view<'a>(
    state: &'a State,
    insp: &'a mneme_desktop::model::cluster::review::EdgeInspector,
) -> iced::Element<'a, Message> {
    let mut col = edge_inspector_header(insp);
    if let Some(section) = edge_source_section(insp) {
        col = col.push(section);
    }
    if let Some(section) = edge_quote_section(insp) {
        col = col.push(section);
    }
    if let Some(section) = edge_support_section(insp) {
        col = col.push(section);
    }
    if let Some(section) = edge_decision_section(insp) {
        col = col.push(section);
    }
    if let Some(section) = edge_review_section(state, insp) {
        col = col.push(section);
    }
    col.into()
}

pub(super) fn edge_inspector_header<'a>(
    insp: &'a mneme_desktop::model::cluster::review::EdgeInspector,
) -> iced::widget::Column<'a, Message> {
    iced::widget::column![
        edge_title_row(insp),
        edge_endpoints_row(insp),
        edge_meta_line(insp),
    ]
    .spacing(mneme_desktop::design::SPACE_SM)
}

pub(super) fn edge_title_row<'a>(
    insp: &'a mneme_desktop::model::cluster::review::EdgeInspector,
) -> iced::Element<'a, Message> {
    iced::widget::row![
        iced::widget::text(format!(
            "{} [{}]",
            insp.edge.relation_type,
            insp.edge.status.label()
        ))
        .size(mneme_desktop::design::TEXT_MD)
        .font(views::bold_font())
        .width(iced::Length::Fill),
        iced::widget::button(iced::widget::text("Close").size(mneme_desktop::design::TEXT_XS))
            .padding([2, 6])
            .style(mneme_desktop::design::ghost_button)
            .on_press(Message::Cluster(Action::ClearSelection)),
    ]
    .align_y(iced::Alignment::Center)
    .into()
}

pub(super) fn edge_endpoints_row<'a>(
    insp: &'a mneme_desktop::model::cluster::review::EdgeInspector,
) -> iced::Element<'a, Message> {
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
    .wrap()
    .into()
}

pub(super) fn edge_meta_line<'a>(
    insp: &'a mneme_desktop::model::cluster::review::EdgeInspector,
) -> iced::Element<'a, Message> {
    iced::widget::text(format!(
        "relation {} · rev {} · recorded {}",
        insp.edge.canonical,
        insp.edge.revision,
        insp.recorded.at()
    ))
    .size(mneme_desktop::design::TEXT_XS)
    .style(mneme_desktop::design::faint_text)
    .into()
}

pub(super) fn edge_source_section<'a>(
    insp: &'a mneme_desktop::model::cluster::review::EdgeInspector,
) -> Option<iced::Element<'a, Message>> {
    let mut col = iced::widget::column![].spacing(mneme_desktop::design::SPACE_SM);
    if let Some(doc) = &insp.source_document {
        col = col.push(source_document_button(doc));
    }
    if let Some(revision) = insp.source_revision {
        col = col.push(small_text(format!("source-revision: {revision}")));
    }
    if let Some((start, end)) = insp.span {
        col = col.push(small_text(format!("span: bytes {start}..{end}")));
    }
    col = col.push(availability_line(insp));
    Some(col.into())
}

pub(super) fn source_document_button(
    doc: &mneme_desktop::model::cluster::review::DocumentLink,
) -> iced::Element<'_, Message> {
    iced::widget::button(
        iced::widget::text(format!("Jump to document: {}", doc.title))
            .size(mneme_desktop::design::TEXT_XS),
    )
    .width(iced::Length::Fill)
    .padding([4, 8])
    .style(mneme_desktop::design::secondary_button)
    .on_press(Message::Cluster(Action::JumpToDocument(doc.record_id)))
    .into()
}

pub(super) fn availability_line(
    insp: &mneme_desktop::model::cluster::review::EdgeInspector,
) -> iced::Element<'_, Message> {
    iced::widget::text(&insp.availability_note)
        .size(mneme_desktop::design::TEXT_XS)
        .style(mneme_desktop::design::muted_text)
        .into()
}

pub(super) fn edge_quote_section<'a>(
    insp: &'a mneme_desktop::model::cluster::review::EdgeInspector,
) -> Option<iced::Element<'a, Message>> {
    let is_empty = insp.quote.is_none() && insp.cosine.is_none() && insp.shared_terms.is_empty();
    if is_empty {
        return None;
    }
    let mut col = iced::widget::column![].spacing(mneme_desktop::design::SPACE_SM);
    if let Some(quote) = &insp.quote {
        col = col.push(quote_block(quote));
    }
    if let Some(cosine) = &insp.cosine {
        col = col.push(small_text(format!("cosine: {cosine}")));
    }
    if !insp.shared_terms.is_empty() {
        col = col.push(shared_terms_line(&insp.shared_terms));
    }
    Some(col.into())
}

pub(super) fn shared_terms_line(terms: &[String]) -> iced::Element<'_, Message> {
    small_text(format!("shared terms: {}", terms.join(", ")))
}

pub(super) fn quote_block(quote: &str) -> iced::Element<'_, Message> {
    iced::widget::container(
        iced::widget::text(format!("\"{quote}\"")).size(mneme_desktop::design::TEXT_XS),
    )
    .padding(mneme_desktop::design::SPACE_XS)
    .style(mneme_desktop::design::card)
    .into()
}

pub(super) fn edge_support_section<'a>(
    insp: &'a mneme_desktop::model::cluster::review::EdgeInspector,
) -> Option<iced::Element<'a, Message>> {
    if insp.datalog_supports.is_empty() {
        return None;
    }
    let mut col = iced::widget::column![section_title("Datalog supports")]
        .spacing(mneme_desktop::design::SPACE_SM);
    for item in &insp.datalog_supports {
        col =
            col.push(iced::widget::text(format!("• {item}")).size(mneme_desktop::design::TEXT_XS));
    }
    Some(col.into())
}

pub(super) fn edge_decision_section<'a>(
    insp: &'a mneme_desktop::model::cluster::review::EdgeInspector,
) -> Option<iced::Element<'a, Message>> {
    let blocker = insp.blocker_id.as_deref();
    let decided_by = insp.decided_by.as_deref();
    if blocker.is_none() && decided_by.is_none() {
        return None;
    }
    let mut col = iced::widget::column![].spacing(mneme_desktop::design::SPACE_SM);
    if let Some(blocker) = blocker {
        col = col.push(
            iced::widget::text(format!("blocker-id: {blocker}"))
                .size(mneme_desktop::design::TEXT_XS),
        );
    }
    if let Some(by) = decided_by {
        col = col.push(decision_line(insp, by));
    }
    Some(col.into())
}

pub(super) fn decision_line<'a>(
    insp: &'a mneme_desktop::model::cluster::review::EdgeInspector,
    by: &'a str,
) -> iced::Element<'a, Message> {
    iced::widget::text(format!(
        "decided by: {by}{}",
        insp.decision_rationale
            .as_deref()
            .map_or_else(String::new, |rationale| format!(" ({rationale})"))
    ))
    .size(mneme_desktop::design::TEXT_XS)
    .into()
}

pub(super) fn edge_review_section<'a>(
    state: &'a State,
    insp: &'a mneme_desktop::model::cluster::review::EdgeInspector,
) -> Option<iced::Element<'a, Message>> {
    if insp.edge.status != mneme_desktop::model::cluster::EdgeEpistemicStatus::Proposed {
        return None;
    }
    let mut col = iced::widget::column![section_title("Review proposal")]
        .spacing(mneme_desktop::design::SPACE_SM);
    col = col.push(edge_rationale_input(state));
    col = col.push(edge_blocker_input(state));
    col = col.push(edge_decision_buttons(state));
    Some(col.into())
}

pub(super) fn edge_rationale_input<'a>(state: &'a State) -> iced::Element<'a, Message> {
    iced::widget::text_input("Rationale (optional)", &state.cluster.rationale)
        .on_input(|val| Message::Cluster(Action::Rationale(val)))
        .size(mneme_desktop::design::TEXT_XS)
        .style(mneme_desktop::design::text_input_style)
        .into()
}

pub(super) fn edge_blocker_input<'a>(state: &'a State) -> iced::Element<'a, Message> {
    iced::widget::text_input("BlockerId for reject (optional)", &state.cluster.blocker_id)
        .on_input(|val| Message::Cluster(Action::BlockerId(val)))
        .size(mneme_desktop::design::TEXT_XS)
        .style(mneme_desktop::design::text_input_style)
        .into()
}

pub(super) fn edge_decision_buttons(state: &State) -> iced::Element<'_, Message> {
    iced::widget::row![accept_button(state), reject_button(state)]
        .spacing(mneme_desktop::design::SPACE_SM)
        .into()
}

pub(super) fn accept_button(state: &State) -> iced::Element<'_, Message> {
    let action = (!state.cluster.commit_in_flight).then_some(Message::Cluster(Action::AcceptEdge));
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
    .on_press_maybe(action)
    .into()
}

pub(super) fn reject_button(state: &State) -> iced::Element<'_, Message> {
    let action = (!state.cluster.commit_in_flight).then_some(Message::Cluster(Action::RejectEdge));
    iced::widget::button(iced::widget::text("Reject edge").size(mneme_desktop::design::TEXT_SM))
        .padding([5, 10])
        .style(mneme_desktop::design::secondary_button)
        .on_press_maybe(action)
        .into()
}
