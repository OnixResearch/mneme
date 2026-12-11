//! Context inspector pane: links, backlinks, hover cards, assistant, and history.

use super::*;

pub(in crate::shell::desktop) fn context_pane(
    state: &State,
    layout: mneme_desktop::design::ShellLayout,
) -> iced::Element<'_, Message> {
    let content = match state.context_tab {
        ContextTab::Links => links_section(state),
        ContextTab::Outline => navigation::outline_section(state),
        ContextTab::Properties => properties_section(state),
        ContextTab::Engine => memory_hint(state),
        ContextTab::Assistant => assistant_section(state),
        ContextTab::History => history_section(state),
        ContextTab::Comments => comments::section(state),
        ContextTab::Media => media::section(state),
        ContextTab::Direction => super::direction::view(state),
        ContextTab::Explore => explore_hint(state),
    };
    iced::widget::container(
        iced::widget::column![
            iced::widget::row![
                tab_button("Links", ContextTab::Links, state.context_tab),
                tab_button("Outline", ContextTab::Outline, state.context_tab),
                tab_button("Properties", ContextTab::Properties, state.context_tab),
                tab_button("Memory", ContextTab::Engine, state.context_tab),
                tab_button("Assistant", ContextTab::Assistant, state.context_tab),
                tab_button("History", ContextTab::History, state.context_tab),
                tab_button("Comments", ContextTab::Comments, state.context_tab),
                tab_button("Media", ContextTab::Media, state.context_tab),
                tab_button("Direction", ContextTab::Direction, state.context_tab),
                tab_button("Explore", ContextTab::Explore, state.context_tab),
            ]
            .spacing(4)
            .wrap(),
            iced::widget::scrollable(content)
                .style(mneme_desktop::design::scrollable_style)
                .height(iced::Length::Fill),
        ]
        .spacing(mneme_desktop::design::SPACE_SM)
        .padding(mneme_desktop::design::SPACE_MD),
    )
    .width(layout.context_width())
    .height(iced::Length::Fill)
    .style(mneme_desktop::design::card)
    .into()
}

pub(super) fn assistant_section(state: &State) -> iced::Element<'_, Message> {
    let mut section = iced::widget::column![
        iced::widget::text("Note assistant")
            .size(mneme_desktop::design::TEXT_MD)
            .font(bold_font()),
        iced::widget::text(
            "Questions use bounded note search. Summaries and drafts stay proposals until you insert them; inserted text is still an unsaved editor draft."
        )
        .size(mneme_desktop::design::TEXT_XS)
        .style(mneme_desktop::design::muted_text),
        iced::widget::text_input("Ask a question about this vault", &state.assistant.query)
            .id(FOCUS_ASSISTANT_QUERY)
            .on_input(Message::AssistantQuery)
            .on_submit(Message::AssistantAsk)
            .style(mneme_desktop::design::text_input_style),
        iced::widget::row![
            iced::widget::button("Ask")
                .style(mneme_desktop::design::primary_button)
                .on_press(Message::AssistantAsk),
            iced::widget::button("Summarize note")
                .style(mneme_desktop::design::secondary_button)
                .on_press(Message::AssistantSummarize),
            iced::widget::button("Draft selection")
                .style(mneme_desktop::design::secondary_button)
                .on_press(Message::AssistantDraftSelection),
        ]
        .spacing(4),
    ]
    .spacing(mneme_desktop::design::SPACE_SM);
    if state.assistant.is_running() {
        section = section.push(
            iced::widget::button("Cancel")
                .style(mneme_desktop::design::secondary_button)
                .on_press(Message::AssistantCancel),
        );
    }
    if let Some(problem) = state.assistant_config_problem.as_ref() {
        section = section.push(
            iced::widget::text(format!("Configuration error: {problem}"))
                .size(mneme_desktop::design::TEXT_XS)
                .style(mneme_desktop::design::danger_text),
        );
    }
    if !state.assistant.message.is_empty() {
        section = section.push(
            iced::widget::text(state.assistant.message.clone())
                .size(mneme_desktop::design::TEXT_XS)
                .style(mneme_desktop::design::muted_text),
        );
    }
    if let Some(output) = state.assistant.output.as_ref() {
        section = section.push(assistant_output(output));
    }
    section.into()
}

