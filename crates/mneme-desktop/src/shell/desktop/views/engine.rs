//! The engine panels of the Memory view: table, graph, inspector, checkpoint
//! and recall.

use super::*;

pub(in crate::shell::desktop) fn table_section(state: &State) -> iced::Element<'_, Message> {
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
        "table {} · schema {} · rules {} · index {}",
        metadata_label(&page.metadata, state),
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
                .on_submit(Message::ApplyTableFilter)
                .style(mneme_desktop::design::text_input_style)
                .width(320.0),
            iced::widget::button("Apply filter")
                .padding([4, 8])
                .style(mneme_desktop::design::secondary_button)
                .on_press(Message::ApplyTableFilter),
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
    page: &mneme_desktop::model::views::tables::TablePage,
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
    page: &'a mneme_desktop::model::views::tables::TablePage,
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

pub(in crate::shell::desktop) fn graph_section(state: &State) -> iced::Element<'_, Message> {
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
        "graph {} · schema {} · rules {} · index {}",
        metadata_label(&graph.metadata, state),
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
        iced::widget::row![
            iced::widget::text("Bounded graph")
                .size(mneme_desktop::design::TEXT_MD)
                .font(bold_font())
                .width(iced::Length::Fill),
            iced::widget::button("Open cluster explorer (Alt+9)")
                .padding([4, 8])
                .style(mneme_desktop::design::secondary_button)
                .on_press(Message::Cluster(cluster::Action::Open)),
        ]
        .align_y(iced::Alignment::Center),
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
    graph: &mneme_desktop::model::views::relations::GraphPage,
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
    graph: &mneme_desktop::model::views::relations::GraphPage,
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
    state: &'a State,
    graph: &'a mneme_desktop::model::views::relations::GraphPage,
) -> Option<iced::Element<'a, Message>> {
    match &state.graph_selection {
        Some(GraphSelection::Node(id)) => graph_node_detail(state, graph, *id),
        Some(GraphSelection::Edge(id)) => graph_edge_detail(graph, *id),
        None => None,
    }
}

fn graph_node_detail<'a>(
    state: &'a State,
    graph: &'a mneme_desktop::model::views::relations::GraphPage,
    id: mneme_core::RecordId,
) -> Option<iced::Element<'a, Message>> {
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
    let shown_assertions = node.assertions.len().min(state.graph_detail_limit);
    let shown_evidence = node.evidence.len().min(state.graph_detail_limit);
    detail = detail.push(claims_detail(&node.assertions, shown_assertions));
    detail = detail.push(evidence_detail(&node.evidence, shown_evidence));
    if node.assertions.len() > shown_assertions || node.evidence.len() > shown_evidence {
        detail = detail.push(
            iced::widget::button("Show more claims and evidence")
                .padding([4, 8])
                .style(mneme_desktop::design::secondary_button)
                .on_press(Message::ShowMoreGraphDetail),
        );
    }
    Some(detail.into())
}

/// The bounded claim rows of one graph node.
fn claims_detail(assertions: &[mneme_core::RecordId], shown: usize) -> iced::Element<'_, Message> {
    let mut detail = iced::widget::column![].spacing(6);
    detail = detail.push(iced::widget::text("Claims (select to inspect)"));
    if assertions.is_empty() {
        detail = detail.push(iced::widget::text("none in this bounded view"));
    }
    for assertion in assertions.iter().take(shown) {
        detail = detail.push(
            iced::widget::button(
                iced::widget::text(format!("Inspect claim {assertion}"))
                    .size(mneme_desktop::design::TEXT_SM),
            )
            .style(mneme_desktop::design::secondary_button)
            .on_press(Message::InspectClaim(*assertion)),
        );
    }
    if assertions.len() > shown {
        detail = detail.push(iced::widget::text(format!(
            "Showing {shown} of {} claims",
            assertions.len()
        )));
    }
    detail.into()
}

