//! Research workspace pane view construction.

use super::*;

pub(super) fn button(label: &str, event: Event) -> iced::Element<'static, Message> {
    iced::widget::button(iced::widget::text(label.to_owned()))
        .style(mneme_desktop::design::secondary_button)
        .on_press(Message::Research(event))
        .into()
}

pub(in crate::shell::desktop) fn pane(state: &State) -> iced::Element<'_, Message> {
    let p = &state.research;
    let mut body = iced::widget::column![
        iced::widget::row![
            iced::widget::text("Research · engineering decisions").size(24),
            button("Back to notes", Event::Close)
        ]
        .spacing(12),
        iced::widget::text(&p.message),
    ]
    .spacing(10);
    if p.busy {
        body = body.push(iced::widget::text(
            "Reading/committing bounded workspace state …",
        ));
    }
    if let Some(evidence) = &p.evidence_opened {
        return source_pane(
            p,
            body,
            "Return to decision · Alt+Left",
            evidence_description(evidence),
            None,
        );
    }
    if let Some(opened) = &p.opened {
        let live_url = opened.source_url.is_some().then(|| opened.citation.clone());
        return source_pane(
            p,
            body,
            "Return to investigation · Alt+Left",
            opened_description(opened),
            live_url,
        );
    }
    body = body.push(question_row(p));
    let body = listing_section(p, body);
    let body = projection_section(p, body);
    let body = passage_section(p, body);
    let body = edit_section(p, body);
    iced::widget::scrollable(iced::widget::container(body).padding(16)).into()
}

/// The exact-source reader: a return control, the retained-source description
/// and the source itself.
pub(super) fn source_pane<'a>(
    p: &'a Panel,
    mut body: iced::widget::Column<'a, Message>,
    return_label: &'static str,
    description: String,
    live_url: Option<mneme_desktop::model::research::passage::Citation>,
) -> iced::Element<'a, Message> {
    body = body.push(button(return_label, Event::Return));
    body = body.push(iced::widget::text(description));
    if let Some(citation) = live_url {
        body = body.push(button(
            "Copy live URL for separate external opening",
            Event::LiveUrl(citation),
        ));
    }
    body = body.push(
        iced::widget::text_editor(&p.source)
            .id(PASSAGE)
            .style(mneme_desktop::design::editor_style)
            .height(iced::Length::Fill)
            .on_action(|a| Message::Research(Event::SourceAction(a))),
    );
    iced::widget::container(body).padding(16).into()
}

pub(super) fn evidence_description(
    evidence: &mneme_desktop::model::research::EvidenceSource,
) -> String {
    format!(
        "Exact evidence {} · source {}/{} · UTF-8 {}..{} · withdrawn {} · {}",
        evidence.evidence.record,
        evidence.source_pin.record,
        evidence.source_pin.revision,
        evidence.start,
        evidence.end,
        evidence.withdrawn,
        evidence.availability
    )
}

pub(super) fn opened_description(
    opened: &mneme_desktop::model::research::passage::Opened,
) -> String {
    format!(
        "{} · source revision {} · bytes {}..{}\nURL: {} · captured: {}\nRetained representation only; live URL is not opened automatically.",
        opened.citation.representation,
        opened.citation.source_revision,
        opened.citation.start,
        opened.citation.end,
        opened.source_url.as_deref().unwrap_or("not recorded"),
        opened.captured.as_deref().unwrap_or("not recorded")
    )
}

pub(super) fn question_row(p: &Panel) -> iced::Element<'_, Message> {
    iced::widget::row![
        iced::widget::text_input("Investigation question", &p.question)
            .style(mneme_desktop::design::text_input_style)
            .on_input(|t| Message::Research(Event::Question(t)))
            .on_submit(Message::Research(Event::New)),
        button("New investigation", Event::New),
        button("Reload list", Event::Reload),
    ]
    .spacing(6)
    .into()
}