pub(super) fn assistant_output(
    output: &mneme_desktop::notes::workers::assistant::Output,
) -> iced::Element<'_, Message> {
    let mut content = iced::widget::column![].spacing(mneme_desktop::design::SPACE_XS);
    match output {
        mneme_desktop::notes::workers::assistant::Output::Answer {
            text,
            sources,
            notice,
            coverage,
        } => {
            content = content.push(iced::widget::text("Answer").font(bold_font()));
            content = content.push(iced::widget::text(text.clone()));
            content = content.push(
                iced::widget::text(coverage.clone())
                    .size(mneme_desktop::design::TEXT_XS)
                    .style(mneme_desktop::design::muted_text),
            );
            if let Some(notice) = notice {
                content = content.push(
                    iced::widget::text(notice.clone())
                        .size(mneme_desktop::design::TEXT_XS)
                        .style(mneme_desktop::design::danger_text),
                );
            }
            content = content.push(assistant_source_rows(sources));
        }
        mneme_desktop::notes::workers::assistant::Output::Proposal {
            kind,
            text,
            sources,
        } => {
            let label = match kind {
                mneme_desktop::notes::workers::assistant::ProposalKind::Summary => {
                    "Summary proposal"
                }
                mneme_desktop::notes::workers::assistant::ProposalKind::Draft => "Draft proposal",
            };
            content = content.push(iced::widget::text(label).font(bold_font()));
            content = content.push(iced::widget::text(text.clone()));
            content = content.push(assistant_source_rows(sources));
            content = content.push(
                iced::widget::row![
                    iced::widget::button("Insert")
                        .style(mneme_desktop::design::primary_button)
                        .on_press(Message::AssistantInsert),
                    iced::widget::button("Discard")
                        .style(mneme_desktop::design::secondary_button)
                        .on_press(Message::AssistantDiscard),
                ]
                .spacing(6),
            );
        }
    }
    iced::widget::container(content)
        .padding(8)
        .width(iced::Length::Fill)
        .style(mneme_desktop::design::raised_surface)
        .into()
}

pub(super) fn assistant_source_rows(
    sources: &[mneme_desktop::notes::workers::assistant::Source],
) -> iced::Element<'static, Message> {
    let mut rows = iced::widget::column![
        iced::widget::text("Sources")
            .size(mneme_desktop::design::TEXT_SM)
            .font(bold_font())
    ]
    .spacing(3);
    if sources.is_empty() {
        rows = rows.push(iced::widget::text("No source notes were retrieved."));
    }
    for source in sources {
        let status = if source.is_cited {
            "cited"
        } else {
            "retrieved, not cited"
        };
        let marker = if source.marker.is_empty() {
            "note".to_owned()
        } else {
            source.marker.clone()
        };
        rows = rows.push(
            iced::widget::button(iced::widget::text(format!(
                "{marker} · {} · {status}",
                source.title
            )))
            .width(iced::Length::Fill)
            .padding([3, 5])
            .style(mneme_desktop::design::ghost_button)
            .on_press(Message::AssistantOpenSource(source.document)),
        );
    }
    rows.into()
}

pub(super) fn history_section(state: &State) -> iced::Element<'_, Message> {
    iced::widget::column![
        iced::widget::text("Committed history")
            .size(mneme_desktop::design::TEXT_MD)
            .font(bold_font()),
        iced::widget::text("Browse retained versions from workspace commits.")
            .size(mneme_desktop::design::TEXT_XS)
            .style(mneme_desktop::design::muted_text),
        history_page(state),
        history_comparison(state),
    ]
    .spacing(mneme_desktop::design::SPACE_SM)
    .into()
}