/// The bounded evidence rows of one graph node.
fn evidence_detail(evidence: &[mneme_core::RecordId], shown: usize) -> iced::Element<'_, Message> {
    let mut detail = iced::widget::column![].spacing(6);
    detail = detail.push(iced::widget::text("Evidence (select to inspect)"));
    if evidence.is_empty() {
        detail = detail.push(iced::widget::text("none in this bounded view"));
    }
    for record in evidence.iter().take(shown) {
        detail = detail.push(
            iced::widget::button(
                iced::widget::text(format!("Inspect evidence {record}"))
                    .size(mneme_desktop::design::TEXT_SM),
            )
            .style(mneme_desktop::design::secondary_button)
            .on_press(Message::InspectEvidence(*record)),
        );
    }
    if evidence.len() > shown {
        detail = detail.push(iced::widget::text(format!(
            "Showing {shown} of {} evidence records",
            evidence.len()
        )));
    }
    detail.into()
}

fn graph_edge_detail(
    graph: &mneme_desktop::model::views::relations::GraphPage,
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

pub(in crate::shell::desktop) fn inspector_section(state: &State) -> iced::Element<'_, Message> {
    let mut section = iced::widget::column![inspector_heading()].spacing(6);
    let Some(inspector) = state.claim_inspector.as_ref() else {
        return push_inspector_messages(state, section).into();
    };
    section = section.push(inspector_return_row());
    if let Some(claim) = inspector.claim() {
        let record = mneme_desktop::model::views::epistemics::node_id(claim);
        section = section.push(super::epistemics::inspect_button(
            super::epistemics::Target::Record(record),
        ));
    }
    section = section.push(inspector_detail(state, inspector));
    push_inspector_messages(state, section).into()
}

/// The control and hint that leave the inspector.
fn inspector_return_row() -> iced::widget::Row<'static, Message> {
    iced::widget::row![
        iced::widget::button("Return to result (Alt+Left)")
            .style(mneme_desktop::design::secondary_button)
            .on_press(Message::ReturnToResult),
        iced::widget::text(
            "Alt+Left or Esc closes this inspector; the graph selection that opened it stays selected.",
        ),
    ]
    .spacing(8)
}

/// The inspected claim, or the reason its target is unavailable.
fn inspector_detail<'a>(
    state: &'a State,
    inspector: &'a mneme_desktop::model::views::audit::ClaimInspector,
) -> iced::Element<'a, Message> {
    match inspector {
        mneme_desktop::model::views::audit::ClaimInspector::Unavailable {
            target, reason, ..
        } => iced::widget::text(format!("Unavailable target {target}: {reason}")).into(),
        mneme_desktop::model::views::audit::ClaimInspector::Available { .. } => {
            inspector_available_content(state, inspector)
        }
    }
}

/// The last claim and proposal messages, when either is set.
fn push_inspector_messages<'a>(
    state: &'a State,
    mut section: iced::widget::Column<'a, Message>,
) -> iced::widget::Column<'a, Message> {
    if !state.claim_message.is_empty() {
        section = section.push(iced::widget::text(&state.claim_message));
    }
    if !state.proposal_message.is_empty() {
        section = section.push(iced::widget::text(&state.proposal_message));
    }
    section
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
    inspector: &'a mneme_desktop::model::views::audit::ClaimInspector,
) -> iced::Element<'a, Message> {
    let mneme_desktop::model::views::audit::ClaimInspector::Available { explanation, .. } =
        inspector
    else {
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
    inspector: &mneme_desktop::model::views::audit::ClaimInspector,
) -> iced::Element<'_, Message> {
    let mneme_desktop::model::views::audit::ClaimInspector::Available { explanation, .. } =
        inspector
    else {
        return iced::widget::column![].into();
    };
    let assertion = &explanation.assertion;
    let mut summary = iced::widget::column![
        claim_identity_line(assertion),
        claim_subject_line(assertion),
        claim_time_line(assertion),
    ]
    .spacing(6);
    if let Some(superseded_by) = assertion.superseded_by {
        summary = summary.push(iced::widget::text(format!("Superseded by {superseded_by}")));
    }
    push_decisions(&explanation.decisions, summary).into()
}

/// The claim's identity, lifecycle, stance and origin.
fn claim_identity_line(assertion: &mneme_memory::AssertionView) -> iced::Element<'_, Message> {
    let stance = stance_label(assertion.stance);
    iced::widget::text(format!(
        "Claim {} · revision {} · lifecycle {} · stance {} · origin {}",
        assertion.record.record_id,
        assertion.record.revision_id,
        assertion.lifecycle.symbol(),
        stance,
        assertion.origin.symbol()
    ))
    .into()
}

