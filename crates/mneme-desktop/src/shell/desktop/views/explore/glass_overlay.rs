//! Capabilities #4 & #5:
//! - Capability #5: Zoomable Glass Citation portal modal/popover built on
//!   upstream `iced_widgets::popover::glass_card_themed`,
//!   `ratcore::popover::PopoverState`, and `iced_widgets::badge::pill_themed`,
//!   displaying the exact historical quote, amber `drifted +N revs · diff`
//!   pill, and unified / side-by-side diff toggle.
//! - Capability #4: Living Standing-Query Atlas badge and table renderer.

use crate::design;
use iced_widgets::badge::{BadgeTone, pill_themed};
use iced_widgets::popover::{IcedPopoverEvent, glass_card_themed};

use super::dto::{
    DiffLineKind, DiffViewMode, ExploreEvent, GlassCitationOverlay, GlassDiffLine, LivingAtlasView,
    LivingQueryBlock, LivingQueryStatus,
};
use super::{
    bold_font, divider, empty_card, monospace_font, role_text, section_header, selection_of,
};

// ---------------------------------------------------------------------------
// Capability #5: Zoomable Glass Citation Portal (`iced_widgets::popover`)
// ---------------------------------------------------------------------------

/// Floating Glass Citation modal drawn over the workspace with click-outside dismiss.
pub fn glass_citation_modal<'a>(
    citation: &'a GlassCitationOverlay,
) -> iced::Element<'a, ExploreEvent> {
    let backdrop = iced::widget::mouse_area(
        iced::widget::container(iced::widget::space())
            .width(iced::Length::Fill)
            .height(iced::Length::Fill)
            .style(modal_backdrop),
    )
    .on_press(ExploreEvent::GlassClose);

    let card = iced::widget::container(iced::widget::opaque(glass_citation_card(citation)))
        .width(iced::Length::Fixed(720.0))
        .max_width(760.0);

    let placed = iced::widget::container(card)
        .padding(design::SPACE_LG)
        .center_x(iced::Length::Fill)
        .center_y(iced::Length::Fill);

    iced::widget::stack![backdrop, placed].into()
}

/// Inner Glass Citation portal card backed directly by `iced_widgets::popover::glass_card_themed`.
pub fn glass_citation_card<'a>(
    citation: &'a GlassCitationOverlay,
) -> iced::Element<'a, ExploreEvent> {
    let drift_badge: iced::Element<'a, ExploreEvent> = if citation.has_drift() {
        iced::widget::button(pill_themed(citation.drift_pill_label(), BadgeTone::Warning))
            .padding(0)
            .style(design::ghost_button)
            .on_press(ExploreEvent::GlassToggleDiff)
            .into()
    } else {
        pill_themed(citation.drift_pill_label(), BadgeTone::Positive)
    };

    let badges = vec![
        drift_badge,
        pill_themed(
            format!("cited {}", citation.cited_revision),
            BadgeTone::Accent,
        ),
        pill_themed(
            format!("head {}", citation.current_revision),
            if citation.has_drift() {
                BadgeTone::Warning
            } else {
                BadgeTone::Neutral
            },
        ),
    ];

    let quote_surface = iced::widget::container(
        iced::widget::column![
            iced::widget::text(format!(
                "Exact historical quote · rev {}",
                citation.cited_revision
            ))
            .size(design::TEXT_XS)
            .font(bold_font())
            .style(design::accent_text),
            iced::widget::text(citation.cited_quote.as_str()).size(design::TEXT_BODY),
        ]
        .spacing(design::SPACE_XS),
    )
    .width(iced::Length::Fill)
    .padding(design::SPACE_MD)
    .style(design::quote);

    let mut footer = iced::widget::row![
        iced::widget::button(iced::widget::text("Open cited rev").size(design::TEXT_XS))
            .padding([5, 10])
            .style(design::secondary_button)
            .on_press(ExploreEvent::GlassJumpToSource {
                document_id: citation.document_id.clone(),
                revision: citation.cited_revision.clone(),
            }),
    ]
    .spacing(design::SPACE_XS)
    .align_y(iced::Alignment::Center);

    if citation.has_drift() {
        footer = footer.push(
            iced::widget::button(iced::widget::text("Open HEAD").size(design::TEXT_XS))
                .padding([5, 10])
                .style(design::secondary_button)
                .on_press(ExploreEvent::GlassJumpToHead(citation.document_id.clone())),
        );
    }

    footer = footer.push(iced::widget::space().width(iced::Length::Fill));
    footer = footer.push(
        iced::widget::button(iced::widget::text("Add to Trail").size(design::TEXT_XS))
            .padding([5, 10])
            .style(design::primary_button)
            .on_press(ExploreEvent::GlassAddToTrail(citation.passage_uri.clone())),
    );

    let primary_body: iced::Element<'a, ExploreEvent> = iced::widget::column![
        iced::widget::text(citation.passage_uri.as_str())
            .size(design::TEXT_XS)
            .font(monospace_font())
            .style(design::faint_text),
        quote_surface,
        divider(),
        footer,
    ]
    .spacing(design::SPACE_SM)
    .into();

    let popover = citation.to_popover_state();
    let toggle_label = citation.has_drift().then_some(if citation.show_diff {
        "Hide diff"
    } else {
        "Show diff"
    });
    let secondary_body = citation.has_drift().then(|| drift_diff_section(citation));

    let portal = glass_card_themed(
        &popover,
        badges,
        primary_body,
        toggle_label,
        secondary_body,
        |event| match event {
            IcedPopoverEvent::Close => ExploreEvent::GlassClose,
            IcedPopoverEvent::ToggleSecondary => ExploreEvent::GlassToggleDiff,
        },
    );

    iced::widget::scrollable(portal)
        .style(design::scrollable_style)
        .height(iced::Length::Shrink)
        .into()
}

