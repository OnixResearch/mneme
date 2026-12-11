//! Capability #1: Federated Cross-Vault Resonance side rail.
//!
//! Displays configured Vault Atlas peers, read-only scan status, relevance
//! score pills (via upstream `iced_widgets::badge::pill_themed`), shared
//! entity chips, snippets, and one-click cross-vault jump.

use crate::design;
use iced_widgets::badge::{BadgeTone, pill_themed};

use super::dto::{ExploreEvent, ResonanceMatch, ResonanceView, VaultAtlasBadge, VaultStatus};
use super::{bold_font, divider, empty_card, section_header, selection_of};

/// Render the Federated Cross-Vault Resonance side rail.
pub fn resonance_rail<'a>(view: &'a ResonanceView) -> iced::Element<'a, ExploreEvent> {
    let target = if view.target_label.is_empty() {
        "Active note or federated query"
    } else {
        view.target_label.as_str()
    };

    let filtered: Vec<&ResonanceMatch> = view
        .matches
        .iter()
        .filter(|item| {
            view.active_vault_filter
                .as_deref()
                .is_none_or(|vault| item.vault == vault)
        })
        .collect();

    let count_badge = if view.is_loading {
        "scanning…".to_owned()
    } else {
        format!("{} hits", filtered.len())
    };
    let badge_tone = if view.is_loading {
        BadgeTone::Warning
    } else if filtered.is_empty() {
        BadgeTone::Neutral
    } else {
        BadgeTone::Accent
    };

    let mut content = iced::widget::column![
        section_header("Cross-Vault Resonance", count_badge, badge_tone, target),
        query_bar(view),
        vault_atlas_strip(view),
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

    if filtered.is_empty() {
        let (headline, guidance) = if view.is_loading {
            (
                "Scanning configured peer vaults…",
                "Every peer vault is opened strictly read-only.",
            )
        } else if view.active_vault_filter.is_some() {
            (
                "No resonance hits in this peer vault",
                "Clear the vault filter pill above to inspect matches across all peers.",
            )
        } else {
            (
                "No cross-vault resonances yet",
                "Open a note or enter a query above to discover overlapping entities and passages across peer vaults.",
            )
        };
        content = content.push(empty_card(headline, guidance));
    } else {
        for item in filtered {
            content = content.push(resonance_card(item));
        }
    }

    content.into()
}

fn query_bar<'a>(view: &'a ResonanceView) -> iced::Element<'a, ExploreEvent> {
    iced::widget::row![
        iced::widget::text_input("Resonate across peer vaults…", &view.query_input)
            .on_input(ExploreEvent::ResonanceQueryChanged)
            .on_submit(ExploreEvent::ResonanceRunQuery)
            .style(design::text_input_style)
            .width(iced::Length::Fill),
        iced::widget::button(iced::widget::text("Scan").size(design::TEXT_SM))
            .padding([5, 11])
            .style(design::primary_button)
            .on_press(ExploreEvent::ResonanceRunQuery),
    ]
    .spacing(design::SPACE_XS)
    .align_y(iced::Alignment::Center)
    .into()
}

fn vault_atlas_strip<'a>(view: &'a ResonanceView) -> iced::Element<'a, ExploreEvent> {
    if view.vaults.is_empty() {
        if view.is_loading {
            return iced::widget::space().height(0).into();
        }
        return iced::widget::text("No peer vaults configured in Vault Atlas.")
            .size(design::TEXT_XS)
            .style(design::faint_text)
            .into();
    }

    let all_selected = selection_of(view.active_vault_filter.is_none());
    let mut chips = iced::widget::row![
        iced::widget::button(
            iced::widget::text(format!("All peers ({})", view.vaults.len())).size(design::TEXT_XS),
        )
        .padding([3, 8])
        .style(design::selectable(all_selected))
        .on_press(ExploreEvent::ResonanceFilterVault(None)),
    ]
    .spacing(design::SPACE_XS);

    let mut unavailable_notes = Vec::new();
    for vault in &view.vaults {
        let is_selected =
            selection_of(view.active_vault_filter.as_deref() == Some(vault.name.as_str()));
        chips = chips.push(vault_chip(vault, is_selected));
        if let VaultStatus::Unavailable { reason } = &vault.status {
            unavailable_notes.push(format!("{}: {reason}", vault.name));
        }
    }

    let mut column = iced::widget::column![chips.wrap()].spacing(design::SPACE_XS);
    if !unavailable_notes.is_empty() {
        column = column.push(
            iced::widget::text(format!(
                "Unavailable peer vaults: {}",
                unavailable_notes.join(" · ")
            ))
            .size(design::TEXT_XS)
            .style(design::danger_text),
        );
    }
    column.into()
}

