//! Explore desktop views covering all seven magical exploration capabilities.
//!
//! Built directly on Mneme's [`crate::design`] tokens and upstream `rats`
//! theme-adaptive primitives (`iced_widgets::badge::pill_themed`,
//! `iced_widgets::breadcrumb_ribbon::ribbon_themed`,
//! `iced_widgets::popover::glass_card_themed`, and
//! `iced_widgets::timeline_strip::strip_themed`) so every badge, ribbon, glass
//! portal, and belief weather strip adapts automatically across dark and light
//! themes.
// Coordinator wires these standalone views into desktop `state.rs`/`handlers.rs`
// after merging the model and UI branches.
#![allow(dead_code)]

pub mod dto;
pub mod frontier_pane;
pub mod glass_overlay;
pub mod resonance_rail;
pub mod weather_strip;

#[cfg(test)]
mod tests;

use crate::design;
use dto::{ExploreEvent, ExploreTab, ExploreViewModel};
use iced_widgets::badge::{BadgeTone, pill_themed};

/// Full Explore workspace pane with tab switcher, persistent trail ribbon,
/// active surface body, keyboard hint strip, and optional glass citation portal.
pub fn explore_pane<'a>(model: &'a ExploreViewModel) -> iced::Element<'a, ExploreEvent> {
    let header = header_bar(model);
    let tabs = tab_switcher(model);

    let body: iced::Element<'a, ExploreEvent> = match model.active_tab {
        ExploreTab::Resonance => resonance_rail::resonance_rail(&model.resonance),
        ExploreTab::Frontier => frontier_pane::frontier_pane(&model.frontier),
        ExploreTab::LivingAtlas => glass_overlay::living_atlas_panel(&model.living_atlas),
        ExploreTab::Weather => weather_strip::weather_panel(&model.weather),
        ExploreTab::Trail => weather_strip::trail_panel(&model.trail),
    };

    let mut content = iced::widget::column![header, tabs].spacing(design::SPACE_SM);

    if let Some(banner) = model.status_banner.as_deref().filter(|s| !s.is_empty()) {
        content = content.push(
            iced::widget::container(
                iced::widget::text(banner)
                    .size(design::TEXT_XS)
                    .style(design::muted_text),
            )
            .width(iced::Length::Fill)
            .padding([5, 8])
            .style(design::raised_surface),
        );
    }

    // Keep the Memex Trail breadcrumb ribbon visible as a low-profile dock across
    // all Explore tabs whenever hops exist (except on the full Trail tab itself).
    if model.active_tab != ExploreTab::Trail && !model.trail.hops.is_empty() {
        content = content.push(weather_strip::trail_ribbon(&model.trail));
    }

    content = content
        .push(
            iced::widget::scrollable(
                iced::widget::container(body)
                    .width(iced::Length::Fill)
                    .padding(iced::Padding {
                        top: 0.0,
                        right: 14.0,
                        bottom: 0.0,
                        left: 0.0,
                    }),
            )
            .style(design::scrollable_style)
            .height(iced::Length::Fill),
        )
        .push(keyboard_hints(model.active_tab));

    let base = iced::widget::container(content.padding(design::SPACE_MD))
        .width(iced::Length::Fill)
        .height(iced::Length::Fill)
        .style(design::card);

    match model.glass.as_ref() {
        Some(citation) => {
            iced::widget::stack![base, glass_overlay::glass_citation_modal(citation),].into()
        }
        None => base.into(),
    }
}

