//! Iced subscriptions and top-level message dispatch loop.

use super::*;

/// The periodic revalidation poll, the window's size and dropped files.
///
/// Key chords do not come through a subscription: a keyboard subscription only
/// sees presses no widget captured, and the text widgets capture every press
/// that carries text. The shell's key layer claims them instead (see [`view`]).
/// How often a resting pointer's hover card checks its delay.
pub(super) const GLANCE_TICK: std::time::Duration = std::time::Duration::from_millis(100);
/// Debounce delay before inline `[mneme-query]` preview blocks run off the UI thread.
pub(super) const DATALOG_QUERY_DEBOUNCE: std::time::Duration =
    std::time::Duration::from_millis(200);
/// Timer cadence while a debounced inline `[mneme-query]` preview evaluation is waiting.
pub(super) const DATALOG_QUERY_TICK: std::time::Duration = std::time::Duration::from_millis(50);
/// Search results are shown in small pages even when the vault index is large.
pub(super) const SEARCH_NOTE_PAGE_SIZE: usize = 20;
/// The reviewed changes are paged so the UI stays responsive for large reviews.
pub(super) const REPLACEMENT_REVIEW_PAGE_SIZE: usize = 20;

/// How often playback reports its position.
pub(super) const PLAYBACK_TICK: std::time::Duration = std::time::Duration::from_millis(200);

/// A paste key press (Ctrl+V, Cmd+V on macOS) that no widget captured, so a
/// focused text field keeps its own paste. Auto-repeat takes nothing in.
pub(super) fn uncaptured_paste(
    event: iced::Event,
    status: iced::event::Status,
    _window: iced::window::Id,
) -> Option<Message> {
    let iced::Event::Keyboard(iced::keyboard::Event::KeyPressed {
        key,
        physical_key,
        modifiers,
        repeat: is_repeat,
        ..
    }) = event
    else {
        return None;
    };
    let is_paste = status == iced::event::Status::Ignored
        && !is_repeat
        && modifiers.command()
        && !modifiers.alt()
        && key.to_latin(physical_key) == Some('v');
    is_paste.then_some(Message::Editor(editing::EditorMessage::Paste))
}

pub(super) fn subscription(state: &State) -> iced::Subscription<Message> {
    let mut subscriptions = vec![
        iced::time::every(std::time::Duration::from_secs(2)).map(|_| Message::Revalidate),
        iced::window::resize_events().map(|(_, size)| Message::WindowResized(size)),
    ];
    subscriptions.extend(file_event_subscriptions(state));
    subscriptions.extend(focus_pointer_subscription(state));
    subscriptions.extend(editor_timer_subscriptions(state));
    subscriptions.extend(preview_timer_subscriptions(state));
    subscriptions.extend(media_timer_subscriptions(state));
    iced::Subscription::batch(subscriptions)
}

/// File drops and an uncaptured paste, only while no dialog owns the window.
pub(super) fn file_event_subscriptions(
    state: &State,
) -> impl Iterator<Item = iced::Subscription<Message>> {
    let has_dialog = state.folder_open.has_dialog();
    let dropped = (!has_dialog).then(|| {
        iced::event::listen_with(|event, _status, _window| {
            if let iced::Event::Window(iced::window::Event::FileDropped(path)) = event {
                Some(Message::FileDropped(path))
            } else {
                None
            }
        })
    });
    // With no note open no editor takes Ctrl+V, so a paste no field captured
    // takes in a clipboard image or copied files as a new note.
    let paste = (state.controller.is_none() && !has_dialog)
        .then(|| iced::event::listen_with(uncaptured_paste));
    dropped.into_iter().chain(paste)
}

/// Clear stale non-text keyboard focus when a pointer click focuses another widget.
pub(super) fn focus_pointer_subscription(state: &State) -> Option<iced::Subscription<Message>> {
    let has_non_text_focus = state
        .accessibility
        .focused_control
        .as_ref()
        .is_some_and(|control| !control.is_text_input());
    has_non_text_focus.then(|| {
        iced::event::listen_with(|event, _status, _window| {
            matches!(
                event,
                iced::Event::Mouse(iced::mouse::Event::ButtonPressed(_))
            )
            .then_some(Message::Accessibility(
                accessibility::Action::ClearNonTextFocus,
            ))
        })
    })
}

/// Autosave and the hover card's delay, only while each is waiting.
pub(super) fn editor_timer_subscriptions(
    state: &State,
) -> impl Iterator<Item = iced::Subscription<Message>> {
    let has_draft = state
        .controller
        .as_ref()
        .is_some_and(|controller| controller.state().draft.is_some());
    // Autosave asks on a short timer only while there is a draft to save.
    let autosave = has_draft.then(|| {
        iced::time::every(editing::AUTOSAVE_TICK)
            .map(|_| Message::Editor(editing::EditorMessage::AutosaveTick))
    });
    // A hover card waits on a short timer only while the pointer rests.
    let glance = state
        .navigation
        .glancing
        .is_waiting()
        .then(|| iced::time::every(GLANCE_TICK).map(Message::GlanceTick));
    autosave.into_iter().chain(glance)
}

