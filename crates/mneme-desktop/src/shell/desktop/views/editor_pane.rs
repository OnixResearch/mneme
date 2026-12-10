//! Main note editor, rendered parts view, draft recovery, and empty-note pane.

use super::*;

pub(super) fn focused_editor_pane(state: &State) -> Option<iced::Element<'_, Message>> {
    if state.ink.is_open() {
        return Some(editing::ink::pane(state));
    }
    if state.research.is_open {
        return Some(super::research::pane(state));
    }
    if state.canvas.mode != CanvasMode::Closed {
        return Some(canvas_pane(state));
    }
    None
}

pub(super) fn note_pane(
    state: &State,
    layout: mneme_desktop::design::ShellLayout,
) -> iced::Element<'_, Message> {
    let mut content = iced::widget::column![].spacing(10);
    if let Some(document) = state
        .controller
        .as_ref()
        .map(|controller| controller.state())
    {
        content = content.push(note_heading(state, document, layout));
        if let Some(reason) = &document.unavailable {
            content = content.push(unavailable_note(reason));
        } else {
            content = content.push(note_editor_body(state, layout));
            if !document.diagnostics.is_empty() {
                content = content.push(
                    iced::widget::text(format!("Diagnostics: {}", document.diagnostics.join("; ")))
                        .size(mneme_desktop::design::TEXT_SM)
                        .style(mneme_desktop::design::danger_text),
                );
            }
        }
    } else {
        content = content.push(empty_note_content(state));
    }
    if state.controller.is_some() {
        content = content.push(
            iced::widget::row![
                iced::widget::text(footer(state))
                    .size(mneme_desktop::design::TEXT_SM)
                    .width(iced::Length::Fill)
                    .style(mneme_desktop::design::faint_text),
                note_revision(state),
            ]
            .spacing(mneme_desktop::design::SPACE_SM),
        );
    }
    iced::widget::container(content.padding(mneme_desktop::design::SPACE_LG))
        .width(iced::Length::Fill)
        .height(iced::Length::Fill)
        .style(mneme_desktop::design::card)
        .into()
}

/// The path, title, actions and draft state of the open note.
pub(super) fn note_heading<'a>(
    state: &'a State,
    document: &'a mneme_desktop::model::views::runtime::DocumentState,
    layout: mneme_desktop::design::ShellLayout,
) -> iced::Element<'a, Message> {
    // Back, forward and the tabs share the path's row, so they cost the
    // editor no height.
    let top: iced::Element<'a, Message> = if state.navigation.tabs.open().is_empty() {
        note_path(state)
    } else {
        iced::widget::row![navigation::tab_strip(state), note_path(state)]
            .spacing(mneme_desktop::design::SPACE_SM)
            .align_y(iced::Alignment::Center)
            .into()
    };
    let mut heading = iced::widget::column![top].spacing(10);
    heading = heading.push(
        iced::widget::text(document.title.clone())
            .size(mneme_desktop::design::TEXT_TITLE)
            .font(bold_font()),
    );
    heading = heading.push(active_note_actions(state));
    heading = heading.push(super::research::toolbar(state));
    heading = heading.extend(navigation::delete_confirmation(state));
    let is_attaching = state.navigation.is_attach_form_shown
        || !state.attachments.path.is_empty()
        || !state.attachments.message.is_empty();
    if document.unavailable.is_none() && is_attaching {
        heading = heading.push(image_attachment_controls(state, layout));
    }
    if let Some(recovery) = state.recovery.as_ref() {
        heading = heading.push(
            iced::widget::text(format!("Recovery: {recovery}"))
                .size(mneme_desktop::design::TEXT_SM)
                .style(mneme_desktop::design::danger_text),
        );
    }
    if let Some(draft) = document.draft.as_ref() {
        let behind = if document.draft_base_is_behind() {
            format!(" · behind revision {}", document.revision)
        } else {
            String::new()
        };
        heading = heading.push(
            iced::widget::text(format!(
                "Draft based on revision {}{behind}",
                draft.base_revision
            ))
            .size(mneme_desktop::design::TEXT_XS)
            .style(mneme_desktop::design::faint_text),
        );
    }
    heading.into()
}

