//! Applying completed command results across all three execution lanes.

use super::*;

/// Whether another note was opened since the command was dispatched.
fn has_moved_note(state: &State, subject: Option<mneme_core::RecordId>) -> bool {
    let Some(subject) = subject else {
        return false;
    };
    !state
        .controller
        .as_ref()
        .is_some_and(|controller| controller.state().document == subject)
}

/// Report when a command result belongs to a note the window has left.
fn should_report_moved_note(
    state: &mut State,
    is_moved: bool,
    label: &str,
    subject: Option<mneme_core::RecordId>,
    failure: Option<&str>,
) -> bool {
    if !is_moved {
        return false;
    }
    report_other_note(state, label, subject, failure);
    true
}

/// Keep text typed while a command ran as a draft over the new revision.
///
/// The decision is the edit counter, not a text comparison: text typed and
/// typed back to the same bytes is still the user's edit (DesktopAudit-11).
fn keep_typed_edit(state: &mut State, edit_mark: u64) {
    if state.edit_sequence == edit_mark {
        let Some(controller) = state.controller.as_ref() else {
            return;
        };
        let draft = controller.draft_source().to_owned();
        replace_editor_text(&mut state.editor, &draft);
        return;
    }
    // Persisting the edited note's own draft is the one storage write the UI
    // thread keeps: it is bounded by that note, not by workspace size.
    let text = state.editor.text();
    let outcome = state
        .controller
        .as_mut()
        .map(|controller| controller.set_draft(text.as_str()));
    match outcome {
        Some(Ok(())) => {}
        Some(Err(error)) => {
            state.message = format!("the text typed during the command was not kept: {error}");
        }
        None => {}
    }
}

/// Apply the form changes a completed document command leaves in the shell.
fn apply_effect(
    state: &mut State,
    effect: CommitEffect,
    selection: &Result<mneme_desktop::model::views::entities::Selection, String>,
) {
    match effect {
        CommitEffect::Keep => {}
        CommitEffect::Property => {
            state.property_dirty = false;
            state.property_stale = false;
            if let Ok(selection) = selection {
                state.property_selection = Some(selection.clone());
            }
        }
        CommitEffect::Draft => state.load_property_form_from(selection.clone()),
        CommitEffect::Reload => apply_reloaded_form(state, selection.clone()),
    }
}

/// Report a command result that belongs to a note the window left.
fn report_other_note(
    state: &mut State,
    label: &str,
    subject: Option<mneme_core::RecordId>,
    failure: Option<&str>,
) {
    let subject = subject
        .map(|document| document.to_hex())
        .unwrap_or_else(|| "another note".to_owned());
    state.message = match failure {
        Some(error) => format!(
            "{label} failed for {subject}, which is no longer open: {error}; the open note was not changed"
        ),
        None => format!(
            "{label} finished for {subject}, which is no longer open; the open note was not changed"
        ),
    };
}

/// The form and report a reloaded document leaves in the shell.
fn apply_reloaded_form(
    state: &mut State,
    selection: Result<mneme_desktop::model::views::entities::Selection, String>,
) {
    if state.property_dirty {
        // The form holds text the user typed; reloading it would silently
        // replace that input, so keep it and mark the form stale instead
        // (DesktopAudit-2, DesktopAudit-4).
        state.property_stale = true;
        state.settings_message =
            "the document changed while the property form was edited; review it and reopen the note before committing"
                .to_owned();
        return;
    }
    state.property_stale = false;
    state.load_property_form_from(selection);
}

/// Apply the controller a successful document command returned and report its
/// outcome in `panel`.
fn apply_document_command(
    state: &mut State,
    command: DocumentCommand,
    panel: Panel,
    edit_mark: u64,
) -> iced::Task<Message> {
    let DocumentCommand {
        controller,
        selection,
        message,
        effect,
    } = command;
    adopt_controller(state, controller);
    apply_effect(state, effect, &selection);
    report(state, panel, message);
    if panel == Panel::Proposal {
        navigation::after_decision(state);
    }
    keep_typed_edit(state, edit_mark);
    refresh_after_mutation(state)
}

