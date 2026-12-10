//! Capabilities #6 & #7:
//! - Capability #6: Belief Weather Map sparkline/event strip built directly on
//!   upstream `iced_widgets::timeline_strip::strip_themed` +
//!   `ratcore::timeline_strip::TimelineStrip`.
//! - Capability #7: Memex Trail breadcrumb ribbon built directly on upstream
//!   `iced_widgets::breadcrumb_ribbon::ribbon_themed` +
//!   `ratcore::breadcrumb::BreadcrumbTrail` with one-click `Crystallize Trail`
//!   button and full chronological hop inspector.

use crate::design;
use iced_widgets::badge::{BadgeTone, pill_themed};
use iced_widgets::breadcrumb_ribbon::{IcedBreadcrumbEvent, ribbon_themed};
use iced_widgets::timeline_strip::{IcedTimelineEvent, strip_themed};

use super::dto::{
    ExploreEvent, MemexTrailView, TrailHopItem, WeatherEventKind, WeatherMapView,
    WeatherRevisionCell,
};
use super::{
    bold_font, divider, empty_card, monospace_font, role_tinted_card, section_header, selection_of,
};

/// Maximum hops displayed in the compact dockable ribbon before collapsing prefix.
const COMPACT_RIBBON_HOPS: usize = 6;

// ---------------------------------------------------------------------------
// Capability #6: Belief Weather Map (`iced_widgets::timeline_strip`)
// ---------------------------------------------------------------------------

/// Compact embeddable Belief Weather Map sparkline/event strip designed to dock
/// directly above or inside the epistemic timeline scrubber.
pub fn weather_strip<'a>(view: &'a WeatherMapView) -> iced::Element<'a, ExploreEvent> {
    let legend = iced::widget::row![
        iced::widget::text("Belief Weather")
            .size(design::TEXT_SM)
            .font(bold_font()),
        pill_themed(format!("+{} ign", view.total_ignited), BadgeTone::Accent),
        pill_themed(format!("✓{} acc", view.total_accepted), BadgeTone::Positive),
        pill_themed(format!("!{} disp", view.total_disputed), BadgeTone::Warning),
        pill_themed(format!("✕{} ret", view.total_retracted), BadgeTone::Danger),
    ]
    .spacing(design::SPACE_XS)
    .align_y(iced::Alignment::Center)
    .wrap();

    let controls = iced::widget::row![
        iced::widget::container(legend).width(iced::Length::Fill),
        iced::widget::button(iced::widget::text("◀").size(design::TEXT_XS))
            .padding([3, 7])
            .style(design::secondary_button)
            .on_press(ExploreEvent::WeatherStepEarlier),
        iced::widget::button(iced::widget::text("▶").size(design::TEXT_XS))
            .padding([3, 7])
            .style(design::secondary_button)
            .on_press(ExploreEvent::WeatherStepLater),
        iced::widget::button(iced::widget::text("Live").size(design::TEXT_XS))
            .padding([3, 8])
            .style(design::secondary_button)
            .on_press(ExploreEvent::WeatherJumpLive),
    ]
    .spacing(design::SPACE_XS)
    .align_y(iced::Alignment::Center);

    let timeline_model = view.to_timeline_strip();
    let sparkline: iced::Element<'a, ExploreEvent> = if timeline_model.is_empty() {
        iced::widget::text(if view.is_loading {
            "Sampling committed revisions for belief transitions…"
        } else {
            "No epistemic revision transitions recorded in this window."
        })
        .size(design::TEXT_XS)
        .style(design::faint_text)
        .into()
    } else {
        let cells = &view.cells;
        strip_themed(&timeline_model, move |IcedTimelineEvent::Select(idx)| {
            let seq = cells.get(idx).map_or(0, |cell| cell.sequence);
            ExploreEvent::WeatherScrubSequence(seq)
        })
    };

    let selected_caption = view
        .selected_sequence
        .and_then(|seq| view.cells.iter().find(|cell| cell.sequence == seq))
        .map(|cell| {
            format!(
                "Selected #{} ({}) · {} active · +{} ign / ✓{} acc / !{} disp / ✕{} ret",
                cell.sequence,
                cell.revision_short,
                cell.active_assertions,
                cell.ignited,
                cell.accepted,
                cell.disputed,
                cell.retracted,
            )
        });

    let mut column = iced::widget::column![controls, sparkline].spacing(design::SPACE_XS);
    if let Some(caption) = selected_caption {
        column = column.push(
            iced::widget::text(caption)
                .size(design::TEXT_XS)
                .style(design::faint_text),
        );
    }

    iced::widget::container(column)
        .width(iced::Length::Fill)
        .padding(design::SPACE_SM)
        .style(design::card)
        .into()
}

