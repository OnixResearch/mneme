//! Inbox pane: proposals, conflicts, missing files, unmerged notes, and activity.

use super::*;

/// The inbox: proposals waiting for a decision, the inspector of the one
/// being reviewed, and what other actors recorded.
pub(super) fn inbox_pane(state: &State) -> iced::Element<'_, Message> {
    let now =
        <mneme_store::SystemClock as mneme_store::Clock>::now(&mneme_store::SystemClock).nanos();
    let mut content =
        iced::widget::column![inbox_heading(state)].spacing(mneme_desktop::design::SPACE_MD);
    content = content
        .extend(inbox_conflicts(state))
        .extend(inbox_missing(state))
        .extend(inbox_unmerged(state))
        .extend(plugins::inbox_edits(state))
        .extend(comments::inbox_waiting(state));
    match state.inbox.as_ref() {
        Some(inbox) => {
            content = content.push(inbox_proposals(&inbox.proposals, now));
            match inbox_review_card(state, inbox) {
                Some(card) => content = content.push(card),
                None if !state.claim_message.is_empty() => {
                    content = content.push(
                        iced::widget::text(state.claim_message.as_str())
                            .size(mneme_desktop::design::TEXT_SM)
                            .style(mneme_desktop::design::muted_text),
                    );
                }
                None => {}
            }
            if state.navigation.is_inspector_expanded && state.claim_inspector.is_some() {
                content = content.push(engine::inspector_section(state));
            }
            content = content.push(inbox_activity(&inbox.activity, now));
        }
        None => {
            content = content.push(
                iced::widget::text(if state.inbox_message.is_empty() {
                    "Reading the inbox …"
                } else {
                    state.inbox_message.as_str()
                })
                .size(mneme_desktop::design::TEXT_SM)
                .style(mneme_desktop::design::muted_text),
            );
        }
    }
    iced::widget::container(
        iced::widget::scrollable(content.padding(mneme_desktop::design::SPACE_LG))
            .style(mneme_desktop::design::scrollable_style)
            .height(iced::Length::Fill),
    )
    .width(iced::Length::Fill)
    .height(iced::Length::Fill)
    .style(mneme_desktop::design::card)
    .into()
}

/// The proposal under review: its claim, who proposed it, its quoted evidence
/// and the decision; the full inspector is one click away.
pub(super) fn inbox_review_card<'a>(
    state: &'a State,
    inbox: &'a mneme_desktop::model::review::Inbox,
) -> Option<iced::Element<'a, Message>> {
    let mneme_desktop::model::views::audit::ClaimInspector::Available {
        explanation,
        evidence,
        ..
    } = state.claim_inspector.as_ref()?
    else {
        return None;
    };
    let assertion = &explanation.assertion;
    let is_proposed = assertion.lifecycle == mneme_core::Lifecycle::Proposed;
    let card = review_card_claim(assertion, inbox, evidence);
    Some(review_card_container(review_card_body(
        state,
        card,
        is_proposed,
    )))
}

/// The rationale input, actions and message that follow the claim.
pub(super) fn review_card_body<'a>(
    state: &'a State,
    mut card: iced::widget::Column<'a, Message>,
    is_proposed: bool,
) -> iced::widget::Column<'a, Message> {
    if is_proposed {
        card = card.push(review_rationale_input(state));
    }
    card = card.push(review_card_actions(state, is_proposed));
    if let Some(message) = review_card_message(state) {
        card = card.push(message);
    }
    card
}

/// The optional rationale the reviewer types with the decision.
pub(super) fn review_rationale_input(state: &State) -> iced::Element<'_, Message> {
    iced::widget::text_input("Why (optional)", &state.proposal_rationale)
        .on_input(Message::ProposalRationale)
        .style(mneme_desktop::design::text_input_style)
        .into()
}

/// The last decision's message, when there is one.
pub(super) fn review_card_message(state: &State) -> Option<iced::Element<'_, Message>> {
    if state.proposal_message.is_empty() {
        return None;
    }
    Some(
        iced::widget::text(state.proposal_message.as_str())
            .size(mneme_desktop::design::TEXT_SM)
            .style(mneme_desktop::design::muted_text)
            .into(),
    )
}