/// Clear the new-note field when it still holds the title that was created.
fn clear_created_title(state: &mut State, finished: Option<&CommandInstruction>) {
    let Some(CommandInstruction::Note(NoteInstruction::Create { title, .. })) = finished else {
        return;
    };
    if state.new_note_title.trim() == title.as_str() {
        state.new_note_title.clear();
    }
}

/// The line imported images go after: the caret's line, or the note's last
/// line when the rendered view has no part open.
fn image_line(state: &State) -> usize {
    let is_reading =
        state.editing.writing == editing::Writing::Rendered && state.editing.active_part.is_none();
    if is_reading {
        state.editor.line_count().saturating_sub(1)
    } else {
        state.editor.cursor().position.line
    }
}

pub(in crate::shell::desktop) fn insert_template(
    state: &mut State,
    body: &str,
    unknown_variables: &[String],
    is_utc_fallback: bool,
) -> iced::Task<Message> {
    if state.controller.is_none() {
        state.message = "open a note to insert a template".to_owned();
        return iced::Task::none();
    }
    if body.is_empty() {
        state.message = "the template has no body to insert".to_owned();
        return iced::Task::none();
    }
    let current = state.editor.text();
    let format = open_note_format(state);
    let (source, caret) = match state.editing.writing {
        editing::Writing::Rendered => {
            let (source, line) = mneme_notes::editing::outline::insert_part(
                &current,
                format,
                image_line(state),
                body,
            );
            (source, mneme_notes::editing::Caret { line, column: 0 })
        }
        editing::Writing::Source => {
            let cursor = state.editor.cursor().position;
            let offset = source_offset(&current, cursor);
            let mut source = String::with_capacity(current.len().saturating_add(body.len()));
            source.push_str(current.get(..offset).unwrap_or_default());
            source.push_str(body);
            source.push_str(current.get(offset..).unwrap_or_default());
            let caret = caret_after(&source, offset.saturating_add(body.len()));
            (source, caret)
        }
    };
    if state.editing.writing == editing::Writing::Rendered {
        editing::leave_part(state);
    }
    let persisted = editing::replace_source(state, &source, caret);
    state.append_message("template inserted");
    if !unknown_variables.is_empty() {
        state.append_message(&format!(
            "unknown template variables left as written: {}",
            unknown_variables.join(", ")
        ));
    }
    if is_utc_fallback {
        state.append_message("local time zone unavailable; using UTC");
    }
    persisted
}

fn source_offset(source: &str, position: iced::widget::text_editor::Position) -> usize {
    let line_start = source
        .split_inclusive('\n')
        .take(position.line)
        .fold(0_usize, |offset, line| offset.saturating_add(line.len()))
        .min(source.len());
    let line = source
        .get(line_start..)
        .unwrap_or_default()
        .split('\n')
        .next()
        .unwrap_or_default();
    let column = line
        .char_indices()
        .nth(position.column)
        .map_or(line.len(), |(offset, _)| offset);
    line_start.saturating_add(column).min(source.len())
}

fn caret_after(source: &str, offset: usize) -> mneme_notes::editing::Caret {
    let prefix = source.get(..offset.min(source.len())).unwrap_or_default();
    let line = prefix.bytes().filter(|byte| *byte == b'\n').count();
    let column = prefix
        .rsplit('\n')
        .next()
        .map_or(0, |line| line.chars().count());
    mneme_notes::editing::Caret { line, column }
}

/// The image macro line of each committed image in `format`, with its caption.
fn image_lines(
    format: mneme_notes::Format,
    imported: &[mneme_doc::images::Imported],
    images: &[ImageSource],
) -> Result<Vec<String>, String> {
    imported
        .iter()
        .zip(images)
        .map(|(image, source)| {
            let caption = mneme_doc::images::encode_caption(&source.caption).map_err(|error| {
                format!(
                    "image imported at revision {}; note not saved and no macro inserted: {error}",
                    image.workspace_revision
                )
            })?;
            let target = mneme_doc::images::target(image.pin);
            Ok(match format {
                mneme_notes::Format::AsciiDoc => format!("image::{target}[{caption}]"),
                mneme_notes::Format::Markdown => format!("![{caption}]({target})"),
            })
        })
        .collect()
}

