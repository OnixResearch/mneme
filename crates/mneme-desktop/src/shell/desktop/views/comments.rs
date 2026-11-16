//! The Comments tab, which lists the open note's comment threads with a field
//! for a new comment or a reply, and the Inbox's comments that wait for the
//! reader.

use super::*;

fn now_nanos() -> i64 {
    <mneme_store::SystemClock as mneme_store::Clock>::now(&mneme_store::SystemClock).nanos()
}

/// The open note's comments and the field to add one.
pub(super) fn section(state: &State) -> iced::Element<'_, Message> {
    if state.controller.is_none() {
        return iced::widget::text("Open a note to read and write its comments.")
            .size(mneme_desktop::design::TEXT_SM)
            .style(mneme_desktop::design::muted_text)
            .into();
    }
    let now = now_nanos();
    let mut content = iced::widget::column![writer(state)].spacing(mneme_desktop::design::SPACE_SM);
    if let Some(comments) = state.comments.as_ref() {
        for thread in &comments.threads {
            content = content.push(thread_card(thread, now));
        }
    }
    if !state.comments_message.is_empty() {
        content = content.push(
            iced::widget::text(state.comments_message.as_str())
                .size(mneme_desktop::design::TEXT_SM)
                .style(mneme_desktop::design::muted_text),
        );
    }
    content.into()
}

/// The field for a new comment, or for a reply with the comment it answers.
fn writer(state: &State) -> iced::Element<'_, Message> {
    let answered = state.comment_reply.and_then(|reply| {
        state
            .comments
            .as_ref()?
            .threads
            .iter()
            .flat_map(|thread| std::iter::once(&thread.head).chain(thread.replies.iter()))
            .find(|entry| entry.id == reply)
    });
    let mut column = iced::widget::column![].spacing(mneme_desktop::design::SPACE_XS);
    if let Some(entry) = answered {
        column = column.push(
            iced::widget::row![
                iced::widget::text(format!("Replying to {}", entry.actor))
                    .size(mneme_desktop::design::TEXT_XS)
                    .style(mneme_desktop::design::muted_text),
                iced::widget::button(
                    iced::widget::text("Cancel").size(mneme_desktop::design::TEXT_XS)
                )
                .padding([2, 6])
                .style(mneme_desktop::design::ghost_button)
                .on_press(Message::Comment(editing::comments::Action::ReplyTo(None))),
            ]
            .spacing(mneme_desktop::design::SPACE_XS)
            .align_y(iced::Alignment::Center),
        );
    }
    let action = if answered.is_some() {
        "Reply"
    } else {
        "Comment"
    };
    column
        .push(
            iced::widget::text_input(
                "Write a comment; @name mentions someone",
                &state.comment_draft,
            )
            .on_input(|text| Message::Comment(editing::comments::Action::Draft(text)))
            .on_submit(Message::Comment(editing::comments::Action::Post))
            .style(mneme_desktop::design::text_input_style),
        )
        .push(
            iced::widget::button(iced::widget::text(action).size(mneme_desktop::design::TEXT_SM))
                .padding([5, 10])
                .style(mneme_desktop::design::primary_button)
                .on_press(Message::Comment(editing::comments::Action::Post)),
        )
        .into()
}

/// Who wrote a comment and when, and what it says.
fn entry_lines(
    entry: &mneme_notes::linking::comments::Entry,
    now: i64,
) -> iced::Element<'static, Message> {
    iced::widget::column![
        iced::widget::text(format!(
            "{} · {}",
            entry.actor,
            mneme_notes::listing::inbox::ago(now, entry.at_nanos)
        ))
        .size(mneme_desktop::design::TEXT_XS)
        .style(mneme_desktop::design::faint_text),
        iced::widget::text(entry.text.clone()).size(mneme_desktop::design::TEXT_SM),
    ]
    .spacing(2)
    .into()
}