fn vault_chip<'a>(
    vault: &'a VaultAtlasBadge,
    selected: design::Selected,
) -> iced::Element<'a, ExploreEvent> {
    let (status_label, status_tone) = match &vault.status {
        VaultStatus::Online => (
            format!("{}d/{}e", vault.document_count, vault.entity_count),
            BadgeTone::Positive,
        ),
        VaultStatus::Unavailable { .. } => ("offline".to_owned(), BadgeTone::Danger),
    };

    let row = iced::widget::row![
        iced::widget::text(vault.name.as_str())
            .size(design::TEXT_XS)
            .font(bold_font()),
        pill_themed(status_label, status_tone),
    ]
    .spacing(design::SPACE_XS)
    .align_y(iced::Alignment::Center);

    let next_filter = match selected {
        design::Selected::Yes => None,
        design::Selected::No => Some(vault.name.clone()),
    };

    iced::widget::button(row)
        .padding([3, 7])
        .style(design::selectable(selected))
        .on_press(ExploreEvent::ResonanceFilterVault(next_filter))
        .into()
}

fn resonance_card<'a>(item: &'a ResonanceMatch) -> iced::Element<'a, ExploreEvent> {
    let badges = iced::widget::row![
        pill_themed(item.vault.as_str(), BadgeTone::Accent),
        pill_themed(
            format!("{} · {}", item.kind.label(), item.scope),
            item.kind.tone(),
        ),
        pill_themed(
            format!("{}%", item.score_percent),
            score_tone(item.score_percent),
        ),
    ]
    .spacing(design::SPACE_XS)
    .align_y(iced::Alignment::Center)
    .wrap();

    let top_row = iced::widget::row![
        iced::widget::container(badges).width(iced::Length::Fill),
        iced::widget::button(iced::widget::text("Jump →").size(design::TEXT_XS))
            .padding([3, 8])
            .style(design::secondary_button)
            .on_press(ExploreEvent::ResonanceJump {
                vault: item.vault.clone(),
                record_id: item.record_id.clone(),
                path: item.path.clone(),
            }),
    ]
    .spacing(design::SPACE_XS)
    .align_y(iced::Alignment::Center);

    let mut card_body = iced::widget::column![
        top_row,
        iced::widget::text(item.title.as_str())
            .size(design::TEXT_BODY)
            .font(bold_font()),
        iced::widget::text(item.path.as_str())
            .size(design::TEXT_XS)
            .style(design::faint_text),
    ]
    .spacing(design::SPACE_XS);

    if !item.snippet.is_empty() {
        card_body = card_body.push(
            iced::widget::text(item.snippet.as_str())
                .size(design::TEXT_SM)
                .style(design::muted_text),
        );
    }

    if !item.shared_entities.is_empty() {
        let mut entity_row = iced::widget::row![
            iced::widget::text("Shared:")
                .size(design::TEXT_XS)
                .style(design::faint_text),
        ]
        .spacing(design::SPACE_XS)
        .align_y(iced::Alignment::Center);

        for entity in &item.shared_entities {
            entity_row = entity_row.push(
                iced::widget::button(pill_themed(format!("#{entity}"), BadgeTone::Positive))
                    .padding(0)
                    .style(design::ghost_button)
                    .on_press(ExploreEvent::ResonanceFilterEntity(entity.clone())),
            );
        }
        card_body = card_body.push(entity_row.wrap());
    }

    if !item.reasons.is_empty() {
        card_body = card_body.push(
            iced::widget::text(item.reasons.join(" · "))
                .size(design::TEXT_XS)
                .style(design::faint_text),
        );
    }

    iced::widget::container(card_body)
        .width(iced::Length::Fill)
        .padding(design::SPACE_SM)
        .style(design::raised_surface)
        .into()
}

const fn score_tone(score_percent: u8) -> BadgeTone {
    if score_percent >= 80 {
        BadgeTone::Positive
    } else if score_percent >= 50 {
        BadgeTone::Accent
    } else {
        BadgeTone::Neutral
    }
}