/// Inline `[mneme-query]` previews and the cluster filter debounce.
pub(super) fn preview_timer_subscriptions(
    state: &State,
) -> impl Iterator<Item = iced::Subscription<Message>> {
    // Inline `[mneme-query]` preview blocks wait on a short debounce timer
    // before dispatching strictly read-only evaluation off the UI thread.
    let datalog = state
        .datalog_preview
        .is_waiting()
        .then(|| iced::time::every(DATALOG_QUERY_TICK).map(Message::DatalogQueryTick));
    // Cluster Explorer text filter debounces before reloading SQLite layout.
    let filter = state.cluster.is_filter_waiting().then(|| {
        iced::time::every(cluster::FILTER_TICK)
            .map(|now| Message::Cluster(cluster::Action::FilterTick(now)))
    });
    datalog.into_iter().chain(filter)
}

/// Playback, transcription, page render and dictation timers.
pub(super) fn media_timer_subscriptions(
    state: &State,
) -> impl Iterator<Item = iced::Subscription<Message>> {
    playback_timer(state)
        .into_iter()
        .chain(voice_timer(state))
        .chain(pages_timer(state))
        .chain(dictation_timer(state))
}

/// Playback reports its position only while an interval plays.
pub(super) fn playback_timer(state: &State) -> Option<iced::Subscription<Message>> {
    (state.media.playback != mneme_desktop::model::audio::State::Idle).then(|| {
        iced::time::every(PLAYBACK_TICK).map(|_| Message::Media(editing::media::Event::Tick))
    })
}

/// A transcription's progress shows on a timer only while one is under way.
pub(super) fn voice_timer(state: &State) -> Option<iced::Subscription<Message>> {
    editing::voice::is_ticking(state).then(|| {
        iced::time::every(editing::voice::VOICE_TICK)
            .map(|_| Message::Voice(editing::voice::Event::Tick))
    })
}

/// A page render's progress shows on a timer only while one is under way.
pub(super) fn pages_timer(state: &State) -> Option<iced::Subscription<Message>> {
    editing::pages::is_ticking(state).then(|| {
        iced::time::every(editing::pages::TICK).map(|_| Message::Pages(editing::pages::Event::Tick))
    })
}

/// A dictation's length shows on a timer only while one is under way.
pub(super) fn dictation_timer(state: &State) -> Option<iced::Subscription<Message>> {
    editing::dictating::is_active(state).then(|| {
        iced::time::every(editing::dictating::TICK)
            .map(|_| Message::Dictation(editing::dictating::Event::Tick))
    })
}

pub(super) fn update(state: &mut State, message: Message) -> iced::Task<Message> {
    let message = match message {
        Message::InitialVaultReply(_) if state.folder_open.is_adopted() => {
            return iced::Task::none();
        }
        Message::InitialVaultReply(message) => *message,
        message => message,
    };
    let task = update_with_background(state, message);
    if !state.folder_open.is_initial() {
        return task;
    }
    task.map(|message| match message {
        Message::InitialVaultReply(_) => message,
        message => Message::InitialVaultReply(Box::new(message)),
    })
}

pub(super) fn update_with_background(state: &mut State, message: Message) -> iced::Task<Message> {
    accessibility::observe_message_focus(state, &message);
    let task = iced::Task::batch([
        update_message(state, message),
        editing::dictating::guard(state),
    ]);
    accessibility::observe_after_update(state);
    match plugins::due(state) {
        Some(layouts) => iced::Task::batch([task, layouts]),
        None => task,
    }
}

pub(super) fn update_message(state: &mut State, message: Message) -> iced::Task<Message> {
    if let Message::FolderOpen(action) = message {
        return onboarding::update(state, action);
    }
    if let Some(task) = folder_open_event(state, &message) {
        return task;
    }
    update_unblocked(state, message)
}

pub(super) fn update_unblocked(state: &mut State, message: Message) -> iced::Task<Message> {
    if let Message::Research(event) = message {
        return research::update(state, event);
    }
    if let Message::Cluster(action) = message {
        return cluster::update(state, action);
    }
    if let Some(task) = research::intercept(state, &message) {
        return task;
    }
    if let Message::ExportFinished { generation, result } = message {
        commands::finish_export(state, generation, result);
        return iced::Task::none();
    }
    update_export_or_background(state, &message).unwrap_or_else(|| update_other(state, message))
}

pub(super) fn folder_open_event(
    state: &mut State,
    message: &Message,
) -> Option<iced::Task<Message>> {
    match message {
        Message::Escape if state.folder_open.has_dialog() => {
            return Some(onboarding::update(state, onboarding::Action::Cancel));
        }
        Message::WindowResized(_) | Message::ReadFinished { .. } => {}
        _ if state.folder_open.has_dialog() => return Some(iced::Task::none()),
        _ => onboarding::observe(state, message),
    }
    None
}

