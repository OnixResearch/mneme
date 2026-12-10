//! Note and panel loading, cache invalidation, and controller adoption.

use super::*;

/// Owned inputs for one note load that runs off the UI thread.
pub(super) struct NoteLoad {
    pub(super) generation: u64,
    pub(super) vault: mneme_desktop::notes::Vault,
    pub(super) document: mneme_core::RecordId,
    pub(super) panels: EnginePanels,
    pub(super) table: mneme_desktop::model::views::tables::TableQuery,
    pub(super) checkpoint: Option<mneme_core::RecordId>,
}

/// Whether a load also reads the engine panels: the table, graph and
/// checkpoints the Engine tab shows. Each is a read of the whole snapshot, so
/// they are read only while that tab is visible.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum EnginePanels {
    Read,
    Deferred,
}

/// One note and every panel the shell shows for it, owned and `Send`.
pub(super) struct LoadedNote {
    pub(super) controller: mneme_desktop::model::WorkspaceController,
    pub(super) selection: Result<mneme_desktop::model::views::entities::Selection, String>,
    pub(super) panels: PanelData,
}

/// Outcome of one note load.
pub(super) struct NoteLoadResult {
    pub(super) generation: u64,
    pub(super) note: Result<LoadedNote, String>,
}

/// Owned inputs for one panel and link reload that runs off the UI thread.
pub(super) struct PanelLoad {
    pub(super) generation: u64,
    pub(super) scope: PanelScope,
    pub(super) reader: mneme_desktop::model::views::runtime::ViewReader,
    pub(super) document: mneme_core::RecordId,
    pub(super) entity: Option<mneme_core::RecordId>,
    pub(super) table: mneme_desktop::model::views::tables::TableQuery,
    pub(super) checkpoint: Option<mneme_core::RecordId>,
}

/// One bounded panel read; `None` marks a panel this reload did not read.
///
/// Links are not a panel read: they come from the note index, which one
/// catalog read builds for every note at once.
pub(super) struct PanelData {
    pub(super) scope: PanelScope,
    pub(super) table: Option<Result<mneme_desktop::model::views::tables::TablePage, String>>,
    pub(super) graph:
        Option<Result<Option<mneme_desktop::model::views::relations::GraphPage>, String>>,
    pub(super) checkpoints: Option<CheckpointData>,
}

/// Checkpoint summaries and the re-inspection of the selected checkpoint.
pub(super) struct CheckpointData {
    pub(super) summaries:
        Result<Vec<mneme_desktop::model::views::audit::CheckpointSummary>, String>,
    pub(super) selected:
        Option<Result<mneme_desktop::model::views::audit::CheckpointInspection, String>>,
}

/// Outcome of one panel reload.
pub(super) struct PanelLoadResult {
    pub(super) generation: u64,
    pub(super) document: mneme_core::RecordId,
    pub(super) panels: PanelData,
}

/// Text a completed note load reports, chosen by the initiating handler.
#[derive(Clone, Debug)]
pub(super) struct NoteAnnouncement {
    /// Header message; a title announcement is used when this is `None`.
    pub(super) message: Option<String>,
    /// Note-settings message; the settings area is cleared when this is `None`.
    pub(super) settings: Option<String>,
    /// Clause appended to the header message, such as the recovery report.
    pub(super) suffix: Option<String>,
    /// Whether the initiating handler moves focus to the source editor.
    ///
    /// Only an action the user took focuses the editor: the startup load and a
    /// draft reconciliation leave the focus status alone.
    pub(super) is_focus_requested: bool,
}

/// The announcement a note the user opened reports: title, no settings, focus.
pub(super) fn open_announcement() -> NoteAnnouncement {
    NoteAnnouncement {
        message: None,
        settings: None,
        suffix: None,
        is_focus_requested: true,
    }
}

/// A one-shot cell that lets a `Clone` message deliver an owned result once.
///
/// iced requires every message to be `Clone`, but a completed storage read is
/// owned data that must reach the shell exactly once: a clone shares the cell,
/// so whichever copy is processed first takes the value and every later copy
/// takes `None` and does nothing (DesktopAudit-10).
pub(super) struct Delivery<T>(pub(super) std::sync::Arc<std::sync::Mutex<Option<T>>>);

impl<T> Delivery<T> {
    pub(super) fn new(value: T) -> Self {
        Delivery(std::sync::Arc::new(std::sync::Mutex::new(Some(value))))
    }