/// Frame the review card as the raised surface of the inbox pane.
pub(super) fn review_card_container<'a>(
    card: iced::widget::Column<'a, Message>,
) -> iced::Element<'a, Message> {
    iced::widget::container(card)
        .padding(mneme_desktop::design::SPACE_MD)
        .width(iced::Length::Fill)
        .style(mneme_desktop::design::raised_surface)
        .into()
}

/// The claim under review, who proposed it, and up to three quoted excerpts
/// of its evidence.
pub(super) fn review_card_claim<'a>(
    assertion: &mneme_memory::AssertionView,
    inbox: &mneme_desktop::model::review::Inbox,
    evidence: &[mneme_desktop::model::views::audit::ClaimEvidence],
) -> iced::widget::Column<'a, Message> {
    let claim = inbox
        .proposals
        .items
        .iter()
        .find(|proposal| proposal.claim == assertion.record.record_id)
        .map_or_else(
            || {
                format!(
                    "{}: {}",
                    assertion.predicate,
                    mneme_core::text::render(&assertion.value)
                )
            },
            mneme_notes::listing::inbox::claim_text,
        );
    let mut card = iced::widget::column![
        iced::widget::text("Reviewing")
            .size(mneme_desktop::design::TEXT_XS)
            .style(mneme_desktop::design::faint_text),
        iced::widget::text(claim)
            .size(mneme_desktop::design::TEXT_MD)
            .font(bold_font()),
        iced::widget::text(format!(
            "proposed by {} · {}",
            assertion.asserted_by,
            assertion.lifecycle.symbol()
        ))
        .size(mneme_desktop::design::TEXT_XS)
        .style(mneme_desktop::design::faint_text),
    ]
    .spacing(mneme_desktop::design::SPACE_XS);
    if evidence.is_empty() {
        card = card.push(
            iced::widget::text("No evidence was attached to this proposal.")
                .size(mneme_desktop::design::TEXT_SM)
                .style(mneme_desktop::design::muted_text),
        );
    }
    for excerpt in evidence
        .iter()
        .filter_map(|item| item.explanation.excerpt.as_ref())
        .take(3)
    {
        card = card.push(
            iced::widget::container(
                iced::widget::text(String::from_utf8_lossy(&excerpt.bytes).into_owned())
                    .size(mneme_desktop::design::TEXT_SM),
            )
            .padding([4, 8])
            .width(iced::Length::Fill)
            .style(mneme_desktop::design::quote),
        );
    }
    card
}

/// Accept and Reject while the claim is proposed, and the details toggle.
pub(super) fn review_card_actions(
    state: &State,
    is_proposed: bool,
) -> iced::Element<'static, Message> {
    let mut actions = iced::widget::row![].spacing(mneme_desktop::design::SPACE_SM);
    if is_proposed {
        actions = actions
            .push(
                iced::widget::button("Accept")
                    .padding([5, 14])
                    .style(mneme_desktop::design::primary_button)
                    .on_press(Message::AcceptProposal),
            )
            .push(
                iced::widget::button("Reject")
                    .padding([5, 14])
                    .style(mneme_desktop::design::secondary_button)
                    .on_press(Message::RejectProposal),
            );
    }
    actions
        .push(
            iced::widget::button(if state.navigation.is_inspector_expanded {
                "Hide details"
            } else {
                "Details"
            })
            .padding([5, 12])
            .style(mneme_desktop::design::ghost_button)
            .on_press(Message::Navigation(
                navigation::Action::ToggleInspectorDetails,
            )),
        )
        .into()
}

