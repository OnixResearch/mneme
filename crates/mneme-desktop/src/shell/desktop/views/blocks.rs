//! Rendered note blocks: Datalog queries, dynamic views, boards, embeds, audio, and images.

use super::*;

/// One rendered block, with the hover card of a link in it once the pointer
/// has rested on that link.
pub(super) fn preview_block<'a>(
    state: &'a State,
    block: &'a mneme_desktop::preview::Block,
) -> iced::Element<'a, Message> {
    with_glance(state, block, block_element(state, block))
}

/// One block of the open note: a Markdown list edits as an outline, every
/// other block renders as its preview.
pub(super) fn note_block<'a>(
    state: &'a State,
    block: &'a mneme_desktop::preview::Block,
) -> iced::Element<'a, Message> {
    if let mneme_desktop::preview::Block::List { kind, items } = block
        && open_note_format(state) == mneme_notes::Format::Markdown
    {
        return with_glance(
            state,
            block,
            editing::outliner::list(state, *kind, items, 0),
        );
    }
    preview_block(state, block)
}

/// `element` for `block`, with the hover card of a link in it once the
/// pointer has rested on that link.
pub(super) fn with_glance<'a>(
    state: &'a State,
    block: &'a mneme_desktop::preview::Block,
    element: iced::Element<'a, Message>,
) -> iced::Element<'a, Message> {
    if !block.has_wiki_link() {
        return element;
    }
    let card = match state.navigation.glancing.card() {
        Some((navigation::Glance::Link(target), card)) if block.links_to(target) => {
            Some(glance_card(state, card))
        }
        Some(_) | None => None,
    };
    hover_card(element, card)
}

pub(in crate::shell::desktop) fn block_element<'a>(
    state: &'a State,
    block: &'a mneme_desktop::preview::Block,
) -> iced::Element<'a, Message> {
    match mneme_desktop::preview::view::block(block) {
        Ok(element) => element,
        Err(mneme_desktop::preview::view::ShellBlock::Image {
            target,
            is_pinned,
            caption,
        }) => {
            if let Ok(capture) = mneme_desktop::model::media::ink::parse_target(target) {
                iced::widget::button(iced::widget::text(format!("{caption} · editable ink")))
                    .on_press(Message::Ink(editing::ink::Event::Open {
                        capture,
                        location: None,
                    }))
                    .style(mneme_desktop::design::secondary_button)
                    .into()
            } else if mneme_notes::linking::media::is_audio_target(target) {
                preview_audio(caption)
            } else if mneme_notes::linking::media::is_pages_target(target) {
                pages::embed(state, target, caption)
            } else {
                preview_image(state, target, is_pinned, caption)
            }
        }
        Err(mneme_desktop::preview::view::ShellBlock::Embed(target)) => embed_block(state, target),
        Err(mneme_desktop::preview::view::ShellBlock::View(definition)) => {
            view_block(state, definition)
        }
        Err(mneme_desktop::preview::view::ShellBlock::Query(key)) => {
            datalog_query_block(state, key)
        }
    }
}

/// Honest empty-row message for an inline `[mneme-query]` outcome.
///
/// Never claims `"No matching rows."` when execution was non-exhaustive,
/// truncated, or did not establish absence.
pub(in crate::shell::desktop) fn datalog_empty_rows_message(
    outcome: &mneme_doc::datalog::QueryOutcome,
) -> &'static str {
    if outcome.exhaustive && outcome.absence_established && !outcome.truncated {
        "No matching rows."
    } else {
        "No matching rows found within budget (incomplete/non-exhaustive — absence not established)"
    }
}

/// Coverage and honesty status pills shown for an inline `[mneme-query]` outcome.
pub(in crate::shell::desktop) fn datalog_status_pills(
    outcome: &mneme_doc::datalog::QueryOutcome,
) -> Vec<(&'static str, mneme_desktop::design::Role)> {
    let mut pills = Vec::with_capacity(3);
    pills.push(datalog_status_pill(outcome));
    if outcome.truncated
        && (!outcome.exhaustive || outcome.status == mneme_datalog::ExecutionStatus::Failed)
    {
        pills.push(("Truncated", mneme_desktop::design::Role::Warning));
    }
    if outcome.absence_established {
        pills.push(("Absence established", mneme_desktop::design::Role::Neutral));
    } else {
        pills.push((
            "Absence not established",
            mneme_desktop::design::Role::Warning,
        ));
    }
    pills
}