/// Add committed images to the open note as one undoable edit of the current
/// editor text, rather than the stale command snapshot, so typing during the
/// import is kept: a part of their own after the part that holds the caret.
fn apply_image_import(
    state: &mut State,
    imported: &[mneme_doc::images::Imported],
    failure: Option<String>,
    finished: Option<&CommandInstruction>,
) -> iced::Task<Message> {
    let Some(CommandInstruction::ImageImport { images, .. }) = finished else {
        report_image(state, "image imported; the note remains unsaved".to_owned());
        return iced::Task::none();
    };
    let format = open_note_format(state);
    let lines = match image_lines(format, imported, images) {
        Ok(lines) => lines,
        Err(message) => {
            report_image(state, message);
            return iced::Task::none();
        }
    };
    let Some(last) = imported.last() else {
        report_image(state, "no image was imported".to_owned());
        return iced::Task::none();
    };
    if state.controller.is_none() {
        report_image(
            state,
            "image imported, but no note is open; the note was not changed".to_owned(),
        );
        return iced::Task::none();
    }
    let current = state.editor.text();
    let (source, line) = mneme_notes::editing::outline::insert_part(
        &current,
        format,
        image_line(state),
        &lines.join("\n\n"),
    );
    editing::leave_part(state);
    let persisted = editing::replace_source(
        state,
        &source,
        mneme_notes::editing::Caret { line, column: 0 },
    );
    let attached = match imported.len() {
        1 => "image".to_owned(),
        count => format!("{count} images"),
    };
    report_image(
        state,
        match failure {
            None => format!(
                "{attached} imported at revision {}; added to the unsaved note draft",
                last.workspace_revision
            ),
            Some(reason) => format!(
                "{attached} imported at revision {} and added to the unsaved note draft; the next one failed: {reason}",
                last.workspace_revision
            ),
        },
    );
    let rebase = begin_command(
        state,
        CommandInstruction::Document(DocumentInstruction::RebaseAfterImageImport),
    );
    iced::Task::batch([persisted, rebase])
}

/// Apply the state a failed document command left behind.
fn apply_failure_state(
    state: &mut State,
    failure: &mut CommandFailure,
    finished: Option<&CommandInstruction>,
    edit_mark: u64,
) -> bool {
    let is_generation_changed = match failure.controller.take() {
        Some(controller) => adopt_controller(state, *controller),
        None => false,
    };
    let is_refresh = matches!(
        finished,
        Some(CommandInstruction::Document(DocumentInstruction::Refresh(
            _
        )))
    );
    if failure.is_unavailable {
        // The open note became suppressed: its source, and every panel derived
        // from it, may not stay on screen.
        state.editor = editing::EditorText::default();
    } else {
        // The failure kept the recoverable draft; the user's own typing since
        // the command started still wins over it.
        keep_typed_edit(state, edit_mark);
    }
    if is_refresh {
        invalidate_content_caches(state, "refresh failed");
        return false;
    }
    if failure.is_unavailable {
        invalidate_content_caches(state, "the open note became unavailable");
        return false;
    }
    is_generation_changed
}

/// Keep a folder sync's walk, show what it found, and reload the note list
/// when it imported notes.
fn apply_folder_sync(
    state: &mut State,
    report: mneme_desktop::notes::folder::Report,
) -> iced::Task<Message> {
    let has_imported = report.added > 0 || report.changed > 0 || !report.merged.is_empty();
    if let Some(summary) = apply_folder_report(state, Ok(report)) {
        state.folder_status = summary;
    }
    if has_imported {
        return reads::begin_read(state, reads::ReadKind::Notes, None);
    }
    iced::Task::none()
}

/// Apply one completed command to its owning execution lane, dropping any
/// superseded/stale generation cleanly.
pub(in crate::shell::desktop) fn apply_command(
    state: &mut State,
    result: CommandResult,
) -> iced::Task<Message> {
    match result.lane {
        lanes::ExecutionLane::InteractiveRead => apply_read_lane(state, result),
        lanes::ExecutionLane::LongRunningJob => apply_job_lane(state, result),
        lanes::ExecutionLane::SerializedCommit => apply_commit_lane(state, result),
    }
}