pub(super) fn inbox_heading(state: &State) -> iced::Element<'_, Message> {
    let waiting = state
        .inbox
        .as_ref()
        .map_or(0, |inbox| inbox.proposals.total);
    let parts: Vec<String> = [
        match waiting {
            0 => None,
            1 => Some("one proposal waits for your review".to_owned()),
            count => Some(format!("{count} proposals wait for your review")),
        },
        match state.conflicts.len() {
            0 => None,
            1 => Some("one note changed on two devices".to_owned()),
            count => Some(format!("{count} notes changed on two devices")),
        },
        match state.unmerged.len() {
            0 => None,
            1 => Some("one merge is unfinished".to_owned()),
            count => Some(format!("{count} merges are unfinished")),
        },
        match state.missing_files.len() {
            0 => None,
            1 => Some("one file is missing".to_owned()),
            count => Some(format!("{count} files are missing")),
        },
        match state.plugins.pending.len() {
            0 => None,
            1 => Some("one plugin edit waits for your review".to_owned()),
            count => Some(format!("{count} plugin edits wait for your review")),
        },
        match state.inbox.as_ref().map_or(0, |inbox| inbox.comments.len()) {
            0 => None,
            1 => Some("one comment waits for your review".to_owned()),
            count => Some(format!("{count} comments wait for your review")),
        },
    ]
    .into_iter()
    .flatten()
    .collect();
    let summary = match parts.split_first() {
        None => "Nothing waits for your review.".to_owned(),
        Some((first, rest)) => {
            let mut sentence = first.clone();
            if let Some(initial) = sentence.get(..1).map(str::to_uppercase) {
                sentence.replace_range(..1, &initial);
            }
            rest.iter()
                .fold(sentence, |sentence, part| format!("{sentence}; {part}"))
                + "."
        }
    };
    iced::widget::row![
        iced::widget::column![
            iced::widget::text("Inbox")
                .size(mneme_desktop::design::TEXT_XL)
                .font(bold_font()),
            iced::widget::text(summary)
                .size(mneme_desktop::design::TEXT_SM)
                .style(mneme_desktop::design::muted_text),
        ]
        .spacing(2)
        .width(iced::Length::Fill),
        iced::widget::button("Back to notes")
            .padding([5, 10])
            .style(mneme_desktop::design::secondary_button)
            .on_press(Message::Navigation(navigation::Action::CloseInbox)),
    ]
    .spacing(mneme_desktop::design::SPACE_MD)
    .align_y(iced::Alignment::Center)
    .into()
}

/// Lines of differences one conflict card shows at most.
pub(super) const DIFFERENCE_LINE_LIMIT: usize = 200;

/// Notes changed on two devices: each copy a file-sync tool kept, how it
/// differs, and what to keep.
pub(super) fn inbox_conflicts(state: &State) -> Option<iced::Element<'_, Message>> {
    if state.conflicts.is_empty() {
        return None;
    }
    let mut section = iced::widget::column![
        iced::widget::text("Changed on two devices")
            .size(mneme_desktop::design::TEXT_MD)
            .font(bold_font()),
        iced::widget::text(
            "A sync tool kept the other device's version beside these notes. \
             Keep one version, or both as separate notes."
        )
        .size(mneme_desktop::design::TEXT_SM)
        .style(mneme_desktop::design::muted_text),
    ]
    .spacing(mneme_desktop::design::SPACE_XS);
    for item in &state.conflicts {
        section = section.push(conflict_card(state, item));
    }
    Some(section.into())
}