/// The completion-state pill of a query outcome.
pub(super) fn datalog_status_pill(
    outcome: &mneme_doc::datalog::QueryOutcome,
) -> (&'static str, mneme_desktop::design::Role) {
    if outcome.status == mneme_datalog::ExecutionStatus::Failed {
        ("Failed", mneme_desktop::design::Role::Danger)
    } else if !outcome.exhaustive {
        (
            "Partial / Non-exhaustive",
            mneme_desktop::design::Role::Warning,
        )
    } else if outcome.truncated {
        ("Truncated", mneme_desktop::design::Role::Warning)
    } else {
        ("Complete", mneme_desktop::design::Role::Success)
    }
}

/// Explicit revision, work, and coverage diagnostics line for an inline query.
pub(in crate::shell::desktop) fn datalog_metadata_line(
    outcome: &mneme_doc::datalog::QueryOutcome,
) -> String {
    format!(
        "rev {} · work {} · exhaustive: {} · truncated: {} · absence established: {}",
        outcome.revision,
        outcome.work,
        if outcome.exhaustive { "yes" } else { "no" },
        if outcome.truncated { "yes" } else { "no" },
        if outcome.absence_established {
            "yes"
        } else {
            "no"
        },
    )
}

/// A bounded, read-only inline Datalog query block (`[mneme-query, ...]`).
pub(super) fn datalog_query_block<'a>(
    state: &'a State,
    key: &'a str,
) -> iced::Element<'a, Message> {
    let content: iced::Element<'a, Message> = match state.datalog_queries.get(key) {
        Some(outcome) => datalog_outcome(state, outcome),
        None => datalog_pending(state),
    };
    iced::widget::container(content)
        .padding(mneme_desktop::design::SPACE_SM)
        .width(iced::Length::Fill)
        .style(mneme_desktop::design::raised_surface)
        .into()
}

/// The block before its query has an outcome.
pub(super) fn datalog_pending(state: &State) -> iced::Element<'static, Message> {
    iced::widget::text(if state.datalog_preview.is_busy() {
        "Evaluating Datalog query …"
    } else {
        "The Datalog query runs once the workspace is loaded."
    })
    .size(mneme_desktop::design::TEXT_SM)
    .style(mneme_desktop::design::muted_text)
    .into()
}

/// One executed query block: status, metadata, diagnostics and rows.
pub(super) fn datalog_outcome<'a>(
    state: &'a State,
    outcome: &'a mneme_doc::datalog::QueryOutcome,
) -> iced::Element<'a, Message> {
    let mut column = datalog_outcome_header(outcome);
    if let Some(diagnostic) = &outcome.diagnostic {
        column = column.push(datalog_diagnostic_line(diagnostic));
    }
    datalog_rows(state, outcome, column).into()
}

/// The query's name, status pills and coverage metadata.
pub(super) fn datalog_outcome_header<'a>(
    outcome: &'a mneme_doc::datalog::QueryOutcome,
) -> iced::widget::Column<'a, Message> {
    iced::widget::column![
        iced::widget::row![
            iced::widget::text(format!(
                "Datalog: {} ({})",
                outcome.relation,
                outcome.status.name()
            ))
            .size(mneme_desktop::design::TEXT_SM)
            .font(bold_font())
            .style(mneme_desktop::design::muted_text),
            datalog_pills_row(outcome),
        ]
        .spacing(mneme_desktop::design::SPACE_SM)
        .align_y(iced::Alignment::Center)
        .wrap(),
        iced::widget::text(datalog_metadata_line(outcome))
            .size(mneme_desktop::design::TEXT_XS)
            .style(mneme_desktop::design::faint_text),
    ]
    .spacing(mneme_desktop::design::SPACE_XS)
}

/// The status pills as one wrapping row.
pub(super) fn datalog_pills_row(
    outcome: &mneme_doc::datalog::QueryOutcome,
) -> iced::Element<'static, Message> {
    let mut row = iced::widget::row![].spacing(mneme_desktop::design::SPACE_XS);
    for (label, role) in datalog_status_pills(outcome) {
        row = row.push(mneme_desktop::design::badge(label, role));
    }
    row.wrap().into()
}