fn apply_read_lane(state: &mut State, result: CommandResult) -> iced::Task<Message> {
    if result.generation != state.work.read_command.request_gen {
        return iced::Task::none();
    }
    let finished = state.work.read_command.instruction.take();
    state.work.read_command.status.clear();
    state.work.read_command.subject = None;
    let edit_mark = state.edit_sequence;
    apply_command_result(state, result, finished, edit_mark)
}

fn apply_job_lane(state: &mut State, result: CommandResult) -> iced::Task<Message> {
    if result.generation != state.work.job.generation {
        state.message = format!(
            "{} finished after a newer background job; its result was discarded",
            result.label
        );
        return iced::Task::none();
    }
    let finished = state.work.job.instruction.take();
    let edit_mark = state.work.job.edit_mark;
    state.work.job.status.clear();
    state.work.job.control = None;
    state.work.job.is_cancel_requested = false;
    if let Err(failure) = &result.outcome
        && failure.is_cancelled
    {
        let panel = finished
            .as_ref()
            .map_or(Panel::Header, CommandInstruction::panel);
        report(
            state,
            panel,
            format!("cancelled {}: {}", result.label, failure.message),
        );
        return iced::Task::none();
    }
    apply_command_result(state, result, finished, edit_mark)
}

fn apply_commit_lane(state: &mut State, result: CommandResult) -> iced::Task<Message> {
    // Check the generation before taking anything: a result from a command the
    // shell already replaced must not take or clear the newer command's slot.
    if result.generation != state.work.command.generation {
        state.message = format!(
            "{} finished after a newer command; its result was discarded",
            result.label
        );
        return super::super::start_queued_images(state);
    }
    let finished = state.work.command.instruction.take();
    let edit_mark = state.work.command.edit_mark;
    state.work.command.status.clear();
    state.work.command.control = None;
    state.work.command.is_cancel_requested = false;
    if let Err(failure) = &result.outcome
        && failure.is_cancelled
    {
        let panel = finished
            .as_ref()
            .map_or(Panel::Header, CommandInstruction::panel);
        report(
            state,
            panel,
            format!("cancelled {}: {}", result.label, failure.message),
        );
        let drained = drain_commit_queue(state);
        return iced::Task::batch([drained, super::super::start_queued_images(state)]);
    }
    let applied = apply_command_result(state, result, finished, edit_mark);
    let drained = drain_commit_queue(state);
    // Images dropped or pasted while this command ran wait until no commit
    // runs, which may be after any queued commits finish.
    iced::Task::batch([applied, drained, super::super::start_queued_images(state)])
}

/// Report a change to the folder's files.
fn apply_folder_change(
    state: &mut State,
    settled: Option<String>,
    message: String,
) -> iced::Task<Message> {
    state.message = message;
    let Some(copy) = settled else {
        return iced::Task::none();
    };
    state.conflicts.retain(|item| item.conflict.copy != copy);
    if state.compared_copy.as_ref() == Some(&copy) {
        state.compared_copy = None;
    }
    state.folder_ticks = super::super::FOLDER_SYNC_TICKS.saturating_sub(1);
    reads::begin_read(state, reads::ReadKind::Notes, None)
}

/// Report another note's change and reload the list, so views show it.
fn apply_other_note_change(state: &mut State, message: String) -> iced::Task<Message> {
    state.message = message;
    reads::begin_read(state, reads::ReadKind::Notes, None)
}

/// Reload the catalog and the open document after another note was committed.
fn apply_note_updated(state: &mut State, message: String) -> iced::Task<Message> {
    state.message = message;
    let notes = reads::begin_read(state, reads::ReadKind::Notes, None);
    let refresh = if state.controller.is_some() {
        begin_command(
            state,
            CommandInstruction::Document(DocumentInstruction::Refresh(RefreshCause::Changed)),
        )
    } else {
        iced::Task::none()
    };
    iced::Task::batch([notes, refresh])
}

/// Show a refreshed draft inventory.
fn apply_draft_inventory(
    state: &mut State,
    inventory: mneme_desktop::model::views::persistence::DraftInventory,
) -> iced::Task<Message> {
    state.draft_inventory = Some(inventory);
    state.draft_inventory_message =
        "draft inventory updated; choose a candidate to recover it".to_owned();
    iced::Task::none()
}