/// One conflict: the note, the copy, the differences when shown, and the
/// three ways to settle it.
pub(super) fn conflict_card<'a>(
    state: &'a State,
    item: &'a mneme_desktop::notes::folder::Conflicted,
) -> iced::Element<'a, Message> {
    let copy = &item.conflict.copy;
    let is_compared = state.compared_copy.as_ref() == Some(copy);
    let mut card = iced::widget::column![
        iced::widget::text(item.conflict.original.as_str())
            .size(mneme_desktop::design::TEXT_BODY)
            .font(bold_font()),
        iced::widget::text(format!("other version: {copy}"))
            .size(mneme_desktop::design::TEXT_XS)
            .style(mneme_desktop::design::faint_text),
        iced::widget::button(
            iced::widget::text(if is_compared {
                "Hide differences"
            } else {
                "Show differences"
            })
            .size(mneme_desktop::design::TEXT_SM)
        )
        .padding([4, 10])
        .style(mneme_desktop::design::ghost_button)
        .on_press(Message::Syncing(navigation::Syncing::Compare(copy.clone()))),
    ]
    .spacing(mneme_desktop::design::SPACE_XS);
    if is_compared {
        if let Some(three_way) = item.three_way.as_ref() {
            card = card.push(three_way_hunks_view(three_way));
        } else if let Some(fallback) = item.merge_fallback.as_ref() {
            let notice = match fallback {
                mneme_desktop::notes::folder::merge::MergeFallback::AncestorForgottenOrErased => {
                    "Shared ancestor was forgotten or erased; reviewing as two-way conflict (no forgotten bytes resurrected).".to_owned()
                }
                mneme_desktop::notes::folder::merge::MergeFallback::NoPriorAncestor => {
                    "No prior committed ancestor revision; reviewing as two-way conflict.".to_owned()
                }
                mneme_desktop::notes::folder::merge::MergeFallback::MergeRefused(reason)
                | mneme_desktop::notes::folder::merge::MergeFallback::NotConcurrent(reason) => {
                    format!("Two-way review: {reason}.")
                }
            };
            card = card.push(
                iced::widget::text(notice)
                    .size(mneme_desktop::design::TEXT_XS)
                    .style(mneme_desktop::design::muted_text),
            );
        }
        card = card.push(differences(&item.comparison));
        if let Some(review) = item.review() {
            card = card.push(conflict_actions(review));
        }
    }
    iced::widget::container(card)
        .padding(mneme_desktop::design::SPACE_MD)
        .width(iced::Length::Fill)
        .style(mneme_desktop::design::raised_surface)
        .into()
}

pub(super) fn three_way_hunks_view(
    three_way: &mneme_desktop::notes::folder::merge::ThreeWayConflict,
) -> iced::Element<'_, Message> {
    let mut section = iced::widget::column![
        iced::widget::text(format!(
            "Three-way merge: {} overlapping hunk(s) against ancestor {}",
            three_way.hunks.len(),
            three_way.ancestor_revision,
        ))
        .size(mneme_desktop::design::TEXT_SM)
        .font(bold_font()),
    ]
    .spacing(mneme_desktop::design::SPACE_XS);
    for hunk in three_way.hunks.iter().take(16) {
        let header = format!(
            "Hunk {} (ancestor lines {}..{})",
            hunk.index.saturating_add(1),
            hunk.ancestor_line_start.saturating_add(1),
            hunk.ancestor_line_end.saturating_add(1),
        );
        let ancestor = hunk.ancestor_lines.concat();
        let local = hunk.local_lines.concat();
        let remote = hunk.remote_lines.concat();
        section = section.push(
            iced::widget::container(
                iced::widget::column![
                    iced::widget::text(header)
                        .size(mneme_desktop::design::TEXT_XS)
                        .font(bold_font()),
                    iced::widget::text(format!("Ancestor: {}", ancestor.trim_end()))
                        .size(mneme_desktop::design::TEXT_XS)
                        .font(monospace_font())
                        .style(mneme_desktop::design::faint_text),
                    iced::widget::text(format!("Local:    {}", local.trim_end()))
                        .size(mneme_desktop::design::TEXT_XS)
                        .font(monospace_font()),
                    iced::widget::text(format!("Remote:   {}", remote.trim_end()))
                        .size(mneme_desktop::design::TEXT_XS)
                        .font(monospace_font())
                        .style(mneme_desktop::design::muted_text),
                ]
                .spacing(2),
            )
            .padding(mneme_desktop::design::SPACE_XS)
            .width(iced::Length::Fill)
            .style(mneme_desktop::design::card),
        );
    }
    section.into()
}

