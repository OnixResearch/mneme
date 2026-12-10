//! Capabilities #2 & #3: Epistemic Leverage Frontier pane + inline
//! "Assume False" Counterfactual Blast Radius & "Why Not?" cards.
//!
//! Organizes epistemic leverage into three ranked lenses with upstream
//! `iced_widgets::badge::pill_themed` severity indicators:
//! - Tension Hotspots (coral/amber) with one-click "Assume False" simulation
//! - Near-Bridge Sparks (amber/teal) across scopes and peer vaults
//! - Unbound Gold (teal) for dense notes lacking entity bindings

use crate::design;
use iced_widgets::badge::{BadgeTone, pill_themed};

use super::dto::{
    BridgeSpark, CounterfactualImpact, CounterfactualView, ExploreEvent, FrontierSection,
    FrontierView, TensionHotspot, UnboundGoldItem, WhyNotView,
};
use super::{
    bold_font, divider, empty_card, monospace_font, role_text, role_tinted_card, section_header,
    selection_of,
};

/// Render the Epistemic Leverage Frontier pane with inline Counterfactual & Why-Not cards.
pub fn frontier_pane<'a>(view: &'a FrontierView) -> iced::Element<'a, ExploreEvent> {
    let context_caption = format!(
        "vault {} · scope {} · rev {}",
        non_empty(&view.vault_label, "active"),
        non_empty(&view.scope_label, "default"),
        non_empty(&view.revision_label, "head"),
    );

    let total_items = view
        .tensions
        .len()
        .saturating_add(view.sparks.len())
        .saturating_add(view.unbound_gold.len());
    let badge_text = if view.is_loading {
        "analyzing…".to_owned()
    } else {
        format!("{total_items} signals")
    };
    let badge_tone = if view.is_loading {
        BadgeTone::Warning
    } else if !view.tensions.is_empty() {
        BadgeTone::Danger
    } else if total_items > 0 {
        BadgeTone::Positive
    } else {
        BadgeTone::Neutral
    };

    let mut content = iced::widget::column![
        section_header(
            "Epistemic Leverage Frontier",
            badge_text,
            badge_tone,
            context_caption,
        ),
        lens_filter_bar(view),
    ]
    .spacing(design::SPACE_SM);

    if let Some(note) = view.status_note.as_deref().filter(|s| !s.is_empty()) {
        content = content.push(
            iced::widget::text(note)
                .size(design::TEXT_XS)
                .style(design::muted_text),
        );
    }

    // Inline Capability #2: "Assume False" blast-radius simulation card.
    if let Some(counterfactual) = view.counterfactual.as_ref() {
        content = content.push(counterfactual_card(counterfactual));
    }

    // Inline Capability #2: "Why Not?" explain-missing card.
    if view.is_why_not_open {
        content = content.push(why_not_card(&view.why_not));
    }

    content = content.push(divider());

    let show_tensions = matches!(
        view.active_section,
        FrontierSection::All | FrontierSection::Tensions
    );
    let show_sparks = matches!(
        view.active_section,
        FrontierSection::All | FrontierSection::Sparks
    );
    let show_unbound = matches!(
        view.active_section,
        FrontierSection::All | FrontierSection::Unbound
    );

    if show_tensions {
        content = content.push(tensions_section(
            &view.tensions,
            view.counterfactual.as_ref().map(|cf| cf.target_id.as_str()),
        ));
    }
    if show_sparks {
        content = content.push(sparks_section(&view.sparks));
    }
    if show_unbound {
        content = content.push(unbound_gold_section(&view.unbound_gold));
    }

    content.into()
}

fn lens_filter_bar<'a>(view: &'a FrontierView) -> iced::Element<'a, ExploreEvent> {
    let mut row = iced::widget::row![].spacing(design::SPACE_XS);
    for section in FrontierSection::ALL {
        let count = match section {
            FrontierSection::All => view
                .tensions
                .len()
                .saturating_add(view.sparks.len())
                .saturating_add(view.unbound_gold.len()),
            FrontierSection::Tensions => view.tensions.len(),
            FrontierSection::Sparks => view.sparks.len(),
            FrontierSection::Unbound => view.unbound_gold.len(),
        };
        let label = format!("{} ({count})", section.label());
        let selected = selection_of(view.active_section == section);
        row = row.push(
            iced::widget::button(iced::widget::text(label).size(design::TEXT_XS))
                .padding([4, 9])
                .style(design::selectable(selected))
                .on_press(ExploreEvent::FrontierSelectSection(section)),
        );
    }

    row = row.push(
        iced::widget::button(iced::widget::text("Why Not?").size(design::TEXT_XS))
            .padding([4, 9])
            .style(design::selectable(selection_of(view.is_why_not_open)))
            .on_press(ExploreEvent::ToggleWhyNot),
    );
    row.wrap().into()
}

