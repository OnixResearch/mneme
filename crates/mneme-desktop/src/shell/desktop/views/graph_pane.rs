//! Link graph and cluster explorer pane.

use super::*;

/// The graph pane's title, counts, scope switch and way back.
pub(super) fn graph_heading(state: &State) -> iced::Element<'static, Message> {
    iced::widget::row![
        graph_title(state),
        graph_scope_button(
            state,
            "Clusters & Entities",
            navigation::GraphScope::Cluster
        ),
        graph_scope_button(state, "This note", navigation::GraphScope::Around),
        graph_scope_button(state, "Whole vault", navigation::GraphScope::Whole),
        iced::widget::button("Back to notes")
            .padding([5, 10])
            .style(mneme_desktop::design::secondary_button)
            .on_press(Message::Structured(navigation::Structured::CloseGraph)),
    ]
    .spacing(mneme_desktop::design::SPACE_SM)
    .align_y(iced::Alignment::Center)
    .into()
}

/// The heading's title and summary column.
pub(super) fn graph_title(state: &State) -> iced::Element<'static, Message> {
    let is_cluster = state.navigation.link_graph == Some(navigation::GraphScope::Cluster);
    let title = if is_cluster {
        "Graph & Clusters"
    } else {
        "Graph"
    };
    graph_title_column(title, graph_summary(state, is_cluster))
}

/// The title and summary as one column.
pub(super) fn graph_title_column(
    title: &'static str,
    summary: String,
) -> iced::Element<'static, Message> {
    iced::widget::column![
        iced::widget::text(title)
            .size(mneme_desktop::design::TEXT_XL)
            .font(bold_font()),
        iced::widget::text(summary)
            .size(mneme_desktop::design::TEXT_SM)
            .style(mneme_desktop::design::muted_text),
    ]
    .spacing(2)
    .width(iced::Length::Fill)
    .into()
}

/// The counts under the graph title, for the cluster or link graph scope.
pub(super) fn graph_summary(state: &State, is_cluster: bool) -> String {
    if is_cluster {
        return cluster::summary_text(state);
    }
    match state.link_graph.as_ref() {
        Some(graph) if graph.is_truncated() => format!(
            "{} notes · {} links · the {} most linked of {}",
            graph.nodes.len(),
            graph.edges.len(),
            graph.nodes.len(),
            graph.total
        ),
        Some(graph) => format!("{} notes · {} links", graph.nodes.len(), graph.edges.len()),
        None => "Indexing the notes …".to_owned(),
    }
}

/// One graph scope switch button.
pub(super) fn graph_scope_button(
    state: &State,
    label: &'static str,
    choice: navigation::GraphScope,
) -> iced::Element<'static, Message> {
    let is_selected = state.navigation.link_graph == Some(choice);
    iced::widget::button(iced::widget::text(label).size(mneme_desktop::design::TEXT_SM))
        .padding([4, 9])
        .style(mneme_desktop::design::selectable(if is_selected {
            mneme_desktop::design::Selected::Yes
        } else {
            mneme_desktop::design::Selected::No
        }))
        .on_press(Message::Structured(navigation::Structured::SetGraphScope(
            choice,
        )))
        .into()
}

/// The graph's filter, the orphan and archive switches, the groups, the
/// local graph's depth, and the legend of the groups drawn.
pub(super) fn graph_controls(state: &State) -> iced::Element<'_, Message> {
    let lens = &state.navigation.graph_lens;
    let choice = |label: String, is_chosen: bool, message: navigation::Structured| {
        iced::widget::button(iced::widget::text(label).size(mneme_desktop::design::TEXT_XS))
            .padding([3, 8])
            .style(mneme_desktop::design::selectable(if is_chosen {
                mneme_desktop::design::Selected::Yes
            } else {
                mneme_desktop::design::Selected::No
            }))
            .on_press(Message::Structured(message))
    };
    let mut row = iced::widget::row![
        iced::widget::text_input("Filter: words, tag:name, path:text", &lens.query)
            .on_input(|query| Message::Structured(navigation::Structured::GraphFilter(query)))
            .size(mneme_desktop::design::TEXT_SM)
            .style(mneme_desktop::design::text_input_style)
            .width(iced::Length::Fixed(240.0)),
        iced::widget::checkbox(lens.should_show_orphans)
            .label("Orphans")
            .on_toggle(
                |is_shown| Message::Structured(navigation::Structured::GraphOrphans(is_shown))
            )
            .size(14)
            .text_size(mneme_desktop::design::TEXT_SM),
        iced::widget::checkbox(lens.should_show_archived)
            .label("Archived")
            .on_toggle(
                |is_shown| Message::Structured(navigation::Structured::GraphArchived(is_shown))
            )
            .size(14)
            .text_size(mneme_desktop::design::TEXT_SM),
    ]
    .spacing(mneme_desktop::design::SPACE_SM)
    .align_y(iced::Alignment::Center);
    for (label, grouping) in [
        ("One color", mneme_notes::listing::graph::Grouping::Plain),
        ("By tag", mneme_notes::listing::graph::Grouping::Tag),
        ("By folder", mneme_notes::listing::graph::Grouping::Folder),
    ] {
        row = row.push(choice(
            label.to_owned(),
            lens.grouping == grouping,
            navigation::Structured::GraphGroups(grouping),
        ));
    }
    if state.navigation.link_graph == Some(navigation::GraphScope::Around) {
        for depth in 1..=mneme_notes::listing::graph::DEPTH_LIMIT {
            row = row.push(choice(
                format!("{depth} link{}", if depth == 1 { "" } else { "s" }),
                state.navigation.graph_depth == depth,
                navigation::Structured::GraphDepth(depth),
            ));
        }
    }
    let mut controls = iced::widget::column![row.wrap()].spacing(mneme_desktop::design::SPACE_XS);
    if let Some(legend) = graph_legend(state) {
        controls = controls.push(legend);
    }
    controls.into()
}