    /// Take the delivered value, if no clone of this message took it already.
    ///
    /// A poisoned lock means another clone panicked while holding it; the value
    /// is then unavailable rather than replayed.
    pub(super) fn take(&self) -> Option<T> {
        let Ok(mut slot) = self.0.lock() else {
            return None;
        };
        slot.take()
    }
}

impl<T> Clone for Delivery<T> {
    fn clone(&self) -> Self {
        Delivery(self.0.clone())
    }
}

impl<T> std::fmt::Debug for Delivery<T> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let Ok(slot) = self.0.lock() else {
            return formatter.write_str("Delivery { poisoned }");
        };
        formatter
            .debug_struct("Delivery")
            .field("is_pending", &slot.is_some())
            .finish()
    }
}

/// Read one note, its links and every panel. This runs off the UI thread.
pub(super) fn load_note(input: NoteLoad) -> NoteLoadResult {
    let controller = match input.vault.open_note(input.document) {
        Ok(controller) => controller,
        Err(error) => {
            return NoteLoadResult {
                generation: input.generation,
                note: Err(error.to_string()),
            };
        }
    };
    let selection = capture_selection_from(&controller);
    let panels = match input.panels {
        EnginePanels::Read => read_panels(&PanelLoad {
            generation: input.generation,
            scope: PanelScope::All,
            reader: controller.reader(),
            document: input.document,
            entity: controller.state().entity,
            table: input.table,
            checkpoint: input.checkpoint,
        }),
        EnginePanels::Deferred => PanelData {
            scope: PanelScope::All,
            table: None,
            graph: None,
            checkpoints: None,
        },
    };
    NoteLoadResult {
        generation: input.generation,
        note: Ok(LoadedNote {
            controller,
            selection,
            panels,
        }),
    }
}

/// Read the panels one table, graph or commit change invalidated.
pub(super) fn load_panels(input: PanelLoad) -> PanelLoadResult {
    PanelLoadResult {
        generation: input.generation,
        document: input.document,
        panels: read_panels(&input),
    }
}

/// Read the panels `input` names, keeping the reads the shell renders.
pub(super) fn read_panels(input: &PanelLoad) -> PanelData {
    let table = input
        .reader
        .table(&input.table)
        .map_err(|error| error.to_string());
    match input.scope {
        PanelScope::Table => PanelData {
            scope: input.scope,
            table: Some(table),
            graph: None,
            checkpoints: None,
        },
        PanelScope::All => read_all_panels(input, table),
    }
}

pub(super) fn read_all_panels(
    input: &PanelLoad,
    table: Result<mneme_desktop::model::views::tables::TablePage, String>,
) -> PanelData {
    PanelData {
        scope: input.scope,
        table: Some(table),
        graph: Some(match input.entity {
            Some(root) => input
                .reader
                .graph(&views::engine::graph_query(root))
                .map(Some)
                .map_err(|error| error.to_string()),
            None => Ok(None),
        }),
        checkpoints: Some(CheckpointData {
            summaries: input
                .reader
                .checkpoints()
                .map_err(|error| error.to_string()),
            selected: input.checkpoint.map(|checkpoint| {
                input
                    .reader
                    .checkpoint_inspector(checkpoint)
                    .map_err(|error| error.to_string())
            }),
        }),
    }
}

/// Replace the editor buffer only when its text actually changes.
///
/// Rebuilding the `Content` moves the cursor to the start of the document, so
/// a background refresh that finds the same text must leave the buffer alone
/// (DesktopAudit-11).
pub(super) fn replace_editor_text(editor: &mut editing::EditorText, text: &str) {
    if editor.text() != text {
        *editor = editing::EditorText::with_text(text);
    }
}

/// Reload the listing, the preview and every panel after a commit.
///
/// The listing and the preview are read in the handler; the links and the
/// table, graph and checkpoint pages are read by the dispatched load.
pub(super) fn refresh_after_mutation(state: &mut State) -> iced::Task<Message> {
    reads::clear_history(state);
    state.refresh_preview();
    let notes = reads::begin_read(state, reads::ReadKind::Notes, None);
    if matches!(state.work.load_wait, LoadWait::Note(_)) {
        // A note load in flight already carries the panels of the note it will
        // show; dispatching a second read for the outgoing note would supersede
        // it and leave the old note on screen.
        return notes;
    }
    let images = reads::begin_images(state);
    if engine_panels(state) == EnginePanels::Deferred {
        // The engine panels describe an older revision now; the Engine tab
        // reloads them when it is shown. Links follow the index read above.
        state.panels_loaded = false;
        reads::refresh_links(state);
        let history = reload_visible_history(state);
        return iced::Task::batch([notes, images, history]);
    }
    let panels = begin_panel_load(state, PanelScope::All);
    let history = reload_visible_history(state);
    iced::Task::batch([notes, panels, images, history])
}