pub(super) fn conflict_actions(
    review: &mneme_desktop::notes::folder::ConflictReview,
) -> iced::Element<'static, Message> {
    let settle = |label: &'static str, resolution: mneme_desktop::notes::folder::Resolution| {
        iced::widget::button(iced::widget::text(label).size(mneme_desktop::design::TEXT_SM))
            .padding([4, 10])
            .style(mneme_desktop::design::secondary_button)
            .on_press(Message::Syncing(navigation::Syncing::Settle(
                Box::new(review.clone()),
                resolution,
            )))
    };
    let mut row = iced::widget::row![
        settle(
            "Keep this version",
            mneme_desktop::notes::folder::Resolution::KeepCurrent
        ),
        settle(
            "Use the other version",
            mneme_desktop::notes::folder::Resolution::UseOther
        ),
        settle(
            "Keep both",
            mneme_desktop::notes::folder::Resolution::KeepBoth
        ),
    ]
    .spacing(mneme_desktop::design::SPACE_SM);
    if let Some(three_way) = review.three_way() {
        let keep_both_choices =
            vec![mneme_desktop::notes::folder::merge::HunkChoice::KeepBoth; three_way.hunks.len()];
        if let Ok(merged) = three_way.resolve_hunks(&keep_both_choices) {
            row = row.push(settle(
                "Merge hunks (keep both)",
                mneme_desktop::notes::folder::Resolution::UseMerged(merged),
            ));
        }
    }
    row.wrap().into()
}

/// The lines that differ between a note and its copy, removed lines marked
/// `-` and added ones `+`, with the unchanged lines between them counted.
pub(super) fn differences(
    comparison: &Result<Vec<mneme_notes::vault::sync::Line>, String>,
) -> iced::Element<'_, Message> {
    let lines = match comparison {
        Ok(lines) => lines,
        Err(reason) => {
            return iced::widget::text(format!("Not compared: {reason}."))
                .size(mneme_desktop::design::TEXT_SM)
                .style(mneme_desktop::design::muted_text)
                .into();
        }
    };
    let changed = lines
        .iter()
        .filter(|line| line.change != mneme_notes::vault::sync::Change::Kept)
        .count();
    if changed == 0 {
        return iced::widget::text("The two versions hold the same lines.")
            .size(mneme_desktop::design::TEXT_SM)
            .style(mneme_desktop::design::muted_text)
            .into();
    }
    let mut column = iced::widget::column![].spacing(1);
    let mut unchanged: usize = 0;
    let mut shown: usize = 0;
    for line in lines {
        let (marker, style): (&str, fn(&iced::Theme) -> iced::widget::text::Style) = match line
            .change
        {
            mneme_notes::vault::sync::Change::Kept => {
                unchanged = unchanged.saturating_add(1);
                continue;
            }
            mneme_notes::vault::sync::Change::Removed => ("-", mneme_desktop::design::danger_text),
            mneme_notes::vault::sync::Change::Added => ("+", mneme_desktop::design::accent_text),
        };
        if unchanged > 0 {
            column = column.push(
                iced::widget::text(match unchanged {
                    1 => "··· 1 unchanged line".to_owned(),
                    count => format!("··· {count} unchanged lines"),
                })
                .size(mneme_desktop::design::TEXT_XS)
                .style(mneme_desktop::design::faint_text),
            );
            unchanged = 0;
        }
        if shown == DIFFERENCE_LINE_LIMIT {
            column = column.push(
                iced::widget::text(format!(
                    "Showing the first {DIFFERENCE_LINE_LIMIT} of {changed} changed lines."
                ))
                .size(mneme_desktop::design::TEXT_XS)
                .style(mneme_desktop::design::faint_text),
            );
            break;
        }
        column = column.push(
            iced::widget::text(format!("{marker} {}", line.text))
                .size(mneme_desktop::design::TEXT_SM)
                .font(monospace_font())
                .style(style),
        );
        shown = shown.saturating_add(1);
    }
    iced::widget::container(column)
        .padding([6, 10])
        .width(iced::Length::Fill)
        .style(mneme_desktop::design::quote)
        .into()
}