pub(super) fn history_page(state: &State) -> iced::Element<'_, Message> {
    let mut content = iced::widget::column![].spacing(mneme_desktop::design::SPACE_XS);
    let Some(page) = state.history_pages.get(state.history_page_index) else {
        if state.controller.is_none() {
            content = content.push(
                iced::widget::text("Open a note to browse its committed versions.")
                    .size(mneme_desktop::design::TEXT_SM)
                    .style(mneme_desktop::design::muted_text),
            );
        }
        return content.into();
    };
    content = content.push(history_controls());
    content = content.push(
        iced::widget::text(format!(
            "Page {} of {} · revision {} · generation {}{}",
            state.history_page_index.saturating_add(1),
            state.history_pages.len(),
            page.revision,
            page.generation,
            if page.has_more {
                " · older versions available"
            } else {
                ""
            },
        ))
        .size(mneme_desktop::design::TEXT_XS)
        .style(mneme_desktop::design::faint_text),
    );
    for entry in &page.entries {
        content = content.push(history_entry(entry, state.history_selected_sequence));
    }
    if !state.history_message.is_empty() {
        content = content.push(
            iced::widget::text(state.history_message.clone())
                .size(mneme_desktop::design::TEXT_XS)
                .style(mneme_desktop::design::danger_text),
        );
    }
    content.into()
}

pub(super) fn history_controls() -> iced::Element<'static, Message> {
    iced::widget::row![
        iced::widget::button("Newer")
            .padding([4, 8])
            .style(mneme_desktop::design::secondary_button)
            .on_press(Message::HistoryNewer),
        iced::widget::button("Older")
            .padding([4, 8])
            .style(mneme_desktop::design::secondary_button)
            .on_press(Message::HistoryOlder),
        iced::widget::button("Reload")
            .padding([4, 8])
            .style(mneme_desktop::design::secondary_button)
            .on_press(Message::HistoryReload),
    ]
    .spacing(4)
    .into()
}

pub(super) fn history_entry(
    entry: &mneme_desktop::notes::revisions::NoteHistoryEntry,
    selected_sequence: Option<u64>,
) -> iced::Element<'static, Message> {
    let timestamp = entry.committed_at_ns;
    let time = format!(
        "Unix {}.{:09} s",
        timestamp.div_euclid(1_000_000_000),
        timestamp.rem_euclid(1_000_000_000),
    );
    let label = iced::widget::column![
        iced::widget::text(format!("Revision {} · {}", entry.sequence, time))
            .size(mneme_desktop::design::TEXT_XS),
        iced::widget::text(format!(
            "{} · current − version {:+} B",
            entry.actor, entry.current_minus_revision_bytes,
        ))
        .size(mneme_desktop::design::TEXT_XS)
        .style(mneme_desktop::design::muted_text),
    ]
    .spacing(2);
    let is_selected = selected_sequence == Some(entry.sequence);
    iced::widget::button(label)
        .width(iced::Length::Fill)
        .padding([6, 8])
        .style(mneme_desktop::design::selectable(if is_selected {
            mneme_desktop::design::Selected::Yes
        } else {
            mneme_desktop::design::Selected::No
        }))
        .on_press(Message::HistorySelect(entry.sequence))
        .into()
}

pub(super) fn history_comparison(state: &State) -> iced::Element<'_, Message> {
    let Some(comparison) = state.history_comparison.as_ref() else {
        let (message, style): (&str, fn(&iced::Theme) -> iced::widget::text::Style) =
            if state.history_comparison_message.is_empty() {
                (
                    "Select a retained version to compare it with the current note.",
                    mneme_desktop::design::faint_text,
                )
            } else {
                (
                    state.history_comparison_message.as_str(),
                    mneme_desktop::design::danger_text,
                )
            };
        return iced::widget::text(message)
            .size(mneme_desktop::design::TEXT_XS)
            .style(style)
            .into();
    };
    let mut content = iced::widget::column![
        iced::widget::text(format!(
            "Compare revision {} with current text",
            comparison.sequence
        ))
        .size(mneme_desktop::design::TEXT_SM)
        .font(bold_font()),
        history_diff(comparison),
    ]
    .spacing(mneme_desktop::design::SPACE_XS);
    if history_has_unsaved_changes(state) {
        content = content.push(
            iced::widget::text("Save or discard unsaved changes before restoring.")
                .size(mneme_desktop::design::TEXT_XS)
                .style(mneme_desktop::design::danger_text),
        );
    }
    if !state.history_comparison_message.is_empty() {
        content = content.push(
            iced::widget::text(state.history_comparison_message.clone())
                .size(mneme_desktop::design::TEXT_XS)
                .style(mneme_desktop::design::danger_text),
        );
    }
    content = content.push(
        iced::widget::button("Restore as new revision")
            .padding([5, 10])
            .style(mneme_desktop::design::primary_button)
            .on_press(Message::RestoreHistory),
    );
    content.into()
}