/// The diagnostic line of a failed query.
pub(super) fn datalog_diagnostic_line(
    diagnostic: &mneme_doc::Diagnostic,
) -> iced::Element<'static, Message> {
    iced::widget::text(format!("{}: {}", diagnostic.code, diagnostic.message))
        .size(mneme_desktop::design::TEXT_SM)
        .style(mneme_desktop::design::danger_text)
        .into()
}

/// Append the query's empty notice or rows to `column`.
pub(super) fn datalog_rows<'a>(
    state: &'a State,
    outcome: &'a mneme_doc::datalog::QueryOutcome,
    column: iced::widget::Column<'a, Message>,
) -> iced::widget::Column<'a, Message> {
    if outcome.rows.is_empty() {
        return column.push(datalog_empty_rows(outcome));
    }
    match outcome.layout {
        mneme_doc::datalog::QueryLayout::Table => datalog_table_rows(state, outcome, column),
        mneme_doc::datalog::QueryLayout::List => datalog_list_rows(state, outcome, column),
    }
}

/// The honest empty-row notice or refusal explanation.
pub(super) fn datalog_empty_rows(
    outcome: &mneme_doc::datalog::QueryOutcome,
) -> iced::Element<'static, Message> {
    let is_honest_empty = outcome.exhaustive && outcome.absence_established && !outcome.truncated;
    iced::widget::text(datalog_empty_rows_message(outcome))
        .size(mneme_desktop::design::TEXT_SM)
        .style(if is_honest_empty {
            mneme_desktop::design::muted_text
        } else {
            mneme_desktop::design::danger_text
        })
        .into()
}

/// Append the table header and rows to `column`.
pub(super) fn datalog_table_rows<'a>(
    state: &'a State,
    outcome: &'a mneme_doc::datalog::QueryOutcome,
    mut column: iced::widget::Column<'a, Message>,
) -> iced::widget::Column<'a, Message> {
    if !outcome.columns.is_empty() {
        column = column.push(datalog_table_header(outcome));
    }
    for row in &outcome.rows {
        column = column.push(datalog_table_row(state, row));
    }
    column
}

/// The table's column headings.
pub(super) fn datalog_table_header(
    outcome: &mneme_doc::datalog::QueryOutcome,
) -> iced::Element<'_, Message> {
    let mut header = iced::widget::row![].spacing(mneme_desktop::design::SPACE_SM);
    for column in &outcome.columns {
        header = header.push(
            iced::widget::container(
                iced::widget::text(column.as_str())
                    .size(mneme_desktop::design::TEXT_SM)
                    .font(bold_font()),
            )
            .width(iced::Length::FillPortion(1)),
        );
    }
    header.into()
}

/// One table row, each cell in an equal-width column.
pub(super) fn datalog_table_row<'a>(
    state: &'a State,
    row: &'a [mneme_doc::datalog::QueryCell],
) -> iced::Element<'a, Message> {
    let mut line = iced::widget::row![].spacing(mneme_desktop::design::SPACE_SM);
    for cell in row {
        line = line.push(
            iced::widget::container(datalog_cell_element(state, cell))
                .width(iced::Length::FillPortion(1)),
        );
    }
    line.into()
}

/// Append the list rows to `column`.
pub(super) fn datalog_list_rows<'a>(
    state: &'a State,
    outcome: &'a mneme_doc::datalog::QueryOutcome,
    mut column: iced::widget::Column<'a, Message>,
) -> iced::widget::Column<'a, Message> {
    for row in &outcome.rows {
        column = column.push(datalog_list_row(state, row));
    }
    column
}

/// One list row, cells separated by a vertical bar.
pub(super) fn datalog_list_row<'a>(
    state: &'a State,
    row: &'a [mneme_doc::datalog::QueryCell],
) -> iced::Element<'a, Message> {
    let mut line = iced::widget::row![].spacing(mneme_desktop::design::SPACE_XS);
    for (index, cell) in row.iter().enumerate() {
        if index > 0 {
            line = line.push(
                iced::widget::text("|")
                    .size(mneme_desktop::design::TEXT_SM)
                    .style(mneme_desktop::design::muted_text),
            );
        }
        line = line.push(datalog_cell_element(state, cell));
    }
    line.into()
}

pub(super) fn datalog_cell_element<'a>(
    state: &'a State,
    cell: &'a mneme_doc::datalog::QueryCell,
) -> iced::Element<'a, Message> {
    let Some(document) = datalog_cell_target(state, cell) else {
        return iced::widget::text(cell.display.as_str())
            .size(mneme_desktop::design::TEXT_SM)
            .into();
    };
    iced::widget::button(
        iced::widget::text(cell.display.as_str()).size(mneme_desktop::design::TEXT_SM),
    )
    .style(mneme_desktop::design::ghost_button)
    .on_press(Message::OpenNote(document))
    .into()
}

