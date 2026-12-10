//! Note properties, entity property editor, settings, and draft conflict controls.

use super::*;

/// The note's own properties: front matter fields or header attributes, each
/// editable in place, and a row to add one.
pub(super) fn note_properties_section(state: &State) -> iced::Element<'_, Message> {
    let mut section = iced::widget::column![
        iced::widget::text("Properties")
            .size(mneme_desktop::design::TEXT_MD)
            .font(bold_font())
    ]
    .spacing(mneme_desktop::design::SPACE_XS);
    if state.note_properties.is_empty() {
        section = section.push(
            iced::widget::text("This note has no properties yet.")
                .size(mneme_desktop::design::TEXT_SM)
                .style(mneme_desktop::design::faint_text),
        );
    }
    for property in &state.note_properties {
        section = section.push(note_property_row(state, property));
    }
    let add = iced::widget::row![
        iced::widget::text_input("name", &state.new_property_name)
            .on_input(|name| Message::Structured(navigation::Structured::NewPropertyName(name)))
            .style(mneme_desktop::design::text_input_style)
            .width(iced::Length::FillPortion(2)),
        iced::widget::text_input("value", &state.new_property_value)
            .on_input(|value| Message::Structured(navigation::Structured::NewPropertyValue(value)))
            .on_submit(Message::Structured(navigation::Structured::AddProperty))
            .style(mneme_desktop::design::text_input_style)
            .width(iced::Length::FillPortion(3)),
        iced::widget::button(iced::widget::text("Add").size(mneme_desktop::design::TEXT_SM))
            .padding([4, 9])
            .style(mneme_desktop::design::secondary_button)
            .on_press(Message::Structured(navigation::Structured::AddProperty)),
    ]
    .spacing(mneme_desktop::design::SPACE_XS)
    .align_y(iced::Alignment::Center);
    section.push(add).into()
}

/// One property: its name and kind, its value (a box for a checkbox) and a
/// remove button.
pub(super) fn note_property_row<'a>(
    state: &'a State,
    property: &'a mneme_notes::vault::properties::Property,
) -> iced::Element<'a, Message> {
    let kind = property_kind_name(property.kind);
    let type_label = property_type_label(state, property);
    let value = property_value_input(state, property);
    let name = property.name.clone();
    iced::widget::row![
        iced::widget::column![
            iced::widget::text(property.name.clone()).size(mneme_desktop::design::TEXT_SM),
            iced::widget::text(kind)
                .size(mneme_desktop::design::TEXT_XS)
                .style(mneme_desktop::design::faint_text),
            iced::widget::button(
                iced::widget::text(type_label).size(mneme_desktop::design::TEXT_XS),
            )
            .padding([1, 3])
            .style(mneme_desktop::design::ghost_button)
            .on_press(Message::Structured(
                navigation::Structured::CyclePropertyType(property.name.clone()),
            )),
        ]
        .width(iced::Length::Fixed(96.0)),
        value,
        iced::widget::button(iced::widget::text("×").size(mneme_desktop::design::TEXT_SM))
            .padding([2, 6])
            .style(mneme_desktop::design::ghost_button)
            .on_press(Message::Structured(navigation::Structured::RemoveProperty(
                name
            ))),
    ]
    .spacing(mneme_desktop::design::SPACE_XS)
    .align_y(iced::Alignment::Center)
    .into()
}

pub(super) fn property_kind_name(kind: mneme_notes::vault::properties::Kind) -> &'static str {
    match kind {
        mneme_notes::vault::properties::Kind::Text => "text",
        mneme_notes::vault::properties::Kind::Number => "number",
        mneme_notes::vault::properties::Kind::Date => "date",
        mneme_notes::vault::properties::Kind::Checkbox => "checkbox",
        mneme_notes::vault::properties::Kind::List => "list",
        mneme_notes::vault::properties::Kind::Link => "link",
    }
}