/// Claim a message that belongs to the export form or to a background task.
pub(super) fn update_export_or_background(
    state: &mut State,
    message: &Message,
) -> Option<iced::Task<Message>> {
    update_export_form(state, message).or_else(|| update_background(state, message))
}

pub(super) fn update_export_form(
    state: &mut State,
    message: &Message,
) -> Option<iced::Task<Message>> {
    if let Message::OpenExport(kind) = message {
        return Some(commands::open_export(state, *kind));
    }
    if let Message::ExportDestination(destination) = message {
        if let Some(form) = state.export_form.as_mut() {
            form.destination.clone_from(destination);
        }
        return Some(iced::Task::none());
    }
    if let Message::ExportSelection(selection) = message {
        if let Some(form) = state.export_form.as_mut() {
            form.selection.clone_from(selection);
        }
        return Some(iced::Task::none());
    }
    if let Message::RunExport = message {
        return Some(commands::start_export(state));
    }
    if let Message::CancelExport = message {
        return Some(commands::cancel_export_modal(state));
    }
    None
}

pub(super) fn update_background(
    state: &mut State,
    message: &Message,
) -> Option<iced::Task<Message>> {
    update_loaded(state, message).or_else(|| update_finished(state, message))
}

pub(super) fn update_loaded(state: &mut State, message: &Message) -> Option<iced::Task<Message>> {
    if let Message::Booted { result } = message {
        return Some(boot_delivery(state, result));
    }
    if let Message::NoteLoaded {
        result,
        announcement,
    } = message
    {
        return Some(note_delivery(state, result, announcement));
    }
    if let Message::PanelsLoaded { result } = message {
        if let Some(result) = result.take() {
            apply_panel_load(state, result);
        }
        return Some(iced::Task::none());
    }
    if let Message::ExploreLoaded {
        generation,
        payload,
    } = message
    {
        if let Some(payload) = payload.take() {
            explore::apply_payload(state, *generation, payload);
        }
        return Some(iced::Task::none());
    }
    None
}

/// Adopt a finished boot unless the workspace was already opened.
pub(super) fn boot_delivery(
    state: &mut State,
    result: &Delivery<launch::BootResult>,
) -> iced::Task<Message> {
    let result = result.take().filter(|_| state.vault.is_none());
    result.map_or_else(iced::Task::none, |result| launch::apply_boot(state, result))
}

pub(super) fn note_delivery(
    state: &mut State,
    result: &Delivery<NoteLoadResult>,
    announcement: &NoteAnnouncement,
) -> iced::Task<Message> {
    let task = result.take().map_or_else(iced::Task::none, |result| {
        apply_note_load(state, result, announcement)
    });
    if state.context_tab == ContextTab::Explore {
        iced::Task::batch([task, explore::on_note_or_boot_ready(state)])
    } else {
        task
    }
}

pub(super) fn update_finished(state: &mut State, message: &Message) -> Option<iced::Task<Message>> {
    if let Message::ReadFinished { result } = message {
        return Some(match result.take() {
            Some(result) => reads::apply_read(state, result),
            None => iced::Task::none(),
        });
    }
    if let Message::CommandFinished { result } = message {
        return Some(match result.take() {
            Some(result) => commands::apply_command(state, result),
            None => iced::Task::none(),
        });
    }
    None
}