/// A missing file is recoverable until the reader explicitly forgets the note.
pub(super) fn inbox_missing(state: &State) -> Option<iced::Element<'_, Message>> {
    if state.missing_files.is_empty() {
        return None;
    }
    let mut section = iced::widget::column![
        iced::widget::text("Missing from the folder")
            .size(mneme_desktop::design::TEXT_MD)
            .font(bold_font()),
        iced::widget::text("The committed notes are still in this vault.")
            .size(mneme_desktop::design::TEXT_SM),
    ]
    .spacing(mneme_desktop::design::SPACE_XS);
    for file in &state.missing_files {
        section = section.push(missing_card(state, file));
    }
    Some(section.into())
}

pub(super) fn missing_card<'a>(
    state: &State,
    file: &'a mneme_desktop::notes::folder::MissingFile,
) -> iced::Element<'a, Message> {
    let action =
        |choice| Message::Syncing(navigation::Syncing::Missing(Box::new(file.clone()), choice));
    let actions = if state.missing_confirmation.as_deref() == Some(file) {
        iced::widget::row![
            iced::widget::button("Forget permanently")
                .style(mneme_desktop::design::danger_button)
                .on_press(action(navigation::MissingChoice::ConfirmForget)),
            iced::widget::button("Cancel")
                .style(mneme_desktop::design::secondary_button)
                .on_press(Message::Syncing(navigation::Syncing::CancelMissingForget)),
        ]
    } else {
        iced::widget::row![
            iced::widget::button("Restore file")
                .style(mneme_desktop::design::secondary_button)
                .on_press(action(navigation::MissingChoice::Restore)),
            iced::widget::button("Forget note…")
                .style(mneme_desktop::design::ghost_button)
                .on_press(action(navigation::MissingChoice::AskForget)),
        ]
    };
    let card = iced::widget::column![
        iced::widget::text(file.path()).size(mneme_desktop::design::TEXT_BODY)
    ]
    .spacing(mneme_desktop::design::SPACE_XS);
    if state.missing_confirmation.as_deref() == Some(file) {
        card.push(
            iced::widget::text("This erases the note, its history and what was derived from it.")
                .size(mneme_desktop::design::TEXT_SM)
                .style(mneme_desktop::design::danger_text),
        )
        .push(actions.spacing(mneme_desktop::design::SPACE_SM).wrap())
        .into()
    } else {
        card.push(actions.spacing(mneme_desktop::design::SPACE_SM).wrap())
            .into()
    }
}

/// Notes whose committed source holds an unfinished git merge.
pub(super) fn inbox_unmerged(state: &State) -> Option<iced::Element<'_, Message>> {
    if state.unmerged.is_empty() {
        return None;
    }
    let mut section = iced::widget::column![
        iced::widget::text("Unfinished merges")
            .size(mneme_desktop::design::TEXT_MD)
            .font(bold_font()),
        iced::widget::text(
            "These notes still hold git's <<<<<<<, ======= and >>>>>>> lines. \
             Open one, keep the lines you want and delete the markers."
        )
        .size(mneme_desktop::design::TEXT_SM)
        .style(mneme_desktop::design::muted_text),
    ]
    .spacing(mneme_desktop::design::SPACE_XS);
    for note in &state.unmerged {
        section = section.push(
            iced::widget::row![
                iced::widget::column![
                    iced::widget::text(note.title.as_str()).size(mneme_desktop::design::TEXT_BODY),
                    iced::widget::text(note.path.as_str())
                        .size(mneme_desktop::design::TEXT_XS)
                        .style(mneme_desktop::design::faint_text),
                ]
                .spacing(1)
                .width(iced::Length::Fill),
                iced::widget::button("Open")
                    .padding([4, 10])
                    .style(mneme_desktop::design::secondary_button)
                    .on_press(Message::Syncing(navigation::Syncing::OpenUnmerged(
                        note.document
                    ))),
            ]
            .spacing(mneme_desktop::design::SPACE_SM)
            .align_y(iced::Alignment::Center),
        );
    }
    Some(section.into())
}