/// The claim's subject, predicate and rendered value.
fn claim_subject_line(assertion: &mneme_memory::AssertionView) -> iced::Element<'_, Message> {
    iced::widget::text(format!(
        "Subject {} · predicate {} · value {}",
        assertion.subject,
        assertion.predicate,
        mneme_core::text::render(&assertion.value)
    ))
    .into()
}

/// The claim's valid time, recorded time and author.
fn claim_time_line(assertion: &mneme_memory::AssertionView) -> iced::Element<'_, Message> {
    iced::widget::text(format!(
        "Valid time: {} · Recorded time: {} order {} · asserted by {}",
        valid_time_label(&assertion.valid_time),
        assertion.record.recorded.at(),
        assertion.record.recorded.revision_order(),
        assertion.asserted_by
    ))
    .into()
}

/// The stance as the inspector spells it.
fn stance_label(stance: mneme_memory::Stance) -> &'static str {
    match stance {
        mneme_memory::Stance::Affirm => "affirm",
        mneme_memory::Stance::Deny => "deny",
        mneme_memory::Stance::Hypothesis => "hypothesis",
    }
}

/// The decisions recorded for the claim.
fn push_decisions<'a>(
    decisions: &[mneme_memory::DecisionView],
    mut summary: iced::widget::Column<'a, Message>,
) -> iced::widget::Column<'a, Message> {
    summary = summary.push(iced::widget::text("Decisions"));
    if decisions.is_empty() {
        summary = summary.push(iced::widget::text("none recorded"));
    }
    for decision in decisions {
        summary = summary.push(iced::widget::text(format!(
            "{} · {} · by {} · {}",
            decision.decision_kind.name(),
            decision.outcome,
            decision.actor,
            decision.rationale
        )));
    }
    summary
}

fn inspector_proposal_controls<'a>(
    state: &'a State,
    inspector: &'a mneme_desktop::model::views::audit::ClaimInspector,
) -> Option<iced::Element<'a, Message>> {
    let mneme_desktop::model::views::audit::ClaimInspector::Available {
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
    Some(proposal_controls_content(
        state, inspector, metadata, assertion,
    ))
}

/// The proposal's base, validation, rationale input and decisions.
fn proposal_controls_content<'a>(
    state: &'a State,
    inspector: &'a mneme_desktop::model::views::audit::ClaimInspector,
    metadata: &'a mneme_desktop::model::views::ViewMetadata,
    assertion: &'a mneme_memory::AssertionView,
) -> iced::Element<'a, Message> {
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
        proposal_decision_row(),
    ]
    .spacing(6)
    .into()
}

/// The accept and reject controls for the proposal.
fn proposal_decision_row() -> iced::widget::Row<'static, Message> {
    iced::widget::row![
        iced::widget::button("Accept proposal")
            .style(mneme_desktop::design::primary_button)
            .on_press(Message::AcceptProposal),
        iced::widget::button("Reject proposal")
            .style(mneme_desktop::design::secondary_button)
            .on_press(Message::RejectProposal),
    ]
    .spacing(8)
}

fn inspector_proposal_validation(
    inspector: &mneme_desktop::model::views::audit::ClaimInspector,
) -> String {
    let mneme_desktop::model::views::audit::ClaimInspector::Available {
        explanation,
        evidence,
        ..
    } = inspector
    else {
        return String::new();
    };
    let mut validation = evidence_validation_issues(evidence);
    if explanation.truncated {
        validation.push("explanation is truncated; validation context is incomplete".to_owned());
    }
    validation_summary(&validation)
}

/// The bounded evidence issues that block a proposal.
fn evidence_validation_issues(
    evidence: &[mneme_desktop::model::views::audit::ClaimEvidence],
) -> Vec<String> {
    let mut validation = Vec::with_capacity(evidence.len());
    if evidence.is_empty() {
        validation.push("no supporting evidence records".to_owned());
    }
    for item in evidence {
        push_evidence_issues(item, &mut validation);
    }
    validation
}

