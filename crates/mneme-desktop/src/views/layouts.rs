//! Database view layouts: the editable table, list, gallery and calendar.

use super::*;

/// Render a title and editable property columns.
pub(super) fn table<'a>(
    state: &'a State,
    shown: &'a mneme_notes::listing::query::Shown,
    view: &mneme_notes::listing::query::View,
) -> iced::Element<'a, Message> {
    let mut table = iced::widget::column![table_header(shown)].spacing(2);
    for row in &shown.rows {
        table = table.push(table_row(state, row, &shown.columns, view));
    }
    table
        .push(
            iced::widget::text(view_count(
                shown.rows.len(),
                shown.total,
                shown.incomplete.as_deref(),
            ))
            .size(mneme_desktop::design::TEXT_XS)
            .style(mneme_desktop::design::faint_text),
        )
        .into()
}

fn table_header(shown: &mneme_notes::listing::query::Shown) -> iced::Element<'_, Message> {
    let mut header = iced::widget::row![
        iced::widget::container(
            iced::widget::text("Title")
                .size(mneme_desktop::design::TEXT_XS)
                .style(mneme_desktop::design::faint_text)
        )
        .width(iced::Length::FillPortion(2))
    ];
    for column in &shown.columns {
        header = header.push(
            iced::widget::container(
                iced::widget::text(column.clone())
                    .size(mneme_desktop::design::TEXT_XS)
                    .style(mneme_desktop::design::faint_text),
            )
            .width(iced::Length::FillPortion(1)),
        );
    }
    header.spacing(mneme_desktop::design::SPACE_SM).into()
}

fn table_row<'a>(
    state: &'a State,
    row: &'a mneme_notes::listing::query::Row,
    columns: &[String],
    view: &mneme_notes::listing::query::View,
) -> iced::Element<'a, Message> {
    let mut line = iced::widget::row![
        iced::widget::button(
            iced::widget::text(row.note.title.clone())
                .size(mneme_desktop::design::TEXT_SM)
                .wrapping(iced::widget::text::Wrapping::None)
        )
        .padding([2, 4])
        .width(iced::Length::FillPortion(2))
        .style(mneme_desktop::design::ghost_button)
        .on_press(Message::OpenNote(row.note.document))
    ]
    .spacing(mneme_desktop::design::SPACE_SM)
    .align_y(iced::Alignment::Center);
    for (column, value) in columns.iter().zip(&row.cells) {
        let is_computed = is_computed(view, column);
        line = line.push(if is_computed || is_reserved(column) {
            iced::widget::container(
                iced::widget::text(value.clone())
                    .size(mneme_desktop::design::TEXT_SM)
                    .wrapping(iced::widget::text::Wrapping::None),
            )
            .width(iced::Length::FillPortion(1))
            .clip(true)
            .into()
        } else {
            property_cell(state, row.note.document, column, value)
        });
    }
    line.into()
}

fn is_computed(view: &mneme_notes::listing::query::View, column: &str) -> bool {
    view.formulas
        .iter()
        .any(|formula| formula.name.eq_ignore_ascii_case(column))
        || view
            .rollups
            .iter()
            .any(|rollup| rollup.name.eq_ignore_ascii_case(column))
}

fn is_reserved(column: &str) -> bool {
    ["title", "path", "tags"]
        .iter()
        .any(|reserved| reserved.eq_ignore_ascii_case(column))
}

fn property_cell<'a>(
    state: &'a State,
    document: mneme_core::RecordId,
    column: &str,
    value: &str,
) -> iced::Element<'a, Message> {
    let key = (document, column.to_owned());
    let current = state
        .view_cell_edits
        .get(&key)
        .map_or(value, String::as_str);
    let typed = column.to_owned();
    let committed = column.to_owned();
    iced::widget::text_input("", current)
        .on_input(move |value| {
            Message::Structured(navigation::Structured::ViewCellValue(
                document,
                typed.clone(),
                value,
            ))
        })
        .on_submit(Message::Structured(navigation::Structured::CommitViewCell(
            document, committed,
        )))
        .style(mneme_desktop::design::text_input_style)
        .width(iced::Length::FillPortion(1))
        .into()
}

/// Render each note as one row with its visible properties.
pub(super) fn list<'a>(
    shown: &'a mneme_notes::listing::query::Shown,
) -> iced::Element<'a, Message> {
    let mut list = iced::widget::column![].spacing(mneme_desktop::design::SPACE_XS);
    for row in &shown.rows {
        let mut item = iced::widget::row![
            iced::widget::button(
                iced::widget::text(row.note.title.clone()).size(mneme_desktop::design::TEXT_SM)
            )
            .padding([2, 4])
            .style(mneme_desktop::design::ghost_button)
            .on_press(Message::OpenNote(row.note.document))
        ]
        .spacing(mneme_desktop::design::SPACE_SM)
        .align_y(iced::Alignment::Center);
        for (column, value) in shown.columns.iter().zip(&row.cells) {
            if !value.is_empty() {
                item = item.push(
                    iced::widget::text(format!("{column}: {value}"))
                        .size(mneme_desktop::design::TEXT_XS)
                        .style(mneme_desktop::design::faint_text),
                );
            }
        }
        list = list.push(item);
    }
    list.push(iced::widget::text(view_count(
        shown.rows.len(),
        shown.total,
        shown.incomplete.as_deref(),
    )))
    .into()
}