/// Full Belief Weather Map tab pairing [`weather_strip`] with the selected
/// revision's detailed epistemic transition readout.
pub fn weather_panel<'a>(view: &'a WeatherMapView) -> iced::Element<'a, ExploreEvent> {
    let caption = format!(
        "scope {} · {} revision stops · peak {} concurrent conflicts",
        if view.scope_label.is_empty() {
            "default"
        } else {
            view.scope_label.as_str()
        },
        view.cells.len(),
        view.peak_conflicts,
    );

    let badge_tone = if view.total_retracted > 0 {
        BadgeTone::Danger
    } else if view.total_disputed > 0 {
        BadgeTone::Warning
    } else if !view.cells.is_empty() {
        BadgeTone::Positive
    } else {
        BadgeTone::Neutral
    };

    let mut content = iced::widget::column![
        section_header(
            "Belief Weather Map",
            format!("{} stops", view.cells.len()),
            badge_tone,
            caption,
        ),
        weather_strip(view),
        divider(),
    ]
    .spacing(design::SPACE_SM);

    let active_cell = view
        .selected_sequence
        .and_then(|seq| view.cells.iter().find(|cell| cell.sequence == seq))
        .or_else(|| view.cells.last());

    match active_cell {
        Some(cell) => content = content.push(weather_detail_card(cell)),
        None => {
            content = content.push(empty_card(
                "No timeline revisions to inspect",
                "Commit assertions or beliefs to watch epistemic ignition, acceptance, dispute, and retraction waves.",
            ));
        }
    }

    content.into()
}

fn weather_detail_card<'a>(cell: &'a WeatherRevisionCell) -> iced::Element<'a, ExploreEvent> {
    let dominant_role = cell
        .dominant_event()
        .map_or(design::Role::Neutral, WeatherEventKind::role);

    let header = iced::widget::row![
        iced::widget::text(format!("Revision #{}", cell.sequence))
            .size(design::TEXT_MD)
            .font(bold_font()),
        pill_themed(cell.revision_short.as_str(), BadgeTone::Accent),
        pill_themed(
            format!("{} active", cell.active_assertions),
            BadgeTone::Neutral
        ),
        iced::widget::space().width(iced::Length::Fill),
        iced::widget::text(format!("{} · {}", cell.actor, cell.committed_at))
            .size(design::TEXT_XS)
            .style(design::faint_text),
    ]
    .spacing(design::SPACE_XS)
    .align_y(iced::Alignment::Center);

    let transitions = iced::widget::row![
        pill_themed(format!("ignited {}", cell.ignited), BadgeTone::Accent),
        pill_themed(format!("accepted {}", cell.accepted), BadgeTone::Positive),
        pill_themed(format!("disputed {}", cell.disputed), BadgeTone::Warning),
        pill_themed(format!("retracted {}", cell.retracted), BadgeTone::Danger),
        pill_themed(
            format!("{} open conflicts", cell.conflict_count),
            if cell.conflict_count > 0 {
                BadgeTone::Danger
            } else {
                BadgeTone::Neutral
            },
        ),
    ]
    .spacing(design::SPACE_XS)
    .wrap();

    let mut column = iced::widget::column![header, transitions].spacing(design::SPACE_SM);

    if cell.highlights.is_empty() {
        column = column.push(
            iced::widget::text("No belief status deltas recorded in this revision.")
                .size(design::TEXT_XS)
                .style(design::muted_text),
        );
    } else {
        let mut list = iced::widget::column![
            iced::widget::text("Belief deltas")
                .size(design::TEXT_XS)
                .font(bold_font())
                .style(design::muted_text),
        ]
        .spacing(2);
        for item in &cell.highlights {
            list = list.push(iced::widget::text(format!("· {item}")).size(design::TEXT_XS));
        }
        column = column.push(list);
    }

    iced::widget::container(column)
        .width(iced::Length::Fill)
        .padding(design::SPACE_MD)
        .style(role_tinted_card(dominant_role))
        .into()
}