pub(super) fn history_diff(
    comparison: &mneme_desktop::notes::revisions::NoteHistoryComparison,
) -> iced::Element<'static, Message> {
    let mut lines = iced::widget::column![].spacing(1);
    for line in &comparison.lines {
        let (marker, style): (&str, fn(&iced::Theme) -> iced::widget::text::Style) = match line.kind
        {
            mneme_notes::listing::revisions::Kind::Unchanged => {
                ("  ", mneme_desktop::design::faint_text)
            }
            mneme_notes::listing::revisions::Kind::Removed => {
                ("− ", mneme_desktop::design::danger_text)
            }
            mneme_notes::listing::revisions::Kind::Added => {
                ("+ ", mneme_desktop::design::accent_text)
            }
        };
        lines = lines.push(
            iced::widget::text(format!("{marker}{}", line.text))
                .size(mneme_desktop::design::TEXT_XS)
                .font(monospace_font())
                .style(style),
        );
    }
    lines.into()
}

pub(super) fn history_has_unsaved_changes(state: &State) -> bool {
    state.controller.as_ref().is_some_and(|controller| {
        controller.state().draft.is_some()
            || controller.draft_source() != state.editor.text().as_str()
    })
}

pub(super) fn memory_hint(state: &State) -> iced::Element<'_, Message> {
    iced::widget::column![
        iced::widget::text("Engine workbench")
            .size(mneme_desktop::design::TEXT_MD)
            .font(bold_font()),
        iced::widget::text(
            "The bounded table, graph, claim/evidence inspector, checkpoint context, and recall execution open in the main pane at full width."
        )
        .size(mneme_desktop::design::TEXT_SM)
        .style(mneme_desktop::design::muted_text),
        iced::widget::text(format!(
            "Scope {} · revision {} · erasure generation {}",
            state
                .vault
                .as_ref()
                .map(|vault| vault.scope().to_string())
                .unwrap_or_default(),
            state
                .controller
                .as_ref()
                .map(|controller| controller.state().revision.to_string())
                .unwrap_or_else(|| "none".to_owned()),
            state
                .controller
                .as_ref()
                .map(|controller| controller.state().generation.to_string())
                .unwrap_or_else(|| "none".to_owned()),
        ))
        .size(mneme_desktop::design::TEXT_XS)
        .style(mneme_desktop::design::faint_text),
    ]
    .spacing(mneme_desktop::design::SPACE_SM)
    .into()
}

pub(super) fn explore_hint(state: &State) -> iced::Element<'_, Message> {
    use super::explore::dto::{ExploreEvent, ExploreTab};

    let vm = &state.explore.vm;
    let active_vault = crate::shell::desktop::explore::vault_display_name(state);
    let active_scope = state
        .vault
        .as_ref()
        .map(|vault| vault.scope().to_string())
        .unwrap_or_default();

    let mut lenses = iced::widget::column![].spacing(4);
    for tab in ExploreTab::ALL {
        let selected = if vm.active_tab == tab {
            mneme_desktop::design::Selected::Yes
        } else {
            mneme_desktop::design::Selected::No
        };
        let marker = if vm.active_tab == tab { "▸ " } else { "" };
        lenses = lenses.push(
            iced::widget::button(
                iced::widget::text(format!("{marker}[{}] {}", tab.shortcut(), tab.label()))
                    .size(mneme_desktop::design::TEXT_SM),
            )
            .width(iced::Length::Fill)
            .padding([5, 10])
            .style(mneme_desktop::design::selectable(selected))
            .on_press(Message::Explore(ExploreEvent::SelectTab(tab))),
        );
    }

    iced::widget::column![
        iced::widget::text("Explore workspace")
            .size(mneme_desktop::design::TEXT_MD)
            .font(bold_font()),
        iced::widget::text(
            "Cross-Vault Resonance, Epistemic Frontier, Living Atlas, Belief Weather, and Memex Trail open at full width in the center pane."
        )
        .size(mneme_desktop::design::TEXT_SM)
        .style(mneme_desktop::design::muted_text),
        iced::widget::text(format!(
            "{active_vault} · {active_scope} · {} resonance · {} frontier · {} trail hops",
            vm.resonance.matches.len(),
            vm.frontier.tensions.len()
                + vm.frontier.sparks.len()
                + vm.frontier.unbound_gold.len(),
            vm.trail.hops.len(),
        ))
        .size(mneme_desktop::design::TEXT_XS)
        .style(mneme_desktop::design::faint_text),
        lenses,
        iced::widget::button(
            iced::widget::text("Back to note").size(mneme_desktop::design::TEXT_SM),
        )
        .width(iced::Length::Fill)
        .padding([5, 10])
        .style(mneme_desktop::design::secondary_button)
        .on_press(Message::SetContextTab(ContextTab::Links)),
    ]
    .spacing(mneme_desktop::design::SPACE_SM)
    .into()
}