pub(super) fn image_attachment_controls(
    state: &State,
    layout: mneme_desktop::design::ShellLayout,
) -> iced::Element<'_, Message> {
    let path = iced::widget::text_input("Local PNG/JPEG path", &state.attachments.path)
        .on_input(Message::ImagePath)
        .on_submit(Message::AttachImage)
        .style(mneme_desktop::design::text_input_style)
        .width(iced::Length::Fill);
    let caption = iced::widget::text_input("Caption", &state.attachments.caption)
        .on_input(Message::ImageCaption)
        .on_submit(Message::AttachImage)
        .style(mneme_desktop::design::text_input_style)
        .width(iced::Length::Fill);
    let attach = iced::widget::button("Attach image")
        .padding([6, 10])
        .style(mneme_desktop::design::secondary_button)
        .on_press(Message::AttachImage);
    let fields: iced::Element<'_, Message> = match layout {
        mneme_desktop::design::ShellLayout::Wide => iced::widget::row![
            path.width(iced::Length::FillPortion(3)),
            caption.width(iced::Length::FillPortion(2)),
            attach,
        ]
        .spacing(mneme_desktop::design::SPACE_SM)
        .align_y(iced::Alignment::Center)
        .into(),
        mneme_desktop::design::ShellLayout::Compact => iced::widget::column![
            path,
            iced::widget::row![caption, attach]
                .spacing(mneme_desktop::design::SPACE_SM)
                .align_y(iced::Alignment::Center),
        ]
        .spacing(mneme_desktop::design::SPACE_XS)
        .into(),
    };
    let mut controls = iced::widget::column![
        iced::widget::text("Attach a local image")
            .size(mneme_desktop::design::TEXT_SM)
            .style(mneme_desktop::design::muted_text),
        fields,
    ]
    .spacing(mneme_desktop::design::SPACE_XS);
    if !state.attachments.message.is_empty() {
        controls = controls.push(
            iced::widget::text(state.attachments.message.clone())
                .size(mneme_desktop::design::TEXT_XS)
                .style(mneme_desktop::design::muted_text),
        );
    }
    controls.into()
}

/// The suppression notice shown instead of the editor.
pub(super) fn unavailable_note(reason: &str) -> iced::Element<'_, Message> {
    iced::widget::column![
        iced::widget::text("Unavailable · current access and erasure policy suppress this view")
            .size(mneme_desktop::design::TEXT_MD)
            .style(mneme_desktop::design::danger_text),
        iced::widget::text(reason.to_owned())
            .size(mneme_desktop::design::TEXT_BASE)
            .style(mneme_desktop::design::muted_text),
        iced::widget::button("Refresh canonical")
            .style(mneme_desktop::design::secondary_button)
            .on_press(Message::Refresh),
    ]
    .spacing(10)
    .into()
}

/// The open note's path, beside its tabs.
pub(super) fn note_path(state: &State) -> iced::Element<'_, Message> {
    let Some(document) = state
        .controller
        .as_ref()
        .map(|controller| controller.state())
    else {
        return iced::widget::column![].into();
    };
    iced::widget::text(document.path.clone())
        .size(mneme_desktop::design::TEXT_SM)
        .style(mneme_desktop::design::muted_text)
        .into()
}

/// The revision and erasure generation the open note was read at, under it
/// (DesktopAudit-15).
pub(super) fn note_revision(state: &State) -> iced::Element<'_, Message> {
    let Some(document) = state
        .controller
        .as_ref()
        .map(|controller| controller.state())
    else {
        return iced::widget::column![].into();
    };
    iced::widget::text(format!(
        "revision {} · erasure generation {}",
        document.revision, document.generation
    ))
    .size(mneme_desktop::design::TEXT_XS)
    .style(mneme_desktop::design::faint_text)
    .into()
}

