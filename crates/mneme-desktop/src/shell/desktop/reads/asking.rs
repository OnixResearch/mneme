//! The note assistant: asking, summarizing and drafting through the
//! operator-configured worker, and inserting its proposals into the editor.

use super::*;

pub(in crate::shell::desktop) fn assistant_setup_message(state: &State) -> String {
    let path = state.settings_dir.as_ref().map_or_else(
        || {
            "$XDG_CONFIG_HOME/mneme/note-assistant.json (or ~/.config/mneme/note-assistant.json)"
                .to_owned()
        },
        |directory| directory.join("note-assistant.json").display().to_string(),
    );
    format!(
        "Assistant is off. Create {path} as JSON with settings, model.{{adapter_id, adapter_version, model_id, model_revision, artifact_digest, tokenizer_id, tokenizer_digest}}, worker.{{executable, args}}, and limits.{{max_input_bytes, max_output_bytes, max_wall_time_ms}}; use profile mneme-note-assistant-v1 and restart Mneme."
    )
}

pub(in crate::shell::desktop) fn assistant_is_configured(state: &mut State) -> bool {
    if let Some(problem) = state.assistant_config_problem.as_ref() {
        state.assistant.message = format!("assistant configuration unavailable: {problem}");
        return false;
    }
    if state.assistant_settings.is_none() {
        state.assistant.message = assistant_setup_message(state);
        return false;
    }
    true
}

pub(in crate::shell::desktop) fn open_assistant(state: &mut State) -> iced::Task<Message> {
    state.context_tab = ContextTab::Assistant;
    state.assistant.output = None;
    state.assistant.message.clear();
    if !assistant_is_configured(state) {
        return iced::Task::none();
    }
    iced::widget::operation::focus(FOCUS_ASSISTANT_QUERY)
}

pub(in crate::shell::desktop) fn start_assistant_ask(state: &mut State) -> iced::Task<Message> {
    state.context_tab = ContextTab::Assistant;
    if !assistant_is_configured(state) {
        return iced::Task::none();
    }
    let query = state.assistant.query.trim().to_owned();
    if query.is_empty() {
        state.assistant.message = "enter a question for your notes".to_owned();
        return iced::Task::none();
    }
    start_assistant(
        state,
        mneme_desktop::notes::workers::assistant::Request::Ask(query),
    )
}

pub(in crate::shell::desktop) fn start_assistant_summary(state: &mut State) -> iced::Task<Message> {
    state.context_tab = ContextTab::Assistant;
    if !assistant_is_configured(state) {
        return iced::Task::none();
    }
    let Some(controller) = state.controller.as_ref() else {
        state.assistant.message = "open a note before asking for a summary".to_owned();
        return iced::Task::none();
    };
    if controller.state().unavailable.is_some() {
        state.assistant.message = "the open note is unavailable".to_owned();
        return iced::Task::none();
    }
    let document = controller.state().document;
    let title = controller.state().title.clone();
    let source = mneme_desktop::notes::workers::assistant::SelectedSource {
        document,
        title,
        text: state.editor.text(),
    };
    start_assistant(
        state,
        mneme_desktop::notes::workers::assistant::Request::Summarize(source),
    )
}

pub(in crate::shell::desktop) fn start_assistant_draft(state: &mut State) -> iced::Task<Message> {
    state.context_tab = ContextTab::Assistant;
    if !assistant_is_configured(state) {
        return iced::Task::none();
    }
    let Some(controller) = state.controller.as_ref() else {
        state.assistant.message = "open a note and select text before drafting".to_owned();
        return iced::Task::none();
    };
    if controller.state().unavailable.is_some() {
        state.assistant.message = "the open note is unavailable".to_owned();
        return iced::Task::none();
    }
    let document = controller.state().document;
    let title = controller.state().title.clone();
    let selection = match state.editing.writing {
        editing::Writing::Source => state.editor.selection(),
        editing::Writing::Rendered if state.editing.active_part.is_some() => {
            state.editing.part_editor.selection()
        }
        editing::Writing::Rendered => None,
    };
    let Some(selection) = selection.filter(|text| !text.trim().is_empty()) else {
        state.assistant.message = "select text in the note before drafting".to_owned();
        return iced::Task::none();
    };
    start_assistant(
        state,
        mneme_desktop::notes::workers::assistant::Request::Draft {
            document,
            title,
            selection,
        },
    )
}