pub(super) fn links_section(state: &State) -> iced::Element<'_, Message> {
    let mut content = iced::widget::column![].spacing(8);
    let current = state
        .links
        .as_ref()
        .filter(|links| state.panel_is_current(&links.metadata));
    if state.links.is_some() && current.is_none() {
        content = content.push(
            iced::widget::text("Links were cleared: they belong to an older revision.")
                .size(11)
                .style(mneme_desktop::design::faint_text),
        );
    }
    match current {
        Some(links) => {
            content = content.push(outgoing_links(state, links));
            content = content.push(backlinks(state, links));
            content = content.push(unlinked_mentions(state, links));
        }
        None => {
            content = content.push(
                iced::widget::text(if state.controller.is_none() {
                    "Open or create a note to see links."
                } else {
                    "Links unavailable."
                })
                .size(mneme_desktop::design::TEXT_SM)
                .style(mneme_desktop::design::muted_text),
            );
        }
    }
    content = content.push(iced::widget::text(state.links_message.clone()).size(11));
    content.into()
}

/// Unlinked title and alias matches in other committed notes.
pub(super) fn unlinked_mentions<'a>(
    state: &'a State,
    links: &'a mneme_desktop::notes::query::NoteLinks,
) -> iced::Element<'a, Message> {
    let report = &links.mentions;
    let mut content = iced::widget::column![
        iced::widget::text(format!("Unlinked mentions · {}", report.occurrences.len())).size(14)
    ]
    .spacing(8);
    if let Some(status) = mention_status(report) {
        content = content.push(
            iced::widget::text(status)
                .size(12)
                .style(mneme_desktop::design::faint_text),
        );
    }
    let target = state
        .controller
        .as_ref()
        .map(|controller| controller.state().document);
    for occurrence in &report.occurrences {
        content = content.push(mention_row(target, occurrence));
    }
    content.into()
}

pub(super) fn mention_row<'a>(
    target: Option<mneme_core::RecordId>,
    occurrence: &'a mneme_notes::linking::mentions::Occurrence,
) -> iced::Element<'a, Message> {
    let details = iced::widget::column![
        iced::widget::text(occurrence.note.title.clone()).size(mneme_desktop::design::TEXT_BODY),
        iced::widget::text(format!("Line {} · {}", occurrence.line, occurrence.excerpt))
            .size(mneme_desktop::design::TEXT_XS)
            .style(mneme_desktop::design::faint_text),
        iced::widget::text(occurrence.note.path.clone())
            .size(mneme_desktop::design::TEXT_XS)
            .style(mneme_desktop::design::faint_text),
    ]
    .spacing(1);
    let row = if let Some(target) = target {
        iced::widget::row![
            details.width(iced::Length::Fill),
            iced::widget::button("Link")
                .padding([4, 8])
                .style(mneme_desktop::design::secondary_button)
                .on_press(Message::LinkMention {
                    target,
                    occurrence: occurrence.clone(),
                }),
        ]
        .spacing(8)
        .align_y(iced::Alignment::Center)
    } else {
        iced::widget::row![details.width(iced::Length::Fill)]
    };
    iced::widget::container(row)
        .width(iced::Length::Fill)
        .padding([5, 7])
        .style(mneme_desktop::design::card)
        .into()
}