/// Reread the History or Comments tab, whichever is shown, after a change.
pub(super) fn reload_visible_history(state: &mut State) -> iced::Task<Message> {
    if state.context_tab == ContextTab::History && state.controller.is_some() {
        reads::begin_history_page(state, None, true)
    } else if state.context_tab == ContextTab::Comments && state.controller.is_some() {
        reads::begin_comments(state)
    } else if state.context_tab == ContextTab::Media && state.controller.is_some() {
        reads::begin_media(state)
    } else {
        iced::Task::none()
    }
}

/// Dispatch one note load, in the background or inline.
pub(super) fn begin_note_load(
    state: &mut State,
    document: mneme_core::RecordId,
    announcement: NoteAnnouncement,
) -> iced::Task<Message> {
    if state.vault.is_none() {
        state.message = "no workspace is open".to_owned();
        return iced::Task::none();
    }
    prepare_note_load(state, document);
    let generation = state.begin_load(LoadWait::Note(document), LOAD_STATUS_NOTE);
    let Some(input) = note_load_input(state, document, generation) else {
        return iced::Task::none();
    };
    dispatch_note_load(state, input, announcement)
}

/// Drop the outgoing note's panes before its replacement loads.
pub(super) fn prepare_note_load(state: &mut State, document: mneme_core::RecordId) {
    if state
        .controller
        .as_ref()
        .is_none_or(|controller| controller.state().document != document)
    {
        state.draft_inventory = None;
        state.draft_inventory_message.clear();
    }
    // Reads for the outgoing note must not repopulate a pane afterwards.
    reads::cancel_all(state);
    editing::pages::preview::invalidate(state);
    state.attachments.cache.clear();
    state.attachments.pending.clear();
    state.attachments.message.clear();
}

/// Dispatch one note load, in the background or inline.
pub(super) fn dispatch_note_load(
    state: &mut State,
    input: NoteLoad,
    announcement: NoteAnnouncement,
) -> iced::Task<Message> {
    let dispatch = state.work.dispatch;
    dispatch.dispatch_with(
        state,
        (input, announcement),
        |state, (input, announcement)| {
            let result = load_note(input);
            apply_note_load(state, result, &announcement)
        },
        |_state, (input, announcement)| {
            iced::Task::perform(async move { load_note(input) }, move |result| {
                Message::NoteLoaded {
                    result: Delivery::new(result),
                    announcement,
                }
            })
        },
    )
}

/// The note read the shell would dispatch for its current state.
pub(super) fn note_load_input(
    state: &State,
    document: mneme_core::RecordId,
    generation: u64,
) -> Option<NoteLoad> {
    Some(NoteLoad {
        generation,
        vault: state.vault.clone()?,
        document,
        panels: engine_panels(state),
        table: views::engine::table_query(
            &state.table_filter,
            state.table_sort.clone(),
            views::engine::table_page(state),
        ),
        checkpoint: state
            .checkpoint
            .as_ref()
            .map(|inspection| inspection.checkpoint),
    })
}

/// Whether loads read the engine panels for the current context tab.
pub(super) fn engine_panels(state: &State) -> EnginePanels {
    if state.context_tab == ContextTab::Engine {
        EnginePanels::Read
    } else {
        EnginePanels::Deferred
    }
}

/// Prepare one panel reload and dispatch it.
pub(super) fn begin_panel_load(state: &mut State, scope: PanelScope) -> iced::Task<Message> {
    if state.controller.is_none() {
        clear_panels_without_controller(state, scope);
        return iced::Task::none();
    }
    let generation = state.begin_load(LoadWait::Panels, LOAD_STATUS_PANELS);
    let Some(input) = panel_load_input(state, scope, generation) else {
        return iced::Task::none();
    };
    dispatch_panel_load(state, input)
}

/// Drop the panels no controller can replace.
pub(super) fn clear_panels_without_controller(state: &mut State, scope: PanelScope) {
    match scope {
        PanelScope::Table => state.table = None,
        PanelScope::All => {
            state.table = None;
            state.graph = None;
            state.checkpoints.clear();
            state.checkpoint = None;
            state.claim_inspector = None;
            state.claim_message.clear();
        }
    }
}