pub(super) fn update_other(state: &mut State, message: Message) -> iced::Task<Message> {
    match message {
        Message::Direction(action) => direction::update(state, action),
        Message::Explore(event) => explore::update(state, event),
        Message::ToggleVaultSwitcher => {
            explore::toggle_switcher(state);
            iced::Task::none()
        }
        Message::SwitchVault {
            root,
            scope,
            document,
        } => explore::switch_vault(state, root, scope, document),
        Message::Epistemics(action) => views::epistemics::update(state, action),
        Message::P2pSync(action) => views::sync::update(state, action),
        Message::FolderOpen(_)
        | Message::InitialVaultReply(_)
        | Message::Booted { .. }
        | Message::NoteLoaded { .. }
        | Message::PanelsLoaded { .. }
        | Message::ExploreLoaded { .. }
        | Message::ReadFinished { .. }
        | Message::CommandFinished { .. }
        | Message::ExportFinished { .. }
        | Message::OpenExport(_)
        | Message::ExportDestination(_)
        | Message::ExportSelection(_)
        | Message::RunExport
        | Message::CancelExport => iced::Task::none(),
        Message::Keyboard(event) => handle_keyboard(state, event).unwrap_or_else(iced::Task::none),
        Message::Focus(target) => {
            handle_focus_target(state, target).unwrap_or_else(iced::Task::none)
        }
        Message::FocusNext(forward) => {
            handle_focus_next(state, forward).unwrap_or_else(iced::Task::none)
        }
        Message::Accessibility(action) => accessibility::update(state, action),
        Message::Escape => handle_escape(state).unwrap_or_else(iced::Task::none),
        Message::ReturnToResult => handle_return_to_result(state).unwrap_or_else(iced::Task::none),
        Message::NextNote(forward) => open_next_note(state, forward),
        Message::CommitForm => handle_commit_form(state),
        Message::InspectSelectedResult => {
            handle_inspect_selected(state).unwrap_or_else(iced::Task::none)
        }
        Message::NoteFilter(text) => handle_note_filter(state, text),
        Message::SidebarScrolled(viewport) => handle_sidebar_scroll(state, viewport),
        Message::NewNoteTitle(title) => update_title_input(state, title),
        Message::NewNoteFormat(format) => update_format_input(state, format),
        Message::ImportPath(path) => handle_import_path(state, path),
        Message::StartImport(kind) => start_import(state, kind),
        Message::ImportGraph => handle_import_graph(state),
        Message::CancelImport => cancel_import(state),
        Message::CancelWork => commands::cancel_work(state),
        Message::CreateNote => handle_create_note(state).unwrap_or_else(iced::Task::none),
        Message::ClipUrl(url) => update_page_url(state, url),
        Message::SubmitClip => handle_clip_submit(state),
        Message::CancelClip => cancel_page_form(state),
        Message::OpenNote(document) => open_note(state, document),
        Message::OpenLink(target) => open_link(state, target),
        Message::Canvas(action) => editing::spatial::update_canvas(state, action),
        Message::Plugin(action) => plugins::update(state, action),
        Message::Comment(action) => editing::comments::update(state, action),
        Message::Media(event) => editing::media::update(state, event),
        Message::Voice(event) => editing::voice::update(state, event),
        Message::Pages(event) => editing::pages::update(state, event),
        Message::Ink(event) => editing::ink::update(state, event),
        Message::Dictation(event) => editing::dictating::update(state, event),
        Message::FootnoteJump { source } => jump_footnote(state, source.as_deref()),
        Message::ToggleSource => toggle_source(state),
        Message::SetContextTab(tab) => handle_context_tab(state, tab),
        Message::ToggleArchived => {
            state.show_archived = !state.show_archived;
            scroll_sidebar_to_top(state)
        }
        _ => update_search(state, message),
    }
}

pub(super) fn update_search(state: &mut State, message: Message) -> iced::Task<Message> {
    match message {
        Message::SearchNotes => handle_search_notes(state).unwrap_or_else(iced::Task::none),
        Message::MoreSearchLines(document) => {
            navigation::marks::handle_more_search_lines(state, document)
        }
        Message::MoreSearchPassages(document) => {
            navigation::marks::handle_more_search_passages(state, document)
        }
        Message::SearchResultsPage(forward) => {
            navigation::marks::handle_search_results_page(state, forward)
        }
        Message::ReplacementReviewPage(forward) => {
            navigation::marks::handle_replacement_review_page(state, forward)
        }
        Message::OpenSearchLine { document, line } => {
            navigation::marks::open_search_line(state, document, line)
        }
        Message::ReplacementFind(find) => {
            state.replacement_find = find;
            state.replacement_preview = None;
            state.replacement_message.clear();
            iced::Task::none()
        }
        Message::ReplacementText(replacement) => {
            state.replacement_text = replacement;
            state.replacement_preview = None;
            state.replacement_message.clear();
            iced::Task::none()
        }
        Message::PreviewReplace => navigation::marks::handle_preview_replace(state),
        Message::CommitReplace => navigation::marks::handle_commit_replace(state),
        Message::CancelReplacePreview => {
            state.replacement_preview = None;
            state.replacement_message = "replacement review cancelled".to_owned();
            iced::Task::none()
        }
        _ => update_attachments(state, message),
    }
}

pub(super) fn handle_link_mention(
    state: &mut State,
    target: mneme_core::RecordId,
    occurrence: mneme_notes::linking::mentions::Occurrence,
) -> iced::Task<Message> {
    commands::begin_command(
        state,
        commands::CommandInstruction::Note(commands::NoteInstruction::LinkMention {
            target,
            occurrence,
        }),
    )
}

pub(super) fn update_title_input(state: &mut State, title: String) -> iced::Task<Message> {
    state.new_note_title = title;
    iced::Task::none()
}

pub(super) fn handle_import_path(state: &mut State, path: String) -> iced::Task<Message> {
    state.import_path = path;
    iced::Task::none()
}

pub(super) fn start_import(
    state: &mut State,
    kind: mneme_notes::vault::imports::SourceKind,
) -> iced::Task<Message> {
    state.import_kind = Some(kind);
    state.import_path.clear();
    state.message.clear();
    iced::Task::none()
}

pub(super) fn cancel_import(state: &mut State) -> iced::Task<Message> {
    state.import_kind = None;
    state.import_path.clear();
    iced::Task::none()
}

pub(super) fn update_format_input(
    state: &mut State,
    format: mneme_notes::Format,
) -> iced::Task<Message> {
    state.new_note_format = Some(format);
    iced::Task::none()
}

pub(super) fn update_page_url(state: &mut State, url: String) -> iced::Task<Message> {
    state.clip_url = url;
    iced::Task::none()
}

pub(super) fn cancel_page_form(state: &mut State) -> iced::Task<Message> {
    state.is_clip_form_open = false;
    state.clip_url.clear();
    state.clip_message.clear();
    iced::Task::none()
}