pub(super) fn property_type_label(
    state: &State,
    property: &mneme_notes::vault::properties::Property,
) -> String {
    let declared = state
        .property_types
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case(&property.name))
        .and_then(|(_, kind)| navigation::parse_property_kind(kind));
    declared.map_or_else(
        || format!("Inferred {}", property_kind_name(property.kind)),
        |kind| format!("Declared {}", navigation::kind_label(kind)),
    )
}

pub(super) fn property_value_input<'a>(
    state: &'a State,
    property: &'a mneme_notes::vault::properties::Property,
) -> iced::Element<'a, Message> {
    if property.kind == mneme_notes::vault::properties::Kind::Checkbox {
        checkbox_property_input(state, property)
    } else {
        text_property_input(state, property)
    }
}

pub(super) fn checkbox_property_input<'a>(
    state: &'a State,
    property: &'a mneme_notes::vault::properties::Property,
) -> iced::Element<'a, Message> {
    let document = state
        .controller
        .as_ref()
        .map(|controller| controller.state().document);
    let mut checkbox = iced::widget::checkbox(property.value == "true").size(14);
    if let Some(document) = document {
        let toggled = property.name.clone();
        checkbox = checkbox.on_toggle(move |is_checked| {
            Message::Structured(navigation::Structured::MoveCard {
                document,
                name: toggled.clone(),
                value: if is_checked { "true" } else { "false" }.to_owned(),
            })
        });
    }
    checkbox.into()
}

pub(super) fn text_property_input<'a>(
    state: &'a State,
    property: &'a mneme_notes::vault::properties::Property,
) -> iced::Element<'a, Message> {
    let typed = property.name.clone();
    let committed = property.name.clone();
    iced::widget::text_input(
        "",
        state
            .property_edits
            .get(&property.name)
            .map_or(property.value.as_str(), String::as_str),
    )
    .on_input(move |value| {
        Message::Structured(navigation::Structured::PropertyValue(typed.clone(), value))
    })
    .on_submit(Message::Structured(navigation::Structured::CommitProperty(
        committed,
    )))
    .style(mneme_desktop::design::text_input_style)
    .width(iced::Length::Fill)
    .into()
}

pub(super) fn properties_section(state: &State) -> iced::Element<'_, Message> {
    if state.controller.is_none() {
        return iced::widget::column![iced::widget::text("No note is open.").size(12)]
            .spacing(8)
            .into();
    }
    let mut content = iced::widget::column![
        note_properties_section(state),
        property_settings_section(state)
    ]
    .spacing(8);
    if let Some(metadata) = property_metadata_section(state) {
        content = content.push(metadata);
    }
    if let Some(values) = property_entity_values(state) {
        content = content.push(values);
    }
    content = content.push(property_edit_form(state));
    if let Some(selection) = property_selection_label(state) {
        content = content.push(selection);
    }
    content.into()
}

pub(super) fn property_settings_section(state: &State) -> iced::Element<'_, Message> {
    let Some(document) = state
        .controller
        .as_ref()
        .map(|controller| controller.state())
    else {
        return iced::widget::column![].into();
    };
    let is_archived = mneme_notes::linking::is_archived_path(&document.path);
    let mut content = iced::widget::column![
        iced::widget::text("Note settings")
            .size(mneme_desktop::design::TEXT_MD)
            .font(bold_font()),
        iced::widget::text("Title")
            .size(mneme_desktop::design::TEXT_SM)
            .style(mneme_desktop::design::muted_text),
        iced::widget::text_input("note title", &state.rename_title)
            .on_input(Message::RenameTitle)
            .style(mneme_desktop::design::text_input_style)
            .width(iced::Length::Fill),
        iced::widget::text("Path")
            .size(mneme_desktop::design::TEXT_SM)
            .style(mneme_desktop::design::muted_text),
        iced::widget::text_input(
            match open_note_format(state) {
                mneme_notes::Format::AsciiDoc => "notes/name.adoc",
                mneme_notes::Format::Markdown => "notes/name.md",
            },
            &state.rename_path
        )
        .on_input(Message::RenamePath)
        .style(mneme_desktop::design::text_input_style)
        .width(iced::Length::Fill),
        iced::widget::row![
            iced::widget::button("Rename")
                .padding([5, 10])
                .style(mneme_desktop::design::primary_button)
                .on_press(Message::RenameNote),
            if is_archived {
                iced::widget::button("Restore")
                    .padding([5, 10])
                    .style(mneme_desktop::design::primary_button)
                    .on_press(Message::RestoreNote)
            } else {
                iced::widget::button("Archive")
                    .padding([5, 10])
                    .style(mneme_desktop::design::secondary_button)
                    .on_press(Message::ArchiveNote)
            },
        ]
        .spacing(mneme_desktop::design::SPACE_XS),
    ]
    .spacing(8);
    if document.draft.is_some() {
        content = content.push(
            iced::widget::text("Save or discard the draft before renaming or archiving.")
                .size(mneme_desktop::design::TEXT_SM)
                .style(mneme_desktop::design::danger_text),
        );
        content = content.push(draft_controls(document));
    }
    if !state.settings_message.is_empty() {
        content = content.push(
            iced::widget::text(&state.settings_message)
                .size(mneme_desktop::design::TEXT_SM)
                .style(mneme_desktop::design::muted_text),
        );
    }
    content.into()
}