pub(super) fn listing_section<'a>(
    p: &'a Panel,
    mut body: iced::widget::Column<'a, Message>,
) -> iced::widget::Column<'a, Message> {
    let Some(listing) = &p.listing else {
        return body;
    };
    body = body.push(
        iced::widget::text_input(
            "Find/select in the loaded question page; Enter opens",
            &p.result_query,
        )
        .id(RESULT)
        .style(mneme_desktop::design::text_input_style)
        .on_input(|q| Message::Research(Event::ResultQuery(q)))
        .on_submit(Message::Research(Event::OpenSelected)),
    );
    body = body.push(iced::widget::text(format!(
        "Revision {} · {} · generation {} · {} shown of {} · {} omitted · {} unavailable",
        listing.revision,
        listing.scope,
        listing.generation,
        listing.entries.len(),
        listing.total,
        listing.omitted,
        listing.unavailable
    )));
    for (index, entry) in listing.entries.iter().enumerate() {
        let label = format!(
            "{} {}",
            if index == p.selected {
                "Selected:"
            } else {
                "Question:"
            },
            entry.question
        );
        let row = iced::widget::button(iced::widget::text(label))
            .on_press(Message::Research(Event::Select(entry.pin.record.clone())));
        body = body.push(row);
    }
    body.push(
        iced::widget::row![
            button("Previous page", Event::Page(false)),
            button("Next page", Event::Page(true))
        ]
        .spacing(6),
    )
}

/// The selected investigation's record and, beneath it, the read-only native
/// ADR controls that only a selected investigation can use.
pub(super) fn projection_section<'a>(
    p: &'a Panel,
    mut body: iced::widget::Column<'a, Message>,
) -> iced::widget::Column<'a, Message> {
    let Some(projection) = &p.projection else {
        return body;
    };
    body = body.push(details(projection));
    adr_section(p, body)
}

pub(super) fn adr_section<'a>(
    p: &'a Panel,
    mut body: iced::widget::Column<'a, Message>,
) -> iced::widget::Column<'a, Message> {
    body = body.push(iced::widget::text(
        "Read-only native Cairn authority (operator executable/store; only adr status runs)",
    ));
    body = body.push(
        iced::widget::text_input("Absolute Cairn executable", &p.adr_executable)
            .on_input(|path| Message::Research(Event::AdrExecutable(path))),
    );
    body = body.push(
        iced::widget::text_input("Absolute native ADR store", &p.adr_store)
            .on_input(|path| Message::Research(Event::AdrStore(path))),
    );
    body = body.push(
        iced::widget::text_input(
            "Native ADR document id (Enter captures status only)",
            &p.adr_document,
        )
        .on_input(|document| Message::Research(Event::AdrDocument(document)))
        .on_submit(Message::Research(Event::ProjectAdr)),
    );
    body.push(button(
        "Capture native ADR status (never accept)",
        Event::ProjectAdr,
    ))
}

pub(super) fn passage_section<'a>(
    p: &'a Panel,
    mut body: iced::widget::Column<'a, Message>,
) -> iced::widget::Column<'a, Message> {
    let Some(key) = &p.focused_slot else {
        return body;
    };
    let Some(selection) = p.slots.get(key) else {
        return body;
    };
    body = body.push(iced::widget::text(format!(
        "Passage ready: {} · source {} · bytes {}..{}",
        selection.view,
        selection.citation.source_revision,
        selection.citation.start,
        selection.citation.end
    )));
    body = body.push(
        iced::widget::text_input("Target item id, native work id or investigation", &p.target)
            .on_input(|target| Message::Research(Event::Target(target))),
    );
    body = body.push(
        iced::widget::text_input(
            "Your interpretation (not a quotation or accepted claim)",
            &p.interpretation,
        )
        .on_input(|text| Message::Research(Event::Interpretation(text))),
    );
    body = body.push(
        iced::widget::row![
            button(
                "Context",
                Event::Relation(mneme_desktop::model::research::Relation::Organization)
            ),
            button(
                "Supports",
                Event::Relation(mneme_desktop::model::research::Relation::Support)
            ),
            button(
                "Challenges",
                Event::Relation(mneme_desktop::model::research::Relation::Challenge)
            )
        ]
        .spacing(6),
    );
    body = body.push(iced::widget::text(format!(
        "Attachment meaning: {:?}; does not promote a claim",
        p.relation
    )));
    body.push(
        iced::widget::row![
            button("Attach passage to research/work…", Event::Attach),
            button("Copy citation", Event::Copy),
            button(
                "Reopen exact passage",
                Event::Reopen(selection.citation.clone())
            )
        ]
        .spacing(6),
    )
}