// ---------------------------------------------------------------------------
// Capability #2: Inline "Assume False" Counterfactual Blast Radius Card
// ---------------------------------------------------------------------------

/// Standalone renderer for the "Assume False" counterfactual blast-radius card.
pub fn counterfactual_card<'a>(view: &'a CounterfactualView) -> iced::Element<'a, ExploreEvent> {
    let header = iced::widget::row![
        pill_themed("ASSUME FALSE", BadgeTone::Danger),
        iced::widget::text(view.target_label.as_str())
            .size(design::TEXT_BODY)
            .font(bold_font())
            .width(iced::Length::Fill),
        pill_themed(view.target_status.as_str(), BadgeTone::Warning),
        iced::widget::button(iced::widget::text("Dismiss").size(design::TEXT_XS))
            .padding([3, 8])
            .style(design::ghost_button)
            .on_press(ExploreEvent::DismissCounterfactual),
    ]
    .spacing(design::SPACE_XS)
    .align_y(iced::Alignment::Center);

    let summary_pills = iced::widget::row![
        pill_themed(
            format!("▼ {} collapse", view.collapsed.len()),
            BadgeTone::Danger
        ),
        pill_themed(
            format!("▲ {} survive", view.surviving.len()),
            BadgeTone::Positive,
        ),
        pill_themed(
            format!("◆ {} decisions affected", view.affected_decisions.len()),
            BadgeTone::Warning,
        ),
    ]
    .spacing(design::SPACE_XS)
    .wrap();

    let mut column = iced::widget::column![header, summary_pills].spacing(design::SPACE_SM);

    if view.is_computing {
        column = column.push(
            iced::widget::text("Computing read-only Hansson kernel contraction…")
                .size(design::TEXT_XS)
                .style(design::muted_text),
        );
    } else {
        if !view.contraction_summary.is_empty() {
            column = column.push(
                iced::widget::text(view.contraction_summary.as_str())
                    .size(design::TEXT_XS)
                    .style(design::muted_text),
            );
        }

        if !view.collapsed.is_empty() {
            column = column.push(impact_list(
                "Collapsing assertions",
                "▼",
                design::Role::Danger,
                &view.collapsed,
            ));
        }

        if !view.affected_decisions.is_empty() {
            column = column.push(impact_list(
                "Affected decisions",
                "◆",
                design::Role::Warning,
                &view.affected_decisions,
            ));
        }

        if !view.surviving.is_empty() {
            column = column.push(impact_list(
                "Surviving with independent support",
                "▲",
                design::Role::Success,
                &view.surviving,
            ));
        }
    }

    column = column.push(
        iced::widget::text(
            "Read-only counterfactual simulation · committed workspace state is never modified.",
        )
        .size(design::TEXT_XS)
        .style(design::faint_text),
    );

    iced::widget::container(column)
        .width(iced::Length::Fill)
        .padding(design::SPACE_MD)
        .style(role_tinted_card(design::Role::Danger))
        .into()
}

fn impact_list<'a>(
    heading: &'a str,
    glyph: &'a str,
    role: design::Role,
    items: &'a [CounterfactualImpact],
) -> iced::Element<'a, ExploreEvent> {
    let mut column = iced::widget::column![
        iced::widget::text(heading)
            .size(design::TEXT_XS)
            .font(bold_font())
            .style(role_text(role)),
    ]
    .spacing(3);

    for item in items {
        let roots_suffix = if item.alternative_roots > 0 {
            format!(" · {} alt roots", item.alternative_roots)
        } else {
            String::new()
        };
        let detail = format!(
            "{glyph} [{}] {}{roots_suffix} — {}",
            item.kind, item.label, item.reason
        );
        column = column.push(
            iced::widget::text(detail)
                .size(design::TEXT_XS)
                .style(role_text(role)),
        );
    }

    column.into()
}