/// Groups the graph's legend names at most.
pub(super) const LEGEND_LIMIT: usize = 12;

/// The groups the graph draws, each with its color and count.
pub(super) fn graph_legend(state: &State) -> Option<iced::Element<'_, Message>> {
    let graph = state.link_graph.as_ref()?;
    let groups = mneme_desktop::notes::graph::legend(graph);
    if groups.is_empty() {
        return None;
    }
    let mut legend = iced::widget::row![].spacing(mneme_desktop::design::SPACE_MD);
    for (group, color, count) in groups.iter().take(LEGEND_LIMIT) {
        legend = legend.push(
            iced::widget::rich_text([
                iced::widget::text::Span::<'static, String>::new("● ").color(*color),
                iced::widget::text::Span::new(format!("{group} · {count}")),
            ])
            .size(mneme_desktop::design::TEXT_XS),
        );
    }
    if groups.len() > LEGEND_LIMIT {
        legend = legend.push(
            iced::widget::text(format!("{} more groups", groups.len() - LEGEND_LIMIT))
                .size(mneme_desktop::design::TEXT_XS)
                .style(mneme_desktop::design::faint_text),
        );
    }
    Some(legend.wrap().into())
}

/// The link graph or SQLite-backed cluster & entity explorer, drawn on a
/// canvas where clicks open notes or inspect entity/edge provenance.
pub(in crate::shell::desktop) fn graph_pane(state: &State) -> iced::Element<'_, Message> {
    let heading = graph_heading(state);
    if state.navigation.link_graph == Some(navigation::GraphScope::Cluster) {
        return graph_cluster_pane(state, heading);
    }
    graph_canvas_pane(state, heading, graph_controls(state))
}

/// The cluster explorer, with the graph heading above it.
pub(super) fn graph_cluster_pane<'a>(
    state: &'a State,
    heading: iced::Element<'a, Message>,
) -> iced::Element<'a, Message> {
    iced::widget::container(
        iced::widget::column![heading, cluster::view(state)]
            .spacing(mneme_desktop::design::SPACE_MD)
            .padding(mneme_desktop::design::SPACE_LG),
    )
    .width(iced::Length::Fill)
    .height(iced::Length::Fill)
    .style(mneme_desktop::design::card)
    .into()
}

/// The link graph, with the heading, controls and canvas stacked.
pub(super) fn graph_canvas_pane<'a>(
    state: &'a State,
    heading: iced::Element<'a, Message>,
    controls: iced::Element<'a, Message>,
) -> iced::Element<'a, Message> {
    let open = state
        .controller
        .as_ref()
        .map(|controller| controller.state().document);
    let body = graph_body(state, open);
    iced::widget::container(
        iced::widget::column![heading, controls, body]
            .spacing(mneme_desktop::design::SPACE_MD)
            .padding(mneme_desktop::design::SPACE_LG),
    )
    .width(iced::Length::Fill)
    .height(iced::Length::Fill)
    .style(mneme_desktop::design::card)
    .into()
}

/// The graph canvas, or the notice that there is nothing to draw.
pub(super) fn graph_body<'a>(
    state: &'a State,
    open: Option<mneme_core::RecordId>,
) -> iced::Element<'a, Message> {
    match state.link_graph.as_ref() {
        Some(graph) if !graph.nodes.is_empty() => graph_canvas(state, graph, open),
        Some(_) | None => iced::widget::text("No notes to draw yet.")
            .size(mneme_desktop::design::TEXT_SM)
            .style(mneme_desktop::design::muted_text)
            .into(),
    }
}

/// The graph canvas, with the hover card of the note under the pointer in
/// its top right corner.
pub(super) fn graph_canvas<'a>(
    state: &'a State,
    graph: &'a mneme_notes::listing::graph::Drawing,
    open: Option<mneme_core::RecordId>,
) -> iced::Element<'a, Message> {
    let canvas: iced::Element<'a, Message> = iced::widget::canvas(
        mneme_desktop::notes::graph::Canvas::new(graph, open, Message::OpenNote).on_hover(
            |left, entered| Message::Glance {
                left: left.map(navigation::Glance::Node),
                entered: entered.map(navigation::Glance::Node),
            },
        ),
    )
    .width(iced::Length::Fill)
    .height(iced::Length::Fill)
    .into();
    // The card is a layer of its own that is always there, so opening it
    // leaves the canvas, and the reader's pan and zoom, as they were.
    let card: iced::Element<'a, Message> = match state.navigation.glancing.card() {
        Some((navigation::Glance::Node(_), card)) => glance_card(state, card),
        Some(_) | None => iced::widget::space().into(),
    };
    let corner = iced::widget::container(card)
        .width(iced::Length::Fill)
        .align_x(iced::alignment::Horizontal::Right)
        .padding(mneme_desktop::design::SPACE_SM);
    iced::widget::stack![canvas, corner].into()
}