/// The note a query cell opens, when it names an indexed note.
pub(super) fn datalog_cell_target(
    state: &State,
    cell: &mneme_doc::datalog::QueryCell,
) -> Option<mneme_core::RecordId> {
    cell.document_id.filter(|id| {
        state
            .index
            .as_ref()
            .is_some_and(|index| index.note(*id).is_some())
    })
}

/// A table or board view: its notes from the committed index, each opening
/// its note; a board's cards move between lanes.
pub(super) fn view_block<'a>(state: &'a State, definition: &'a str) -> iced::Element<'a, Message> {
    let content: iced::Element<'a, Message> = match state.views.get(definition) {
        Some(Ok(shown)) => match mneme_notes::listing::query::parse(definition) {
            Ok(view) => match view.layout {
                mneme_notes::listing::query::Layout::Table => layouts::table(state, shown, &view),
                mneme_notes::listing::query::Layout::Board => {
                    board(shown, view.group.unwrap_or_default())
                }
                mneme_notes::listing::query::Layout::Tasks => {
                    task_view(state, shown, view.group.as_deref())
                }
                mneme_notes::listing::query::Layout::List => layouts::list(shown),
                mneme_notes::listing::query::Layout::Gallery => {
                    layouts::gallery(state, shown, view.cover.as_deref().unwrap_or("cover"))
                }
                mneme_notes::listing::query::Layout::Calendar => {
                    layouts::calendar(shown, view.month.unwrap_or_default())
                }
                mneme_notes::listing::query::Layout::Plugin => {
                    plugins::laid_view(state, definition)
                }
            },
            Err(error) => iced::widget::text(format!("This view cannot be read: {error}"))
                .size(mneme_desktop::design::TEXT_SM)
                .style(mneme_desktop::design::danger_text)
                .into(),
        },
        Some(Err(error)) => iced::widget::text(format!("This view cannot be read: {error}"))
            .size(mneme_desktop::design::TEXT_SM)
            .style(mneme_desktop::design::danger_text)
            .into(),
        None => iced::widget::text("The view runs once the notes are indexed.")
            .size(mneme_desktop::design::TEXT_SM)
            .style(mneme_desktop::design::muted_text)
            .into(),
    };
    iced::widget::container(content)
        .padding(mneme_desktop::design::SPACE_SM)
        .width(iced::Length::Fill)
        .style(mneme_desktop::design::raised_surface)
        .into()
}

/// A task list, or open tasks grouped into an agenda.
pub(super) fn task_view<'a>(
    state: &'a State,
    shown: &'a mneme_notes::listing::query::Shown,
    group: Option<&str>,
) -> iced::Element<'a, Message> {
    if group.is_some_and(|value| value.eq_ignore_ascii_case("agenda")) {
        let Some(today) = state.local_today.as_deref() else {
            return iced::widget::text("The agenda needs the system's local date.")
                .size(mneme_desktop::design::TEXT_SM)
                .style(mneme_desktop::design::danger_text)
                .into();
        };
        return match mneme_notes::listing::query::agenda(&shown.tasks, today) {
            Ok(groups) => task_agenda(state, &groups),
            Err(error) => iced::widget::text(error)
                .size(mneme_desktop::design::TEXT_SM)
                .style(mneme_desktop::design::danger_text)
                .into(),
        };
    }
    let mut list = iced::widget::column![task_header()].spacing(mneme_desktop::design::SPACE_XS);
    for row in &shown.tasks {
        list = list.push(task_line(state, row));
    }
    list = list.push(
        iced::widget::text(task_count(
            shown.tasks.len(),
            shown.total,
            shown.incomplete.as_deref(),
        ))
        .size(mneme_desktop::design::TEXT_XS)
        .style(mneme_desktop::design::faint_text),
    );
    list.into()
}

