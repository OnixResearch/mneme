//! Applying completed background reads and image/media/history updates.

use super::*;

/// Apply one completed read, unless a newer request superseded it.
pub(in crate::shell::desktop) fn apply_read(
    state: &mut State,
    result: ReadResult,
) -> iced::Task<Message> {
    if !state.work.reads.is_current(result.kind, result.generation) {
        // A superseded read never changes the screen.
        return iced::Task::none();
    }
    apply_current_outcome(state, result)
}

pub(super) fn apply_current_outcome(state: &mut State, result: ReadResult) -> iced::Task<Message> {
    match result.outcome {
        ReadOutcome::Notes(outcome) => apply_notes(state, outcome),
        ReadOutcome::Inbox(outcome) => {
            match outcome {
                Ok(inbox) => {
                    state.inbox = Some(inbox);
                    state.inbox_message.clear();
                }
                Err(error) => state.inbox_message = error,
            }
            iced::Task::none()
        }
        ReadOutcome::Comments(outcome) => {
            apply_comments(state, outcome);
            iced::Task::none()
        }
        ReadOutcome::Media(outcome) => {
            editing::media::apply_review(state, outcome);
            iced::Task::batch([
                editing::voice::refresh(state),
                editing::pages::refresh(state),
            ])
        }
        ReadOutcome::Mentions(outcome) => {
            apply_mentions(state, outcome);
            iced::Task::none()
        }
        ReadOutcome::Metadata(outcome) => apply_metadata(state, outcome),
        ReadOutcome::Claim(outcome) => {
            apply_claim(state, outcome);
            iced::Task::none()
        }
        ReadOutcome::Checkpoint(outcome) => {
            apply_checkpoint(state, outcome);
            iced::Task::none()
        }
        ReadOutcome::Images(outcome) => {
            apply_images(state, result.generation, outcome);
            iced::Task::none()
        }
        ReadOutcome::HistoryPage {
            outcome,
            before_sequence,
            is_reset,
        } => apply_history_page(state, outcome, before_sequence, is_reset),
        ReadOutcome::HistoryComparison {
            outcome,
            sequence,
            edit_sequence,
        } => {
            apply_history_comparison(
                state,
                outcome,
                ComparisonPin {
                    sequence,
                    edit_sequence,
                },
            );
            iced::Task::none()
        }
        ReadOutcome::HistoryRestore { outcome, action } => {
            apply_history_restore(state, outcome, action)
        }
    }
}

pub(super) fn apply_history_page(
    state: &mut State,
    outcome: Result<mneme_desktop::notes::revisions::NoteHistoryPage, String>,
    before_sequence: Option<u64>,
    is_reset: bool,
) -> iced::Task<Message> {
    let page = match outcome {
        Ok(page) => page,
        Err(error) => {
            clear_history(state);
            state.history_message = error;
            return iced::Task::none();
        }
    };
    if !history_page_is_current(state, &page)
        || (page.has_more && page.next_before_sequence.is_none())
    {
        clear_history(state);
        state.history_message = "the note changed while history loaded; reload history".to_owned();
        return iced::Task::none();
    }
    if is_reset {
        clear_history(state);
    } else if !history_page_cursor_matches(state, before_sequence) {
        clear_history(state);
        state.history_message = "history paging changed; reload history".to_owned();
        return iced::Task::none();
    }
    let count = page.entries.len();
    let has_more = page.has_more;
    discard_oldest_history_page(state);
    state.history_pages.push(page);
    state.history_page_index = state.history_pages.len().saturating_sub(1);
    state.history_message = if count == 0 && has_more {
        "no retained source versions on this page; older pages may contain versions".to_owned()
    } else if count == 0 {
        "no retained committed versions are available".to_owned()
    } else {
        String::new()
    };
    iced::Task::none()
}

pub(super) fn history_page_is_current(
    state: &State,
    page: &mneme_desktop::notes::revisions::NoteHistoryPage,
) -> bool {
    state.controller.as_ref().is_some_and(|controller| {
        controller.state().revision == page.revision
            && controller.state().generation == page.generation
    })
}

pub(super) fn history_page_cursor_matches(state: &State, before_sequence: Option<u64>) -> bool {
    state.history_pages.last().is_some_and(|previous| {
        previous.has_more && previous.next_before_sequence == before_sequence
    })
}