pub(super) fn active_note_actions(state: &State) -> iced::Element<'static, Message> {
    let document = state
        .controller
        .as_ref()
        .map(|controller| controller.state());
    let is_draft = document.is_some_and(|document| document.draft.is_some());
    let is_archived =
        document.is_some_and(|document| mneme_notes::linking::is_archived_path(&document.path));
    let mut actions = iced::widget::row![
        iced::widget::button("Save")
            .padding([6, 14])
            .style(mneme_desktop::design::primary_button)
            .on_press(Message::Save),
        iced::widget::button(match state.editing.writing {
            editing::Writing::Rendered => "Edit source",
            editing::Writing::Source => "Rendered view",
        })
        .padding([6, 12])
        .style(mneme_desktop::design::secondary_button)
        .on_press(Message::ToggleSource),
        iced::widget::button("Refresh")
            .padding([6, 12])
            .style(mneme_desktop::design::secondary_button)
            .on_press(Message::Refresh),
        iced::widget::button("Attach image…")
            .padding([6, 12])
            .style(mneme_desktop::design::secondary_button)
            .on_press(Message::Navigation(navigation::Action::ToggleAttachForm)),
        mneme_desktop::design::badge(
            if is_draft { "Unsaved" } else { "Saved" },
            if is_draft {
                mneme_desktop::design::Role::Warning
            } else {
                mneme_desktop::design::Role::Success
            },
        ),
    ]
    .spacing(mneme_desktop::design::SPACE_SM)
    .align_y(iced::Alignment::Center);
    if is_archived {
        actions = actions.push(mneme_desktop::design::badge(
            "ARCHIVED",
            mneme_desktop::design::Role::Neutral,
        ));
    }
    actions.extend(navigation::delete_button(state)).into()
}

pub(super) fn note_editor_body(
    state: &State,
    _layout: mneme_desktop::design::ShellLayout,
) -> iced::Element<'_, Message> {
    if state.editing.writing == editing::Writing::Rendered && !state.preview_limited {
        return rendered_body(state);
    }
    let format = open_note_format(state);
    let label = if state.preview_limited {
        format!(
            "Source · {} · larger than {} KiB, so it is not rendered",
            format.label(),
            mneme_desktop::preview::PREVIEW_SOURCE_LIMIT / 1024
        )
    } else {
        format!("Source · {}", format.label())
    };
    iced::widget::column![
        draft_recovery_section(state),
        iced::widget::text(label)
            .size(mneme_desktop::design::TEXT_SM)
            .style(mneme_desktop::design::muted_text),
        editing::feature_status(state),
        editing::find_bar(state),
        iced::widget::text_editor(&state.editor)
            .id(FOCUS_EDITOR)
            .placeholder(match format {
                mneme_notes::Format::AsciiDoc => "AsciiDoc source",
                mneme_notes::Format::Markdown => "Markdown source",
            })
            .wrapping(iced::widget::text::Wrapping::WordOrGlyph)
            .on_action(Message::Edit)
            .key_binding(editing::key_binding(
                state.editing.completion.is_some(),
                state.editing.vim,
            ))
            .highlight_with::<editing::SourceHighlighter>(
                editing::source_settings(state, format, &state.editor),
                editing::source_format,
            )
            .style(mneme_desktop::design::editor_style)
            .padding(10)
            .height(iced::Length::Fill),
        editing::completion_strip(state),
        editing::autosave_line(state),
    ]
    .spacing(mneme_desktop::design::SPACE_XS)
    .height(iced::Length::Fill)
    .into()
}

/// The rendered note: every part rendered except the one open as source.
pub(super) fn rendered_body(state: &State) -> iced::Element<'_, Message> {
    iced::widget::column![
        draft_recovery_section(state),
        editing::feature_status(state),
        editing::find_bar(state),
        // A click that no part takes, below the last one, opens the note's end.
        iced::widget::mouse_area(
            iced::widget::scrollable(
                iced::widget::container(rendered_parts(state))
                    .padding(iced::Padding::new(0.0).right(mneme_desktop::design::SPACE_MD))
            )
            .id(RENDERED_SCROLL)
            .style(mneme_desktop::design::scrollable_style)
            .height(iced::Length::Fill)
        )
        .on_press(Message::Editor(editing::EditorMessage::EditEnd))
        .interaction(iced::mouse::Interaction::Text),
        editing::completion_strip(state),
        editing::autosave_line(state),
    ]
    .spacing(mneme_desktop::design::SPACE_XS)
    .height(iced::Length::Fill)
    .into()
}

/// Whether a part is the note's leading title, which the pane's heading
/// already shows: the first part that renders anything, when it is one
/// top-level heading.
pub(super) fn is_title_part(
    state: &State,
    index: usize,
    part: &mneme_desktop::preview::Part,
) -> bool {
    let first = state
        .preview_parts
        .iter()
        .position(|candidate| !candidate.blocks.is_empty());
    first == Some(index)
        && matches!(
            state.preview.get(part.blocks.clone()),
            Some([mneme_desktop::preview::Block::Heading { level: 1, .. }])
        )
}