// ---------------------------------------------------------------------------
// Capability #7: Memex Trail Breadcrumb Ribbon (`iced_widgets::breadcrumb_ribbon`)
// ---------------------------------------------------------------------------

/// Compact embeddable Memex Trail breadcrumb ribbon backed directly by upstream
/// `iced_widgets::breadcrumb_ribbon::ribbon_themed` with one-click
/// `Crystallize Trail`.
pub fn trail_ribbon<'a>(view: &'a MemexTrailView) -> iced::Element<'a, ExploreEvent> {
    let breadcrumb = view.to_breadcrumb_trail();
    if breadcrumb.is_empty() {
        let trail_title = if view.trail_name.is_empty() {
            "Active Trail"
        } else {
            view.trail_name.as_str()
        };
        return iced::widget::container(
            iced::widget::row![
                pill_themed(trail_title, BadgeTone::Accent),
                iced::widget::text(
                    "No hops yet — explore notes, glass quotes, or peer resonances.",
                )
                .size(design::TEXT_XS)
                .style(design::faint_text)
                .width(iced::Length::Fill),
            ]
            .spacing(design::SPACE_XS)
            .align_y(iced::Alignment::Center),
        )
        .width(iced::Length::Fill)
        .padding([6, 10])
        .style(design::raised_surface)
        .into();
    }

    let action_label = view.can_crystallize().then_some("Crystallize Trail");
    let hops = &view.hops;
    ribbon_themed(
        &breadcrumb,
        COMPACT_RIBBON_HOPS,
        action_label,
        move |event| match event {
            IcedBreadcrumbEvent::Select(abs_idx) => {
                let hop_idx = hops
                    .get(abs_idx)
                    .map_or_else(|| u32::try_from(abs_idx).unwrap_or(0), |hop| hop.index);
                ExploreEvent::TrailJumpHop(hop_idx)
            }
            IcedBreadcrumbEvent::Action => ExploreEvent::TrailCrystallize,
        },
    )
}

/// Full Memex Trail panel with upstream breadcrumb ribbon, crystallization
/// question input, research confirmation banner, and hop-by-hop audit list.
pub fn trail_panel<'a>(view: &'a MemexTrailView) -> iced::Element<'a, ExploreEvent> {
    let caption = format!(
        "trail {} · scope {} · {} hop(s) · {} revision-pinned quote(s)",
        if view.trail_name.is_empty() {
            "active"
        } else {
            view.trail_name.as_str()
        },
        if view.scope_label.is_empty() {
            "default"
        } else {
            view.scope_label.as_str()
        },
        view.hops.len(),
        view.passage_count(),
    );

    let question_bar = iced::widget::row![
        iced::widget::text_input(
            "Investigation question for Crystallize Trail…",
            &view.crystallize_question,
        )
        .on_input(ExploreEvent::TrailQuestionChanged)
        .on_submit(ExploreEvent::TrailCrystallize)
        .style(design::text_input_style)
        .width(iced::Length::Fill),
        iced::widget::button(iced::widget::text("Clear").size(design::TEXT_XS))
            .padding([5, 9])
            .style(design::ghost_button)
            .on_press(ExploreEvent::TrailClear),
    ]
    .spacing(design::SPACE_XS)
    .align_y(iced::Alignment::Center);

    let mut content = iced::widget::column![
        section_header(
            "Memex Trail",
            format!("{} hops", view.hops.len()),
            if view.hops.is_empty() {
                BadgeTone::Neutral
            } else {
                BadgeTone::Accent
            },
            caption,
        ),
        trail_ribbon(view),
        question_bar,
    ]
    .spacing(design::SPACE_SM);

    if view.is_crystallizing {
        content = content.push(
            iced::widget::text("Committing research investigation and passage citations…")
                .size(design::TEXT_XS)
                .style(design::accent_text),
        );
    }

    if let Some(research_id) = view.last_crystallized_id.as_deref() {
        content = content.push(
            iced::widget::container(
                iced::widget::row![
                    pill_themed("crystallized", BadgeTone::Positive),
                    iced::widget::text(format!("Committed research investigation {research_id}"))
                        .size(design::TEXT_XS)
                        .width(iced::Length::Fill),
                    iced::widget::button(
                        iced::widget::text("Open research →").size(design::TEXT_XS),
                    )
                    .padding([3, 8])
                    .style(design::secondary_button)
                    .on_press(ExploreEvent::TrailOpenResearch(research_id.to_owned())),
                ]
                .spacing(design::SPACE_XS)
                .align_y(iced::Alignment::Center),
            )
            .width(iced::Length::Fill)
            .padding(design::SPACE_SM)
            .style(role_tinted_card(design::Role::Success)),
        );
    }

    if let Some(note) = view.status_note.as_deref().filter(|s| !s.is_empty()) {
        content = content.push(
            iced::widget::text(note)
                .size(design::TEXT_XS)
                .style(design::muted_text),
        );
    }

    content = content.push(divider());

    if view.hops.is_empty() {
        content = content.push(empty_card(
            "Trail is empty",
            "Every jump across vaults, glass quotes, and counterfactuals can be recorded here and crystallized into a committed mneme research investigation.",
        ));
    } else {
        for hop in &view.hops {
            let selected = selection_of(view.active_hop_index == Some(hop.index));
            content = content.push(trail_hop_card(hop, selected));
        }
    }

    content.into()
}