pub(super) fn discard_oldest_history_page(state: &mut State) {
    if state.history_pages.len() != MAX_HISTORY_CACHED_PAGES {
        return;
    }
    let removed = state.history_pages.remove(0);
    if state.history_selected_sequence.is_some_and(|sequence| {
        removed
            .entries
            .iter()
            .any(|entry| entry.sequence == sequence)
    }) {
        state.history_selected_sequence = None;
        state.history_comparison = None;
        state.history_comparison_message.clear();
    }
}

pub(super) struct ComparisonPin {
    sequence: u64,
    edit_sequence: u64,
}

pub(super) fn apply_history_comparison(
    state: &mut State,
    outcome: Result<mneme_desktop::notes::revisions::NoteHistoryComparison, String>,
    ComparisonPin {
        sequence,
        edit_sequence,
    }: ComparisonPin,
) {
    if state.edit_sequence != edit_sequence || state.history_selected_sequence != Some(sequence) {
        state.history_comparison = None;
        state.history_comparison_message =
            "the note changed while the comparison loaded; select the version again".to_owned();
        return;
    }
    let comparison = match outcome {
        Ok(comparison) => comparison,
        Err(error) => {
            clear_history(state);
            state.history_comparison_message = error;
            return;
        }
    };
    admit_history_comparison(state, comparison, sequence);
}

pub(super) fn admit_history_comparison(
    state: &mut State,
    comparison: mneme_desktop::notes::revisions::NoteHistoryComparison,
    sequence: u64,
) {
    let is_current = state.controller.as_ref().is_some_and(|controller| {
        controller.state().revision == comparison.revision
            && controller.state().generation == comparison.generation
    });
    if !is_current || comparison.sequence != sequence {
        clear_history(state);
        state.history_message =
            "the note changed while the comparison loaded; reload history".to_owned();
        return;
    }
    state.history_comparison = Some(comparison);
    state.history_comparison_message.clear();
}

pub(super) fn apply_history_restore(
    state: &mut State,
    outcome: Result<mneme_desktop::notes::revisions::NoteHistorySource, String>,
    action: Option<HistoryAction>,
) -> iced::Task<Message> {
    let Some(HistoryAction::Restore {
        sequence,
        expected_revision,
        expected_generation,
        edit_sequence,
    }) = action
    else {
        state.history_comparison_message = "invalid history restore request".to_owned();
        return iced::Task::none();
    };
    match history_restore_check(
        state,
        sequence,
        expected_revision,
        expected_generation,
        edit_sequence,
    ) {
        HistoryRestoreCheck::Ready => {}
        HistoryRestoreCheck::Refused(message) => {
            state.history_comparison_message = message.to_owned();
            return iced::Task::none();
        }
        HistoryRestoreCheck::Stale => {
            clear_history(state);
            state.history_message =
                "history changed; reload it before restoring a version".to_owned();
            return iced::Task::none();
        }
    }
    let source = match outcome {
        Ok(source) => source,
        Err(error) => {
            clear_history(state);
            state.history_comparison_message = error;
            return iced::Task::none();
        }
    };
    if source.sequence != sequence
        || source.revision != expected_revision
        || source.generation != expected_generation
    {
        clear_history(state);
        state.history_message = "history changed; reload it before restoring a version".to_owned();
        return iced::Task::none();
    }
    begin_history_restore_save(state, &source.source)
}