/// Top header bar with Explore title, live counts, Refresh, and Close actions.
fn header_bar<'a>(model: &'a ExploreViewModel) -> iced::Element<'a, ExploreEvent> {
    let subtitle = format!(
        "{} resonance · {} tensions · {} trail hops",
        model.resonance.matches.len(),
        model.frontier.tensions.len(),
        model.trail.hops.len(),
    );

    iced::widget::row![
        iced::widget::container(iced::widget::space())
            .width(8)
            .height(8)
            .style(design::brand_dot),
        iced::widget::column![
            iced::widget::text("Explore")
                .size(design::TEXT_LG)
                .font(bold_font()),
            iced::widget::text(subtitle)
                .size(design::TEXT_XS)
                .style(design::faint_text),
        ]
        .spacing(1)
        .width(iced::Length::Fill),
        iced::widget::button(iced::widget::text("Refresh").size(design::TEXT_XS))
            .padding([4, 9])
            .style(design::secondary_button)
            .on_press(ExploreEvent::RefreshActive),
        iced::widget::button(iced::widget::text("Close").size(design::TEXT_XS))
            .padding([4, 9])
            .style(design::ghost_button)
            .on_press(ExploreEvent::CloseExplore),
    ]
    .spacing(design::SPACE_SM)
    .align_y(iced::Alignment::Center)
    .into()
}

/// Top-level Explore surface switcher tabs with numeric counts and shortcuts.
fn tab_switcher<'a>(model: &'a ExploreViewModel) -> iced::Element<'a, ExploreEvent> {
    let mut row = iced::widget::row![].spacing(design::SPACE_XS);
    for tab in ExploreTab::ALL {
        let count = tab_count(model, tab);
        let label = if count > 0 {
            format!("[{}] {} ({count})", tab.shortcut(), tab.label())
        } else {
            format!("[{}] {}", tab.shortcut(), tab.label())
        };
        let selected = selection_of(model.active_tab == tab);
        row = row.push(
            iced::widget::button(iced::widget::text(label).size(design::TEXT_SM))
                .padding([5, 10])
                .style(design::selectable(selected))
                .on_press(ExploreEvent::SelectTab(tab)),
        );
    }
    row.wrap().into()
}

fn tab_count(model: &ExploreViewModel, tab: ExploreTab) -> u32 {
    let raw = match tab {
        ExploreTab::Resonance => model.resonance.matches.len(),
        ExploreTab::Frontier => model
            .frontier
            .tensions
            .len()
            .saturating_add(model.frontier.sparks.len())
            .saturating_add(model.frontier.unbound_gold.len()),
        ExploreTab::LivingAtlas => model.living_atlas.blocks.len(),
        ExploreTab::Weather => model.weather.cells.len(),
        ExploreTab::Trail => model.trail.hops.len(),
    };
    u32::try_from(raw).unwrap_or(u32::MAX)
}

/// Subtle keyboard shortcut legend tailored to the active Explore tab.
fn keyboard_hints<'a>(tab: ExploreTab) -> iced::Element<'a, ExploreEvent> {
    let specific = match tab {
        ExploreTab::Resonance => "Enter run query · click card to jump across vaults",
        ExploreTab::Frontier => "Assume False simulates contraction · Why Not? checks derivation",
        ExploreTab::LivingAtlas => "Standing queries evaluate read-only · toggle source to inspect",
        ExploreTab::Weather => "◀ / ▶ step revisions · click any slot on the weather strip",
        ExploreTab::Trail => "Click breadcrumb hop to revisit · Crystallize Trail commits research",
    };
    iced::widget::container(
        iced::widget::row![
            iced::widget::text("1–5 switch lens")
                .size(design::TEXT_XS)
                .style(design::faint_text),
            iced::widget::text("·")
                .size(design::TEXT_XS)
                .style(design::faint_text),
            iced::widget::text(specific)
                .size(design::TEXT_XS)
                .style(design::faint_text),
        ]
        .spacing(design::SPACE_XS)
        .wrap(),
    )
    .width(iced::Length::Fill)
    .padding([4, 6])
    .style(design::raised_surface)
    .into()
}

// ---------------------------------------------------------------------------
// Shared visual helpers for `views/explore/*`
// ---------------------------------------------------------------------------

pub(super) fn bold_font() -> iced::Font {
    design::typeface::support().bold()
}

pub(super) fn monospace_font() -> iced::Font {
    design::typeface::support().monospace()
}