pub(super) fn edit_section<'a>(
    p: &'a Panel,
    mut body: iced::widget::Column<'a, Message>,
) -> iced::widget::Column<'a, Message> {
    if p.edit.is_none() {
        return body;
    }
    body = body.push(iced::widget::text("Structured investigation edit · local/proposed choices only. Add attempts/decisions; never rewrite prior ones. CAS conflicts preserve this proposal."));
    body = body.push(
        iced::widget::text_editor(&p.editor)
            .id(EDITOR)
            .style(mneme_desktop::design::editor_style)
            .height(300)
            .on_action(|a| Message::Research(Event::EditAction(a))),
    );
    body = body.push(button("Commit structured investigation", Event::Save));
    body.push(
        iced::widget::row![
            button(
                "Review/rebase proposal onto current revision",
                Event::Reconcile
            ),
            button("Discard proposed edit", Event::DiscardEdit)
        ]
        .spacing(6),
    )
}

pub(super) fn details(
    p: &mneme_desktop::model::research::Projection,
) -> iced::Element<'_, Message> {
    let body = iced::widget::column![iced::widget::text(&p.data.question).size(22),
        iced::widget::text(format!("Investigation {} / {} · selected workspace {} · current support {} · scope {} · generation {}\n{} · limit {} · {} omitted",
            p.pin.record, p.pin.revision, p.revision, p.current_revision, p.scope, p.generation, p.coverage, p.limit, p.omitted)),
        iced::widget::text(format!("Current interpretation (not evidence): {}", p.data.interpretation)),
        button("Edit investigation…", Event::Edit),
    ].spacing(8);
    let body = decision_records(p, body);
    support_records(p, body).into()
}

/// The investigation's own record: alternatives, assumptions, attempts,
/// decisions and their impacts.
pub(super) fn decision_records<'a>(
    p: &'a mneme_desktop::model::research::Projection,
    mut body: iced::widget::Column<'a, Message>,
) -> iced::widget::Column<'a, Message> {
    for a in &p.data.alternatives {
        body = body.push(iced::widget::text(format!(
            "Alternative {} · {:?}: {}\n{}\nReason: {}",
            a.id, a.status, a.title, a.approach, a.reason
        )));
    }
    for a in &p.data.assumptions {
        body = body.push(iced::widget::text(format!(
            "Assumption {}: {} · claim {}/{}",
            a.id, a.statement, a.claim.record, a.claim.revision
        )));
        body = body.push(super::super::views::epistemics::inspect_button(
            super::super::views::epistemics::Target::Record(a.claim.record.clone()),
        ));
    }
    for a in &p.data.attempts {
        body = body.push(iced::widget::text(format!("Attempt {} on {} · {:?}\nSetup: {}\nObserved: {}\nExact sources: {:?}\nArtifacts: {:?}\nUnavailable: {:?}", a.id, a.alternative, a.outcome, a.setup, a.observation, a.sources, a.artifacts, a.unavailable)));
    }
    for d in &p.data.decisions {
        body = body.push(iced::widget::text(format!("Decision {} · {:?} by {} · option {}\nRationale: {}\nScope: {} · authority/policy: {}\nSupersedes: {:?} · subsequent work: {:?}", d.id, d.kind, d.maker, d.option, d.rationale, d.effective_scope, d.authority_policy, d.supersedes, d.subsequent_work)));
    }
    for impact in &p.impacts {
        body = body.push(iced::widget::text(format!(
            "Impact {}: {} · unresolved {}\n{}\nSurviving eligible claims: {:?}",
            impact.decision,
            if impact.reconsider {
                "NEEDS RECONSIDERATION (not false)"
            } else {
                "no change observed within coverage"
            },
            impact.unresolved,
            impact.reasons.join("\n"),
            impact.surviving_claims
        )));
    }
    body
}