pub(super) fn task_agenda<'a>(
    state: &'a State,
    groups: &[mneme_notes::listing::query::AgendaGroup],
) -> iced::Element<'a, Message> {
    let mut list = iced::widget::column![].spacing(mneme_desktop::design::SPACE_SM);
    for group in groups {
        list = list.push(
            iced::widget::text(format!("{} · {}", group.kind.label(), group.items.len()))
                .size(mneme_desktop::design::TEXT_SM)
                .font(bold_font()),
        );
        if group.items.is_empty() {
            list = list.push(
                iced::widget::text("No tasks")
                    .size(mneme_desktop::design::TEXT_XS)
                    .style(mneme_desktop::design::faint_text),
            );
        }
        for row in &group.items {
            list = list.push(task_line(state, row));
        }
    }
    list.into()
}

pub(super) fn task_header() -> iced::Element<'static, Message> {
    iced::widget::row![
        iced::widget::container(iced::widget::text("Task").size(mneme_desktop::design::TEXT_XS))
            .width(iced::Length::FillPortion(4)),
        iced::widget::container(iced::widget::text("Note").size(mneme_desktop::design::TEXT_XS))
            .width(iced::Length::FillPortion(2)),
        iced::widget::container(iced::widget::text("Status").size(mneme_desktop::design::TEXT_XS))
            .width(iced::Length::FillPortion(1)),
        iced::widget::container(iced::widget::text("Dates").size(mneme_desktop::design::TEXT_XS))
            .width(iced::Length::FillPortion(3)),
    ]
    .spacing(mneme_desktop::design::SPACE_XS)
    .into()
}

pub(super) fn task_line<'a>(
    state: &'a State,
    row: &mneme_notes::listing::query::TaskRow,
) -> iced::Element<'a, Message> {
    let task = row.clone();
    let checkbox = iced::widget::checkbox(row.item.is_done)
        .on_toggle(move |_| Message::Structured(navigation::Structured::ToggleTask(task.clone())))
        .size(14);
    let note = glance_area(
        state,
        iced::widget::button(
            iced::widget::text(row.note.title.clone()).size(mneme_desktop::design::TEXT_SM),
        )
        .padding([2, 4])
        .style(mneme_desktop::design::ghost_button)
        .on_press(Message::OpenNote(row.note.document)),
        navigation::Glance::Note(row.note.document),
    );
    let status = if row.item.is_done { "Done" } else { "Open" };
    iced::widget::row![
        iced::widget::container(checkbox).width(iced::Length::FillPortion(1)),
        iced::widget::container(
            iced::widget::text(row.item.text.clone())
                .size(mneme_desktop::design::TEXT_SM)
                .wrapping(iced::widget::text::Wrapping::Word),
        )
        .width(iced::Length::FillPortion(3)),
        iced::widget::container(note).width(iced::Length::FillPortion(2)),
        iced::widget::container(iced::widget::text(status).size(mneme_desktop::design::TEXT_XS))
            .width(iced::Length::FillPortion(1)),
        iced::widget::container(
            iced::widget::text(task_dates(&row.item))
                .size(mneme_desktop::design::TEXT_XS)
                .wrapping(iced::widget::text::Wrapping::Word),
        )
        .width(iced::Length::FillPortion(3)),
    ]
    .spacing(mneme_desktop::design::SPACE_XS)
    .align_y(iced::Alignment::Center)
    .into()
}

pub(super) fn task_dates(item: &mneme_notes::editing::tasks::Item) -> String {
    let mut dates = Vec::with_capacity(4);
    if let Some(date) = &item.due {
        dates.push(format!("Due {date}"));
    }
    if let Some(date) = &item.scheduled {
        dates.push(format!("Scheduled {date}"));
    }
    if let Some(date) = &item.start {
        dates.push(format!("Start {date}"));
    }
    if let Some(date) = &item.done {
        dates.push(format!("Done {date}"));
    }
    dates.join(" · ")
}

pub(super) fn matched_count(
    shown: usize,
    total: usize,
    singular: &str,
    plural: &str,
    incomplete: Option<&str>,
) -> String {
    let count = match (shown, total) {
        (_, 0) => format!("No {plural} match this view."),
        (1, 1) => format!("1 {singular}"),
        (shown, total) if shown == total => format!("{total} {plural}"),
        (shown, total) => format!("Showing {shown} of {total} {plural}"),
    };
    match incomplete {
        Some(reason) => format!("{count} · incomplete: {reason}"),
        None => count,
    }
}

pub(super) fn task_count(shown: usize, total: usize, incomplete: Option<&str>) -> String {
    matched_count(shown, total, "task", "tasks", incomplete)
}

