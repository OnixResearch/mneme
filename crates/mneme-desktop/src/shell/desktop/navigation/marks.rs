//! Bookmarks and search results: adding, ordering and opening bookmarks,
//! paging search results and reviewing replacements.

use super::*;

pub(in crate::shell::desktop) fn add_bookmark(
    state: &mut State,
    target: mneme_desktop::notes::pins::Target,
) -> iced::Task<Message> {
    if state.bookmarks.contains(&target) {
        state.message = "That bookmark is already in the sidebar".to_owned();
        return iced::Task::none();
    }
    let label = mneme_desktop::notes::pins::label(&target, state.index.as_deref());
    let next = mneme_desktop::notes::pins::inserted(&state.bookmarks, target);
    if replace_bookmarks(state, next) {
        state.message = format!("Bookmark added: {label}");
    }
    iced::Task::none()
}

pub(in crate::shell::desktop) fn replace_bookmarks(
    state: &mut State,
    bookmarks: Vec<mneme_desktop::notes::pins::Target>,
) -> bool {
    if bookmarks == state.bookmarks {
        return false;
    }
    let persisted = match state.prefs.as_mut() {
        Some(store) => store.put("bookmarks", &bookmarks),
        None => Ok(()),
    };
    match persisted {
        Ok(()) => {
            state.bookmarks = bookmarks;
            state.bookmarks_message = if state.prefs.is_some() {
                String::new()
            } else {
                "Bookmarks last for this session without a settings directory".to_owned()
            };
            true
        }
        Err(error) => {
            state.bookmarks_message = format!("Bookmarks were not saved: {error}");
            false
        }
    }
}

pub(in crate::shell::desktop) fn open_bookmark(
    state: &mut State,
    position: usize,
) -> iced::Task<Message> {
    let Some(target) = state.bookmarks.get(position).cloned() else {
        return iced::Task::none();
    };
    match &target {
        mneme_desktop::notes::pins::Target::Document { .. } => {
            open_bookmarked_note(state, &target, None)
        }
        mneme_desktop::notes::pins::Target::Heading {
            heading,
            level,
            occurrence,
            ..
        } => open_bookmarked_note(state, &target, Some((heading, *level, *occurrence))),
        mneme_desktop::notes::pins::Target::Search { query, mode } => {
            let scroll = handle_note_filter(state, query.clone());
            if *mode == mneme_desktop::notes::pins::SearchMode::Content {
                let search = handle_search_notes(state).unwrap_or_else(iced::Task::none);
                iced::Task::batch([scroll, search])
            } else {
                scroll
            }
        }
    }
}

pub(in crate::shell::desktop) fn open_bookmarked_note(
    state: &mut State,
    target: &mneme_desktop::notes::pins::Target,
    heading: Option<(&str, u8, usize)>,
) -> iced::Task<Message> {
    let Some(index) = state.index.as_deref() else {
        state.message = "Bookmark is waiting for the note index".to_owned();
        return iced::Task::none();
    };
    let Some(document) = mneme_desktop::notes::pins::resolve_document(target, Some(index)) else {
        state.message = "Bookmark note is missing or archived".to_owned();
        return iced::Task::none();
    };
    if let Some((text, level, occurrence)) = heading {
        if state
            .controller
            .as_ref()
            .is_some_and(|controller| controller.state().document == document)
        {
            return navigation::jump_to_bookmarked_heading(state, text, level, occurrence);
        }
        state.navigation.pending_heading = Some(navigation::PendingHeading::Bookmark {
            text: text.to_owned(),
            level,
            occurrence,
        });
    } else {
        state.navigation.pending_heading = None;
    }
    open_note(state, document)
}

pub(in crate::shell::desktop) fn move_bookmark(
    state: &mut State,
    position: usize,
    direction: mneme_desktop::notes::pins::MoveDirection,
) -> iced::Task<Message> {
    let Some(bookmarks) = mneme_desktop::notes::pins::moved(&state.bookmarks, position, direction)
    else {
        return iced::Task::none();
    };
    if replace_bookmarks(state, bookmarks) {
        state.message = "Bookmarks reordered".to_owned();
    }
    iced::Task::none()
}

pub(in crate::shell::desktop) fn remove_bookmark(
    state: &mut State,
    position: usize,
) -> iced::Task<Message> {
    let Some(bookmarks) = mneme_desktop::notes::pins::removed(&state.bookmarks, position) else {
        return iced::Task::none();
    };
    if replace_bookmarks(state, bookmarks) {
        state.message = "Bookmark removed".to_owned();
    }
    iced::Task::none()
}

/// Load the next page of a search hit's recognized passages.
pub(in crate::shell::desktop) fn handle_more_search_passages(
    state: &mut State,
    document: mneme_core::RecordId,
) -> iced::Task<Message> {
    let (Some(search), Some(index)) = (state.search.as_ref(), state.index.as_ref()) else {
        state.search_message = "search results are no longer available".to_owned();
        return iced::Task::none();
    };
    let Some(hit) = search.hits.iter().find(|hit| hit.note.document == document) else {
        state.search_message = "that note is not in the current search results".to_owned();
        return iced::Task::none();
    };
    if hit.passages.len() >= hit.passages_total {
        return iced::Task::none();
    }
    let page = mneme_notes::search::passages_for(
        index,
        document,
        &search.query,
        hit.passages.len(),
        mneme_notes::search::SEARCH_LINE_PAGE_SIZE,
    );
    let title = hit.note.title.clone();
    match page {
        Ok(passages) if !passages.is_empty() => {
            if let Some(hit) = state.search.as_mut().and_then(|search| {
                search
                    .hits
                    .iter_mut()
                    .find(|hit| hit.note.document == document)
            }) {
                hit.passages.extend(passages);
            }
        }
        Ok(_) => {
            state.search_message = format!("could not load more recognized passages for {title}");
        }
        Err(refusal) => {
            state.search_message = format!(
                "could not load more recognized passages for {title}: {}",
                refusal.reason()
            );
        }
    }
    iced::Task::none()
}