/// Dispatch one panel reload, in the background or inline.
pub(super) fn dispatch_panel_load(state: &mut State, input: PanelLoad) -> iced::Task<Message> {
    let dispatch = state.work.dispatch;
    dispatch.dispatch_with(
        state,
        input,
        |state, input| {
            let result = load_panels(input);
            apply_panel_load(state, result);
            iced::Task::none()
        },
        |_state, input| {
            iced::Task::perform(async move { load_panels(input) }, |result| {
                Message::PanelsLoaded {
                    result: Delivery::new(result),
                }
            })
        },
    )
}

/// The panel read the shell would dispatch for its current state.
pub(super) fn panel_load_input(
    state: &State,
    scope: PanelScope,
    generation: u64,
) -> Option<PanelLoad> {
    let controller = state.controller.as_ref()?;
    Some(PanelLoad {
        generation,
        scope,
        reader: controller.reader(),
        document: controller.state().document,
        entity: controller.state().entity,
        table: views::engine::table_query(
            &state.table_filter,
            state.table_sort.clone(),
            views::engine::table_page(state),
        ),
        checkpoint: state
            .checkpoint
            .as_ref()
            .map(|inspection| inspection.checkpoint),
    })
}

/// Read and apply one table page without dispatching it.
///
/// This is the inline table path the shell tests exercise; the running shell
/// dispatches the same read through [`begin_panel_load`] so it stays off the UI
/// thread.
#[cfg(test)]
pub(super) fn reload_table(state: &mut State) {
    if state.controller.is_none() {
        state.table = None;
        return;
    }
    let generation = state.work.load_generation;
    let Some(input) = panel_load_input(state, PanelScope::Table, generation) else {
        return;
    };
    let result = load_panels(input);
    apply_panel_load(state, result);
}

/// Cancel the newest dispatched read; its result will be dropped.
pub(super) fn cancel_load(state: &mut State) -> bool {
    if state.work.load_wait == LoadWait::Idle {
        return false;
    }
    state.work.load_generation = state.work.load_generation.saturating_add(1);
    state.work.load_wait = LoadWait::Idle;
    state.work.load_status = "cancelled the running load; its result will be discarded".to_owned();
    true
}

/// Cancel an in-flight panel read, so a newer filter cannot be overwritten.
pub(super) fn cancel_pending_panels(state: &mut State) -> bool {
    if state.work.load_wait != LoadWait::Panels {
        return false;
    }
    state.work.load_generation = state.work.load_generation.saturating_add(1);
    state.work.load_wait = LoadWait::Idle;
    state.work.load_status.clear();
    true
}

/// Apply one completed note load, unless a newer load superseded it.
pub(super) fn apply_note_load(
    state: &mut State,
    result: NoteLoadResult,
    announcement: &NoteAnnouncement,
) -> iced::Task<Message> {
    if result.generation != state.work.load_generation {
        // The result is dropped. When a newer load is still running its own
        // status stays on screen; otherwise the drop is reported.
        if state.work.load_wait == LoadWait::Idle {
            state.work.load_status = format!(
                "load {} was superseded and did not change the view",
                result.generation
            );
        }
        return iced::Task::none();
    }
    state.work.load_wait = LoadWait::Idle;
    state.work.load_status.clear();
    let loaded = match result.note {
        Ok(loaded) => loaded,
        Err(error) => {
            // A failed load never clears the note on screen or its draft.
            state.pending_search_line = None;
            state.message = error;
            append_announcement_suffix(state, announcement);
            return reads::begin_images(state);
        }
    };
    apply_loaded_note(state, loaded, announcement)
}

pub(super) fn apply_loaded_note(
    state: &mut State,
    loaded: LoadedNote,
    announcement: &NoteAnnouncement,
) -> iced::Task<Message> {
    let title = loaded.controller.state().title.clone();
    let opened = loaded.controller.state().document;
    let generation = loaded.controller.state().generation;
    reads::clear_history(state);
    clear_erased_caches(state, generation);
    let panels = install_loaded_note(state, loaded);
    let pending_line = pending_search_line(state, opened);
    if let Some(line) = pending_line {
        move_to_pending_line(state, line);
    }
    apply_panels(state, panels);
    let scan_dictation = editing::dictating::opened(state);
    iced::Task::batch([
        scan_dictation,
        finish_note_load(state, announcement, title, opened, pending_line.is_some()),
    ])
}