fn apply_draft_inventory_result(
    state: &mut State,
    has_moved_note: bool,
    label: &str,
    subject: Option<mneme_core::RecordId>,
    inventory: mneme_desktop::model::views::persistence::DraftInventory,
) -> iced::Task<Message> {
    if has_moved_note {
        report_other_note(state, label, subject, None);
        return iced::Task::none();
    }
    apply_draft_inventory(state, inventory)
}

/// Leave a deleted note: drop it from the history and the tabs, reload the
/// list and open another note when the deleted one was open.
fn apply_note_deletion(
    state: &mut State,
    document: mneme_core::RecordId,
    message: String,
) -> iced::Task<Message> {
    clear_missing_file(state, document);
    let next = navigation::after_note_deleted(state, document);
    let is_open = state
        .controller
        .as_ref()
        .is_some_and(|controller| controller.state().document == document);
    invalidate_content_caches(state, "a note was forgotten");
    state.notes.retain(|note| note.document != document);
    if !is_open {
        state.message = message;
        return reads::begin_read(state, reads::ReadKind::Notes, None);
    }
    // The forgotten controller must not trigger a refresh that supersedes
    // the successor's load while it is in flight.
    state.controller = None;
    state.recall_runner = None;
    editing::load_source(state, "");
    state.refresh_preview();
    match next {
        Some(next) => {
            // A note load cancels the reads in flight, so the list reload
            // starts after it.
            let load = begin_note_load(
                state,
                next,
                NoteAnnouncement {
                    message: None,
                    settings: None,
                    suffix: Some(message),
                    is_focus_requested: false,
                },
            );
            let notes = reads::begin_read(state, reads::ReadKind::Notes, None);
            iced::Task::batch([load, notes])
        }
        None => {
            state.message = message;
            reads::begin_read(state, reads::ReadKind::Notes, None)
        }
    }
}

fn apply_replacement_preview(
    state: &mut State,
    preview: Box<mneme_desktop::notes::replace::ReplacementPreview>,
) -> iced::Task<Message> {
    state.replacement_message = format!(
        "{} line changes across {} notes · review before committing",
        preview.changes.len(),
        preview.sources.len()
    );
    state.replacement_preview = Some(std::sync::Arc::new(*preview));
    iced::Task::none()
}

fn apply_replacement_commit(
    state: &mut State,
    documents: usize,
    revision: mneme_core::WorkspaceRevisionId,
) -> iced::Task<Message> {
    state.replacement_preview = None;
    state.replacement_message =
        format!("replaced text in {documents} notes · one revision {revision}");
    state.search = None;
    state.search_message =
        "search results cleared after replacement; search again to refresh".to_owned();
    refresh_after_mutation(state)
}

/// Whether a command is the vault-wide replacement, whose outcome belongs to
/// the search pane rather than to the note open when it started.
fn is_replacement_command(instruction: Option<&CommandInstruction>) -> bool {
    matches!(
        instruction,
        Some(CommandInstruction::Note(
            NoteInstruction::PreviewReplace { .. } | NoteInstruction::CommitReplace(_)
        ))
    )
}

/// Apply a failed command to the note that still belongs to the window.
fn apply_command_failure(
    state: &mut State,
    mut error: CommandFailure,
    finished: Option<&CommandInstruction>,
    label: &str,
    subject: Option<mneme_core::RecordId>,
    edit_mark: u64,
) -> iced::Task<Message> {
    if matches!(
        finished,
        Some(CommandInstruction::Note(
            NoteInstruction::Settle { .. }
                | NoteInstruction::RestoreMissing(_)
                | NoteInstruction::ForgetMissing(_)
        ))
    ) {
        state.message = error.message;
        state.folder_scan = Some(mneme_desktop::notes::folder::Scan::empty());
        state.folder_ticks = super::super::FOLDER_SYNC_TICKS;
        return super::super::begin_folder_sync(state).unwrap_or_else(iced::Task::none);
    }
    let has_moved_note = has_moved_note(state, subject) && !is_replacement_command(finished);
    if should_report_moved_note(
        state,
        has_moved_note,
        label,
        subject,
        Some(error.message.as_str()),
    ) {
        return iced::Task::none();
    }
    let is_reload = apply_failure_state(state, &mut error, finished, edit_mark);
    let panel = finished.map_or(Panel::Header, CommandInstruction::panel);
    report(state, panel, error.message);
    if is_reload {
        return refresh_after_mutation(state);
    }
    iced::Task::none()
}