/// The evaluated support behind the investigation: claims and their evidence,
/// saved passages, owner-reported ADRs and native work, links, and open
/// questions.
pub(super) fn support_records<'a>(
    p: &'a mneme_desktop::model::research::Projection,
    mut body: iced::widget::Column<'a, Message>,
) -> iced::widget::Column<'a, Message> {
    for support in &p.supports {
        body = body.push(iced::widget::text(format!("Claim {}: {} · eligible {} · {} independent ancestry roots · shared ancestry {} · truncated {}\nDerivations: {:?}", support.expected.record,
            support.lifecycle, support.eligible, support.independent_supports, support.shared_ancestry, support.truncated, support.alternatives)));
        for e in &support.evidence {
            body = body.push(iced::widget::text(format!("{} evidence {} · source {}/{} · bytes {:?}..={:?} · {} · withdrawn {} · eligible {}\n{}", e.relation, e.pin.record, e.source.record, e.source.revision, e.start, e.end_inclusive, e.availability, e.withdrawn, e.eligible, e.excerpt.as_deref().unwrap_or("excerpt unavailable"))));
            body = body.push(button(
                "Inspect exact evidence · Alt+Shift+Enter opens first",
                Event::Evidence(e.pin.clone()),
            ));
        }
    }
    for attachment in &p.data.passages {
        body = body.push(button(
            &format!(
                "Open {} · {:?} on {}",
                attachment.id, attachment.relation, attachment.target
            ),
            Event::Reopen(attachment.citation.clone()),
        ));
    }
    for adr in &p.data.adrs {
        body = body.push(iced::widget::text(format!("Read-only Cairn ADR {} · owner-reported {} · conflict {}\nState {} · content {}\nOwner lifecycle/lineage: {}\nCaptured receipt, not a new Mneme acceptance; refresh in Cairn for current authority", adr.document_id, adr.lifecycle, adr.conflicted, adr.state_identity, adr.content_identity, adr.owner_state)));
        body = body.push(button(
            "Inspect exact native receipt",
            Event::Reopen(adr.receipt.clone()),
        ));
    }
    for work in &p.data.work {
        body = body.push(iced::widget::text(format!(
            "Native {:?} {} @ {} · cue only: {} · exact source {:?}",
            work.owner, work.identity, work.version, work.cue, work.source
        )));
    }
    for work in &p.work {
        body = body.push(iced::widget::text(format!(
            "Owner report for {} @ {} (captured; not a current authority attestation):\n{}",
            work.identity,
            work.version,
            work.text
                .as_deref()
                .unwrap_or_else(|| work.unavailable.as_deref().unwrap_or("unavailable"))
        )));
    }
    for link in &p.data.links {
        body = body.push(iced::widget::text(format!(
            "{:?}: {} -> {} · evidence {:?}",
            link.relation, link.from, link.to, link.evidence
        )));
    }
    for question in &p.data.unresolved {
        body = body.push(iced::widget::text(format!("Unresolved: {question}")));
    }
    body
}

/// The note's research actions, with the research panel's last status: a
/// citation refused on the note view must say why where it was asked for.
pub(in crate::shell::desktop) fn toolbar(state: &State) -> iced::Element<'_, Message> {
    let actions = iced::widget::row![
        button("Research · Alt+8", Event::Open),
        button("Cite selected passage…", Event::SelectPassage),
        button("Copy citation", Event::Copy)
    ]
    .spacing(6);
    if state.research.message.is_empty() {
        return actions.into();
    }
    iced::widget::column![
        actions,
        iced::widget::text(&state.research.message)
            .size(mneme_desktop::design::TEXT_SM)
            .style(mneme_desktop::design::muted_text)
    ]
    .spacing(4)
    .into()
}