/// The eligibility and availability issues of one evidence record.
fn push_evidence_issues(
    item: &mneme_desktop::model::views::audit::ClaimEvidence,
    validation: &mut Vec<String>,
) {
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

/// The validation result the inspector shows.
fn validation_summary(validation: &[String]) -> String {
    if validation.is_empty() {
        "Validation: no issues detected in the bounded proposal context".to_owned()
    } else {
        format!("Validation issues: {}", validation.join("; "))
    }
}

fn inspector_evidence_section(
    inspector: &mneme_desktop::model::views::audit::ClaimInspector,
) -> iced::Element<'_, Message> {
    let mneme_desktop::model::views::audit::ClaimInspector::Available { evidence, .. } = inspector
    else {
        return iced::widget::column![].into();
    };
    let mut section =
        iced::widget::column![iced::widget::text("Evidence and exact sources")].spacing(6);
    if evidence.is_empty() {
        section = section.push(iced::widget::text("no evidence records in the explanation"));
    }
    for item in evidence {
        section = push_evidence_item(section, item);
    }
    section.into()
}

/// The identity, span, excerpt and eligibility lines of one evidence record.
fn push_evidence_item<'a>(
    mut section: iced::widget::Column<'a, Message>,
    item: &'a mneme_desktop::model::views::audit::ClaimEvidence,
) -> iced::widget::Column<'a, Message> {
    let detail = &item.explanation;
    section = section.push(evidence_identity_line(item));
    section = section.push(evidence_span_line(detail));
    section = section.push(evidence_excerpt_line(detail));
    section = section.push(evidence_eligibility_line(detail));
    section
}

/// The evidence record's identity, origin and availability.
fn evidence_identity_line<'a>(
    item: &'a mneme_desktop::model::views::audit::ClaimEvidence,
) -> iced::Element<'a, Message> {
    let detail = &item.explanation;
    iced::widget::text(format!(
        "Evidence {} · {} · origin {} · source {} revision {} · availability {}",
        item.evidence,
        item.relation,
        item.origin,
        detail.source,
        detail.source_revision,
        detail.availability.name()
    ))
    .into()
}

/// The exact span of the evidence, when one was recorded.
fn evidence_span_line(detail: &mneme_memory::EvidenceExplanation) -> iced::Element<'_, Message> {
    match (detail.span_start, detail.span_end) {
        (Some(start), Some(end)) => {
            iced::widget::text(format!("Exact span: bytes {start}..={end}")).into()
        }
        _ => iced::widget::text("Exact span: not recorded").into(),
    }
}

/// The exact excerpt of the evidence, when one was retained.
fn evidence_excerpt_line(detail: &mneme_memory::EvidenceExplanation) -> iced::Element<'_, Message> {
    let Some(excerpt) = &detail.excerpt else {
        return iced::widget::text("No exact excerpt is available for this evidence state.").into();
    };
    let text_value = String::from_utf8(excerpt.bytes.clone()).unwrap_or_else(|_| {
        format!(
            "[{} exact bytes; the excerpt is not valid UTF-8]",
            excerpt.bytes.len()
        )
    });
    iced::widget::text(format!(
        "Exact excerpt{}:\n{text_value}",
        truncated_suffix(excerpt)
    ))
    .into()
}

/// The marker that says the excerpt is shorter than the cited span.
fn truncated_suffix(excerpt: &mneme_memory::SourceExcerpt) -> &'static str {
    if excerpt.truncated {
        " (truncated)"
    } else {
        ""
    }
}

/// Whether the evidence is withdrawn and eligible, and its ancestry count.
fn evidence_eligibility_line(
    detail: &mneme_memory::EvidenceExplanation,
) -> iced::Element<'_, Message> {
    iced::widget::text(format!(
        "withdrawn {} · eligible {} · ancestry roots {}",
        detail.withdrawn,
        detail.eligible,
        detail.ancestry_roots.len()
    ))
    .into()
}

fn inspector_ancestry_section(
    inspector: &mneme_desktop::model::views::audit::ClaimInspector,
) -> iced::Element<'_, Message> {
    let mneme_desktop::model::views::audit::ClaimInspector::Available {
        explanation,
        ancestry_roots,
        ..
    } = inspector
    else {
        return iced::widget::column![].into();
    };
    let mut section =
        iced::widget::column![iced::widget::text("Deduplicated ancestry roots")].spacing(6);
    section = push_ancestry_roots(section, ancestry_roots);
    push_corroboration(explanation, section).into()
}

