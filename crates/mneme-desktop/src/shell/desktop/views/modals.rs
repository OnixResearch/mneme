//! Modal overlays drawn above the desktop workspace shell.

use super::*;

/// The destination and optional site scope form drawn over the notes shell.
pub(in crate::shell::desktop) fn export_dialog(
    state: &State,
) -> Option<iced::Element<'_, Message>> {
    let form = state.export_form.as_ref()?;
    let (title, has_selection) = match form.kind {
        ExportKind::NoteHtml => ("Export note as HTML", false),
        ExportKind::NotePdf => ("Export note as PDF", false),
        ExportKind::Site => ("Export a static site", true),
    };
    let destination =
        iced::widget::text_input("Destination directory (must be empty)", &form.destination)
            .id(EXPORT_DESTINATION)
            .on_input(Message::ExportDestination)
            .on_submit(Message::RunExport)
            .style(mneme_desktop::design::text_input_style);
    let mut fields = iced::widget::column![destination].spacing(mneme_desktop::design::SPACE_SM);
    if has_selection {
        fields = fields.push(
            iced::widget::text_input(
                "Folder path or #tag (blank means vault root)",
                &form.selection,
            )
            .on_input(Message::ExportSelection)
            .style(mneme_desktop::design::text_input_style),
        );
    }
    let mut buttons = iced::widget::row![
        iced::widget::button("Export")
            .padding([6, 12])
            .style(mneme_desktop::design::primary_button)
            .on_press_maybe((!form.is_running).then_some(Message::RunExport)),
        iced::widget::button("Cancel")
            .padding([6, 12])
            .style(mneme_desktop::design::secondary_button)
            .on_press(Message::CancelExport),
    ]
    .spacing(mneme_desktop::design::SPACE_SM);
    if form.is_running {
        buttons = buttons.push(iced::widget::text("Writing…"));
    }
    let card = iced::widget::container(
        iced::widget::column![
            iced::widget::text(title)
                .size(mneme_desktop::design::TEXT_LG)
                .font(bold_font()),
            fields,
            iced::widget::text(form.message.clone())
                .size(mneme_desktop::design::TEXT_SM)
                .style(mneme_desktop::design::muted_text),
            buttons,
        ]
        .spacing(mneme_desktop::design::SPACE_MD)
        .padding(mneme_desktop::design::SPACE_LG),
    )
    .width(iced::Length::Fixed(560.0))
    .style(mneme_desktop::design::raised_surface);
    let backdrop = iced::widget::mouse_area(
        iced::widget::container(iced::widget::space())
            .width(iced::Length::Fill)
            .height(iced::Length::Fill),
    )
    .on_press(Message::CancelExport);
    let placed = iced::widget::container(iced::widget::opaque(card))
        .center_x(iced::Length::Fill)
        .center_y(iced::Length::Fill);
    Some(iced::widget::stack![backdrop, placed].into())
}