fn drift_diff_section<'a>(citation: &'a GlassCitationOverlay) -> iced::Element<'a, ExploreEvent> {
    let mode_bar = iced::widget::row![
        iced::widget::text("Source drift diff")
            .size(design::TEXT_XS)
            .font(bold_font())
            .style(role_text(design::Role::Warning)),
        iced::widget::space().width(iced::Length::Fill),
        diff_mode_button(DiffViewMode::Unified, citation.diff_mode),
        diff_mode_button(DiffViewMode::SideBySide, citation.diff_mode),
    ]
    .spacing(design::SPACE_XS)
    .align_y(iced::Alignment::Center);

    let diff_body: iced::Element<'a, ExploreEvent> = if citation.diff_lines.is_empty() {
        iced::widget::text(format!(
            "Current HEAD excerpt: {}",
            citation.current_excerpt
        ))
        .size(design::TEXT_XS)
        .style(design::muted_text)
        .into()
    } else {
        match citation.diff_mode {
            DiffViewMode::Unified => unified_diff(&citation.diff_lines),
            DiffViewMode::SideBySide => side_by_side_diff(
                &citation.cited_revision,
                &citation.current_revision,
                &citation.diff_lines,
            ),
        }
    };

    iced::widget::column![mode_bar, diff_body]
        .spacing(design::SPACE_XS)
        .into()
}

fn diff_mode_button<'a>(
    mode: DiffViewMode,
    current: DiffViewMode,
) -> iced::Element<'a, ExploreEvent> {
    iced::widget::button(iced::widget::text(mode.label()).size(design::TEXT_XS))
        .padding([3, 8])
        .style(design::selectable(selection_of(mode == current)))
        .on_press(ExploreEvent::GlassSetDiffMode(mode))
        .into()
}

fn unified_diff<'a>(lines: &'a [GlassDiffLine]) -> iced::Element<'a, ExploreEvent> {
    let mut column = iced::widget::column![].spacing(1);
    for line in lines {
        let (prefix, style): (&str, fn(&iced::Theme) -> iced::widget::text::Style) = match line.kind
        {
            DiffLineKind::Context => ("  ", design::faint_text),
            DiffLineKind::Removed => ("− ", design::danger_text),
            DiffLineKind::Added => ("+ ", design::accent_text),
        };
        let old_num = format_line_no(line.old_line);
        let new_num = format_line_no(line.new_line);
        let rendered = format!("{old_num} {new_num} {prefix}{}", line.text);
        column = column.push(
            iced::widget::text(rendered)
                .size(design::TEXT_XS)
                .font(monospace_font())
                .style(style),
        );
    }
    iced::widget::container(column)
        .width(iced::Length::Fill)
        .padding(design::SPACE_XS)
        .style(design::raised_surface)
        .into()
}