pub(super) fn mention_status(
    report: &mneme_notes::linking::mentions::ScanReport,
) -> Option<String> {
    if report.occurrences.is_empty() {
        if report.exhaustive {
            Some("No unlinked mentions.".to_owned())
        } else if report.scanned == 0 && report.skipped.is_empty() {
            Some("Scanning committed notes for mentions …".to_owned())
        } else {
            Some("No matches found in all readable notes; the scan is incomplete.".to_owned())
        }
    } else if report.truncated {
        Some(format!(
            "Showing the first {} mentions; more may exist.",
            report.occurrences.len()
        ))
    } else if !report.exhaustive {
        Some(mention_coverage(report))
    } else {
        None
    }
}

pub(super) fn mention_coverage(report: &mneme_notes::linking::mentions::ScanReport) -> String {
    format!(
        "Checked {} of {} notes; {} source(s) could not be scanned.",
        report.scanned,
        report.total_in_scope,
        report.skipped.len()
    )
}

/// The note's outgoing links, or the read failure that stopped the scan.
pub(super) fn outgoing_links<'a>(
    state: &'a State,
    links: &'a mneme_desktop::notes::query::NoteLinks,
) -> iced::Element<'a, Message> {
    let mut content = iced::widget::column![].spacing(8);
    content = content.push(iced::widget::text("Outgoing links").size(14));
    if links.outgoing_unavailable.is_some() {
        // A source that could not be read is a failure, never evidence
        // that the note has no links.
        content = content.push(
            iced::widget::text("Outgoing links unavailable: the note source could not be read")
                .size(12)
                .style(mneme_desktop::design::danger_text),
        );
    } else if links.outgoing.is_empty() {
        content = content.push(
            iced::widget::text("No [[wiki links]] in this note.")
                .size(12)
                .style(mneme_desktop::design::faint_text),
        );
    }
    for link in &links.outgoing {
        content = content.push(link_row(state, link));
    }
    // A block link whose block is gone, or whose `((id))` names no single
    // block, is listed with the reason.
    let broken: Vec<(&str, String)> = links
        .blocks
        .iter()
        .filter_map(|checked| {
            checked
                .found
                .problem(&checked.reference)
                .map(|problem| (checked.reference.text.as_str(), problem))
        })
        .collect();
    if !broken.is_empty() {
        content = content
            .push(iced::widget::text(format!("Broken block links · {}", broken.len())).size(14));
    }
    for (text, problem) in broken {
        content = content.push(
            iced::widget::column![
                iced::widget::text(text.to_owned()).size(mneme_desktop::design::TEXT_BODY),
                iced::widget::text(problem)
                    .size(mneme_desktop::design::TEXT_XS)
                    .style(mneme_desktop::design::danger_text),
            ]
            .spacing(1),
        );
    }
    content.into()
}

/// The bounded backlink list with its scan coverage.
pub(super) fn backlinks<'a>(
    state: &'a State,
    links: &'a mneme_desktop::notes::query::NoteLinks,
) -> iced::Element<'a, Message> {
    let mut content = iced::widget::column![].spacing(8);
    content =
        content.push(iced::widget::text(format!("Backlinks · {}", links.backlinks.len())).size(14));
    if links.backlinks.is_empty() {
        content = content.push(iced::widget::text("No committed note links here.").size(12));
    }
    let shown = links.backlinks.len().min(state.backlink_limit);
    for note in links.backlinks.iter().take(shown) {
        content = content.push(glance_area(
            state,
            iced::widget::button(
                iced::widget::column![
                    iced::widget::text(note.title.clone()).size(mneme_desktop::design::TEXT_BODY),
                    iced::widget::text(note.path.clone())
                        .size(mneme_desktop::design::TEXT_XS)
                        .style(mneme_desktop::design::faint_text),
                ]
                .spacing(1),
            )
            .width(iced::Length::Fill)
            .padding([5, 7])
            .style(mneme_desktop::design::selectable(
                mneme_desktop::design::Selected::No,
            ))
            .on_press(Message::OpenNote(note.document)),
            navigation::Glance::Note(note.document),
        ));
    }
    if links.backlinks.len() > shown {
        content = content.push(
            iced::widget::text(format!(
                "Showing {shown} of {} backlinks",
                links.backlinks.len()
            ))
            .size(11)
            .style(mneme_desktop::design::faint_text),
        );
        content = content.push(
            iced::widget::button("Show more backlinks")
                .padding([4, 8])
                .style(mneme_desktop::design::secondary_button)
                .on_press(Message::ShowMoreBacklinks),
        );
    }
    // A partial scan never reads as "no other note links here".
    let coverage = if links.exhaustive {
        format!("All {} notes were checked.", links.total_in_scope)
    } else {
        format!(
            "Checked {} of {} notes; more may link here.",
            links.scanned, links.total_in_scope
        )
    };
    content = content.push(
        iced::widget::text(coverage)
            .size(11)
            .style(mneme_desktop::design::faint_text),
    );
    if links.truncated {
        content = content.push(
            iced::widget::text("Backlink scan limit reached; this list may be incomplete").size(11),
        );
    }
    for skipped in &links.skipped {
        content = content.push(iced::widget::text(skipped.clone()).size(11));
    }
    content.into()
}