/// Render cover cards using images already retained by the pinned image reader.
pub(super) fn gallery<'a>(
    state: &'a State,
    shown: &'a mneme_notes::listing::query::Shown,
    cover_name: &str,
) -> iced::Element<'a, Message> {
    let mut gallery = iced::widget::column![].spacing(mneme_desktop::design::SPACE_SM);
    for chunk in shown.rows.chunks(3) {
        let mut line = iced::widget::row![].spacing(mneme_desktop::design::SPACE_SM);
        for row in chunk {
            line = line.push(gallery_card(state, row, &shown.columns, cover_name));
        }
        gallery = gallery.push(line);
    }
    gallery
        .push(iced::widget::text(view_count(
            shown.rows.len(),
            shown.total,
            shown.incomplete.as_deref(),
        )))
        .into()
}

fn gallery_card<'a>(
    state: &'a State,
    row: &'a mneme_notes::listing::query::Row,
    columns: &'a [String],
    cover_name: &str,
) -> iced::Element<'a, Message> {
    let cover: iced::Element<'a, Message> = match row.cover.as_deref() {
        Some(target) if !target.is_empty() => gallery_cover(state, target),
        Some(_) | None => iced::widget::text(format!("Missing image: {cover_name}"))
            .size(mneme_desktop::design::TEXT_XS)
            .style(mneme_desktop::design::muted_text)
            .into(),
    };
    let mut card = iced::widget::column![
        cover,
        iced::widget::button(
            iced::widget::text(row.note.title.clone()).size(mneme_desktop::design::TEXT_SM)
        )
        .padding([2, 4])
        .style(mneme_desktop::design::ghost_button)
        .on_press(Message::OpenNote(row.note.document)),
    ]
    .spacing(mneme_desktop::design::SPACE_XS);
    for (column, value) in columns.iter().zip(&row.cells) {
        if !value.is_empty() {
            card = card.push(
                iced::widget::text(format!("{column}: {value}"))
                    .size(mneme_desktop::design::TEXT_XS)
                    .style(mneme_desktop::design::faint_text),
            );
        }
    }
    iced::widget::container(card)
        .width(iced::Length::FillPortion(1))
        .height(iced::Length::Fixed(220.0))
        .padding(mneme_desktop::design::SPACE_SM)
        .style(mneme_desktop::design::card)
        .into()
}

fn gallery_cover<'a>(state: &'a State, target: &'a str) -> iced::Element<'a, Message> {
    let pin = mneme_doc::images::parse_target(target)
        .ok()
        .filter(|pin| mneme_doc::images::target(*pin) == target);
    match pin.and_then(|_| state.attachments.cache.get(target)) {
        Some(PreviewImage::Ready { handle, .. }) => iced::widget::container(
            iced::widget::image(handle.clone())
                .width(iced::Length::Fill)
                .height(iced::Length::Fixed(140.0))
                .content_fit(iced::ContentFit::Contain),
        )
        .into(),
        Some(PreviewImage::Loading) => iced::widget::text(format!("Loading image: {target}"))
            .size(mneme_desktop::design::TEXT_XS)
            .style(mneme_desktop::design::muted_text)
            .into(),
        Some(PreviewImage::Unavailable) | None => {
            iced::widget::text(format!("Missing image: {target}"))
                .size(mneme_desktop::design::TEXT_XS)
                .style(mneme_desktop::design::muted_text)
                .into()
        }
    }
}

/// Render one bounded Monday-first month grid.
pub(super) fn calendar<'a>(
    shown: &'a mneme_notes::listing::query::Shown,
    month: String,
) -> iced::Element<'a, Message> {
    let mut calendar = iced::widget::column![
        iced::widget::text(month)
            .size(mneme_desktop::design::TEXT_SM)
            .font(bold_font()),
        iced::widget::row![
            iced::widget::text("Mon"),
            iced::widget::text("Tue"),
            iced::widget::text("Wed"),
            iced::widget::text("Thu"),
            iced::widget::text("Fri"),
            iced::widget::text("Sat"),
            iced::widget::text("Sun"),
        ]
        .spacing(mneme_desktop::design::SPACE_XS),
    ]
    .spacing(mneme_desktop::design::SPACE_XS);
    for week in shown.calendar.chunks(7) {
        let mut line = iced::widget::row![].spacing(mneme_desktop::design::SPACE_XS);
        for day in week {
            line = line.push(calendar_day(day));
        }
        calendar = calendar.push(line);
    }
    calendar
        .push(iced::widget::text(view_count(
            shown.total,
            shown.total,
            shown.incomplete.as_deref(),
        )))
        .into()
}

fn calendar_day(day: &mneme_notes::listing::query::CalendarDay) -> iced::Element<'_, Message> {
    let mut cell = iced::widget::column![
        iced::widget::text(
            day.day
                .map_or_else(String::new, |number| number.to_string())
        )
        .size(mneme_desktop::design::TEXT_XS)
        .font(bold_font())
    ]
    .spacing(2);
    for row in &day.rows {
        cell = cell.push(
            iced::widget::button(
                iced::widget::text(row.note.title.clone()).size(mneme_desktop::design::TEXT_XS),
            )
            .padding([1, 2])
            .style(mneme_desktop::design::ghost_button)
            .on_press(Message::OpenNote(row.note.document)),
        );
    }
    iced::widget::container(cell)
        .width(iced::Length::FillPortion(1))
        .height(iced::Length::Fixed(86.0))
        .padding(4)
        .style(mneme_desktop::design::raised_surface)
        .into()
}