// ---------------------------------------------------------------------------
// Capability #2: Inline "Why Not?" Explain-Missing Card
// ---------------------------------------------------------------------------

/// Standalone renderer for the "Why Not?" Datalog derivation diagnostic card.
pub fn why_not_card<'a>(view: &'a WhyNotView) -> iced::Element<'a, ExploreEvent> {
    let header = iced::widget::row![
        pill_themed("WHY NOT?", BadgeTone::Accent),
        iced::widget::text("Explain missing derivation")
            .size(design::TEXT_SM)
            .font(bold_font())
            .width(iced::Length::Fill),
        iced::widget::button(iced::widget::text("Hide").size(design::TEXT_XS))
            .padding([3, 8])
            .style(design::ghost_button)
            .on_press(ExploreEvent::ToggleWhyNot),
    ]
    .spacing(design::SPACE_XS)
    .align_y(iced::Alignment::Center);

    let inputs = iced::widget::row![
        iced::widget::text_input("Predicate (e.g. corroborated)", &view.predicate_input)
            .on_input(ExploreEvent::WhyNotPredicateChanged)
            .on_submit(ExploreEvent::RunWhyNot)
            .style(design::text_input_style)
            .width(iced::Length::FillPortion(2)),
        iced::widget::text_input("Terms (comma-separated)", &view.terms_input)
            .on_input(ExploreEvent::WhyNotTermsChanged)
            .on_submit(ExploreEvent::RunWhyNot)
            .style(design::text_input_style)
            .width(iced::Length::FillPortion(3)),
        iced::widget::button(iced::widget::text("Explain").size(design::TEXT_XS))
            .padding([5, 10])
            .style(design::primary_button)
            .on_press(ExploreEvent::RunWhyNot),
    ]
    .spacing(design::SPACE_XS)
    .align_y(iced::Alignment::Center);

    let mut column = iced::widget::column![header, inputs].spacing(design::SPACE_SM);

    if view.is_computing {
        column = column.push(
            iced::widget::text("Evaluating missing witnesses and defeaters…")
                .size(design::TEXT_XS)
                .style(design::muted_text),
        );
    } else if !view.predicate.is_empty() {
        let atom = format!("{}({})", view.predicate, view.terms.join(", "));
        let (status_label, status_tone) = if view.derived {
            ("derived", BadgeTone::Positive)
        } else {
            ("not derived", BadgeTone::Warning)
        };
        column = column.push(
            iced::widget::row![
                iced::widget::text(atom)
                    .size(design::TEXT_XS)
                    .font(monospace_font()),
                pill_themed(status_label, status_tone),
            ]
            .spacing(design::SPACE_SM)
            .align_y(iced::Alignment::Center)
            .wrap(),
        );

        if !view.missing_witnesses.is_empty() {
            column = column.push(why_not_bucket(
                "Missing witnesses",
                design::Role::Warning,
                &view.missing_witnesses,
            ));
        }
        if !view.undefeated_defeaters.is_empty() {
            column = column.push(why_not_bucket(
                "Undefeated defeaters",
                design::Role::Danger,
                &view.undefeated_defeaters,
            ));
        }
        if !view.blocking_rules.is_empty() {
            column = column.push(why_not_bucket(
                "Blocking rules",
                design::Role::Accent,
                &view.blocking_rules,
            ));
        }
        if let Some(note) = view.explanation_note.as_deref().filter(|s| !s.is_empty()) {
            column = column.push(
                iced::widget::text(note)
                    .size(design::TEXT_XS)
                    .style(design::muted_text),
            );
        }
    }

    iced::widget::container(column)
        .width(iced::Length::Fill)
        .padding(design::SPACE_MD)
        .style(design::raised_surface)
        .into()
}

fn why_not_bucket<'a>(
    title: &'a str,
    role: design::Role,
    entries: &'a [String],
) -> iced::Element<'a, ExploreEvent> {
    let mut column = iced::widget::column![
        iced::widget::text(title)
            .size(design::TEXT_XS)
            .font(bold_font())
            .style(role_text(role)),
    ]
    .spacing(2);

    for entry in entries {
        column = column.push(
            iced::widget::text(format!("· {entry}"))
                .size(design::TEXT_XS)
                .font(monospace_font())
                .style(design::muted_text),
        );
    }

    column.into()
}