/// How many notes a view shows of how many matched.
pub(super) fn view_count(shown_rows: usize, total: usize, incomplete: Option<&str>) -> String {
    matched_count(shown_rows, total, "note", "notes", incomplete)
}

/// A board: one lane per value of `group`, cards that open their note and
/// move to the neighbouring lane.
pub(super) fn board(
    shown: &mneme_notes::listing::query::Shown,
    group: String,
) -> iced::Element<'_, Message> {
    let values: Vec<&str> = shown.lanes.iter().map(|lane| lane.value.as_str()).collect();
    let mut lanes = iced::widget::row![].spacing(mneme_desktop::design::SPACE_SM);
    for (position, lane) in shown.lanes.iter().enumerate() {
        let title = if lane.value.is_empty() {
            format!("No {group} · {}", lane.rows.len())
        } else {
            format!("{} · {}", lane.value, lane.rows.len())
        };
        let mut column = iced::widget::column![
            iced::widget::text(title)
                .size(mneme_desktop::design::TEXT_SM)
                .font(bold_font())
        ]
        .spacing(mneme_desktop::design::SPACE_XS)
        .width(iced::Length::Fixed(210.0));
        let neighbour = |offset: isize| {
            position
                .checked_add_signed(offset)
                .and_then(|other| values.get(other).copied())
        };
        for row in &lane.rows {
            column = column.push(board_card(shown, row, &group, neighbour(-1), neighbour(1)));
        }
        lanes = lanes.push(column);
    }
    iced::widget::column![
        iced::widget::scrollable(lanes)
            .direction(iced::widget::scrollable::Direction::Horizontal(
                iced::widget::scrollable::Scrollbar::new()
                    .width(4)
                    .scroller_width(4),
            ))
            .style(mneme_desktop::design::scrollable_style),
        iced::widget::text(view_count(
            shown.lanes.iter().map(|lane| lane.rows.len()).sum(),
            shown.total,
            shown.incomplete.as_deref(),
        ))
        .size(mneme_desktop::design::TEXT_XS)
        .style(mneme_desktop::design::faint_text),
    ]
    .spacing(mneme_desktop::design::SPACE_XS)
    .into()
}

/// One board card: the note's title, its column values and move buttons.
pub(super) fn board_card<'a>(
    shown: &'a mneme_notes::listing::query::Shown,
    row: &'a mneme_notes::listing::query::Row,
    group: &str,
    previous: Option<&str>,
    next: Option<&str>,
) -> iced::Element<'a, Message> {
    let mut card = iced::widget::column![
        iced::widget::button(
            iced::widget::text(row.note.title.clone()).size(mneme_desktop::design::TEXT_SM)
        )
        .padding([2, 4])
        .width(iced::Length::Fill)
        .style(mneme_desktop::design::ghost_button)
        .on_press(Message::OpenNote(row.note.document))
    ]
    .spacing(2);
    for (column, value) in shown.columns.iter().zip(&row.cells) {
        if !value.is_empty() {
            card = card.push(
                iced::widget::text(format!("{column}: {value}"))
                    .size(mneme_desktop::design::TEXT_XS)
                    .style(mneme_desktop::design::faint_text),
            );
        }
    }
    let mover = |label: &'static str, value: Option<&str>| {
        iced::widget::button(iced::widget::text(label).size(mneme_desktop::design::TEXT_XS))
            .padding([1, 6])
            .style(mneme_desktop::design::ghost_button)
            .on_press_maybe(value.map(|value| {
                Message::Structured(navigation::Structured::MoveCard {
                    document: row.note.document,
                    name: group.to_owned(),
                    value: value.to_owned(),
                })
            }))
    };
    card = card.push(iced::widget::row![mover("◀", previous), mover("▶", next)].spacing(2));
    iced::widget::container(card)
        .padding(mneme_desktop::design::SPACE_XS)
        .width(iced::Length::Fill)
        .style(mneme_desktop::design::card)
        .into()
}