fn trail_hop_card<'a>(
    hop: &'a TrailHopItem,
    selected: design::Selected,
) -> iced::Element<'a, ExploreEvent> {
    let mut actions = iced::widget::row![
        iced::widget::button(iced::widget::text("Revisit").size(design::TEXT_XS))
            .padding([3, 8])
            .style(design::selectable(selected))
            .on_press(ExploreEvent::TrailJumpHop(hop.index)),
    ]
    .spacing(design::SPACE_XS);

    if let Some(uri) = hop.passage_uri.as_deref() {
        actions = actions.push(
            iced::widget::button(iced::widget::text("Peek glass").size(design::TEXT_XS))
                .padding([3, 8])
                .style(design::secondary_button)
                .on_press(ExploreEvent::GlassOpenCitation(uri.to_owned())),
        );
    }

    actions = actions.push(iced::widget::space().width(iced::Length::Fill));
    actions = actions.push(
        iced::widget::button(iced::widget::text("Remove").size(design::TEXT_XS))
            .padding([3, 7])
            .style(design::ghost_button)
            .on_press(ExploreEvent::TrailRemoveHop(hop.index)),
    );

    let mut body = iced::widget::column![
        iced::widget::row![
            pill_themed(
                format!("#{}", hop.index.saturating_add(1)),
                BadgeTone::Neutral,
            ),
            pill_themed(hop.kind.tag(), hop.kind.tone()),
            pill_themed(hop.vault.as_str(), BadgeTone::Accent),
            iced::widget::space().width(iced::Length::Fill),
            iced::widget::text(hop.recorded_at.as_str())
                .size(design::TEXT_XS)
                .style(design::faint_text),
        ]
        .spacing(design::SPACE_XS)
        .align_y(iced::Alignment::Center),
        iced::widget::text(hop.label.as_str())
            .size(design::TEXT_BODY)
            .font(bold_font()),
    ]
    .spacing(design::SPACE_XS);

    if let Some(uri) = hop.passage_uri.as_deref() {
        body = body.push(
            iced::widget::text(uri)
                .size(design::TEXT_XS)
                .font(monospace_font())
                .style(design::faint_text),
        );
    }

    if let Some(note) = hop.note.as_deref().filter(|s| !s.is_empty()) {
        body = body.push(
            iced::widget::text(note)
                .size(design::TEXT_XS)
                .style(design::muted_text),
        );
    }

    body = body.push(actions);

    iced::widget::container(body)
        .width(iced::Length::Fill)
        .padding(design::SPACE_SM)
        .style(design::raised_surface)
        .into()
}