// ---------------------------------------------------------------------------
// Capability #3: Frontier Lens Sections
// ---------------------------------------------------------------------------

fn tensions_section<'a>(
    tensions: &'a [TensionHotspot],
    simulated_target: Option<&'a str>,
) -> iced::Element<'a, ExploreEvent> {
    let mut column = iced::widget::column![section_header(
        "Tension Hotspots",
        format!("{}", tensions.len()),
        if tensions.is_empty() {
            BadgeTone::Neutral
        } else {
            BadgeTone::Danger
        },
        "Conflicted assertions, open defeaters, and low-corroboration beliefs.",
    )]
    .spacing(design::SPACE_XS);

    if tensions.is_empty() {
        column = column.push(empty_card(
            "No epistemic tension hotspots",
            "Active beliefs in this scope currently have no unresolved conflicts or open defeaters.",
        ));
    } else {
        for hotspot in tensions {
            let is_simulated = selection_of(simulated_target == Some(hotspot.record_id.as_str()));
            column = column.push(tension_card(hotspot, is_simulated));
        }
    }

    column.into()
}

fn tension_card<'a>(
    hotspot: &'a TensionHotspot,
    simulated: design::Selected,
) -> iced::Element<'a, ExploreEvent> {
    let mut badges = iced::widget::row![
        pill_themed(hotspot.severity.label(), hotspot.severity.tone()),
        pill_themed(hotspot.kind.as_str(), BadgeTone::Neutral),
        pill_themed(
            format!("{} roots", hotspot.independent_roots),
            if hotspot.independent_roots <= 1 {
                BadgeTone::Warning
            } else {
                BadgeTone::Positive
            },
        ),
    ]
    .spacing(design::SPACE_XS);

    if hotspot.conflict_count > 0 {
        badges = badges.push(pill_themed(
            format!("{} conflicts", hotspot.conflict_count),
            BadgeTone::Danger,
        ));
    }

    let mut actions = iced::widget::row![
        iced::widget::button(iced::widget::text("Inspect").size(design::TEXT_XS))
            .padding([3, 8])
            .style(design::secondary_button)
            .on_press(ExploreEvent::FrontierInspectTension(
                hotspot.record_id.clone(),
            )),
    ]
    .spacing(design::SPACE_XS);

    if hotspot.can_assume_false {
        let label = match simulated {
            design::Selected::Yes => "Assume False · active",
            design::Selected::No => "Assume False",
        };
        actions = actions.push(
            iced::widget::button(iced::widget::text(label).size(design::TEXT_XS))
                .padding([3, 9])
                .style(design::selectable(simulated))
                .on_press(ExploreEvent::AssumeFalse(hotspot.record_id.clone())),
        );
    }

    iced::widget::container(
        iced::widget::column![
            badges.wrap(),
            iced::widget::text(hotspot.label.as_str())
                .size(design::TEXT_BODY)
                .font(bold_font()),
            iced::widget::text(hotspot.detail.as_str())
                .size(design::TEXT_XS)
                .style(design::muted_text),
            actions,
        ]
        .spacing(design::SPACE_XS),
    )
    .width(iced::Length::Fill)
    .padding(design::SPACE_SM)
    .style(role_tinted_card(hotspot.severity.role()))
    .into()
}

fn sparks_section<'a>(sparks: &'a [BridgeSpark]) -> iced::Element<'a, ExploreEvent> {
    let mut column = iced::widget::column![section_header(
        "Near-Bridge Sparks",
        format!("{}", sparks.len()),
        if sparks.is_empty() {
            BadgeTone::Neutral
        } else {
            BadgeTone::Warning
        },
        "Entities and concepts appearing across scopes or peer vaults without an explicit link.",
    )]
    .spacing(design::SPACE_XS);

    if sparks.is_empty() {
        column = column.push(empty_card(
            "No unlinked bridge sparks",
            "Cross-scope entities and terms already have explicit linking relations.",
        ));
    } else {
        for spark in sparks {
            column = column.push(spark_card(spark));
        }
    }

    column.into()
}

