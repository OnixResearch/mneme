//! Writing, replying to, resolving and deciding on a note's comments.

use super::*;

/// A comment message from the Comments tab or the Inbox.
#[derive(Clone, Debug)]
pub(in crate::shell::desktop) enum Action {
    /// Edit the comment being written.
    Draft(String),
    /// Reply to a comment, or stop replying.
    ReplyTo(Option<mneme_core::RecordId>),
    /// Commit the comment being written, or the reply.
    Post,
    /// Resolve a comment with a later record.
    Resolve(mneme_core::RecordId),
    /// Accept or dismiss a comment that waits in the Inbox.
    Decide {
        comment: mneme_core::RecordId,
        decision: mneme_notes::linking::comments::Decision,
    },
}

/// Apply one comment message.
pub(in crate::shell::desktop) fn update(state: &mut State, action: Action) -> iced::Task<Message> {
    match action {
        Action::Draft(text) => {
            state.comment_draft = text;
            iced::Task::none()
        }
        Action::ReplyTo(comment) => {
            state.comment_reply = comment;
            iced::Task::none()
        }
        Action::Post => post(state),
        Action::Resolve(comment) => commands::begin_command(
            state,
            commands::CommandInstruction::Note(commands::NoteInstruction::Review(
                commands::ReviewInstruction::ResolveComment(comment),
            )),
        ),
        Action::Decide { comment, decision } => commands::begin_command(
            state,
            commands::CommandInstruction::Note(commands::NoteInstruction::Review(
                commands::ReviewInstruction::DecideComment { comment, decision },
            )),
        ),
    }
}

/// Commit the comment being written on the open note, or the reply, after
/// checking its text.
fn post(state: &mut State) -> iced::Task<Message> {
    let Some(document) = state
        .controller
        .as_ref()
        .map(|controller| controller.state().document)
    else {
        state.comments_message = "open a note to comment on it".to_owned();
        return iced::Task::none();
    };
    if let Err(problem) = mneme_notes::linking::comments::check_text(&state.comment_draft) {
        state.comments_message = problem;
        return iced::Task::none();
    }
    let text = std::mem::take(&mut state.comment_draft);
    let reply_to = state.comment_reply.take();
    commands::begin_command(
        state,
        commands::CommandInstruction::Note(commands::NoteInstruction::Review(
            commands::ReviewInstruction::Comment {
                document,
                text,
                reply_to,
            },
        )),
    )
}