/// Drop caches that were read before the erasure generation changed.
pub(super) fn clear_erased_caches(state: &mut State, generation: u64) {
    // The time-travel view is compared with its own generation: it may have
    // been read while no note was open, so no controller vouches for it.
    views::epistemics::observe_generation(state, generation);
    let is_generation_changed = state
        .controller
        .as_ref()
        .is_some_and(|previous| previous.state().generation != generation);
    if is_generation_changed {
        // Every other pane is replaced below. Recall responses are the one
        // cache a note load keeps, and these were read before the erasure
        // generation changed (DesktopAudit-1).
        state.recall = mneme_desktop::model::views::search::RecallSession::new();
        state.recall_message = "recall responses cleared: erasure generation changed".to_owned();
    }
    // Search results are the vault's, kept while their notes are opened, but
    // not past an erasure: they are compared with their own generation, since
    // no note may have been open when the generation moved on.
    let is_search_erased = state
        .search
        .as_ref()
        .is_some_and(|search| search.metadata.generation != generation);
    if is_search_erased {
        state.search = None;
        state.search_message = "search results cleared: erasure generation changed".to_owned();
    }
}

/// Install the loaded controller and return its panels for the caller to apply.
pub(super) fn install_loaded_note(state: &mut State, loaded: LoadedNote) -> PanelData {
    editing::load_source(state, loaded.controller.draft_source());
    clear_attachment_preview(state);
    state.preview_source.clear();
    state.recovery = loaded.controller.state().recovery.clone();
    state.recall_runner = Some(loaded.controller.recall_runner());
    state.controller = Some(loaded.controller);
    reset_note_panels(state);
    state.sync_settings();
    state.load_property_form_from(loaded.selection);
    state.settings_message.clear();
    state.refresh_preview();
    loaded.panels
}

/// Take the pending search line for this document from the load request.
pub(super) fn pending_search_line(
    state: &mut State,
    opened: mneme_core::RecordId,
) -> Option<usize> {
    state
        .pending_search_line
        .take()
        .filter(|(document, _)| *document == opened)
        .map(|(_, line)| line)
}

/// Move the caret to the pending search line and reveal its rendered part.
pub(super) fn move_to_pending_line(state: &mut State, line: usize) {
    let line = line
        .saturating_sub(1)
        .min(state.editor.line_count().saturating_sub(1));
    state.editor.move_to(iced::widget::text_editor::Cursor {
        position: iced::widget::text_editor::Position { line, column: 0 },
        selection: None,
    });
    open_rendered_part(state);
}

pub(super) fn finish_note_load(
    state: &mut State,
    announcement: &NoteAnnouncement,
    title: String,
    opened: mneme_core::RecordId,
    is_line_pending: bool,
) -> iced::Task<Message> {
    state.message = announcement
        .message
        .clone()
        .unwrap_or_else(|| format!("opened \"{title}\""));
    append_announcement_suffix(state, announcement);
    navigation::after_note_opened(state, opened);
    if let Some(settings) = announcement.settings.as_deref() {
        state.settings_message = settings.to_owned();
    }
    let mentions = reads::begin_mentions(state);
    if (announcement.is_focus_requested || is_line_pending)
        && state.editing.writing == editing::Writing::Source
    {
        let images = reads::begin_images(state);
        let history = begin_history_if_shown(state);
        return iced::Task::batch([focus_source_editor(state), images, mentions, history]);
    }
    if announcement.is_focus_requested && !is_line_pending {
        // The rendered view opens with every part rendered: nothing has focus.
        state.focus_target = None;
        state.focus_status.clear();
    }
    let images = reads::begin_images(state);
    let history = begin_history_if_shown(state);
    if is_line_pending {
        iced::Task::batch([focus_source_editor(state), images, mentions, history])
    } else {
        iced::Task::batch([images, mentions, history])
    }
}

/// Read the open note's first history page, or its comments, when the History
/// or Comments tab is shown.
pub(super) fn begin_history_if_shown(state: &mut State) -> iced::Task<Message> {
    if state.context_tab == ContextTab::History {
        reads::begin_history_page(state, None, true)
    } else if state.context_tab == ContextTab::Comments {
        reads::begin_comments(state)
    } else if state.context_tab == ContextTab::Media {
        reads::begin_media(state)
    } else {
        iced::Task::none()
    }
}

/// Clear the panels that belong to the previously open note.
pub(super) fn reset_note_panels(state: &mut State) {
    editing::media::reset(state);
    editing::dictating::reset_review(state);
    editing::pages::preview::invalidate(state);
    editing::ink::reset(state);
    state.comments = None;
    state.comment_reply = None;
    state.table = None;
    state.table_selection = None;
    state.table_message.clear();
    state.graph = None;
    state.graph_selection = None;
    state.graph_message.clear();
    state.graph_detail_limit = GRAPH_DETAIL_PAGE;
    state.claim_inspector = None;
    state.claim_message.clear();
    state.proposal_message.clear();
    state.proposal_rationale.clear();
    state.checkpoint = None;
    state.checkpoint_limit = CHECKPOINT_PAGE;
    state.backlink_limit = BACKLINK_PAGE;
    state.rename_dirty = false;
}