pub(super) fn link_row<'a>(
    state: &'a State,
    link: &'a mneme_notes::linking::NoteLink,
) -> iced::Element<'a, Message> {
    let status = match (&link.resolved, &link.problem) {
        (Some(document), _) => state
            .index
            .as_ref()
            .and_then(|index| index.note(*document))
            .map_or_else(
                || "opens a note".to_owned(),
                |note| format!("→ {}", note.title),
            ),
        (None, Some(mneme_notes::linking::LinkProblem::Ambiguous)) => {
            "more than one note has this name".to_owned()
        }
        _ => "no note has this name".to_owned(),
    };
    let entry = iced::widget::button(
        iced::widget::column![
            iced::widget::text(format!("[[{}]]", link.target))
                .size(mneme_desktop::design::TEXT_BODY),
            iced::widget::text(status)
                .size(mneme_desktop::design::TEXT_XS)
                .style(mneme_desktop::design::faint_text),
        ]
        .spacing(1),
    )
    .width(iced::Length::Fill)
    .padding([5, 7])
    .style(mneme_desktop::design::selectable(
        mneme_desktop::design::Selected::No,
    ));
    match link.resolved {
        Some(document) => glance_area(
            state,
            entry.on_press(Message::OpenNote(document)),
            navigation::Glance::Note(document),
        ),
        None => entry.into(),
    }
}

/// `element` reporting when the pointer rests on it, showing the hover card
/// of `glance` beside the pointer once it is open.
pub(super) fn glance_area<'a>(
    state: &'a State,
    element: impl Into<iced::Element<'a, Message>>,
    glance: navigation::Glance,
) -> iced::Element<'a, Message> {
    let card = state
        .navigation
        .glancing
        .card_for(&glance)
        .map(|card| glance_card(state, card));
    let area = iced::widget::mouse_area(element)
        .on_enter(Message::Glance {
            left: None,
            entered: Some(glance.clone()),
        })
        .on_exit(Message::Glance {
            left: Some(glance),
            entered: None,
        });
    hover_card(area, card)
}

/// `element` with `card` floating beside the pointer while it is over it.
///
/// The tooltip is there with or without a card, so opening the card keeps the
/// state of `element`, which is what reports the pointer leaving it.
pub(super) fn hover_card<'a>(
    element: impl Into<iced::Element<'a, Message>>,
    card: Option<iced::Element<'a, Message>>,
) -> iced::Element<'a, Message> {
    let card = card.unwrap_or_else(|| iced::widget::space().into());
    iced::widget::tooltip(element, card, iced::widget::tooltip::Position::FollowCursor)
        .gap(mneme_desktop::design::SPACE_MD)
        .into()
}