/// The deduplicated source-revision roots.
fn push_ancestry_roots<'a>(
    mut section: iced::widget::Column<'a, Message>,
    ancestry_roots: &[(mneme_core::RecordId, mneme_core::RevisionId)],
) -> iced::widget::Column<'a, Message> {
    if ancestry_roots.is_empty() {
        section = section.push(iced::widget::text("none recorded"));
    }
    for (source, revision) in ancestry_roots {
        section = section.push(iced::widget::text(format!("{source}@{revision}")));
    }
    section
}

/// The corroboration counts and their shared roots.
fn push_corroboration<'a>(
    explanation: &mneme_memory::Explanation,
    mut section: iced::widget::Column<'a, Message>,
) -> iced::widget::Column<'a, Message> {
    section = section.push(iced::widget::text(format!(
        "Corroboration: {} independent supports · shared ancestry {}",
        explanation.corroboration.independent_supports, explanation.corroboration.shared_ancestry
    )));
    for (source, revision) in &explanation.corroboration.roots {
        section = section.push(iced::widget::text(format!("root {source}@{revision}")));
    }
    section
}

fn inspector_derivation_section(
    inspector: &mneme_desktop::model::views::audit::ClaimInspector,
) -> iced::Element<'_, Message> {
    let mneme_desktop::model::views::audit::ClaimInspector::Available { explanation, .. } =
        inspector
    else {
        return iced::widget::column![].into();
    };
    let mut section = iced::widget::column![iced::widget::text("Derivation support")].spacing(6);
    section = push_derivations(section, &explanation.derivations);
    if explanation.truncated {
        section = section.push(iced::widget::text(
            "Explanation is truncated at the configured node/excerpt limit.",
        ));
    }
    section.into()
}

/// The alternative derivations and whether they support the claim.
fn push_derivations<'a>(
    mut section: iced::widget::Column<'a, Message>,
    derivations: &[mneme_memory::DerivationAlternative],
) -> iced::widget::Column<'a, Message> {
    if derivations.is_empty() {
        section = section.push(iced::widget::text("none recorded"));
    }
    for derivation in derivations {
        section = section.push(iced::widget::text(format!(
            "rule {} version {} · eligible {} · {}",
            derivation.rule_id,
            derivation.rule_version,
            derivation.eligible,
            derivation.reasons.join("; ")
        )));
    }
    section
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