/// Every part of the open note in source order: rendered and clickable, the
/// open part as its source editor. Parts touch, so a click between two parts
/// opens one of them.
pub(in crate::shell::desktop) fn rendered_parts(state: &State) -> iced::Element<'_, Message> {
    if let Some(zoomed) = zoomed_parts(state) {
        return iced::widget::column![zoomed, end_of_note(state)].into();
    }
    let open = state.editing.active_part.as_ref();
    let mut column = iced::widget::column![];
    let mut is_open_shown = false;
    for (index, part) in state.preview_parts.iter().enumerate() {
        if let Some(open) = open
            && !is_open_shown
            && open.start <= part.lines.start
        {
            column = column.push(part_editor(state));
            is_open_shown = true;
            if *open == part.lines {
                continue;
            }
        }
        if is_title_part(state, index, part) {
            continue;
        }
        column = column.push(rendered_part(state, index, part));
    }
    if open.is_some() && !is_open_shown {
        column = column.push(part_editor(state));
    }
    column.push(end_of_note(state)).into()
}

/// The zoomed view of the open note: the zoomed item's trail and the item
/// with its children, or the open part's editor under the trail; `None`
/// when no zoom names an item of the note.
pub(super) fn zoomed_parts(state: &State) -> Option<iced::Element<'_, Message>> {
    let line = state.editing.zoom?;
    let is_item = mneme_notes::editing::outline::lists::item_at(&state.preview_source, line)
        .is_some_and(|item| item.line == line);
    if !is_item {
        return None;
    }
    if state.editing.active_part.is_some() {
        return Some(
            iced::widget::column![
                editing::outliner::breadcrumb(state, &state.preview_source, line),
                part_editor(state)
            ]
            .spacing(mneme_desktop::design::SPACE_SM)
            .into(),
        );
    }
    let part = state
        .preview_parts
        .iter()
        .position(|part| part.lines.contains(&line))?;
    let zoomed = editing::outliner::zoomed(state, line)?;
    Some(
        iced::widget::mouse_area(zoomed)
            .on_press(Message::Editor(editing::EditorMessage::EditPart(part)))
            .interaction(iced::mouse::Interaction::Text)
            .into(),
    )
}

/// One rendered part; a click opens its source. A part that renders nothing,
/// such as front matter or a comment, shows its source faintly.
pub(super) fn rendered_part<'a>(
    state: &'a State,
    index: usize,
    part: &'a mneme_desktop::preview::Part,
) -> iced::Element<'a, Message> {
    let blocks = state.preview.get(part.blocks.clone()).unwrap_or_default();
    let content: iced::Element<'a, Message> = if blocks.is_empty() {
        if part.is_hidden {
            iced::widget::space().into()
        } else {
            iced::widget::text(source_excerpt(state, &part.lines))
                .size(mneme_desktop::design::TEXT_SM)
                .font(monospace_font())
                .style(mneme_desktop::design::faint_text)
                .into()
        }
    } else {
        let mut rendered = iced::widget::column![].spacing(10);
        for block in blocks {
            rendered = rendered.push(note_block(state, block));
        }
        rendered.into()
    };
    iced::widget::mouse_area(
        iced::widget::container(content)
            .padding([mneme_desktop::design::SPACE_XS, 4.0])
            .width(iced::Length::Fill),
    )
    .on_press(Message::Editor(editing::EditorMessage::EditPart(index)))
    .interaction(iced::mouse::Interaction::Text)
    .into()
}

/// Lines of source a part that renders nothing shows at most.
pub(super) const SOURCE_EXCERPT_LINES: usize = 6;

/// The first lines of a part's source, with a mark when there are more.
pub(super) fn source_excerpt(state: &State, lines: &std::ops::Range<usize>) -> String {
    let mut shown: Vec<String> = lines
        .clone()
        .take(SOURCE_EXCERPT_LINES)
        .filter_map(|line| state.editor.line(line).map(|text| text.text.to_string()))
        .collect();
    if lines.len() > SOURCE_EXCERPT_LINES {
        shown.push("…".to_owned());
    }
    shown.join("\n")
}