pub(super) fn clear_attachment_preview(state: &mut State) {
    editing::pages::preview::invalidate(state);
    state.attachments.cache.clear();
    state.attachments.pending.clear();
    state.attachments.message.clear();
}

/// Apply one completed panel reload, unless a newer load superseded it.
pub(super) fn apply_panel_load(state: &mut State, result: PanelLoadResult) {
    let is_same_document = state
        .controller
        .as_ref()
        .is_some_and(|controller| controller.state().document == result.document);
    if result.generation != state.work.load_generation || !is_same_document {
        if state.work.load_wait == LoadWait::Idle {
            state.work.load_status = format!(
                "panel reload {} was superseded and did not change the view",
                result.generation
            );
        }
        return;
    }
    state.work.load_wait = LoadWait::Idle;
    state.work.load_status.clear();
    apply_panels(state, result.panels);
}

/// Append the announcement's trailer clause to the header message.
pub(super) fn append_announcement_suffix(state: &mut State, announcement: &NoteAnnouncement) {
    if let Some(suffix) = announcement.suffix.as_deref() {
        state.append_message(suffix);
    }
}

/// Explain a failed save, naming the reconciliation controls when the draft is
/// behind the committed revision (DesktopAudit-5).
pub(super) fn save_failure_message(
    document: &mneme_desktop::model::views::runtime::DocumentState,
    error: &mneme_desktop::model::UiError,
) -> String {
    if document.draft.is_some() && document.draft_base_is_behind() {
        format!(
            "{error} · the draft is behind revision {}: rebase it, save it as a copy, or discard it",
            document.revision
        )
    } else {
        error.to_string()
    }
}

/// Drop every cached panel that rendered content from an older view.
///
/// Erased content must leave the screen even when the open note still loads:
/// search snippets, recall candidates, link targets, evidence excerpts, the
/// table and the graph all came from the previous generation
/// (DesktopAudit-1, DesktopAudit-15, SnapshotCompleteness-12).
pub(super) fn invalidate_content_caches(state: &mut State, reason: &str) {
    research::invalidate(state, reason);
    direction::invalidate(state, reason);
    views::epistemics::invalidate(state, reason);
    // A read that started before the invalidation must not repopulate a pane
    // with content from the superseded generation: this covers the note and
    // panel load and every background read.
    cancel_load(state);
    reads::supersede_all(state);
    invalidate_index_caches(state, reason);
    invalidate_read_panels(state, reason);
    invalidate_graph_panels(state, reason);
    invalidate_note_surfaces(state, reason);
}

/// Drop the index-derived caches of the superseded view.
pub(super) fn invalidate_index_caches(state: &mut State, reason: &str) {
    // The index holds committed source text of the superseded view, as do
    // the conflict comparisons, and the inbox holds its claims.
    state.index = None;
    // Plugin calls were handed the index too; their answers are revoked.
    plugins::withhold(state);
    state.clear_datalog_queries();
    state.datalog_query_cache = mneme_store::SharedRecordCache::new();
    state.unmerged.clear();
    state.conflicts.clear();
    state.missing_files.clear();
    state.missing_confirmation = None;
    state.compared_copy = None;
    reads::supersede_inbox(state, reason);
    state.navigation.is_inbox_stale = true;
}

/// Drop the read, search and table panes that showed the superseded view.
pub(super) fn invalidate_read_panels(state: &mut State, reason: &str) {
    state.search = None;
    state.search_message = format!("search results cleared: {reason}");
    state.links = None;
    state.links_message = format!("links cleared: {reason}");
    state.claim_inspector = None;
    state.claim_message = format!("inspector cleared: {reason}");
    state.proposal_message.clear();
    state.panels_loaded = false;
    state.table = None;
    state.table_selection = None;
    state.table_message = format!("table page cleared: {reason}");
}

/// Drop the graph and checkpoint panes that showed the superseded view.
pub(super) fn invalidate_graph_panels(state: &mut State, reason: &str) {
    state.graph = None;
    state.graph_selection = None;
    state.graph_message = format!("graph page cleared: {reason}");
    state.checkpoints.clear();
    state.checkpoint = None;
    state.checkpoint_message = format!("checkpoints cleared: {reason}");
}