/// A hover card: the start of a linked note, rendered and bounded in size,
/// or why the link shows no note.
pub(super) fn glance_card<'a>(
    state: &'a State,
    card: &'a mneme_desktop::preview::transclusion::Embedded,
) -> iced::Element<'a, Message> {
    let mut content = iced::widget::column![].spacing(mneme_desktop::design::SPACE_SM);
    match card {
        mneme_desktop::preview::transclusion::Embedded::Note { title, blocks } => {
            // A note that opens with its own title as a heading shows it once.
            let is_titled = matches!(
                blocks.first(),
                Some(mneme_desktop::preview::Block::Heading { text, .. })
                    if mneme_notes::linking::normalize(text) == mneme_notes::linking::normalize(title)
            );
            if !is_titled {
                content = content.push(
                    iced::widget::text(title.as_str())
                        .size(mneme_desktop::design::TEXT_MD)
                        .font(bold_font()),
                );
            }
            let mut body = iced::widget::column![].spacing(mneme_desktop::design::SPACE_SM);
            for block in blocks {
                body = body.push(card_block(state, block));
            }
            content = content.push(
                iced::widget::container(body)
                    .max_height(GLANCE_CARD_HEIGHT)
                    .clip(true),
            );
            content = content.push(
                iced::widget::text("Committed text · click to open in a tab")
                    .size(mneme_desktop::design::TEXT_XS)
                    .style(mneme_desktop::design::faint_text),
            );
        }
        mneme_desktop::preview::transclusion::Embedded::Missing(reason) => {
            content = content.push(
                iced::widget::text(reason.as_str())
                    .size(mneme_desktop::design::TEXT_SM)
                    .style(mneme_desktop::design::muted_text),
            );
        }
    }
    iced::widget::container(content)
        .padding(mneme_desktop::design::SPACE_MD)
        .max_width(GLANCE_CARD_WIDTH)
        .style(mneme_desktop::design::popover)
        .into()
}

/// One block of a hover card. Images, embeds and views are named rather than
/// loaded, so a card never starts a read.
pub(super) fn card_block<'a>(
    state: &'a State,
    block: &'a mneme_desktop::preview::Block,
) -> iced::Element<'a, Message> {
    match card_block_label(block) {
        Some(label) => card_named(label),
        None => block_element(state, block),
    }
}

/// The hover card's own name for a block it does not load, when it has one.
pub(super) fn card_block_label(block: &mneme_desktop::preview::Block) -> Option<String> {
    match block {
        mneme_desktop::preview::Block::Image { .. } => card_image_label(block),
        mneme_desktop::preview::Block::Embed { target } => Some(format!("Embedded note: {target}")),
        mneme_desktop::preview::Block::View { .. } => Some("A table or board view".to_owned()),
        mneme_desktop::preview::Block::Heading { .. }
        | mneme_desktop::preview::Block::Paragraph(_)
        | mneme_desktop::preview::Block::List { .. }
        | mneme_desktop::preview::Block::Code { .. }
        | mneme_desktop::preview::Block::Math { .. }
        | mneme_desktop::preview::Block::Diagram { .. }
        | mneme_desktop::preview::Block::Footnotes { .. }
        | mneme_desktop::preview::Block::Fallback { .. }
        | mneme_desktop::preview::Block::Quote(_)
        | mneme_desktop::preview::Block::Admonition { .. }
        | mneme_desktop::preview::Block::Rule
        | mneme_desktop::preview::Block::Query { .. }
        | mneme_desktop::preview::Block::Table { .. } => None,
    }
}

/// The one-line name of an image block.
pub(super) fn card_image_label(block: &mneme_desktop::preview::Block) -> Option<String> {
    let mneme_desktop::preview::Block::Image {
        caption, target, ..
    } = block
    else {
        return None;
    };
    Some(
        if mneme_desktop::model::media::ink::parse_target(target).is_ok() {
            format!("Editable ink: {caption}")
        } else if mneme_notes::linking::media::is_audio_target(target) {
            format!("Audio: {caption}")
        } else if mneme_notes::linking::media::is_pages_target(target) {
            format!("Retained pages: {caption}")
        } else {
            format!("Image: {caption}")
        },
    )
}

/// One muted line of text in a hover card.
pub(super) fn card_named(label: String) -> iced::Element<'static, Message> {
    iced::widget::text(label)
        .size(mneme_desktop::design::TEXT_SM)
        .style(mneme_desktop::design::muted_text)
        .into()
}