/// The proposals waiting for review, newest first.
pub(super) fn inbox_proposals(
    proposals: &mneme_notes::listing::inbox::Bounded<mneme_notes::listing::inbox::Proposal>,
    now: i64,
) -> iced::Element<'_, Message> {
    let mut section = iced::widget::column![
        iced::widget::text("Waiting for review")
            .size(mneme_desktop::design::TEXT_MD)
            .font(bold_font()),
    ]
    .spacing(mneme_desktop::design::SPACE_XS);
    if proposals.items.is_empty() {
        section = section.push(
            iced::widget::text("No proposals wait.")
                .size(mneme_desktop::design::TEXT_SM)
                .style(mneme_desktop::design::faint_text),
        );
    }
    for proposal in &proposals.items {
        let evidence = match proposal.evidence {
            0 => "no evidence".to_owned(),
            1 => "1 piece of evidence".to_owned(),
            count => format!("{count} pieces of evidence"),
        };
        section = section.push(
            iced::widget::row![
                iced::widget::column![
                    iced::widget::text(mneme_notes::listing::inbox::claim_text(proposal))
                        .size(mneme_desktop::design::TEXT_BODY),
                    iced::widget::text(format!(
                        "proposed by {} · {} · {evidence}",
                        proposal.proposed_by,
                        mneme_notes::listing::inbox::ago(now, proposal.at_nanos)
                    ))
                    .size(mneme_desktop::design::TEXT_XS)
                    .style(mneme_desktop::design::faint_text),
                ]
                .spacing(1)
                .width(iced::Length::Fill),
                iced::widget::button("Review")
                    .padding([4, 10])
                    .style(mneme_desktop::design::secondary_button)
                    .on_press(Message::Navigation(navigation::Action::ReviewClaim(
                        proposal.claim,
                    ))),
            ]
            .spacing(mneme_desktop::design::SPACE_SM)
            .align_y(iced::Alignment::Center),
        );
    }
    if proposals.is_truncated() {
        section = section.push(
            iced::widget::text(format!(
                "Showing the newest {} of {} proposals.",
                proposals.items.len(),
                proposals.total
            ))
            .size(mneme_desktop::design::TEXT_XS)
            .style(mneme_desktop::design::faint_text),
        );
    }
    section.into()
}

/// What other actors recorded, newest first.
pub(super) fn inbox_activity(
    activity: &mneme_notes::listing::inbox::Bounded<mneme_notes::listing::inbox::Event>,
    now: i64,
) -> iced::Element<'_, Message> {
    let mut section = iced::widget::column![
        iced::widget::text("Recent activity")
            .size(mneme_desktop::design::TEXT_MD)
            .font(bold_font()),
    ]
    .spacing(mneme_desktop::design::SPACE_XS);
    if activity.items.is_empty() {
        section = section.push(
            iced::widget::text("No other actor has recorded anything in this vault.")
                .size(mneme_desktop::design::TEXT_SM)
                .style(mneme_desktop::design::faint_text),
        );
    }
    for event in &activity.items {
        let line = iced::widget::column![
            iced::widget::text(mneme_notes::listing::inbox::sentence(event))
                .size(mneme_desktop::design::TEXT_BODY),
            iced::widget::text(mneme_notes::listing::inbox::ago(now, event.at_nanos))
                .size(mneme_desktop::design::TEXT_XS)
                .style(mneme_desktop::design::faint_text),
        ]
        .spacing(1);
        let mut row = iced::widget::button(line)
            .width(iced::Length::Fill)
            .padding([4, 7])
            .style(mneme_desktop::design::ghost_button);
        if let Some(claim) = event.claim {
            row = row.on_press(Message::Navigation(navigation::Action::ReviewClaim(claim)));
        }
        section = section.push(row);
    }
    if activity.is_truncated() {
        section = section.push(
            iced::widget::text(format!(
                "Showing the newest {} of {} events.",
                activity.items.len(),
                activity.total
            ))
            .size(mneme_desktop::design::TEXT_XS)
            .style(mneme_desktop::design::faint_text),
        );
    }
    section.into()
}
