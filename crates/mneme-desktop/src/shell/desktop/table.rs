//! Desktop table navigation and cell editing.

use super::*;

pub(super) fn filter(state: &mut State, text: String) -> iced::Task<Message> {
    let was_empty = state.table_filter.trim().is_empty();
    state.table_filter = text;
    state.table_offset = 0;
    state.table_selection = None;
    // A keystroke must not re-read the workspace: applying the filter is an
    // explicit submit. It still supersedes a running reload, so a page read for
    // the previous filter text is discarded instead of overwriting the field
    // the user is typing in (DesktopAudit-10).
    cancel_pending_panels(state);
    // Clearing the filter restores the full page at once.
    if state.table_filter.trim().is_empty() && !was_empty {
        return begin_panel_load(state, PanelScope::Table);
    }
    state.table_message = "filter edited; press Enter or Apply filter to reload".to_owned();
    iced::Task::none()
}

pub(super) fn sort(state: &mut State, column: String) -> iced::Task<Message> {
    state.table_sort = Some(match &state.table_sort {
        Some(sort) if sort.column == column => mneme_desktop::model::TableSort {
            column,
            descending: !sort.descending,
        },
        Some(_) | None => mneme_desktop::model::TableSort {
            column,
            descending: false,
        },
    });
    state.table_offset = 0;
    state.table_selection = None;
    begin_panel_load(state, PanelScope::Table)
}

pub(super) fn previous(state: &mut State) -> iced::Task<Message> {
    state.table_offset = state.table_offset.saturating_sub(state.table_limit);
    state.table_selection = None;
    begin_panel_load(state, PanelScope::Table)
}

pub(super) fn next(state: &mut State) -> iced::Task<Message> {
    if let Some(page) = state.table.as_ref()
        && page.rows.len() < page.total_matching.saturating_sub(page.offset)
    {
        state.table_offset = state.table_offset.saturating_add(page.limit);
        state.table_selection = None;
        return begin_panel_load(state, PanelScope::Table);
    }
    iced::Task::none()
}

pub(super) fn select_cell(state: &mut State, row: mneme_core::RecordId, column: String) {
    state.table_selection = Some((row, column.clone()));
    state.table_value.clear();
    if let Some(cell) = state
        .table
        .as_ref()
        .and_then(|page| page.cell(row, &column))
        .cloned()
    {
        state.table_message = if cell.mapping.is_some() {
            state.table_value = cell.display;
            "authored cell selected; edit the typed cell value".to_owned()
        } else {
            cell.explanation
                .unwrap_or_else(|| "cell is read-only".to_owned())
        };
    }
}

pub(super) fn commit_cell(state: &mut State) -> Option<iced::Task<Message>> {
    let Some(page) = state.table.clone() else {
        state.table_message = "no table page is loaded".to_owned();
        return Some(iced::Task::none());
    };
    let Some((row, column)) = state.table_selection.clone() else {
        state.table_message = "select a table cell first".to_owned();
        return Some(iced::Task::none());
    };
    let value = match page.cell(row, &column) {
        Some(cell) => match cell.value_from_text(&state.table_value) {
            Ok(value) => value,
            Err(error) => {
                state.table_message = error.to_string();
                return Some(iced::Task::none());
            }
        },
        None => {
            state.table_message = "selected cell is not on this page".to_owned();
            return Some(iced::Task::none());
        }
    };
    Some(commands::begin_command(
        state,
        commands::CommandInstruction::Document(commands::DocumentInstruction::EditTableCell {
            page: Box::new(page),
            row,
            column,
            value,
        }),
    ))
}