pub(super) fn property_metadata_section(state: &State) -> Option<iced::Element<'_, Message>> {
    let document = state
        .controller
        .as_ref()
        .map(|controller| controller.state())?;
    let mut content = iced::widget::column![].spacing(8);
    let source_title = document
        .source
        .lines()
        .next()
        .and_then(|line| line.strip_prefix("= "))
        .map(str::trim)
        .unwrap_or_default();
    let has_source_title = !source_title.is_empty() && source_title != document.title;
    if has_source_title {
        content = content.push(
            iced::widget::text(format!(
                "Source title line is \"= {source_title}\"; rename changes the note title, not source bytes."
            ))
            .size(mneme_desktop::design::TEXT_SM)
            .style(mneme_desktop::design::faint_text),
        );
    }
    let has_entity = document.entity.is_some();
    if let Some(entity) = document.entity {
        content = content.push(
            iced::widget::text(format!("Bound entity: {entity}"))
                .size(mneme_desktop::design::TEXT_SM)
                .style(mneme_desktop::design::muted_text),
        );
    }
    if has_source_title || has_entity {
        Some(content.into())
    } else {
        None
    }
}

pub(super) fn property_entity_values(state: &State) -> Option<iced::Element<'_, Message>> {
    let document = state
        .controller
        .as_ref()
        .map(|controller| controller.state())?;
    let entity = document
        .cached_rows
        .iter()
        .find(|entity| Some(entity.canonical) == document.entity)?;
    if entity.editable_properties.is_empty() {
        return None;
    }
    let mut values = iced::widget::column![].spacing(8);
    for property in &entity.editable_properties {
        values = values.push(engine::property_row(property));
    }
    Some(values.into())
}

pub(super) fn property_edit_form(state: &State) -> iced::Element<'_, Message> {
    let mut form = iced::widget::column![
        iced::widget::text("Property name")
            .size(mneme_desktop::design::TEXT_SM)
            .style(mneme_desktop::design::muted_text),
    ]
    .spacing(8);
    form = form.push(property_value_controls(state));
    if state.property_stale {
        form = form.push(
            iced::widget::text(
                "This form is stale: the document changed after it was loaded. Reopen the note to edit it.",
            )
            .size(mneme_desktop::design::TEXT_SM)
            .style(mneme_desktop::design::danger_text),
        );
    }
    let commit = iced::widget::button(
        iced::widget::container(iced::widget::text("Commit typed property"))
            .center_x(iced::Length::Fill),
    )
    .width(iced::Length::Fill)
    .padding([6, 10])
    .style(mneme_desktop::design::primary_button);
    if state.property_read_only || state.property_stale || state.property_selection.is_none() {
        form = form.push(commit.style(mneme_desktop::design::secondary_button));
    } else {
        form = form.push(commit.on_press(Message::CommitProperty));
    }
    form = form.push(
        iced::widget::button(
            iced::widget::container(iced::widget::text("Clear binding"))
                .center_x(iced::Length::Fill),
        )
        .width(iced::Length::Fill)
        .padding([6, 10])
        .style(mneme_desktop::design::secondary_button)
        .on_press(Message::ClearBinding),
    );
    form.into()
}