fn apply_command_result(
    state: &mut State,
    result: CommandResult,
    finished: Option<CommandInstruction>,
    edit_mark: u64,
) -> iced::Task<Message> {
    let has_moved_note = has_moved_note(state, result.subject);
    let label = result.label;
    let subject = result.subject;
    let panel = finished
        .as_ref()
        .map_or(Panel::Header, CommandInstruction::panel);
    match result.outcome {
        Ok(CommandOutcome::Document(command)) => {
            if should_report_moved_note(state, has_moved_note, label, subject, None) {
                return iced::Task::none();
            }
            if matches!(
                finished.as_ref(),
                Some(CommandInstruction::Document(
                    DocumentInstruction::RecoverDraft(_)
                ))
            ) && state.edit_sequence != edit_mark
            {
                state.draft_inventory_message = "recovery finished after newer editor input; the typed text was kept and no candidate was adopted".to_owned();
                return iced::Task::none();
            }
            apply_document_command(state, *command, panel, edit_mark)
        }
        Ok(CommandOutcome::Opened {
            document,
            announcement,
        }) => {
            if should_report_moved_note(state, has_moved_note, label, subject, None) {
                return iced::Task::none();
            }
            clear_created_title(state, finished.as_ref());
            let load = begin_note_load(state, document, announcement);
            let notes = reads::begin_read(state, reads::ReadKind::Notes, None);
            iced::Task::batch([load, notes])
        }
        Ok(CommandOutcome::ImagesImported { imported, failure }) => {
            if should_report_moved_note(state, has_moved_note, label, subject, None) {
                return iced::Task::none();
            }
            apply_image_import(state, &imported, failure, finished.as_ref())
        }
        Ok(CommandOutcome::FolderSynced(report)) => apply_folder_sync(state, *report),
        Ok(CommandOutcome::FileRestored(file)) => apply_file_restoration(state, &file),
        Ok(CommandOutcome::Deleted(doc, message)) => apply_note_deletion(state, doc, message),
        Ok(CommandOutcome::PropertySet(message)) | Ok(CommandOutcome::TaskToggled(message)) => {
            apply_other_note_change(state, message)
        }
        Ok(CommandOutcome::NoteUpdated(message)) => {
            editing::media::committed(state, finished.as_ref());
            apply_note_updated(state, message)
        }
        Ok(CommandOutcome::FolderChanged { settled, message }) => {
            apply_folder_change(state, settled, message)
        }
        Ok(CommandOutcome::DraftInventory(inventory)) => {
            apply_draft_inventory_result(state, has_moved_note, label, subject, inventory)
        }
        Ok(CommandOutcome::ReplacementPreview(preview)) => {
            apply_replacement_preview(state, preview)
        }
        Ok(CommandOutcome::Replaced {
            documents,
            revision,
        }) => apply_replacement_commit(state, documents, revision),
        Err(error) => {
            let media = editing::media::not_committed(state, finished.as_ref(), &error.message);
            let failure =
                apply_command_failure(state, error, finished.as_ref(), label, subject, edit_mark);
            iced::Task::batch([media, failure])
        }
    }
}

fn apply_file_restoration(
    state: &mut State,
    file: &mneme_desktop::notes::folder::MissingFile,
) -> iced::Task<Message> {
    clear_missing_file(state, file.document());
    state.message = format!("restored {} from the committed note", file.path());
    iced::Task::none()
}

fn clear_missing_file(state: &mut State, document: mneme_core::RecordId) {
    let before = state.missing_files.len();
    state
        .missing_files
        .retain(|file| file.document() != document);
    if state.missing_files.len() != before {
        state.folder_status = match state.missing_files.len() {
            0 => "notes: no missing files".to_owned(),
            count => format!("notes: {count} missing from the folder"),
        };
    }
}