pub(super) fn jump_footnote(state: &State, source: Option<&str>) -> iced::Task<Message> {
    let last = state.editor.line_count().saturating_sub(1).max(1);
    let line = source
        .and_then(|marker| footnote_source_offset(&state.preview_source, marker))
        .map_or(last, |offset| {
            state.preview_source[..offset]
                .bytes()
                .filter(|byte| *byte == b'\n')
                .count()
                .min(last)
        });
    iced::widget::operation::snap_to(
        RENDERED_SCROLL,
        iced::widget::scrollable::RelativeOffset {
            x: None,
            y: Some(line as f32 / last as f32),
        },
    )
}

pub(super) fn footnote_source_offset(source: &str, marker: &str) -> Option<usize> {
    source.match_indices(marker).find_map(|(offset, _)| {
        let after = offset.checked_add(marker.len())?;
        (!source[after..].starts_with(':')).then_some(offset)
    })
}

/// Record the sidebar viewport so the list renders the rows in view.
pub(super) fn handle_sidebar_scroll(
    state: &mut State,
    viewport: iced::widget::scrollable::Viewport,
) -> iced::Task<Message> {
    state.sidebar_viewport = Some(mneme_notes::listing::Viewport {
        offset: viewport.absolute_offset().y,
        height: viewport.bounds().height,
    });
    iced::Task::none()
}

/// Show a context tab, reading the engine panels the first time the Engine tab
/// is shown for the current revision.
pub(super) fn handle_context_tab(state: &mut State, tab: ContextTab) -> iced::Task<Message> {
    if state.context_tab == ContextTab::History && tab != ContextTab::History {
        reads::clear_history(state);
    }
    state.context_tab = tab;
    if tab == ContextTab::Engine && !state.panels_loaded && state.controller.is_some() {
        return begin_panel_load(state, PanelScope::All);
    }
    if tab == ContextTab::Comments && state.controller.is_some() {
        return reads::begin_comments(state);
    }
    if tab == ContextTab::Media && state.controller.is_some() {
        return reads::begin_media(state);
    }
    if tab == ContextTab::Explore {
        return explore::ensure_loaded(state);
    }
    if tab == ContextTab::History
        && state.history_pages.is_empty()
        && !state.history_message.starts_with("loading note history")
        && state.controller.is_some()
    {
        return reads::begin_history_page(state, None, true);
    }
    iced::Task::none()
}

pub(super) fn handle_history_select(state: &mut State, sequence: u64) -> iced::Task<Message> {
    if !state
        .history_pages
        .iter()
        .any(|page| page.entries.iter().any(|entry| entry.sequence == sequence))
    {
        state.history_message = "select a version from the loaded history page".to_owned();
        return iced::Task::none();
    }
    reads::clear_history_comparison(state);
    state.history_selected_sequence = Some(sequence);
    let current_text = state.editor.text();
    let edit_sequence = state.edit_sequence;
    reads::begin_history_comparison(state, sequence, current_text, edit_sequence)
}

pub(super) fn handle_history_older(state: &mut State) -> iced::Task<Message> {
    if state.history_page_index.saturating_add(1) < state.history_pages.len() {
        state.history_page_index = state.history_page_index.saturating_add(1);
        return iced::Task::none();
    }
    let Some(page) = state.history_pages.last() else {
        return reads::begin_history_page(state, None, true);
    };
    if !page.has_more {
        state.history_message = "there are no older retained versions".to_owned();
        return iced::Task::none();
    }
    match page.next_before_sequence {
        Some(before_sequence) => reads::begin_history_page(state, Some(before_sequence), false),
        None => {
            state.history_message = "the history page has no older-page cursor".to_owned();
            iced::Task::none()
        }
    }
}

pub(super) fn handle_history_newer(state: &mut State) -> iced::Task<Message> {
    if state.history_page_index > 0 {
        state.history_page_index -= 1;
    }
    iced::Task::none()
}

pub(super) fn handle_history_reload(state: &mut State) -> iced::Task<Message> {
    reads::clear_history(state);
    reads::begin_history_page(state, None, true)
}

pub(super) fn handle_history_restore(state: &mut State) -> iced::Task<Message> {
    if state.work.command.instruction.is_some() {
        state.history_comparison_message =
            "wait for the current workspace command to finish before restoring a version"
                .to_owned();
        return iced::Task::none();
    }
    let Some(comparison) = state.history_comparison.as_ref() else {
        state.history_comparison_message = "select a retained version before restoring".to_owned();
        return iced::Task::none();
    };
    let Some(controller) = state.controller.as_ref() else {
        state.history_comparison_message = "no note is open".to_owned();
        return iced::Task::none();
    };
    let current_text = state.editor.text();
    if controller.state().draft.is_some() || controller.draft_source() != current_text.as_str() {
        state.history_comparison_message =
            "save or discard the unsaved note changes before restoring a version".to_owned();
        return iced::Task::none();
    }
    if comparison.revision != controller.state().revision
        || comparison.generation != controller.state().generation
        || state.history_selected_sequence != Some(comparison.sequence)
    {
        reads::clear_history(state);
        state.history_message = "history changed; reload it before restoring a version".to_owned();
        return iced::Task::none();
    }
    let sequence = comparison.sequence;
    let revision = comparison.revision;
    let generation = comparison.generation;
    let edit_sequence = state.edit_sequence;
    reads::begin_history_restore(state, sequence, revision, generation, edit_sequence)
}