pub(super) enum HistoryRestoreCheck {
    Ready,
    Refused(&'static str),
    Stale,
}

pub(super) fn history_restore_check(
    state: &State,
    sequence: u64,
    expected_revision: mneme_core::WorkspaceRevisionId,
    expected_generation: u64,
    edit_sequence: u64,
) -> HistoryRestoreCheck {
    if state.work.command.instruction.is_some() {
        return HistoryRestoreCheck::Refused(
            "wait for the current workspace command to finish before restoring a version",
        );
    }
    if state.edit_sequence != edit_sequence {
        return HistoryRestoreCheck::Refused(
            "the note changed while restore was checked; select the version again",
        );
    }
    let Some(controller) = state.controller.as_ref() else {
        return HistoryRestoreCheck::Refused("no note is open");
    };
    let current_text = state.editor.text();
    if controller.state().draft.is_some() || controller.draft_source() != current_text.as_str() {
        return HistoryRestoreCheck::Refused(
            "save or discard the unsaved note changes before restoring a version",
        );
    }
    let Some(comparison) = state.history_comparison.as_ref() else {
        return HistoryRestoreCheck::Refused("select a retained version before restoring");
    };
    if comparison.sequence != sequence
        || comparison.revision != expected_revision
        || comparison.generation != expected_generation
        || state.history_selected_sequence != Some(sequence)
        || controller.state().revision != expected_revision
        || controller.state().generation != expected_generation
    {
        return HistoryRestoreCheck::Stale;
    }
    HistoryRestoreCheck::Ready
}

pub(super) fn begin_history_restore_save(state: &mut State, source: &str) -> iced::Task<Message> {
    clear_history(state);
    let persisted = super::super::editing::replace_source(
        state,
        source,
        mneme_notes::editing::Caret { line: 0, column: 0 },
    );
    let has_draft = state
        .controller
        .as_ref()
        .is_some_and(|controller| controller.state().draft.is_some());
    if !has_draft {
        state.history_comparison_message =
            "the selected version already matches the current text; no new revision was created"
                .to_owned();
        return persisted;
    }
    state.history_comparison_message =
        "restoring the selected version as a new revision …".to_owned();
    let save = super::super::commands::begin_command(
        state,
        super::super::commands::CommandInstruction::Document(
            super::super::commands::DocumentInstruction::SaveDraft,
        ),
    );
    iced::Task::batch([persisted, save])
}

/// Begin one bounded batch load for current valid pinned image blocks.
pub(in crate::shell::desktop) fn begin_images(state: &mut State) -> iced::Task<Message> {
    if state
        .controller
        .as_ref()
        .is_none_or(|controller| controller.state().unavailable.is_some())
    {
        cancel_images(state);
        state.attachments.cache.clear();
        return iced::Task::none();
    }
    let (references, pending) = prepare_image_references(state);
    if pending.is_empty() {
        if !state.attachments.pending.is_empty() {
            cancel_images(state);
        }
        return iced::Task::none();
    }
    if state.attachments.pending == pending {
        return iced::Task::none();
    }
    let cached_bytes = state
        .attachments
        .cache
        .values()
        .fold(0usize, |total, image| match image {
            super::super::PreviewImage::Ready { rgba_bytes, .. } => {
                total.saturating_add(*rgba_bytes)
            }
            super::super::PreviewImage::Loading | super::super::PreviewImage::Unavailable => total,
        });
    let pixel_budget = super::super::MAX_PREVIEW_IMAGE_BYTES.saturating_sub(cached_bytes);
    if pixel_budget == 0 {
        mark_images_unavailable(state, &pending);
        return iced::Task::none();
    }
    let Some(vault) = state.vault.clone() else {
        mark_images_unavailable(state, &pending);
        return iced::Task::none();
    };
    let images = pending
        .iter()
        .filter_map(|target| {
            references.get(target).copied().map(|pin| ImageReference {
                target: target.clone(),
                pin,
            })
        })
        .collect();
    let generation = state.work.reads.next(ReadKind::Images);
    state.attachments.pending = pending;
    let request = ReadRequest {
        kind: ReadKind::Images,
        generation,
        vault,
        controller: state.controller.clone(),
        target: None,
        images,
        image_pixel_budget: pixel_budget,
        index: state.index.clone(),
        history_action: None,
    };
    dispatch_read(state, request)
}

/// Show every pending image as unavailable and stop reading images.
pub(super) fn mark_images_unavailable(state: &mut State, pending: &[String]) {
    for target in pending {
        state
            .attachments
            .cache
            .insert(target.clone(), super::super::PreviewImage::Unavailable);
    }
    cancel_images(state);
}

pub(super) fn dispatch_read(state: &mut State, request: ReadRequest) -> iced::Task<Message> {
    match state.work.dispatch {
        LoadDispatch::Inline => {
            let result = run_read(request);
            apply_read(state, result)
        }
        LoadDispatch::Background => {
            iced::Task::perform(async move { run_read(request) }, |result| {
                Message::ReadFinished {
                    result: Delivery::new(result),
                }
            })
        }
    }
}

pub(super) fn prepare_image_references(
    state: &mut State,
) -> (
    std::collections::BTreeMap<String, mneme_doc::SourcePin>,
    Vec<String>,
) {
    let mut references = std::collections::BTreeMap::new();
    for block in &state.preview {
        if let mneme_desktop::preview::Block::Image { pin: Some(pin), .. } = block {
            references
                .entry(mneme_doc::images::target(*pin))
                .or_insert(*pin);
        }
    }
    for shown in state.views.values().filter_map(|shown| shown.as_ref().ok()) {
        for row in &shown.rows {
            if let Some(target) = row.cover.as_deref()
                && let Ok(pin) = mneme_doc::images::parse_target(target)
                && mneme_doc::images::target(pin) == target
            {
                references.entry(target.to_owned()).or_insert(pin);
            }
        }
    }
    references = references
        .into_iter()
        .take(super::super::MAX_PREVIEW_IMAGES)
        .collect();
    state
        .attachments
        .cache
        .retain(|target, _| references.contains_key(target));
    for target in references.keys() {
        state
            .attachments
            .cache
            .entry(target.clone())
            .or_insert(super::super::PreviewImage::Loading);
    }
    let pending: Vec<String> = references
        .keys()
        .filter(|target| {
            matches!(
                state.attachments.cache.get(*target),
                Some(super::super::PreviewImage::Loading)
            )
        })
        .cloned()
        .collect();
    (references, pending)
}

/// Invalidate the newest image load; stale deliveries can no longer apply.
pub(in crate::shell::desktop) fn cancel_images(state: &mut State) {
    state.work.reads.cancel_images();
    state.attachments.pending.clear();
    for image in state.attachments.cache.values_mut() {
        if matches!(image, super::super::PreviewImage::Loading) {
            *image = super::super::PreviewImage::Unavailable;
        }
    }
}

/// Apply image pixels only to the exact current document, scope and eligibility
/// generation that authorized the read.
pub(super) fn apply_images(state: &mut State, generation: u64, outcome: ImageReadOutcome) {
    let Some(document) = state
        .controller
        .as_ref()
        .map(|controller| controller.state())
    else {
        return;
    };
    if outcome.document != Some(document.document)
        || outcome.scope.as_ref() != Some(&document.scope)
        || outcome.eligibility_generation != Some(document.generation)
        || state.work.reads.generation(ReadKind::Images) != generation
    {
        if state.work.reads.generation(ReadKind::Images) == generation {
            for image in state.attachments.cache.values_mut() {
                if matches!(image, super::super::PreviewImage::Loading) {
                    *image = super::super::PreviewImage::Unavailable;
                }
            }
            state.attachments.pending.clear();
        }
        return;
    }
    if outcome
        .observed_generation
        .is_some_and(|observed| observed != document.generation)
    {
        super::super::invalidate_content_caches(state, "image read crossed an eligibility change");
        return;
    }
    for (target, image) in outcome.images {
        let Some(status) = state.attachments.cache.get_mut(&target) else {
            continue;
        };
        if !matches!(status, super::super::PreviewImage::Loading) {
            continue;
        }
        *status = match image {
            Ok(decoded) => {
                let rgba_bytes = decoded.rgba.len();
                super::super::PreviewImage::Ready {
                    handle: iced::widget::image::Handle::from_rgba(
                        decoded.width,
                        decoded.height,
                        decoded.rgba,
                    ),
                    rgba_bytes,
                }
            }
            Err(_) => super::super::PreviewImage::Unavailable,
        };
    }
    state.attachments.pending.clear();
}

/// Install one note index: the listing, the open note's links and every
/// later search and link resolution come from it.
pub(in crate::shell::desktop) fn apply_notes(
    state: &mut State,
    outcome: Result<mneme_notes::vault::NoteIndex, NotesFailure>,
) -> iced::Task<Message> {
    let is_inbox_due = outcome.is_ok()
        && ((state.inbox.is_none() && state.inbox_message.is_empty())
            || state.navigation.is_inbox_open
            || state.navigation.is_inbox_stale);
    install_notes(state, outcome);
    let mentions = begin_mentions(state);
    navigation::refresh_link_graph(state);
    if !is_inbox_due {
        return mentions;
    }
    // A new note list reads the inbox once at startup, after a change made
    // outside this window, and on every change while the inbox is shown.
    state.navigation.is_inbox_stale = false;
    iced::Task::batch([mentions, begin_read(state, ReadKind::Inbox, None)])
}

/// Scan mentions against the installed index away from the UI thread.
pub(in crate::shell::desktop) fn begin_mentions(state: &mut State) -> iced::Task<Message> {
    let Some(document) = state
        .controller
        .as_ref()
        .map(|controller| controller.state().document)
    else {
        return iced::Task::none();
    };
    let has_current_links = state.index.as_ref().is_some_and(|index| {
        state.links.as_ref().is_some_and(|links| {
            links.metadata.revision == index.key().revision
                && links.metadata.generation == index.key().generation
                && links.metadata.scope == index.key().scope
                && links.mentions.target == document
        })
    });
    if !has_current_links {
        return iced::Task::none();
    }
    begin_read(state, ReadKind::Mentions, Some(document))
}

/// Read the open note's comments, for the Comments tab.
pub(in crate::shell::desktop) fn begin_comments(state: &mut State) -> iced::Task<Message> {
    let Some(document) = state
        .controller
        .as_ref()
        .map(|controller| controller.state().document)
    else {
        return iced::Task::none();
    };
    begin_read(state, ReadKind::Comments, Some(document))
}

/// Read the open note's media and their recognized text, for the Media tab.
pub(in crate::shell::desktop) fn begin_media(state: &mut State) -> iced::Task<Message> {
    let Some(document) = state
        .controller
        .as_ref()
        .map(|controller| controller.state().document)
    else {
        return iced::Task::none();
    };
    begin_read(state, ReadKind::Media, Some(document))
}

/// A saved embed supersedes the old review immediately, including pending
/// reads. Only the visible tab needs another query now.
pub(in crate::shell::desktop) fn refresh_changed_media(state: &mut State) -> iced::Task<Message> {
    state.media.review = None;
    if state.context_tab == ContextTab::Media && state.controller.is_some() {
        return begin_media(state);
    }
    state.work.reads.next(ReadKind::Media);
    iced::Task::none()
}

/// Install a note's comments when they belong to the note still open.
pub(super) fn apply_comments(
    state: &mut State,
    outcome: Result<mneme_desktop::model::comments::Discussion, String>,
) {
    match outcome {
        Ok(comments) => {
            let is_current_note = state
                .controller
                .as_ref()
                .is_some_and(|controller| controller.state().document == comments.document);
            if is_current_note {
                state.comments_message = if comments.threads.is_empty() {
                    "No comments on this note yet.".to_owned()
                } else {
                    String::new()
                };
                state.comments = Some(comments);
            }
        }
        Err(error) => {
            state.comments = None;
            state.comments_message = format!("comments unavailable: {error}");
        }
    }
}

/// Install a mention scan only when its note and index revision are current.
pub(super) fn apply_mentions(state: &mut State, outcome: Result<MentionRead, String>) {
    match outcome {
        Ok(result) => {
            let is_current_note = state
                .controller
                .as_ref()
                .is_some_and(|controller| controller.state().document == result.document);
            let is_current_index = state.index.as_ref().is_some_and(|index| {
                index.key().revision == result.revision && result.report.target == result.document
            });
            let is_current_links = state.links.as_ref().is_some_and(|links| {
                links.metadata.revision == result.revision
                    && links.mentions.target == result.document
            });
            if is_current_note && is_current_index && is_current_links {
                if let Some(links) = state.links.as_mut() {
                    links.mentions = result.report;
                }
                state.links_message.clear();
            }
        }
        Err(error) => state.links_message = format!("unlinked mentions unavailable: {error}"),
    }
}

/// Why a note index read failed, kept typed from the read to the screen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::shell::desktop) enum NotesFailure {
    /// The engine refuses to serve the vault's content, cannot vouch for
    /// it, or a full read refuses the committed state
    /// ([`mneme_desktop::notes::catalog::withholds_index`]): no index read before may
    /// stay installed or feed a later read.
    Withheld(String),
    /// The read failed without saying anything about what was served: the
    /// installed index still describes the last read state.
    Failed(String),
}