fn side_by_side_diff<'a>(
    cited_rev: &'a str,
    current_rev: &'a str,
    lines: &'a [GlassDiffLine],
) -> iced::Element<'a, ExploreEvent> {
    let mut left = iced::widget::column![
        iced::widget::text(format!("Cited @ {cited_rev}"))
            .size(design::TEXT_XS)
            .font(bold_font())
            .style(design::muted_text),
    ]
    .spacing(1)
    .width(iced::Length::FillPortion(1));

    let mut right = iced::widget::column![
        iced::widget::text(format!("HEAD @ {current_rev}"))
            .size(design::TEXT_XS)
            .font(bold_font())
            .style(design::muted_text),
    ]
    .spacing(1)
    .width(iced::Length::FillPortion(1));

    for line in lines {
        match line.kind {
            DiffLineKind::Context => {
                let left_text = format!("{}   {}", format_line_no(line.old_line), line.text);
                let right_text = format!("{}   {}", format_line_no(line.new_line), line.text);
                left = left.push(
                    iced::widget::text(left_text)
                        .size(design::TEXT_XS)
                        .font(monospace_font())
                        .style(design::faint_text),
                );
                right = right.push(
                    iced::widget::text(right_text)
                        .size(design::TEXT_XS)
                        .font(monospace_font())
                        .style(design::faint_text),
                );
            }
            DiffLineKind::Removed => {
                let left_text = format!("{} − {}", format_line_no(line.old_line), line.text);
                left = left.push(
                    iced::widget::text(left_text)
                        .size(design::TEXT_XS)
                        .font(monospace_font())
                        .style(design::danger_text),
                );
                right = right.push(
                    iced::widget::text(" ")
                        .size(design::TEXT_XS)
                        .font(monospace_font()),
                );
            }
            DiffLineKind::Added => {
                let right_text = format!("{} + {}", format_line_no(line.new_line), line.text);
                left = left.push(
                    iced::widget::text(" ")
                        .size(design::TEXT_XS)
                        .font(monospace_font()),
                );
                right = right.push(
                    iced::widget::text(right_text)
                        .size(design::TEXT_XS)
                        .font(monospace_font())
                        .style(design::accent_text),
                );
            }
        }
    }

    iced::widget::container(iced::widget::row![left, right].spacing(design::SPACE_SM))
        .width(iced::Length::Fill)
        .padding(design::SPACE_XS)
        .style(design::raised_surface)
        .into()
}

fn format_line_no(number: Option<u32>) -> String {
    match number {
        Some(n) => format!("{n:>3}"),
        None => "   ".to_owned(),
    }
}

fn modal_backdrop(theme: &iced::Theme) -> iced::widget::container::Style {
    let base = theme.palette().background;
    iced::widget::container::Style {
        background: Some(
            iced::Color {
                r: base.r,
                g: base.g,
                b: base.b,
                a: 0.72,
            }
            .into(),
        ),
        ..iced::widget::container::Style::default()
    }
}

// ---------------------------------------------------------------------------
// Capability #4: Living Standing-Query Atlas Notes
// ---------------------------------------------------------------------------

/// Render the Living Standing-Query Atlas panel containing evaluated inline query blocks.
pub fn living_atlas_panel<'a>(view: &'a LivingAtlasView) -> iced::Element<'a, ExploreEvent> {
    let caption = format!(
        "{} · scope {} · rev {}",
        if view.note_title.is_empty() {
            "Living Atlas Note"
        } else {
            view.note_title.as_str()
        },
        if view.scope_label.is_empty() {
            "default"
        } else {
            view.scope_label.as_str()
        },
        if view.revision_label.is_empty() {
            "head"
        } else {
            view.revision_label.as_str()
        },
    );

    let badge_text = if view.is_previewing {
        "evaluating…".to_owned()
    } else {
        format!("{} standing queries", view.blocks.len())
    };
    let badge_tone = if view.is_previewing {
        BadgeTone::Warning
    } else if view.blocks.is_empty() {
        BadgeTone::Neutral
    } else {
        BadgeTone::Positive
    };

    let controls = iced::widget::row![
        iced::widget::button(iced::widget::text("Refresh queries").size(design::TEXT_XS))
            .padding([4, 9])
            .style(design::secondary_button)
            .on_press(ExploreEvent::LivingRefreshQueries),
        iced::widget::button(iced::widget::text("Show Datalog").size(design::TEXT_XS))
            .padding([4, 9])
            .style(design::selectable(selection_of(view.show_query_source)))
            .on_press(ExploreEvent::LivingToggleQuerySource),
        iced::widget::space().width(iced::Length::Fill),
        iced::widget::button(iced::widget::text("Generate Atlas Note").size(design::TEXT_XS),)
            .padding([4, 10])
            .style(design::primary_button)
            .on_press(ExploreEvent::LivingGenerateAtlasNote),
    ]
    .spacing(design::SPACE_XS)
    .align_y(iced::Alignment::Center);

    let mut content = iced::widget::column![
        section_header("Living Standing Queries", badge_text, badge_tone, caption),
        controls,
    ]
    .spacing(design::SPACE_SM);

    if let Some(note) = view.status_note.as_deref().filter(|s| !s.is_empty()) {
        content = content.push(
            iced::widget::text(note)
                .size(design::TEXT_XS)
                .style(design::muted_text),
        );
    }

    content = content.push(divider());

    if view.blocks.is_empty() {
        content = content.push(empty_card(
            "No inline standing queries in this note",
            "Generate a Living Atlas Note to embed live Datalog tables for active entities, beliefs, and open conflicts.",
        ));
    } else {
        let source_visibility = if view.show_query_source {
            QuerySourceVisibility::Shown
        } else {
            QuerySourceVisibility::Hidden
        };
        for block in &view.blocks {
            let selected =
                selection_of(view.selected_block_id.as_deref() == Some(block.id.as_str()));
            content = content.push(living_query_card(block, selected, source_visibility));
        }
    }

    content.into()
}