pub(super) fn update_attachments(state: &mut State, message: Message) -> iced::Task<Message> {
    match message {
        Message::ImagePath(path) => {
            state.attachments.path = path;
            iced::Task::none()
        }
        Message::ImageCaption(caption) => {
            state.attachments.caption = caption;
            iced::Task::none()
        }
        Message::AttachImage => handle_attach_image(state),
        Message::LinkMention { target, occurrence } => {
            handle_link_mention(state, target, occurrence)
        }
        Message::ToggleTheme => {
            state.dark = !state.dark;
            navigation::remembered::remember_window(state);
            iced::Task::none()
        }
        Message::Glance { left, entered } => navigation::glance(state, left, entered),
        Message::GlanceTick(now) => navigation::glance_tick(state, now),
        Message::DatalogQueryTick(now) => handle_datalog_query_tick(state, now),
        Message::DatalogQueriesLoaded {
            note_id,
            serial,
            result,
        } => {
            if let Some(outcomes) = result.take() {
                apply_datalog_queries(state, note_id, serial, outcomes);
            }
            iced::Task::none()
        }
        Message::UseTheme(name) => navigation::remembered::use_theme(state, name),
        _ => update_navigation(state, message),
    }
}

pub(super) fn handle_datalog_query_tick(
    state: &mut State,
    now: std::time::Instant,
) -> iced::Task<Message> {
    let Some((note_id, serial)) = debounced_datalog_fence(state, now) else {
        return iced::Task::none();
    };
    if !datalog_fence_is_current(state, note_id, serial) {
        return iced::Task::none();
    }
    let Some(tick) = due_datalog_tick(state, note_id, serial) else {
        return iced::Task::none();
    };
    state.datalog_preview.in_flight = true;
    let dispatch = state.work.dispatch;
    dispatch.dispatch_with(
        state,
        tick,
        datalog_queries_inline,
        datalog_queries_background,
    )
}

/// Wait out the debounce for the pending preview evaluation.
///
/// Returns the fence once the delay elapsed; arms the timer on the first tick.
pub(super) fn debounced_datalog_fence(
    state: &mut State,
    now: std::time::Instant,
) -> Option<(mneme_core::RecordId, u64)> {
    let (note_id, serial, started) = {
        let (note_id, serial, since) = state.datalog_preview.pending.as_mut()?;
        let Some(started) = *since else {
            *since = Some(now);
            return None;
        };
        (*note_id, *serial, started)
    };
    if now.saturating_duration_since(started) < DATALOG_QUERY_DEBOUNCE {
        return None;
    }
    state.datalog_preview.pending = None;
    Some((note_id, serial))
}

/// Whether the fence still names the open note and the newest preview serial.
pub(super) fn datalog_fence_is_current(
    state: &State,
    note_id: mneme_core::RecordId,
    serial: u64,
) -> bool {
    state
        .controller
        .as_ref()
        .is_some_and(|controller| controller.state().document == note_id)
        && state.datalog_preview.note_id == Some(note_id)
        && state.datalog_preview.serial == serial
}

/// One due inline `[mneme-query]` evaluation and the data it needs.
pub(super) struct DatalogTick {
    pub(super) vault: crate::notes::Vault,
    pub(super) cache: mneme_store::SharedRecordCache,
    pub(super) blocks: Vec<mneme_desktop::preview::Block>,
    pub(super) note_id: mneme_core::RecordId,
    pub(super) serial: u64,
}

/// The preview's query blocks and the read inputs for their evaluation.
pub(super) fn due_datalog_tick(
    state: &State,
    note_id: mneme_core::RecordId,
    serial: u64,
) -> Option<DatalogTick> {
    let vault = state.vault.clone()?;
    let blocks: Vec<mneme_desktop::preview::Block> = state
        .preview
        .iter()
        .filter(|block| matches!(block, mneme_desktop::preview::Block::Query { .. }))
        .cloned()
        .collect();
    if blocks.is_empty() {
        return None;
    }
    Some(DatalogTick {
        vault,
        cache: state.datalog_query_cache.clone(),
        blocks,
        note_id,
        serial,
    })
}

pub(super) fn datalog_queries_inline(state: &mut State, tick: DatalogTick) -> iced::Task<Message> {
    let DatalogTick {
        vault,
        cache,
        blocks,
        note_id,
        serial,
    } = tick;
    let outcomes =
        mneme_desktop::preview::queries::of_datalog_blocks_with_cache(Some(&vault), cache, &blocks);
    apply_datalog_queries(state, note_id, serial, outcomes);
    iced::Task::none()
}