impl From<mneme_desktop::model::UiError> for NotesFailure {
    fn from(error: mneme_desktop::model::UiError) -> Self {
        if mneme_desktop::notes::catalog::withholds_index(&error) {
            NotesFailure::Withheld(error.to_string())
        } else {
            NotesFailure::Failed(error.to_string())
        }
    }
}

/// Install one note index result.
///
/// A withheld read removes the installed index and everything derived from
/// it: the listing, the open note's links, search results, previews and the
/// other panels that rendered its content, and every read still running that
/// was handed the old index, so no later request can clone it again.
pub(super) fn install_notes(
    state: &mut State,
    outcome: Result<mneme_notes::vault::NoteIndex, NotesFailure>,
) {
    match outcome {
        Ok(index) => {
            let listing = mneme_desktop::notes::query::NoteListing::of(&index);
            state.archived_count = listing
                .notes
                .iter()
                .filter(|note| mneme_notes::linking::is_archived_path(&note.path))
                .count();
            state.notes = listing.notes;
            state.notes_total = listing.total;
            state.notes_truncated = listing.truncated;
            state.notes_message.clear();
            state.unmerged = index.unmerged().into_iter().cloned().collect();
            state.index = Some(std::sync::Arc::new(index));
            state.navigation.listing_generation =
                state.navigation.listing_generation.wrapping_add(1);
            state.refresh_embeds();
            refresh_links(state);
            if state
                .controller
                .as_ref()
                .is_some_and(|controller| controller.state().draft.is_none())
            {
                state.sync_settings();
            }
        }
        Err(NotesFailure::Failed(error)) => state.notes_message = error,
        Err(NotesFailure::Withheld(error)) => {
            super::super::invalidate_content_caches(state, "the workspace withheld the note index");
            state.notes.clear();
            state.notes_total = 0;
            state.notes_truncated = false;
            state.archived_count = 0;
            state.navigation.listing_generation =
                state.navigation.listing_generation.wrapping_add(1);
            state.refresh_embeds();
            state.notes_message = error;
        }
    }
}