/// Convert a boolean condition to [`design::Selected`] without passing raw bools
/// across public view helpers.
pub(super) const fn selection_of(is_selected: bool) -> design::Selected {
    if is_selected {
        design::Selected::Yes
    } else {
        design::Selected::No
    }
}

/// Subtle horizontal hairline divider using the theme border color.
pub(super) fn divider<'a, Message: 'a>() -> iced::Element<'a, Message> {
    iced::widget::container(iced::widget::space())
        .width(iced::Length::Fill)
        .height(1)
        .style(design::rule)
        .into()
}

/// Section header with title, upstream themed badge pill, and muted caption.
pub(super) fn section_header<'a, Message: 'a>(
    title: &'a str,
    count_label: String,
    tone: BadgeTone,
    caption: impl Into<String>,
) -> iced::Element<'a, Message> {
    iced::widget::column![
        iced::widget::row![
            iced::widget::text(title)
                .size(design::TEXT_MD)
                .font(bold_font()),
            pill_themed(count_label, tone),
        ]
        .spacing(design::SPACE_SM)
        .align_y(iced::Alignment::Center),
        iced::widget::text(caption.into())
            .size(design::TEXT_XS)
            .style(design::muted_text),
    ]
    .spacing(2)
    .into()
}

/// Semantic subtle tinted card surface for coral/amber/teal severity highlights.
pub(super) fn role_tinted_card(
    role: design::Role,
) -> impl Fn(&iced::Theme) -> iced::widget::container::Style {
    move |theme| {
        let palette = theme.palette();
        let accent = match role {
            design::Role::Neutral => design::border_color(theme),
            design::Role::Accent => palette.primary,
            design::Role::Success => palette.success,
            design::Role::Warning => palette.warning,
            design::Role::Danger => palette.danger,
        };
        let fill = mix_color(accent, palette.background, 0.90);
        let stroke = mix_color(accent, palette.background, 0.58);
        iced::widget::container::Style {
            background: Some(fill.into()),
            text_color: Some(palette.text),
            border: iced::Border {
                color: stroke,
                width: 1.0,
                radius: design::RADIUS_MD.into(),
            },
            ..iced::widget::container::Style::default()
        }
    }
}

/// Theme-adaptive color for a semantic [`design::Role`].
pub(super) fn role_color(theme: &iced::Theme, role: design::Role) -> iced::Color {
    let palette = theme.palette();
    match role {
        design::Role::Neutral => design::muted(theme),
        design::Role::Accent => palette.primary,
        design::Role::Success => palette.success,
        design::Role::Warning => palette.warning,
        design::Role::Danger => palette.danger,
    }
}

/// Role-colored text style that adapts cleanly across dark and light themes.
pub(super) fn role_text(role: design::Role) -> impl Fn(&iced::Theme) -> iced::widget::text::Style {
    move |theme| iced::widget::text::Style {
        color: Some(role_color(theme, role)),
    }
}

/// Linear interpolation between two colors in RGBA space.
pub(super) fn mix_color(left: iced::Color, right: iced::Color, amount: f32) -> iced::Color {
    let t = amount.clamp(0.0, 1.0);
    iced::Color {
        r: left.r + (right.r - left.r) * t,
        g: left.g + (right.g - left.g) * t,
        b: left.b + (right.b - left.b) * t,
        a: left.a + (right.a - left.a) * t,
    }
}

/// Format an empty-state placeholder card with restrained typography.
pub(super) fn empty_card<'a, Message: 'a>(
    headline: &'a str,
    guidance: &'a str,
) -> iced::Element<'a, Message> {
    iced::widget::container(
        iced::widget::column![
            iced::widget::text(headline)
                .size(design::TEXT_SM)
                .font(bold_font()),
            iced::widget::text(guidance)
                .size(design::TEXT_XS)
                .style(design::muted_text),
        ]
        .spacing(design::SPACE_XS),
    )
    .width(iced::Length::Fill)
    .padding(design::SPACE_MD)
    .style(design::raised_surface)
    .into()
}