/// The open part's source editor.
pub(super) fn part_editor(state: &State) -> iced::Element<'_, Message> {
    let format = open_note_format(state);
    iced::widget::container(
        iced::widget::text_editor(&state.editing.part_editor)
            .id(FOCUS_EDITOR)
            .wrapping(iced::widget::text::Wrapping::WordOrGlyph)
            .on_action(|action| Message::Editor(editing::EditorMessage::PartAction(action)))
            .key_binding(editing::key_binding(
                state.editing.completion.is_some(),
                state.editing.vim,
            ))
            .highlight_with::<editing::SourceHighlighter>(
                editing::source_settings(state, format, &state.editing.part_editor),
                editing::source_format,
            )
            .style(mneme_desktop::design::editor_style)
            .padding(8),
    )
    .padding([mneme_desktop::design::SPACE_XS, 0.0])
    .into()
}

/// The space under the last part, which the rendered view's click area
/// covers. A note with nothing under its title says where to write.
pub(super) fn end_of_note(state: &State) -> iced::Element<'_, Message> {
    let is_empty = state
        .preview_parts
        .iter()
        .enumerate()
        .all(|(index, part)| is_title_part(state, index, part));
    iced::widget::container(
        iced::widget::text(if is_empty && state.editing.active_part.is_none() {
            "Click here to write."
        } else {
            ""
        })
        .size(mneme_desktop::design::TEXT_SM)
        .style(mneme_desktop::design::faint_text),
    )
    .padding([6, 4])
    .width(iced::Length::Fill)
    .height(iced::Length::Fixed(64.0))
    .into()
}

/// Render only the cached candidate inventory; storage work is message-driven.
/// The box appears once asked for or once there is something to report.
pub(super) fn draft_recovery_section(state: &State) -> iced::Element<'_, Message> {
    let is_relevant = state.navigation.is_draft_versions_shown
        || state.draft_inventory.is_some()
        || !state.draft_inventory_message.is_empty();
    if !is_relevant {
        return iced::widget::space().height(0).into();
    }
    let mut content = iced::widget::column![
        iced::widget::row![
            iced::widget::text("Recoverable draft versions")
                .size(mneme_desktop::design::TEXT_SM)
                .style(mneme_desktop::design::muted_text),
            iced::widget::button("Find drafts")
                .padding([4, 9])
                .style(mneme_desktop::design::secondary_button)
                .on_press(Message::FindDrafts),
        ]
        .spacing(mneme_desktop::design::SPACE_XS)
        .align_y(iced::Alignment::Center),
    ]
    .spacing(4);
    if !state.draft_inventory_message.is_empty() {
        content = content.push(
            iced::widget::text(state.draft_inventory_message.clone())
                .size(mneme_desktop::design::TEXT_XS)
                .style(mneme_desktop::design::muted_text),
        );
    }
    if let Some(inventory) = state.draft_inventory.as_ref() {
        content = content.push(draft_inventory_content(inventory));
    }
    iced::widget::container(content)
        .padding(6)
        .width(iced::Length::Fill)
        .style(mneme_desktop::design::raised_surface)
        .into()
}

pub(super) fn draft_inventory_content(
    inventory: &mneme_desktop::model::views::persistence::DraftInventory,
) -> iced::Element<'_, Message> {
    let mut content = iced::widget::column![].spacing(2);
    if !inventory.complete {
        content = content.push(
            iced::widget::text(
                "Inventory incomplete; the candidates below may not include every draft.",
            )
            .size(mneme_desktop::design::TEXT_XS)
            .style(mneme_desktop::design::danger_text),
        );
    }
    for diagnostic in &inventory.diagnostics {
        content = content.push(
            iced::widget::text(format!("Inventory diagnostic: {diagnostic}"))
                .size(mneme_desktop::design::TEXT_XS)
                .style(mneme_desktop::design::muted_text),
        );
    }
    for candidate in &inventory.candidates {
        content = content.push(draft_candidate_row(candidate));
    }
    if inventory.candidates.is_empty() && inventory.complete {
        content = content.push(
            iced::widget::text("No recoverable draft candidates found.")
                .size(mneme_desktop::design::TEXT_XS)
                .style(mneme_desktop::design::faint_text),
        );
    }
    content.into()
}