pub(super) fn datalog_queries_background(
    _state: &mut State,
    tick: DatalogTick,
) -> iced::Task<Message> {
    let note_id = tick.note_id;
    let serial = tick.serial;
    iced::Task::perform(
        async move {
            mneme_desktop::preview::queries::of_datalog_blocks_with_cache(
                Some(&tick.vault),
                tick.cache,
                &tick.blocks,
            )
        },
        move |outcomes| Message::DatalogQueriesLoaded {
            note_id,
            serial,
            result: Delivery::new(outcomes),
        },
    )
}

pub(super) fn cancel_datalog_query(state: &mut State) -> bool {
    if !state.datalog_preview.is_busy() {
        return false;
    }
    state.datalog_preview.serial = state.datalog_preview.serial.saturating_add(1);
    state.datalog_preview.pending = None;
    state.datalog_preview.in_flight = false;
    state.message = "cancelled the running Datalog query; its result will be discarded".to_owned();
    true
}

pub(super) fn apply_datalog_queries(
    state: &mut State,
    note_id: mneme_core::RecordId,
    serial: u64,
    outcomes: std::collections::BTreeMap<String, mneme_doc::datalog::QueryOutcome>,
) {
    let is_current_note = state
        .controller
        .as_ref()
        .is_some_and(|controller| controller.state().document == note_id);
    if !is_current_note
        || state.datalog_preview.note_id != Some(note_id)
        || state.datalog_preview.serial != serial
    {
        return;
    }
    state.datalog_preview.in_flight = false;
    state.datalog_queries = outcomes;
}

/// Graph and table navigation, selection and bounded paging messages.
pub(super) fn update_navigation(state: &mut State, message: Message) -> iced::Task<Message> {
    match message {
        Message::AddBookmark(target) => navigation::marks::add_bookmark(state, target),
        Message::OpenBookmark(position) => navigation::marks::open_bookmark(state, position),
        Message::MoveBookmark {
            position,
            direction,
        } => navigation::marks::move_bookmark(state, position, direction),
        Message::RemoveBookmark(position) => navigation::marks::remove_bookmark(state, position),
        Message::GraphFilter(filter) => {
            state.graph_filter = filter;
            iced::Task::none()
        }
        Message::ShowMoreGraphDetail => {
            state.graph_detail_limit = state.graph_detail_limit.saturating_add(GRAPH_DETAIL_PAGE);
            iced::Task::none()
        }
        Message::ShowMoreCheckpoints => {
            state.checkpoint_limit = state.checkpoint_limit.saturating_add(CHECKPOINT_PAGE);
            iced::Task::none()
        }
        Message::ShowMoreBacklinks => {
            state.backlink_limit = state.backlink_limit.saturating_add(BACKLINK_PAGE);
            iced::Task::none()
        }
        Message::GraphNextNode => {
            if state.navigation.link_graph == Some(navigation::GraphScope::Cluster) {
                return cluster::update(state, cluster::Action::StepSelection(true));
            }
            select_graph_node(state, true);
            iced::Task::none()
        }
        Message::GraphPrevNode => {
            if state.navigation.link_graph == Some(navigation::GraphScope::Cluster) {
                return cluster::update(state, cluster::Action::StepSelection(false));
            }
            select_graph_node(state, false);
            iced::Task::none()
        }
        Message::TableNextCell => {
            move_table_cell(state, true);
            iced::Task::none()
        }
        Message::TablePrevCell => {
            move_table_cell(state, false);
            iced::Task::none()
        }
        _ => update_middle(state, message),
    }
}

pub(super) fn update_middle(state: &mut State, message: Message) -> iced::Task<Message> {
    match message {
        Message::RenameTitle(title) => {
            state.rename_title = title;
            state.rename_dirty = true;
            iced::Task::none()
        }
        Message::RenamePath(path) => {
            state.rename_path = path;
            state.rename_dirty = true;
            iced::Task::none()
        }
        Message::RenameNote => apply_note_settings(state, NoteSettingsAction::Rename),
        Message::ArchiveNote => apply_note_settings(state, NoteSettingsAction::Archive),
        Message::RestoreNote => apply_note_settings(state, NoteSettingsAction::Restore),
        Message::DiscardDraft => handle_draft_action(state, DraftAction::Discard),
        Message::FindDrafts => handle_find_drafts(state),
        Message::RecoverDraft(candidate) => handle_recover_draft(state, candidate),
        Message::RebaseDraft => handle_draft_action(state, DraftAction::Rebase),
        Message::SaveAsCopy => handle_draft_action(state, DraftAction::SaveAsCopy),
        Message::Edit(action) => handle_edit(state, action),
        Message::Editor(message) => editing::update(state, message),
        Message::Navigation(message) => navigation::update(state, message),
        Message::Structured(message) => navigation::structured(state, message),
        Message::Syncing(message) => navigation::syncing(state, message),
        Message::Zoom(change) => {
            change_zoom(state, change);
            navigation::remembered::remember_window(state);
            iced::Task::none()
        }
        Message::FileDropped(path) => handle_drop(state, path),
        Message::WindowResized(size) => {
            let factor = state.zoom.factor();
            state.unzoomed_window =
                Some(iced::Size::new(size.width * factor, size.height * factor));
            iced::Task::none()
        }
        Message::Save => handle_save(state),
        Message::Refresh => {
            if state.navigation.link_graph == Some(navigation::GraphScope::Cluster) {
                return iced::Task::batch([
                    handle_refresh(state),
                    cluster::update(state, cluster::Action::Reload),
                ]);
            }
            handle_refresh(state)
        }
        Message::Revalidate => handle_revalidate(state),
        Message::HistorySelect(sequence) => handle_history_select(state, sequence),
        Message::HistoryOlder => handle_history_older(state),
        Message::HistoryNewer => handle_history_newer(state),
        Message::HistoryReload => handle_history_reload(state),
        Message::RestoreHistory => handle_history_restore(state),
        Message::PropertyName(name) => {
            state.property_name = name;
            state.property_dirty = true;
            iced::Task::none()
        }
        Message::PropertyValue(value) => {
            state.property_value = value;
            state.property_dirty = true;
            iced::Task::none()
        }
        Message::CommitProperty => handle_commit_property(state).unwrap_or_else(iced::Task::none),
        Message::ClearBinding => handle_clear_binding(state).unwrap_or_else(iced::Task::none),
        _ => update_table(state, message),
    }
}