/// Apply one search over the note index.
pub(in crate::shell::desktop) fn apply_search(
    state: &mut State,
    outcome: Result<mneme_desktop::notes::query::NoteSearch, String>,
) {
    match outcome {
        Ok(search) => {
            let bounded = if search.exhaustive {
                "complete".to_owned()
            } else if search.index_truncated {
                format!(
                    "index bound reached: at most {} of {} notes were indexed",
                    mneme_notes::vault::INDEX_NOTE_LIMIT,
                    search.total
                )
            } else if !search.skipped.is_empty() {
                format!("incomplete: {} source(s) skipped", search.skipped.len())
            } else {
                "result bound reached; more matches may exist".to_owned()
            };
            state.search_message = format!(
                "{} matching notes shown · scanned {} of {} · {} skipped · {bounded}",
                search.hits.len(),
                search.scanned,
                search.total,
                search.skipped.len()
            );
            state.search = Some(search);
        }
        Err(error) => {
            state.search = None;
            state.search_message = error;
        }
    }
}

/// Apply one revision-metadata read: a changed revision refreshes in a task.
pub(super) fn apply_metadata(
    state: &mut State,
    outcome: Result<mneme_desktop::model::views::ViewMetadata, String>,
) -> iced::Task<Message> {
    let metadata = match outcome {
        Ok(metadata) => metadata,
        Err(error) => {
            state.message = error;
            return iced::Task::none();
        }
    };
    if state.work.command.instruction.is_some() {
        // The automatic poll must not report a command that is already running;
        // the command's own result refreshes the shell.
        return iced::Task::none();
    }
    // The time-travel view is checked against its own generation, with or
    // without an open note.
    views::epistemics::observe_generation(state, metadata.generation);
    views::sync::observe_generation(state, metadata.generation);
    let Some(controller) = state.controller.as_ref() else {
        return iced::Task::none();
    };
    let is_generation_changed = metadata.generation != controller.state().generation;
    let is_revision_changed = metadata.revision != controller.state().revision;
    if !is_generation_changed && !is_revision_changed {
        return iced::Task::none();
    }
    clear_history(state);
    if is_generation_changed {
        // Erasure may have happened: nothing cached from the old generation may
        // be redisplayed, whether or not the open note still loads
        // (DesktopAudit-1, SnapshotCompleteness-12).
        invalidate_content_caches(state, "erasure generation changed");
    }
    // Another actor committed: the next note list reads the inbox again.
    state.navigation.is_inbox_stale = true;
    commands::begin_command(
        state,
        commands::CommandInstruction::Document(commands::DocumentInstruction::Refresh(
            commands::RefreshCause::Changed,
        )),
    )
}

/// Apply one claim or evidence inspector read.
pub(super) fn apply_claim(
    state: &mut State,
    outcome: Result<mneme_desktop::model::views::audit::ClaimInspector, String>,
) {
    match outcome {
        Ok(inspector) => {
            state.claim_inspector = Some(inspector);
            state.claim_message.clear();
            state.proposal_message.clear();
            state.proposal_rationale.clear();
            state.focus_return = Some(FocusTarget::GraphFilter);
        }
        Err(error) => {
            state.claim_inspector = None;
            state.claim_message = error;
        }
    }
}

/// Apply one checkpoint inspector read.
pub(super) fn apply_checkpoint(
    state: &mut State,
    outcome: Result<Box<mneme_desktop::model::views::audit::CheckpointInspection>, String>,
) {
    match outcome {
        Ok(inspection) => {
            state.checkpoint = Some(*inspection);
            state.checkpoint_message.clear();
        }
        Err(error) => {
            state.checkpoint = None;
            state.checkpoint_message = error;
        }
    }
}