/// The editable or read-only name and value controls for the loaded property.
pub(super) fn property_value_controls(state: &State) -> iced::Element<'_, Message> {
    let mut form = iced::widget::column![].spacing(8);
    if state.property_read_only {
        // Unsupported typed values are inspectable, never editable as strings.
        form = form.push(
            iced::widget::text(state.property_name.clone())
                .size(mneme_desktop::design::TEXT_BODY)
                .style(mneme_desktop::design::muted_text),
        );
        form = form.push(
            iced::widget::text("Property value (read-only typed value)")
                .size(mneme_desktop::design::TEXT_SM)
                .style(mneme_desktop::design::muted_text),
        );
        form = form.push(
            iced::widget::text(state.property_value.clone())
                .size(mneme_desktop::design::TEXT_BODY)
                .style(mneme_desktop::design::muted_text),
        );
    } else {
        form = form.push(
            iced::widget::text_input("property name", &state.property_name)
                .id(FOCUS_PROPERTY_NAME)
                .on_input(Message::PropertyName)
                .style(mneme_desktop::design::text_input_style),
        );
        form = form.push(
            iced::widget::text("Property value (typed as the stored value)")
                .size(mneme_desktop::design::TEXT_SM)
                .style(mneme_desktop::design::muted_text),
        );
        form = form.push(
            iced::widget::text_input("typed value", &state.property_value)
                .id(FOCUS_PROPERTY_VALUE)
                .on_input(Message::PropertyValue)
                .style(mneme_desktop::design::text_input_style),
        );
    }
    form.into()
}

pub(super) fn property_selection_label(state: &State) -> Option<iced::Element<'_, Message>> {
    let selection = state.property_selection.as_ref()?;
    Some(
        iced::widget::text(mneme_desktop::model::views::runtime::selection_label(
            selection,
        ))
        .size(mneme_desktop::design::TEXT_XS)
        .style(mneme_desktop::design::faint_text)
        .into(),
    )
}

/// Explicit draft reconciliation: rebase, save as a copy, or discard.
pub(super) fn draft_controls(
    document: &mneme_desktop::model::views::runtime::DocumentState,
) -> iced::Element<'_, Message> {
    iced::widget::column![
        iced::widget::text(draft_behind_message(document))
            .size(mneme_desktop::design::TEXT_SM)
            .style(mneme_desktop::design::muted_text),
        draft_action_row(),
    ]
    .spacing(4)
    .into()
}

/// Say whether the draft is behind the committed revision.
pub(super) fn draft_behind_message(
    document: &mneme_desktop::model::views::runtime::DocumentState,
) -> String {
    if document.draft_base_is_behind() {
        format!(
            " The draft is behind revision {}; rebase it, save it as a copy, or discard it.",
            document.revision
        )
    } else {
        " The draft is based on the current committed revision.".to_owned()
    }
}

/// The three explicit draft reconciliation actions.
pub(super) fn draft_action_row() -> iced::widget::Row<'static, Message> {
    iced::widget::row![
        iced::widget::button("Rebase draft")
            .padding([5, 10])
            .style(mneme_desktop::design::secondary_button)
            .on_press(Message::RebaseDraft),
        iced::widget::button("Save as copy")
            .padding([5, 10])
            .style(mneme_desktop::design::secondary_button)
            .on_press(Message::SaveAsCopy),
        iced::widget::button("Discard draft")
            .padding([5, 10])
            .style(mneme_desktop::design::primary_button)
            .on_press(Message::DiscardDraft),
    ]
    .spacing(mneme_desktop::design::SPACE_XS)
}

/// The widest a hover card grows, in logical pixels.
pub(super) const GLANCE_CARD_WIDTH: f32 = 420.0;
/// The tallest a hover card's note text grows; longer notes are cut off at
/// the bottom, above the card's footer.
pub(super) const GLANCE_CARD_HEIGHT: f32 = 280.0;