/// Table filter, sort, paging and cell messages.
pub(super) fn update_table(state: &mut State, message: Message) -> iced::Task<Message> {
    match message {
        Message::TableFilter(text) => table::filter(state, text),
        Message::ApplyTableFilter => begin_panel_load(state, PanelScope::Table),
        Message::TableSort(column) => table::sort(state, column),
        Message::TablePrev => table::previous(state),
        Message::TableNext => table::next(state),
        Message::TableCell { row, column } => {
            table::select_cell(state, row, column);
            iced::Task::none()
        }
        _ => update_tail(state, message),
    }
}

pub(super) fn update_tail(state: &mut State, message: Message) -> iced::Task<Message> {
    match message {
        Message::TableValue(value) => {
            state.table_value = value;
            iced::Task::none()
        }
        Message::CommitTableCell => table::commit_cell(state).unwrap_or_else(iced::Task::none),
        Message::GraphNode(node) => {
            handle_graph_node(state, node);
            iced::Task::none()
        }
        Message::GraphEdge(edge) => {
            handle_graph_edge(state, edge);
            iced::Task::none()
        }
        Message::InspectClaim(claim) => handle_inspect_claim(state, claim),
        Message::InspectEvidence(evidence) => handle_inspect_evidence(state, evidence),
        Message::InspectCheckpoint(checkpoint) => handle_inspect_checkpoint(state, checkpoint),
        Message::RecallQuery(query) => {
            state.recall_query = query;
            iced::Task::none()
        }
        Message::RunRecall => handle_run_recall(state).unwrap_or_else(iced::Task::none),
        Message::CancelRecall => {
            handle_cancel_recall(state);
            iced::Task::none()
        }
        Message::RecallFinished {
            query_id,
            query,
            result,
        } => {
            handle_recall_finished(state, query_id, query, result);
            iced::Task::none()
        }
        Message::AssistantOpen => reads::asking::open_assistant(state),
        Message::AssistantQuery(query) => {
            state.assistant.query = query;
            iced::Task::none()
        }
        Message::AssistantAsk => reads::asking::start_assistant_ask(state),
        Message::AssistantSummarize => reads::asking::start_assistant_summary(state),
        Message::AssistantDraftSelection => reads::asking::start_assistant_draft(state),
        Message::AssistantCancel => {
            reads::asking::cancel_assistant(state);
            iced::Task::none()
        }
        Message::AssistantInsert => reads::asking::insert_assistant_proposal(state),
        Message::AssistantDiscard => {
            state.assistant.output = None;
            state.assistant.message = "proposal discarded".to_owned();
            iced::Task::none()
        }
        Message::AssistantOpenSource(document) => open_note(state, document),
        Message::AssistantFinished { run_id, result } => {
            reads::asking::finish_assistant(state, run_id, *result);
            iced::Task::none()
        }
        Message::ProposalRationale(rationale) => {
            state.proposal_rationale = rationale;
            iced::Task::none()
        }
        Message::AcceptProposal => resolve_proposal(state, true),
        Message::RejectProposal => resolve_proposal(state, false),
        _ => iced::Task::none(),
    }
}

/// Decide the open proposal, unless the cluster explorer's edge inspector owns
/// the decision instead.
pub(super) fn resolve_proposal(state: &mut State, accept: bool) -> iced::Task<Message> {
    if state.navigation.link_graph == Some(navigation::GraphScope::Cluster)
        && state.cluster.edge_inspector.is_some()
    {
        let action = if accept {
            cluster::Action::AcceptEdge
        } else {
            cluster::Action::RejectEdge
        };
        return cluster::update(state, action);
    }
    decide_proposal(state, accept)
}