pub(in crate::shell::desktop) fn start_assistant(
    state: &mut State,
    request: mneme_desktop::notes::workers::assistant::Request,
) -> iced::Task<Message> {
    let Some(settings) = state.assistant_settings.clone() else {
        state.assistant.message = assistant_setup_message(state);
        return iced::Task::none();
    };
    let Some(vault) = state.vault.clone() else {
        state.assistant.message = "no workspace is open".to_owned();
        return iced::Task::none();
    };
    if let Some(active) = state.assistant.active.as_ref() {
        active.control.cancel();
    }
    state.assistant.next_id = state.assistant.next_id.saturating_add(1);
    let run_id = state.assistant.next_id;
    let control = mneme_recall::inference::InvocationControl::new();
    state.assistant.active = Some(AssistantRun {
        id: run_id,
        control: control.clone(),
    });
    state.assistant.output = None;
    state.assistant.message = "assistant request running · Esc cancels".to_owned();
    iced::Task::perform(
        async move {
            mneme_desktop::notes::workers::assistant::run(
                &vault,
                Some(&settings),
                request,
                &control,
            )
        },
        move |result| Message::AssistantFinished {
            run_id,
            result: Box::new(result),
        },
    )
}

pub(in crate::shell::desktop) fn cancel_assistant(state: &mut State) {
    if let Some(active) = state.assistant.active.as_ref() {
        active.control.cancel();
        state.assistant.message = "cancellation requested".to_owned();
    } else {
        state.assistant.message = "no assistant request is running".to_owned();
    }
}

pub(in crate::shell::desktop) fn finish_assistant(
    state: &mut State,
    run_id: u64,
    result: Result<mneme_desktop::notes::workers::assistant::Output, String>,
) {
    if !state
        .assistant
        .active
        .as_ref()
        .is_some_and(|active| active.id == run_id)
    {
        return;
    }
    state.assistant.active = None;
    match result {
        Ok(output) => {
            state.assistant.output = Some(output);
            state.assistant.message = "assistant result ready".to_owned();
        }
        Err(error) => {
            state.assistant.output = None;
            state.assistant.message = format!("assistant request failed: {error}");
        }
    }
}

pub(in crate::shell::desktop) fn insert_assistant_proposal(
    state: &mut State,
) -> iced::Task<Message> {
    let proposal = match state.assistant.output.as_ref() {
        Some(mneme_desktop::notes::workers::assistant::Output::Proposal {
            text, sources, ..
        }) => sources
            .first()
            .map(|source| (text.clone(), source.document)),
        Some(mneme_desktop::notes::workers::assistant::Output::Answer { .. }) | None => None,
    };
    let Some((text, document)) = proposal else {
        state.assistant.message = "there is no text proposal to insert".to_owned();
        return iced::Task::none();
    };
    let Some(controller) = state.controller.as_ref() else {
        state.assistant.message = "open the proposal's source note before inserting".to_owned();
        return iced::Task::none();
    };
    if controller.state().document != document {
        state.assistant.message = "open the proposal's source note before inserting".to_owned();
        return iced::Task::none();
    }
    if controller.state().unavailable.is_some() {
        state.assistant.message = "the open note is unavailable; proposal not inserted".to_owned();
        return iced::Task::none();
    }
    state.assistant.output = None;
    state.assistant.message =
        "inserted as one undoable edit; the note remains an unsaved draft".to_owned();
    if state.editing.writing == editing::Writing::Source {
        let cursor = state.editor.cursor();
        state.editor.move_to(iced::widget::text_editor::Cursor {
            position: cursor.position,
            selection: None,
        });
        return handle_edit(
            state,
            iced::widget::text_editor::Action::Edit(iced::widget::text_editor::Edit::Paste(
                std::sync::Arc::new(text),
            )),
        );
    }
    insert_assistant_part(state, &text)
}

pub(in crate::shell::desktop) fn insert_assistant_part(
    state: &mut State,
    text: &str,
) -> iced::Task<Message> {
    let line = state.editing.active_part.as_ref().map_or_else(
        || state.editor.line_count().saturating_sub(1),
        |part| part.start,
    );
    let source = state.editor.text();
    let (updated, inserted_line) =
        mneme_notes::editing::outline::insert_part(&source, open_note_format(state), line, text);
    editing::leave_part(state);
    editing::replace_source(
        state,
        &updated,
        mneme_notes::editing::Caret {
            line: inserted_line,
            column: 0,
        },
    )
}