/// An embedded note or section, framed, with a link to open it. Embeds inside
/// it are shown as links, so a note that embeds itself cannot recurse.
pub(super) fn embed_block<'a>(state: &'a State, target: &'a str) -> iced::Element<'a, Message> {
    let mut content = iced::widget::column![].spacing(mneme_desktop::design::SPACE_SM);
    match state.embeds.get(target) {
        Some(mneme_desktop::preview::transclusion::Embedded::Note { title, blocks }) => {
            content = content.push(
                iced::widget::button(
                    iced::widget::text(format!("↳ {title}"))
                        .size(mneme_desktop::design::TEXT_SM)
                        .font(bold_font()),
                )
                .padding([2, 4])
                .style(mneme_desktop::design::ghost_button)
                .on_press(Message::OpenLink(target.to_owned())),
            );
            for block in blocks {
                content = content.push(match block {
                    mneme_desktop::preview::Block::Embed { target } => {
                        embed_link(target, "embedded note")
                    }
                    other => preview_block(state, other),
                });
            }
        }
        Some(mneme_desktop::preview::transclusion::Embedded::Missing(reason)) => {
            content = content.push(embed_link(target, reason));
        }
        None => content = content.push(embed_link(target, "embedded note loading")),
    }
    iced::widget::container(content)
        .padding(mneme_desktop::design::SPACE_SM)
        .width(iced::Length::Fill)
        .style(mneme_desktop::design::admonition)
        .into()
}

/// A one-line link to an embedded note that is not shown in place.
pub(super) fn embed_link<'a>(target: &'a str, reason: &str) -> iced::Element<'a, Message> {
    iced::widget::button(
        iced::widget::text(format!("{reason}: {target}"))
            .size(mneme_desktop::design::TEXT_SM)
            .style(mneme_desktop::design::muted_text),
    )
    .padding([2, 4])
    .style(mneme_desktop::design::ghost_button)
    .on_press(Message::OpenLink(target.to_owned()))
    .into()
}

/// An audio memo the note references. Its recognized text, playback and
/// corrections are in the Media tab.
pub(super) fn preview_audio<'a>(caption: &str) -> iced::Element<'a, Message> {
    let title = if caption.is_empty() {
        "Audio memo"
    } else {
        caption
    };
    iced::widget::container(
        iced::widget::row![
            iced::widget::column![
                iced::widget::text("Audio")
                    .size(mneme_desktop::design::TEXT_SM)
                    .style(mneme_desktop::design::muted_text),
                iced::widget::text(title.to_owned()).size(mneme_desktop::design::TEXT_BODY),
            ]
            .spacing(mneme_desktop::design::SPACE_XS)
            .width(iced::Length::Fill),
            iced::widget::button(
                iced::widget::text("Open in Media").size(mneme_desktop::design::TEXT_SM)
            )
            .padding([2, 6])
            .style(mneme_desktop::design::ghost_button)
            .on_press(Message::SetContextTab(ContextTab::Media)),
        ]
        .spacing(mneme_desktop::design::SPACE_SM)
        .align_y(iced::alignment::Vertical::Center),
    )
    .padding(mneme_desktop::design::SPACE_SM)
    .width(iced::Length::Fill)
    .style(mneme_desktop::design::raised_surface)
    .into()
}

pub(super) fn preview_image<'a>(
    state: &'a State,
    target: &str,
    is_pinned: bool,
    caption: &str,
) -> iced::Element<'a, Message> {
    let image = if is_pinned {
        state.attachments.cache.get(target)
    } else {
        None
    };
    let mut content = iced::widget::column![].spacing(mneme_desktop::design::SPACE_XS);
    match image {
        Some(PreviewImage::Ready { handle, .. }) => {
            content = content.push(
                iced::widget::container(
                    iced::widget::image(handle.clone())
                        .width(iced::Length::Fill)
                        .height(iced::Length::Shrink)
                        .content_fit(iced::ContentFit::Contain),
                )
                .width(iced::Length::Fill)
                .max_height(280.0),
            );
        }
        Some(PreviewImage::Loading) => {
            content = content.push(
                iced::widget::text("Loading pinned image …")
                    .size(mneme_desktop::design::TEXT_SM)
                    .style(mneme_desktop::design::muted_text),
            );
        }
        Some(PreviewImage::Unavailable) | None => {
            content = content.push(
                iced::widget::text("Image unavailable")
                    .size(mneme_desktop::design::TEXT_SM)
                    .style(mneme_desktop::design::danger_text),
            );
        }
    }
    if !caption.is_empty() {
        content = content.push(
            iced::widget::text(caption.to_owned())
                .size(mneme_desktop::design::TEXT_BODY)
                .style(mneme_desktop::design::muted_text),
        );
    }
    iced::widget::container(content)
        .padding(mneme_desktop::design::SPACE_SM)
        .width(iced::Length::Fill)
        .style(mneme_desktop::design::raised_surface)
        .into()
}