pub(in crate::shell::desktop) fn handle_more_search_lines(
    state: &mut State,
    document: mneme_core::RecordId,
) -> iced::Task<Message> {
    let Some(search) = state.search.as_ref() else {
        state.search_message = "search results are no longer available".to_owned();
        return iced::Task::none();
    };
    let Some(index) = state.index.as_ref() else {
        state.search_message = "search index is no longer available".to_owned();
        return iced::Task::none();
    };
    let Some(hit) = search.hits.iter().find(|hit| hit.note.document == document) else {
        state.search_message = "that note is not in the current search results".to_owned();
        return iced::Task::none();
    };
    if hit.lines.len() >= hit.lines_total {
        return iced::Task::none();
    }
    let query = search.query.clone();
    let offset = hit.lines.len();
    let title = hit.note.title.clone();
    let page = mneme_notes::search::lines_for(
        index,
        document,
        &query,
        offset,
        mneme_notes::search::SEARCH_LINE_PAGE_SIZE,
    );
    match page {
        Ok(lines) if !lines.is_empty() => {
            if let Some(hit) = state.search.as_mut().and_then(|search| {
                search
                    .hits
                    .iter_mut()
                    .find(|hit| hit.note.document == document)
            }) {
                hit.lines.extend(lines);
            }
        }
        Ok(_) => {
            state.search_message = format!("could not load more matching lines for {title}");
        }
        Err(refusal) => {
            state.search_message = format!(
                "could not load more matching lines for {}: {}",
                title,
                refusal.reason()
            );
        }
    }
    iced::Task::none()
}

pub(in crate::shell::desktop) fn handle_search_results_page(
    state: &mut State,
    forward: bool,
) -> iced::Task<Message> {
    let total = state.search.as_ref().map_or(0, |search| search.hits.len());
    let last_start = total.saturating_sub(1) / SEARCH_NOTE_PAGE_SIZE * SEARCH_NOTE_PAGE_SIZE;
    state.search_offset = if forward {
        state
            .search_offset
            .saturating_add(SEARCH_NOTE_PAGE_SIZE)
            .min(last_start)
    } else {
        state.search_offset.saturating_sub(SEARCH_NOTE_PAGE_SIZE)
    };
    scroll_sidebar_to_top(state)
}

pub(in crate::shell::desktop) fn handle_replacement_review_page(
    state: &mut State,
    forward: bool,
) -> iced::Task<Message> {
    let total = state
        .replacement_preview
        .as_ref()
        .map_or(0, |preview| preview.changes.len());
    let last_start =
        total.saturating_sub(1) / REPLACEMENT_REVIEW_PAGE_SIZE * REPLACEMENT_REVIEW_PAGE_SIZE;
    state.replacement_offset = if forward {
        state
            .replacement_offset
            .saturating_add(REPLACEMENT_REVIEW_PAGE_SIZE)
            .min(last_start)
    } else {
        state
            .replacement_offset
            .saturating_sub(REPLACEMENT_REVIEW_PAGE_SIZE)
    };
    scroll_sidebar_to_top(state)
}

pub(in crate::shell::desktop) fn handle_preview_replace(state: &mut State) -> iced::Task<Message> {
    let Some(search) = state.search.as_ref() else {
        state.replacement_message = "run Search before previewing a replacement".to_owned();
        return iced::Task::none();
    };
    let query = search.query.clone();
    if query != state.note_filter.trim() {
        state.replacement_message = "run Search again to refresh the current query".to_owned();
        return iced::Task::none();
    }
    if state.replacement_find.is_empty() {
        state.replacement_message = "enter the literal text to find".to_owned();
        return iced::Task::none();
    }
    state.replacement_preview = None;
    state.replacement_offset = 0;
    state.replacement_message = "building an exhaustive replacement review …".to_owned();
    let find = state.replacement_find.clone();
    let replacement = state.replacement_text.clone();
    let instruction =
        commands::CommandInstruction::Note(commands::NoteInstruction::PreviewReplace {
            query,
            find,
            replacement,
        });
    commands::begin_command(state, instruction)
}

pub(in crate::shell::desktop) fn handle_commit_replace(state: &mut State) -> iced::Task<Message> {
    let Some(preview) = state.replacement_preview.clone() else {
        state.replacement_message = "preview the replacement before committing it".to_owned();
        return iced::Task::none();
    };
    state.replacement_message = "committing all reviewed changes as one revision …".to_owned();
    commands::begin_command(
        state,
        commands::CommandInstruction::Note(commands::NoteInstruction::CommitReplace(preview)),
    )
}

pub(in crate::shell::desktop) fn open_search_line(
    state: &mut State,
    document: mneme_core::RecordId,
    line: usize,
) -> iced::Task<Message> {
    if state
        .controller
        .as_ref()
        .is_some_and(|controller| controller.state().document == document)
    {
        state.pending_search_line = None;
        if matches!(state.work.load_wait, LoadWait::Note(_)) {
            cancel_load(state);
            state.work.load_status.clear();
        }
        let line = line
            .saturating_sub(1)
            .min(state.editor.line_count().saturating_sub(1));
        state.editor.move_to(iced::widget::text_editor::Cursor {
            position: iced::widget::text_editor::Position { line, column: 0 },
            selection: None,
        });
        open_rendered_part(state);
        return focus_source_editor(state);
    }
    state.pending_search_line = Some((document, line));
    begin_note_load(state, document, open_announcement())
}