/// Whether a [`LivingQueryBlock`] expands its Datalog query source inline.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub enum QuerySourceVisibility {
    Shown,
    Hidden,
}

/// Render one inline Living Standing-Query block (upstream themed badge header + compact table).
pub fn living_query_card<'a>(
    block: &'a LivingQueryBlock,
    selected: design::Selected,
    source_visibility: QuerySourceVisibility,
) -> iced::Element<'a, ExploreEvent> {
    let (status_label, status_tone) = match &block.status {
        LivingQueryStatus::Live => (
            format!("live · {}", block.evaluated_at_revision),
            BadgeTone::Positive,
        ),
        LivingQueryStatus::Stale { behind_revs } => {
            (format!("stale −{behind_revs} revs"), BadgeTone::Warning)
        }
        LivingQueryStatus::Error { .. } => ("query error".to_owned(), BadgeTone::Danger),
    };

    let row_pill = if block.truncated {
        format!("{}/{} rows", block.rows.len(), block.total_rows)
    } else {
        format!("{} rows", block.total_rows)
    };

    let header = iced::widget::row![
        iced::widget::button(
            iced::widget::text(block.title.as_str())
                .size(design::TEXT_BODY)
                .font(bold_font()),
        )
        .padding([2, 6])
        .style(design::selectable(selected))
        .on_press(ExploreEvent::LivingSelectBlock(block.id.clone())),
        pill_themed(status_label, status_tone),
        pill_themed(row_pill, BadgeTone::Accent),
    ]
    .spacing(design::SPACE_XS)
    .align_y(iced::Alignment::Center)
    .wrap();

    let mut column = iced::widget::column![header].spacing(design::SPACE_XS);

    if matches!(source_visibility, QuerySourceVisibility::Shown) && !block.query_source.is_empty() {
        column = column.push(
            iced::widget::container(
                iced::widget::text(block.query_source.as_str())
                    .size(design::TEXT_XS)
                    .font(monospace_font())
                    .style(design::muted_text),
            )
            .width(iced::Length::Fill)
            .padding(design::SPACE_XS)
            .style(design::raised_surface),
        );
    }

    if let LivingQueryStatus::Error { message } = &block.status {
        column = column.push(
            iced::widget::text(message.as_str())
                .size(design::TEXT_XS)
                .style(design::danger_text),
        );
    } else if block.rows.is_empty() {
        column = column.push(
            iced::widget::text("Query returned 0 rows at this revision.")
                .size(design::TEXT_XS)
                .style(design::faint_text),
        );
    } else {
        column = column.push(standing_query_table(&block.columns, &block.rows));
    }

    if block.truncated {
        column = column.push(
            iced::widget::text(format!(
                "Showing first {} of {} rows (bounded desktop preview).",
                block.rows.len(),
                block.total_rows
            ))
            .size(design::TEXT_XS)
            .style(design::faint_text),
        );
    }

    iced::widget::container(column)
        .width(iced::Length::Fill)
        .padding(design::SPACE_SM)
        .style(design::raised_surface)
        .into()
}

fn standing_query_table<'a>(
    columns: &'a [String],
    rows: &'a [Vec<String>],
) -> iced::Element<'a, ExploreEvent> {
    let mut table = iced::widget::column![].spacing(0);

    if !columns.is_empty() {
        let mut head = iced::widget::row![].spacing(0);
        for col in columns {
            head = head.push(
                iced::widget::container(
                    iced::widget::text(col.as_str())
                        .size(design::TEXT_XS)
                        .font(bold_font())
                        .style(design::muted_text),
                )
                .padding([4, 6])
                .width(iced::Length::FillPortion(1))
                .style(design::table_cell),
            );
        }
        table = table.push(head);
    }

    for row_cells in rows {
        let mut line = iced::widget::row![].spacing(0);
        for cell in row_cells {
            line = line.push(
                iced::widget::container(iced::widget::text(cell.as_str()).size(design::TEXT_XS))
                    .padding([4, 6])
                    .width(iced::Length::FillPortion(1))
                    .style(design::table_cell),
            );
        }
        let target = row_cells.first().cloned().unwrap_or_default();
        if target.is_empty() {
            table = table.push(line);
        } else {
            table = table.push(
                iced::widget::button(line)
                    .padding(0)
                    .width(iced::Length::Fill)
                    .style(design::ghost_button)
                    .on_press(ExploreEvent::LivingOpenRowTarget(target)),
            );
        }
    }

    table.into()
}