/// Buttons in the pinned Iced release are not focusable. Every action is also
/// offered by the keyboard-operated palette and uses the identical Event path.
pub(in crate::shell::desktop) fn palette(state: &State) -> Vec<navigation::Command> {
    if !state.research.is_open {
        return Vec::new();
    }
    let mut commands = palette_actions();
    commands.extend(palette_navigation());
    if let Some(opened) = &state.research.opened
        && opened.source_url.is_some()
    {
        commands.push(navigation::Command {
            label: "Research: copy live URL for external opening",
            message: Message::Research(Event::LiveUrl(opened.citation.clone())),
        });
    }
    commands
}

/// Commands that work on the investigation and its selected passage.
pub(super) fn palette_actions() -> Vec<navigation::Command> {
    vec![
        navigation::Command {
            label: "Research: new investigation",
            message: Message::Research(Event::New),
        },
        navigation::Command {
            label: "Research: edit investigation",
            message: Message::Research(Event::Edit),
        },
        navigation::Command {
            label: "Research: commit proposed edit",
            message: Message::Research(Event::Save),
        },
        navigation::Command {
            label: "Research: explicitly reconcile proposed edit",
            message: Message::Research(Event::Reconcile),
        },
        navigation::Command {
            label: "Research: discard proposed edit",
            message: Message::Research(Event::DiscardEdit),
        },
        navigation::Command {
            label: "Research: attach selected passage now",
            message: Message::Research(Event::Attach),
        },
        navigation::Command {
            label: "Research: passage is context (not evidence)",
            message: Message::Research(Event::Relation(
                mneme_desktop::model::research::Relation::Organization,
            )),
        },
        navigation::Command {
            label: "Research: passage supports interpretation",
            message: Message::Research(Event::Relation(
                mneme_desktop::model::research::Relation::Support,
            )),
        },
        navigation::Command {
            label: "Research: passage challenges interpretation",
            message: Message::Research(Event::Relation(
                mneme_desktop::model::research::Relation::Challenge,
            )),
        },
    ]
}

/// Commands that move between pages, saved passages and exact sources.
pub(super) fn palette_navigation() -> Vec<navigation::Command> {
    vec![
        navigation::Command {
            label: "Research: next question page",
            message: Message::Research(Event::Page(true)),
        },
        navigation::Command {
            label: "Research: previous question page",
            message: Message::Research(Event::Page(false)),
        },
        navigation::Command {
            label: "Research: next saved passage",
            message: Message::Research(Event::StepPassage(true)),
        },
        navigation::Command {
            label: "Research: previous saved passage",
            message: Message::Research(Event::StepPassage(false)),
        },
        navigation::Command {
            label: "Research: reopen selected saved passage",
            message: Message::Research(Event::OpenSelectedPassage),
        },
        navigation::Command {
            label: "Research: inspect next exact evidence",
            message: Message::Research(Event::FirstEvidence),
        },
        navigation::Command {
            label: "Research: capture native Cairn status (never accept)",
            message: Message::Research(Event::ProjectAdr),
        },
        navigation::Command {
            label: "Research: return from evidence",
            message: Message::Research(Event::Return),
        },
        navigation::Command {
            label: "Research: back to notes",
            message: Message::Research(Event::Close),
        },
    ]
}

pub(in crate::shell::desktop) fn intercept(
    state: &mut State,
    message: &Message,
) -> Option<iced::Task<Message>> {
    if !state.research.is_open {
        return None;
    }
    match message {
        Message::FocusNext(true) => Some(iced::widget::operation::focus_next()),
        Message::FocusNext(false) => Some(iced::widget::operation::focus_previous()),
        Message::Refresh => Some(update(state, Event::Reload)),
        Message::ReturnToResult | Message::Escape
            if state.research.opened.is_some() || state.research.evidence_opened.is_some() =>
        {
            Some(update(state, Event::Return))
        }
        Message::InspectSelectedResult => Some(update(state, Event::OpenSelected)),
        Message::Save if state.research.edit.is_some() => Some(update(state, Event::Save)),
        // Every other message belongs to another surface: the research panel
        // intercepts only the commands listed above while it is open.
        _ => None,
    }
}