pub(super) fn draft_candidate_row(
    candidate: &mneme_desktop::model::views::persistence::DraftCandidate,
) -> iced::Element<'_, Message> {
    let preview = candidate.draft.source.chars().take(160).collect::<String>();
    let mut row = draft_row_body(candidate, &preview);
    if candidate.artifact == mneme_desktop::model::views::persistence::DraftArtifact::Final {
        row = row.push(
            iced::widget::button("Recover this exact version")
                .padding([4, 9])
                .style(mneme_desktop::design::primary_button)
                .on_press(Message::RecoverDraft(candidate.clone())),
        );
    }
    row.into()
}

/// The identity and preview line of one draft candidate.
pub(super) fn draft_row_body<'a>(
    candidate: &'a mneme_desktop::model::views::persistence::DraftCandidate,
    preview: &str,
) -> iced::widget::Column<'a, Message> {
    iced::widget::column![
        iced::widget::text(draft_identity(candidate))
            .size(mneme_desktop::design::TEXT_XS)
            .style(mneme_desktop::design::faint_text),
        iced::widget::text(format!("Preview: {preview}"))
            .size(mneme_desktop::design::TEXT_SM)
            .style(mneme_desktop::design::muted_text),
    ]
    .spacing(2)
}

/// The document, session, version and artifact kind of one candidate.
pub(super) fn draft_identity(
    candidate: &mneme_desktop::model::views::persistence::DraftCandidate,
) -> String {
    format!(
        "document {} · session {} · version {} · {}",
        candidate.draft.document,
        candidate.session_id.as_deref().unwrap_or("legacy"),
        candidate.version,
        match candidate.artifact {
            mneme_desktop::model::views::persistence::DraftArtifact::Final => "final",
            mneme_desktop::model::views::persistence::DraftArtifact::Temporary =>
                "interrupted temporary",
            mneme_desktop::model::views::persistence::DraftArtifact::Quarantined => "quarantined",
        }
    )
}

pub(super) fn empty_note_content(state: &State) -> iced::Element<'_, Message> {
    let title = if state.vault_created && state.notes.is_empty() {
        "Your vault is ready"
    } else {
        "No note is open"
    };
    let content = iced::widget::column![
        iced::widget::text(title)
            .size(mneme_desktop::design::TEXT_XL)
            .font(bold_font())
    ]
    .spacing(10);
    let content = content.push(empty_note_guidance(state));
    let content = empty_note_actions(state, content);
    empty_note_vault_details(state, content).into()
}

/// The one line of guidance below the empty-note heading.
pub(super) fn empty_note_guidance(state: &State) -> iced::Element<'_, Message> {
    if state.vault.is_none() {
        return iced::widget::text(state.message.clone())
            .size(mneme_desktop::design::TEXT_BASE)
            .style(mneme_desktop::design::danger_text)
            .into();
    }
    let guidance = if state.notes.is_empty() {
        "Create your first note in the sidebar."
    } else {
        "Choose a note from the sidebar, or create one with a title."
    };
    iced::widget::text(guidance)
        .size(mneme_desktop::design::TEXT_BASE)
        .style(mneme_desktop::design::muted_text)
        .into()
}

/// Append the first-launch choice while it is still offered.
pub(super) fn empty_note_actions<'a>(
    state: &State,
    content: iced::widget::Column<'a, Message>,
) -> iced::widget::Column<'a, Message> {
    if !onboarding::is_offered(state) {
        return content;
    }
    content.push(
        iced::widget::button(onboarding::LABEL)
            .padding([6, 12])
            .style(mneme_desktop::design::secondary_button)
            .on_press(Message::FolderOpen(onboarding::Action::Begin)),
    )
}

/// Append the open vault's location and the writing shortcut.
pub(super) fn empty_note_vault_details<'a>(
    state: &State,
    mut content: iced::widget::Column<'a, Message>,
) -> iced::widget::Column<'a, Message> {
    let Some(vault) = state.vault.as_ref() else {
        return content;
    };
    content = content.push(
        iced::widget::text(format!("Vault: {}", vault.root().display()))
            .size(mneme_desktop::design::TEXT_XS)
            .style(mneme_desktop::design::faint_text),
    );
    content.push(
        iced::widget::text("Press Ctrl+N to start writing, or use the new-note field.")
            .size(mneme_desktop::design::TEXT_SM)
            .style(mneme_desktop::design::faint_text),
    )
}