/// Drop the previews, playback and recall responses of the superseded view.
pub(super) fn invalidate_note_surfaces(state: &mut State, reason: &str) {
    state.preview.clear();
    state.preview_parts.clear();
    state.preview_source.clear();
    state.editing.active_part = None;
    editing::pages::preview::invalidate(state);
    editing::media::stop(state);
    editing::dictating::reset_review(state);
    state.attachments.cache.clear();
    state.attachments.pending.clear();
    state.recall = mneme_desktop::model::views::search::RecallSession::new();
    state.recall_message = format!("recall responses cleared: {reason}");
}

/// Adopt a controller as the open note's state and say whether it comes from
/// another erasure generation.
///
/// A controller at another generation than the previous one means the cached
/// panes were read before an erasure or authorization change. Whichever path
/// notices first clears them: a command can observe the new generation before
/// the periodic poll does, and the poll then sees no difference
/// (DesktopAudit-1).
pub(super) fn adopt_controller(
    state: &mut State,
    controller: mneme_desktop::model::WorkspaceController,
) -> bool {
    let generation = controller.state().generation;
    let is_generation_changed = state
        .controller
        .as_ref()
        .is_some_and(|previous| previous.state().generation != generation);
    let is_document_or_scope_changed = state.controller.as_ref().is_some_and(|previous| {
        previous.state().document != controller.state().document
            || previous.state().scope != controller.state().scope
    });
    state.controller = Some(controller);
    if is_generation_changed || is_document_or_scope_changed {
        invalidate_content_caches(state, "document, scope or erasure generation changed");
    }
    is_generation_changed
}

/// Apply one bounded panel read.
pub(super) fn apply_panels(state: &mut State, panels: PanelData) {
    let is_full_read = panels.scope == PanelScope::All && panels.table.is_some();
    if let Some(table) = panels.table {
        apply_table(state, table);
    }
    if let Some(graph) = panels.graph {
        apply_graph(state, graph);
    }
    if let Some(checkpoints) = panels.checkpoints {
        apply_checkpoints(state, checkpoints);
    }
    if panels.scope == PanelScope::All {
        state.panels_loaded = is_full_read;
        reads::refresh_links(state);
        state.claim_inspector = None;
        state.claim_message.clear();
    }
}

/// Apply one table page, keeping a selection that survives on the new page.
pub(super) fn apply_table(
    state: &mut State,
    page: Result<mneme_desktop::model::views::tables::TablePage, String>,
) {
    match page {
        Ok(page) => {
            state.table_offset = page.offset;
            state.table_limit = page.limit;
            if let Some((row, column)) = &state.table_selection
                && page.cell(*row, column).is_none()
            {
                state.table_selection = None;
            }
            state.table = Some(page);
        }
        Err(error) => {
            state.table = None;
            state.table_message = error;
        }
    }
}

/// Apply one graph page, keeping a selection that survives on the new page.
pub(super) fn apply_graph(
    state: &mut State,
    page: Result<Option<mneme_desktop::model::views::relations::GraphPage>, String>,
) {
    match page {
        Ok(Some(graph)) => {
            let is_selection_present = match &state.graph_selection {
                Some(GraphSelection::Node(node)) => graph
                    .nodes
                    .iter()
                    .any(|candidate| candidate.canonical == *node),
                Some(GraphSelection::Edge(edge)) => graph
                    .edges
                    .iter()
                    .any(|candidate| candidate.canonical == *edge),
                None => true,
            };
            if !is_selection_present {
                state.graph_selection = None;
            }
            state.graph = Some(graph);
            state.graph_message.clear();
        }
        Ok(None) => {
            state.graph = None;
            state.graph_message = "Bind a document entity to open its bounded graph.".to_owned();
        }
        Err(error) => {
            state.graph = None;
            state.graph_message = error;
        }
    }
}

/// Apply checkpoint summaries and the re-inspection of the selected checkpoint.
pub(super) fn apply_checkpoints(state: &mut State, data: CheckpointData) {
    let summaries = match data.summaries {
        Ok(summaries) => summaries,
        Err(error) => {
            state.checkpoints.clear();
            state.checkpoint = None;
            state.checkpoint_message = error;
            return;
        }
    };
    state.checkpoints = summaries;
    let selected = state
        .checkpoint
        .as_ref()
        .map(|inspection| inspection.checkpoint);
    let Some(selected) = selected else {
        return;
    };
    if !state
        .checkpoints
        .iter()
        .any(|summary| summary.checkpoint == selected)
    {
        state.checkpoint = None;
        state.checkpoint_message = "checkpoint is no longer available".to_owned();
        return;
    }
    match data.selected {
        Some(Ok(inspection)) => {
            state.checkpoint = Some(inspection);
            state.checkpoint_message.clear();
        }
        Some(Err(error)) => {
            state.checkpoint = None;
            state.checkpoint_message = error;
        }
        None => {}
    }
}