pub(in crate::shell::desktop) fn checkpoint_section(state: &State) -> iced::Element<'_, Message> {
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
    let shown = state.checkpoints.len().min(state.checkpoint_limit);
    for summary in state.checkpoints.iter().take(shown) {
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
    if state.checkpoints.len() > shown {
        list = list.push(iced::widget::text(format!(
            "Showing {shown} of {} checkpoints",
            state.checkpoints.len()
        )));
        list = list.push(
            iced::widget::button("Show more checkpoints")
                .padding([4, 8])
                .style(mneme_desktop::design::secondary_button)
                .on_press(Message::ShowMoreCheckpoints),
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
    checkpoint: &mneme_desktop::model::views::audit::CheckpointInspection,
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
    checkpoint: &mneme_desktop::model::views::audit::CheckpointInspection,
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
    checkpoint: &mneme_desktop::model::views::audit::CheckpointInspection,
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

/// The Memory view: the engine workbench header and its panels.
pub(super) fn memory_pane(state: &State) -> iced::Element<'_, Message> {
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

/// The engine panels, in reading order.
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

/// One page of table rows, so offset and limit cannot be swapped.
pub(in crate::shell::desktop) struct TablePage {
    first_row: usize,
    row_count: usize,
}

/// The table request the shell would send for one filter, sort and page.
pub(in crate::shell::desktop) fn table_query(
    filter: &str,
    sort: Option<mneme_desktop::model::views::tables::TableSort>,
    page: TablePage,
) -> mneme_desktop::model::views::tables::TableQuery {
    let filter = if filter.trim().is_empty() {
        None
    } else {
        Some(mneme_desktop::model::views::tables::TableFilter {
            text: filter.to_owned(),
        })
    };
    mneme_desktop::model::views::tables::TableQuery {
        offset: page.first_row,
        limit: page.row_count,
        filter,
        sort,
    }
}

/// The table page the shell currently asks for.
pub(in crate::shell::desktop) fn table_page(state: &State) -> TablePage {
    TablePage {
        first_row: state.table_offset,
        row_count: state.table_limit,
    }
}

/// The bounded graph query for one entity root.
pub(in crate::shell::desktop) fn graph_query(
    root: mneme_core::RecordId,
) -> mneme_desktop::model::views::relations::GraphQuery {
    mneme_desktop::model::views::relations::GraphQuery::new(
        root,
        mneme_desktop::model::views::limits::GRAPH_DEFAULT_NODES,
        mneme_desktop::model::views::limits::GRAPH_DEFAULT_EDGES,
        mneme_desktop::model::views::limits::GRAPH_DEFAULT_DEPTH,
    )
}

pub(in crate::shell::desktop) fn recall_section(state: &State) -> iced::Element<'_, Message> {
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
        "Coverage: served revision {} · erasure generation {} · exhaustive {} · absence established {} · truncated {} · omissions {}",
        response.context.served_revision,
        response.context.eligibility_generation,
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
    details = details.push(iced::widget::text(recall_budget_label(&response.budget)));
    if !modes.is_empty() {
        details = details.push(iced::widget::text(format!("Modes: {modes}")));
    }
    details = details.push(iced::widget::text(recall_candidates_label(response)));
    for candidate in &response.candidates {
        details = details.push(iced::widget::text(recall_candidate_line(candidate)));
        for citation in &candidate.media_locations {
            details = details.push(media_citation(citation));
        }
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

/// State the used and allowed amount of every limit the response reports.
pub(in crate::shell::desktop) fn recall_budget_label(budget: &mneme_recall::BudgetUse) -> String {
    format!(
        "Budget: items {}/{} · text bytes {}/{} · excerpt bytes {}/{} · time {}ms/{}ms · work {}/{}",
        budget.items_used,
        budget.items_allowed,
        budget.text_bytes_used,
        budget.text_bytes_allowed,
        budget.excerpt_bytes_used,
        budget.excerpt_bytes_allowed,
        budget.elapsed_ms_used,
        budget.elapsed_ms_allowed,
        budget.work_used,
        budget.work_allowed
    )
}

/// State how many candidates the panel renders and what the response reported.
pub(in crate::shell::desktop) fn recall_candidates_label(
    response: &mneme_recall::Response,
) -> String {
    format!(
        "Showing {} of {} candidates the response returned · response truncated {} · omissions {}",
        response.candidates.len(),
        response.candidates.len(),
        response.truncated,
        response.omissions.len()
    )
}

/// A recalled passage's place in its original. Choosing it opens the note
/// that embeds the original, at that place.
fn media_citation(citation: &mneme_recall::MediaCitation) -> iced::Element<'static, Message> {
    iced::widget::button(
        iced::widget::text(format!(
            "↳ open {} in its original",
            super::media::location_label(Some(&citation.location))
        ))
        .size(mneme_desktop::design::TEXT_XS),
    )
    .padding([2, 7])
    .style(mneme_desktop::design::ghost_button)
    .on_press(Message::Media(editing::media::Event::OpenCitation {
        capture: citation.media_source,
        location: Some(citation.location.clone()),
    }))
    .into()
}

/// One candidate line, marking text the panel itself cut.
pub(in crate::shell::desktop) fn recall_candidate_line(
    candidate: &mneme_recall::Candidate,
) -> String {
    let text_value = candidate
        .text
        .chars()
        .take(RECALL_TEXT_CHARS)
        .collect::<String>();
    let is_cut = candidate.text.chars().count() > RECALL_TEXT_CHARS;
    format!(
        "{} · score {:.3} · independent {} · truncated {}{}{}",
        candidate.content_kind.name(),
        candidate.score,
        candidate.independent_support,
        candidate.text_truncated,
        if is_cut {
            format!(" · text cut by the panel after {RECALL_TEXT_CHARS} characters: ")
        } else {
            " · ".to_owned()
        },
        text_value,
    )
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

pub(super) fn property_row(
    property: &mneme_desktop::model::views::entities::PropertyControl,
) -> iced::Element<'static, Message> {
    let status = if property.editable {
        "editable"
    } else {
        "read-only"
    };
    iced::widget::text(format!(
        "{}: {} · {}{}",
        property.name,
        mneme_desktop::model::views::runtime::property_text(&property.value),
        status,
        property
            .reason
            .as_ref()
            .map(|reason| format!(" · {reason}"))
            .unwrap_or_default()
    ))
    .into()
}