/// One thread: the comment, its replies, and Reply and Resolve while open.
fn thread_card(
    thread: &mneme_notes::linking::comments::Thread,
    now: i64,
) -> iced::Element<'static, Message> {
    let mut card = iced::widget::column![entry_lines(&thread.head, now)]
        .spacing(mneme_desktop::design::SPACE_XS);
    if thread.is_about_older_text {
        card = card.push(
            iced::widget::text("About an earlier version of the note")
                .size(mneme_desktop::design::TEXT_XS)
                .style(mneme_desktop::design::faint_text),
        );
    }
    for reply in &thread.replies {
        card = card.push(
            iced::widget::container(entry_lines(reply, now))
                .padding(iced::Padding::ZERO.left(mneme_desktop::design::SPACE_MD)),
        );
    }
    if thread.is_resolved {
        card = card.push(
            iced::widget::text("Resolved")
                .size(mneme_desktop::design::TEXT_XS)
                .style(mneme_desktop::design::muted_text),
        );
    } else {
        card = card.push(
            iced::widget::row![
                iced::widget::button(
                    iced::widget::text("Reply").size(mneme_desktop::design::TEXT_XS)
                )
                .padding([3, 8])
                .style(mneme_desktop::design::ghost_button)
                .on_press(Message::Comment(editing::comments::Action::ReplyTo(Some(
                    thread.head.id,
                )))),
                iced::widget::button(
                    iced::widget::text("Resolve").size(mneme_desktop::design::TEXT_XS)
                )
                .padding([3, 8])
                .style(mneme_desktop::design::ghost_button)
                .on_press(Message::Comment(editing::comments::Action::Resolve(
                    thread.head.id,
                ))),
            ]
            .spacing(mneme_desktop::design::SPACE_XS),
        );
    }
    iced::widget::container(card)
        .padding(mneme_desktop::design::SPACE_SM)
        .width(iced::Length::Fill)
        .style(mneme_desktop::design::raised_surface)
        .into()
}

/// The Inbox's comments that wait for the reader: who wrote what about which
/// note, whether it mentions the reader, and the decision.
pub(super) fn inbox_waiting(state: &State) -> Option<iced::Element<'_, Message>> {
    let waiting = &state.inbox.as_ref()?.comments;
    if waiting.is_empty() {
        return None;
    }
    let reader = state.vault.as_ref().map(mneme_desktop::notes::Vault::actor);
    let now = now_nanos();
    let mut section = iced::widget::column![
        iced::widget::text(format!("Comments waiting ({})", waiting.len()))
            .size(mneme_desktop::design::TEXT_MD),
    ]
    .spacing(mneme_desktop::design::SPACE_SM);
    for item in waiting {
        let note = state
            .index
            .as_ref()
            .and_then(|index| index.note(item.document))
            .map_or_else(|| "a note".to_owned(), |note| note.title.clone());
        let is_mentioning_reader =
            reader.is_some_and(|actor| item.entry.mentions.iter().any(|name| name == actor));
        let mut card = iced::widget::column![
            iced::widget::text(format!(
                "{} on {note}{}",
                item.entry.actor,
                if is_mentioning_reader {
                    " · mentions you"
                } else {
                    ""
                }
            ))
            .size(mneme_desktop::design::TEXT_SM),
            entry_lines(&item.entry, now),
        ]
        .spacing(mneme_desktop::design::SPACE_XS);
        card = card.push(
            iced::widget::row![
                iced::widget::button(
                    iced::widget::text("Accept").size(mneme_desktop::design::TEXT_SM)
                )
                .padding([5, 10])
                .style(mneme_desktop::design::primary_button)
                .on_press(Message::Comment(editing::comments::Action::Decide {
                    comment: item.entry.id,
                    decision: mneme_notes::linking::comments::Decision::Accept,
                })),
                iced::widget::button(
                    iced::widget::text("Dismiss").size(mneme_desktop::design::TEXT_SM)
                )
                .padding([5, 10])
                .style(mneme_desktop::design::secondary_button)
                .on_press(Message::Comment(editing::comments::Action::Decide {
                    comment: item.entry.id,
                    decision: mneme_notes::linking::comments::Decision::Dismiss,
                })),
            ]
            .spacing(mneme_desktop::design::SPACE_XS),
        );
        section = section.push(
            iced::widget::container(card)
                .padding(mneme_desktop::design::SPACE_MD)
                .width(iced::Length::Fill)
                .style(mneme_desktop::design::raised_surface),
        );
    }
    Some(section.into())
}