fn spark_card<'a>(spark: &'a BridgeSpark) -> iced::Element<'a, ExploreEvent> {
    let route = format!(
        "{}/{} ↔ {}/{}",
        spark.left_vault, spark.left_scope, spark.right_vault, spark.right_scope
    );
    let mut terms = iced::widget::row![].spacing(design::SPACE_XS);
    for term in &spark.shared_terms {
        terms = terms.push(pill_themed(term.as_str(), BadgeTone::Accent));
    }

    let actions = iced::widget::row![
        iced::widget::button(iced::widget::text("Inspect bridge").size(design::TEXT_XS))
            .padding([3, 8])
            .style(design::secondary_button)
            .on_press(ExploreEvent::FrontierOpenSpark(spark.id.clone())),
        iced::widget::button(iced::widget::text("Link relation").size(design::TEXT_XS))
            .padding([3, 9])
            .style(design::primary_button)
            .on_press(ExploreEvent::FrontierLinkSpark(spark.id.clone())),
    ]
    .spacing(design::SPACE_XS);

    iced::widget::container(
        iced::widget::column![
            iced::widget::row![
                pill_themed(spark.severity.label(), spark.severity.tone()),
                pill_themed(
                    format!("{}% match", spark.confidence_percent),
                    BadgeTone::Accent
                ),
                iced::widget::text(route)
                    .size(design::TEXT_XS)
                    .style(design::faint_text),
            ]
            .spacing(design::SPACE_XS)
            .align_y(iced::Alignment::Center)
            .wrap(),
            iced::widget::text(spark.label.as_str())
                .size(design::TEXT_BODY)
                .font(bold_font()),
            terms.wrap(),
            actions,
        ]
        .spacing(design::SPACE_XS),
    )
    .width(iced::Length::Fill)
    .padding(design::SPACE_SM)
    .style(role_tinted_card(spark.severity.role()))
    .into()
}

fn unbound_gold_section<'a>(items: &'a [UnboundGoldItem]) -> iced::Element<'a, ExploreEvent> {
    let mut column = iced::widget::column![section_header(
        "Unbound Gold",
        format!("{}", items.len()),
        if items.is_empty() {
            BadgeTone::Neutral
        } else {
            BadgeTone::Positive
        },
        "High-density committed notes with no :entity-id: binding or outgoing relations yet.",
    )]
    .spacing(design::SPACE_XS);

    if items.is_empty() {
        column = column.push(empty_card(
            "No unbound gold remaining",
            "Every high-density note in this scope is bound to an entity or linked into the graph.",
        ));
    } else {
        for item in items {
            column = column.push(unbound_gold_card(item));
        }
    }

    column.into()
}

fn unbound_gold_card<'a>(item: &'a UnboundGoldItem) -> iced::Element<'a, ExploreEvent> {
    let actions = iced::widget::row![
        iced::widget::button(iced::widget::text("Open note").size(design::TEXT_XS))
            .padding([3, 8])
            .style(design::ghost_button)
            .on_press(ExploreEvent::FrontierOpenDocument(item.record_id.clone())),
        iced::widget::button(iced::widget::text("Bind entity").size(design::TEXT_XS))
            .padding([3, 9])
            .style(design::secondary_button)
            .on_press(ExploreEvent::FrontierBindUnboundGold(
                item.record_id.clone(),
            )),
    ]
    .spacing(design::SPACE_XS);

    iced::widget::container(
        iced::widget::column![
            iced::widget::row![
                pill_themed("unbound", BadgeTone::Positive),
                pill_themed(format!("{} words", item.word_count), BadgeTone::Neutral),
                pill_themed(
                    format!("{} candidates", item.candidate_entities),
                    BadgeTone::Accent,
                ),
            ]
            .spacing(design::SPACE_XS)
            .wrap(),
            iced::widget::text(item.title.as_str())
                .size(design::TEXT_BODY)
                .font(bold_font()),
            iced::widget::text(item.path.as_str())
                .size(design::TEXT_XS)
                .style(design::faint_text),
            iced::widget::text(item.detail.as_str())
                .size(design::TEXT_XS)
                .style(design::muted_text),
            actions,
        ]
        .spacing(design::SPACE_XS),
    )
    .width(iced::Length::Fill)
    .padding(design::SPACE_SM)
    .style(role_tinted_card(design::Role::Success))
    .into()
}

fn non_empty<'a>(value: &'a str, fallback: &'a str) -> &'a str {
    if value.is_empty() { fallback } else { value }
}