pub(super) fn select_graph_node(state: &mut State, forward: bool) {
    let Some(graph) = state.graph.as_ref() else {
        state.graph_message = "no graph page is loaded".to_owned();
        return;
    };
    if graph.nodes.is_empty() {
        state.graph_message = "graph has no nodes".to_owned();
        return;
    }
    let current = match &state.graph_selection {
        Some(GraphSelection::Node(node)) => graph
            .nodes
            .iter()
            .position(|candidate| candidate.canonical == *node),
        _ => None,
    };
    let index = match (current, forward) {
        (Some(index), true) => (index + 1).checked_rem(graph.nodes.len()).unwrap_or(0),
        (Some(index), false) => (index + graph.nodes.len() - 1)
            .checked_rem(graph.nodes.len())
            .unwrap_or(0),
        (None, _) => 0,
    };
    let node = graph.nodes[index].canonical;
    state.graph_selection = Some(GraphSelection::Node(node));
    state.graph_message = format!("keyboard-selected graph node {node}");
    state.focus_status = "focus: graph node selection".to_owned();
}

pub(super) fn move_table_cell(state: &mut State, forward: bool) {
    let Some(page) = state.table.as_ref() else {
        state.table_message = "no table page is loaded".to_owned();
        return;
    };
    let cells = page
        .rows
        .iter()
        .flat_map(|row| {
            row.cells.iter().map(move |cell| {
                (
                    row.canonical,
                    cell.column.clone(),
                    cell.display.clone(),
                    cell.mapping.is_some(),
                )
            })
        })
        .collect::<Vec<_>>();
    if cells.is_empty() {
        state.table_message = "table page has no cells".to_owned();
        return;
    }
    let current = state.table_selection.as_ref().and_then(|(row, column)| {
        cells
            .iter()
            .position(|(candidate, key, _, _)| candidate == row && key == column)
    });
    let index = match (current, forward) {
        (Some(index), true) => (index + 1).checked_rem(cells.len()).unwrap_or(0),
        (Some(index), false) => (index + cells.len() - 1)
            .checked_rem(cells.len())
            .unwrap_or(0),
        (None, _) => 0,
    };
    let (row, column, display, editable) = &cells[index];
    state.table_selection = Some((*row, column.clone()));
    state.table_value = if *editable {
        display.clone()
    } else {
        String::new()
    };
    state.table_message = if *editable {
        format!("keyboard-selected authored cell {column}")
    } else {
        format!("keyboard-selected read-only cell {column}")
    };
    state.focus_status = "focus: table cell selection".to_owned();
}

pub(super) fn decide_proposal(state: &mut State, accept: bool) -> iced::Task<Message> {
    let Some(inspector) = state.claim_inspector.clone() else {
        state.proposal_message = "open a proposal before deciding".to_owned();
        return iced::Task::none();
    };
    if state.controller.is_none() {
        state.proposal_message = "no workspace is open".to_owned();
        return iced::Task::none();
    }
    navigation::before_decision(state, accept);
    commands::begin_command(
        state,
        commands::CommandInstruction::Document(commands::DocumentInstruction::DecideProposal {
            inspector: Box::new(inspector),
            rationale: state.proposal_rationale.clone(),
            decision: if accept {
                commands::ProposalDecision::Accept
            } else {
                commands::ProposalDecision::Reject
            },
        }),
    )
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum NoteSettingsAction {
    Rename,
    Archive,
    Restore,
}

pub(super) fn apply_note_settings(
    state: &mut State,
    action: NoteSettingsAction,
) -> iced::Task<Message> {
    let Some(controller) = state.controller.as_ref() else {
        state.settings_message = "no note is open".to_owned();
        return iced::Task::none();
    };
    if controller.state().draft.is_some() {
        state.settings_message =
            "Save or discard the draft before renaming, archiving, or restoring.".to_owned();
        return iced::Task::none();
    }
    let instruction = match action {
        NoteSettingsAction::Rename => {
            commands::CommandInstruction::Note(commands::NoteInstruction::Rename {
                title: state.rename_title.clone(),
                path: state.rename_path.clone(),
            })
        }
        NoteSettingsAction::Archive => {
            commands::CommandInstruction::Note(commands::NoteInstruction::Archive)
        }
        NoteSettingsAction::Restore => {
            commands::CommandInstruction::Note(commands::NoteInstruction::Restore)
        }
    };
    commands::begin_command(state, instruction)
}
