//! Syncing actions, tabs, sidebar views, and navigation overlays.

use super::*;

/// Apply one conflict or ignore-file action.
pub(in crate::shell::desktop) fn syncing(
    state: &mut State,
    action: Syncing,
) -> iced::Task<Message> {
    match action {
        Syncing::Compare(copy) => {
            state.compared_copy = if state.compared_copy.as_ref() == Some(&copy) {
                None
            } else {
                Some(copy)
            };
            iced::Task::none()
        }
        Syncing::Settle(review, resolution) => {
            if !state
                .conflicts
                .iter()
                .any(|item| item.review() == Some(&review))
                || state.compared_copy.as_deref() != Some(review.copy())
            {
                state.message =
                    "that comparison is no longer shown; review the current versions".to_owned();
                return iced::Task::none();
            }
            commands::begin_command(
                state,
                commands::CommandInstruction::Note(commands::NoteInstruction::Settle {
                    review,
                    resolution,
                }),
            )
        }
        Syncing::IgnoreWorkspace => commands::begin_command(
            state,
            commands::CommandInstruction::Note(commands::NoteInstruction::IgnoreWorkspace),
        ),
        Syncing::Missing(file, choice) => choose_missing_file(state, file, choice),
        Syncing::CancelMissingForget => {
            state.missing_confirmation = None;
            iced::Task::none()
        }
        Syncing::OpenUnmerged(document) => {
            state.navigation.is_inbox_open = false;
            super::super::update(state, Message::OpenNote(document))
        }
    }
}

pub(super) fn choose_missing_file(
    state: &mut State,
    file: Box<mneme_desktop::notes::folder::MissingFile>,
    choice: MissingChoice,
) -> iced::Task<Message> {
    if !state.navigation.is_inbox_open || !state.missing_files.contains(&file) {
        state.message =
            "that file is no longer listed as missing; check the Inbox again".to_owned();
        return iced::Task::none();
    }
    let instruction = match choice {
        MissingChoice::Restore => commands::NoteInstruction::RestoreMissing(file),
        MissingChoice::AskForget => {
            state.missing_confirmation = Some(file);
            return iced::Task::none();
        }
        MissingChoice::ConfirmForget => {
            if state.missing_confirmation.as_ref() != Some(&file) {
                return iced::Task::none();
            }
            if state.controller.as_ref().is_some_and(|controller| {
                controller.state().document == file.document() && controller.state().draft.is_some()
            }) {
                state.message = "save or discard this note's draft before forgetting it".to_owned();
                return iced::Task::none();
            }
            commands::NoteInstruction::ForgetMissing(file)
        }
    };
    state.missing_confirmation = None;
    commands::begin_command(state, commands::CommandInstruction::Note(instruction))
}

/// Show the link graph or cluster explorer of `scope`, or close it.
pub(super) fn show_graph(state: &mut State, scope: Option<GraphScope>) -> iced::Task<Message> {
    if scope == Some(GraphScope::Cluster) {
        return cluster::update(state, cluster::Action::Open);
    }
    state.navigation.link_graph = scope;
    if scope.is_some() {
        state.navigation.is_inbox_open = false;
        state.navigation.picker = None;
    }
    refresh_link_graph(state);
    iced::Task::none()
}

/// Lay out the link graph the main pane shows, from the current index.
pub(in crate::shell::desktop) fn refresh_link_graph(state: &mut State) {
    let Some(scope) = state.navigation.link_graph else {
        state.link_graph = None;
        return;
    };
    let open = state
        .controller
        .as_ref()
        .map(|controller| controller.state().document);
    state.link_graph = layout_link_graph(state, scope, open);
}

pub(super) fn layout_link_graph(
    state: &State,
    scope: GraphScope,
    open: Option<mneme_core::RecordId>,
) -> Option<mneme_notes::listing::graph::Drawing> {
    let (lens, depth) = (&state.navigation.graph_lens, state.navigation.graph_depth);
    match scope {
        GraphScope::Cluster => None,
        GraphScope::Around => state.index.as_ref().map(|index| match open {
            Some(open) => mneme_notes::listing::graph::around(index, open, depth, lens),
            None => mneme_notes::listing::graph::whole(index, lens),
        }),
        GraphScope::Whole => state
            .index
            .as_ref()
            .map(|index| mneme_notes::listing::graph::whole(index, lens)),
    }
}

/// Apply one change to the navigation state.
pub(super) fn change(state: &mut State, edit: impl FnOnce(&mut Navigator)) -> iced::Task<Message> {
    edit(&mut state.navigation);
    iced::Task::none()
}

/// Remember what the inbox reports when the decision about the inspected
/// claim is committed.
pub(in crate::shell::desktop) fn before_decision(state: &mut State, is_accepted: bool) {
    let claim = state
        .claim_inspector
        .as_ref()
        .and_then(|inspector| decided_claim(state, inspector));
    let verb = if is_accepted { "Accepted" } else { "Rejected" };
    state.navigation.decided = claim.map(|claim| format!("{verb}: {claim}"));
}

/// The label a committed decision reports for the inspected claim.
pub(super) fn decided_claim(
    state: &State,
    inspector: &mneme_desktop::model::views::audit::ClaimInspector,
) -> Option<String> {
    let mneme_desktop::model::views::audit::ClaimInspector::Available { explanation, .. } =
        inspector
    else {
        return None;
    };
    let assertion = &explanation.assertion;
    Some(claim_label(assertion, state.inbox.as_ref()))
}

/// The inbox's label for the assertion, or its predicate and value.
pub(super) fn claim_label(
    assertion: &mneme_memory::AssertionView,
    inbox: Option<&mneme_desktop::model::review::Inbox>,
) -> String {
    let listed = inbox.and_then(|inbox| {
        inbox
            .proposals
            .items
            .iter()
            .find(|proposal| proposal.claim == assertion.record.record_id)
    });
    listed.map_or_else(
        || assertion_label(assertion),
        mneme_notes::listing::inbox::claim_text,
    )
}

/// The fallback label when the inbox does not list the claim.
pub(super) fn assertion_label(assertion: &mneme_memory::AssertionView) -> String {
    format!(
        "{}: {}",
        assertion.predicate,
        mneme_core::text::render(&assertion.value)
    )
}

/// Close the inbox's review card once its decision is committed, and say
/// what was decided.
pub(in crate::shell::desktop) fn after_decision(state: &mut State) {
    let Some(decided) = state.navigation.decided.take() else {
        return;
    };
    if !state.navigation.is_inbox_open {
        return;
    }
    state.claim_inspector = None;
    state.proposal_message.clear();
    state.claim_message = decided;
}

/// Show the inbox and read it again.
pub(in crate::shell::desktop) fn open_inbox(state: &mut State) -> iced::Task<Message> {
    state.sync_panel.close();
    state.navigation.is_inbox_open = true;
    state.missing_confirmation = None;
    state.navigation.picker = None;
    reads::begin_read(state, reads::ReadKind::Inbox, None)
}

/// Delete the open note once the user confirmed it.
pub(super) fn delete_open_note(state: &mut State) -> iced::Task<Message> {
    state.navigation.is_delete_armed = false;
    // An unsaved draft of the note would otherwise outlive it.
    if let Some(controller) = state.controller.as_mut()
        && let Err(error) = controller.discard_draft()
    {
        state.message = format!("the note was not deleted: {error}");
        return iced::Task::none();
    }
    commands::begin_command(
        state,
        commands::CommandInstruction::Note(commands::NoteInstruction::Delete),
    )
}

/// Move the picker selection one row, staying on the rows shown.
pub(super) fn select(state: &mut State, direction: Direction) -> iced::Task<Message> {
    let count = state
        .navigation
        .picker
        .clone()
        .map_or(0, |picker| picker_rows(state, &picker).len());
    if let Some(picker) = state.navigation.picker.as_mut() {
        picker.selected = match direction {
            Direction::Down => picker
                .selected
                .saturating_add(1)
                .min(count.saturating_sub(1)),
            Direction::Up => picker.selected.saturating_sub(1),
        };
    }
    iced::Task::none()
}

pub(super) fn open_picker(state: &mut State, kind: PickerKind) -> iced::Task<Message> {
    if kind != PickerKind::TemplateTitle {
        state.navigation.pending_template = None;
    }
    state.navigation.picker = Some(Picker {
        kind,
        query: String::new(),
        selected: 0,
    });
    iced::widget::operation::focus(PICKER_INPUT)
}

/// Send the chosen row's message and close the picker.
pub(super) fn choose(state: &mut State, position: Option<usize>) -> iced::Task<Message> {
    let Some(picker) = state.navigation.picker.take() else {
        return iced::Task::none();
    };
    let rows = picker_rows(state, &picker);
    let Some((_, _, message)) = rows.into_iter().nth(position.unwrap_or(picker.selected)) else {
        state.message = "nothing matches".to_owned();
        return iced::Task::none();
    };
    super::super::update(state, message)
}

/// Step back or forward through the trail.
pub(super) fn step(state: &mut State, direction: Direction) -> iced::Task<Message> {
    let trail = std::mem::replace(
        &mut state.navigation.trail,
        mneme_notes::listing::history::Trail::empty(),
    );
    let stepped = match direction {
        Direction::Up => trail.back(),
        Direction::Down => trail.forward(),
    };
    match stepped {
        Ok((trail, document)) => {
            state.navigation.trail = trail;
            state.navigation.is_stepping = true;
            open_note(state, document)
        }
        Err(trail) => {
            state.navigation.trail = trail;
            state.message = match direction {
                Direction::Up => "no earlier note to go back to".to_owned(),
                Direction::Down => "no later note to go forward to".to_owned(),
            };
            iced::Task::none()
        }
    }
}

pub(super) fn close_tab(state: &mut State, document: mneme_core::RecordId) -> iced::Task<Message> {
    let is_active = state.navigation.tabs.active() == Some(document);
    let tabs = std::mem::replace(
        &mut state.navigation.tabs,
        mneme_notes::listing::history::Tabs::empty(),
    );
    let (tabs, next) = tabs.close(document);
    state.navigation.tabs = tabs;
    if let Some(next) = next {
        return open_note(state, next);
    }
    if is_active {
        super::super::close_note(state);
    }
    iced::Task::none()
}

/// Record a loaded note in the trail and the tabs, and move to the heading a
/// link named.
pub(in crate::shell::desktop) fn after_note_opened(
    state: &mut State,
    document: mneme_core::RecordId,
) {
    if state.navigation.is_stepping {
        state.navigation.is_stepping = false;
    } else {
        let trail = std::mem::replace(
            &mut state.navigation.trail,
            mneme_notes::listing::history::Trail::empty(),
        );
        state.navigation.trail = trail.visit(document);
    }
    let tabs = std::mem::replace(
        &mut state.navigation.tabs,
        mneme_notes::listing::history::Tabs::empty(),
    );
    state.navigation.tabs = tabs.show(document);
    state.navigation.is_delete_armed = false;
    state.editing.zoom = None;
    state.property_edits.clear();
    state.view_cell_edits.clear();
    if state.navigation.link_graph == Some(GraphScope::Around) {
        refresh_link_graph(state);
    }
    match state.navigation.pending_heading.take() {
        Some(PendingHeading::Link(heading)) => {
            // The load already chose its own focus; only the caret moves.
            let _ = jump_to_heading(state, &heading);
        }
        Some(PendingHeading::Bookmark {
            text,
            level,
            occurrence,
        }) => {
            let _ = jump_to_bookmarked_heading(state, &text, level, occurrence);
        }
        None => {}
    }
}

/// Put the caret on the heading `heading` of the open note.
pub(in crate::shell::desktop) fn jump_to_heading(
    state: &mut State,
    heading: &str,
) -> iced::Task<Message> {
    let source = state.editor.text();
    // A `^id` names a block: the caret goes to its first line, outside any zoom.
    if let Some(id) = heading.strip_prefix('^') {
        let marker = mneme_notes::linking::blocks::markers(&source, open_note_format(state))
            .find(id)
            .map(|marker| marker.lines.start);
        return match marker {
            Some(line) => {
                state.editing.zoom = None;
                jump_to_line(state, line)
            }
            None => {
                state.append_message(&format!("no block ^{id} in this note"));
                iced::Task::none()
            }
        };
    }
    match mneme_notes::editing::outline::find(&source, open_note_format(state), heading) {
        Some(found) => jump_to_line(state, found.line),
        None => {
            state.append_message(&format!("no heading \"{heading}\" in this note"));
            iced::Task::none()
        }
    }
}

#[allow(unknown_lints, usize_in_public_api)] // outline occurrence distinguishes repeated headings
pub(in crate::shell::desktop) fn jump_to_bookmarked_heading(
    state: &mut State,
    text: &str,
    level: u8,
    occurrence: usize,
) -> iced::Task<Message> {
    let line = state
        .headings
        .iter()
        .filter(|heading| heading.level == level && heading.text == text)
        .nth(occurrence)
        .map(|heading| heading.line);
    match line {
        Some(line) => jump_to_line(state, line),
        None => {
            state.append_message(&format!("no heading \"{text}\" in this note"));
            iced::Task::none()
        }
    }
}

/// Forget a deleted note everywhere the window remembers it, and the note to
/// show instead.
pub(in crate::shell::desktop) fn after_note_deleted(
    state: &mut State,
    document: mneme_core::RecordId,
) -> Option<mneme_core::RecordId> {
    let trail = std::mem::replace(
        &mut state.navigation.trail,
        mneme_notes::listing::history::Trail::empty(),
    );
    state.navigation.trail = trail.without(document);
    let tabs = std::mem::replace(
        &mut state.navigation.tabs,
        mneme_notes::listing::history::Tabs::empty(),
    );
    let (tabs, next) = tabs.close(document);
    state.navigation.tabs = tabs;
    next.or_else(|| {
        state
            .notes
            .iter()
            .find(|note| {
                note.document != document && !mneme_notes::vault::templates::is_path(&note.path)
            })
            .map(|note| note.document)
    })
}

/// Put the editor caret at the start of `line` and focus the editor.
pub(super) fn jump_to_line(state: &mut State, line: usize) -> iced::Task<Message> {
    let line = line.min(state.editor.line_count().saturating_sub(1));
    state.editor.move_to(iced::widget::text_editor::Cursor {
        position: iced::widget::text_editor::Position { line, column: 0 },
        selection: None,
    });
    focus_source_editor(state)
}

/// The positions in `state.notes` the sidebar lists: the filter, the
/// archive toggle and the selected tag applied.
pub(in crate::shell::desktop) fn visible_positions(
    state: &State,
    open: Option<mneme_core::RecordId>,
) -> Vec<usize> {
    let archived = if state.show_archived {
        mneme_notes::listing::Archived::Shown
    } else {
        mneme_notes::listing::Archived::Hidden
    };
    let mut rows =
        mneme_notes::listing::visible_rows(&state.notes, &state.note_filter, archived, open);
    if state.navigation.sidebar == SidebarMode::List {
        rows.retain(|position| {
            state
                .notes
                .get(*position)
                .is_some_and(|note| !mneme_notes::vault::templates::is_path(&note.path))
        });
    }
    let (Some(tag), Some(index)) = (state.navigation.tag.as_deref(), state.index.as_ref()) else {
        return rows;
    };
    let tagged: std::collections::BTreeSet<mneme_core::RecordId> =
        index.tagged(tag).iter().map(|note| note.document).collect();
    rows.into_iter()
        .filter(|position| {
            state
                .notes
                .get(*position)
                .is_some_and(|note| tagged.contains(&note.document))
        })
        .collect()
}

/// The folder rows of the listed notes, rebuilt only when what they show
/// changed.
pub(in crate::shell::desktop) fn folder_rows(
    state: &State,
) -> std::sync::Arc<Vec<mneme_notes::listing::tree::Row>> {
    let open = state
        .controller
        .as_ref()
        .map(|controller| controller.state().document);
    let key = TreeKey {
        generation: state.navigation.listing_generation,
        filter: state.note_filter.clone(),
        sidebar: state.navigation.sidebar,
        is_archived_shown: state.show_archived,
        tag: state.navigation.tag.clone(),
        open,
        collapsed: state.navigation.collapsed.clone(),
    };
    if let Some(memo) = state.navigation.tree.borrow().as_ref()
        && memo.key == key
    {
        return std::sync::Arc::clone(&memo.rows);
    }
    let positions = visible_positions(state, open);
    let rows = std::sync::Arc::new(mneme_notes::listing::tree::rows(
        positions
            .iter()
            .filter_map(|position| state.notes.get(*position)),
        &state.navigation.collapsed,
    ));
    state.navigation.tree.replace(Some(TreeMemo {
        key,
        rows: std::sync::Arc::clone(&rows),
    }));
    rows
}

/// The List, Folders, and Results switch of the sidebar. "Results" shows the
/// last content search; the Search button beside the filter runs one.
pub(in crate::shell::desktop) fn sidebar_modes(state: &State) -> iced::Element<'static, Message> {
    let button = |label: &'static str, mode: SidebarMode| {
        iced::widget::button(iced::widget::text(label).size(mneme_desktop::design::TEXT_SM))
            .padding([5, 9])
            .style(mneme_desktop::design::selectable(
                if state.navigation.sidebar == mode {
                    mneme_desktop::design::Selected::Yes
                } else {
                    mneme_desktop::design::Selected::No
                },
            ))
            .on_press(Message::Navigation(Action::SetSidebar(mode)))
    };
    iced::widget::row![
        button("List", SidebarMode::List),
        button("Folders", SidebarMode::Folders),
        button("Results", SidebarMode::Search)
    ]
    .spacing(2)
    .into()
}

/// Tags shown as chips under the filter at most.
pub(super) const TAG_CHIPS: usize = 16;

/// The most used tags; choosing one lists only its notes.
pub(in crate::shell::desktop) fn tag_chips(state: &State) -> iced::Element<'static, Message> {
    let tags = state
        .index
        .as_ref()
        .map(|index| index.tags())
        .unwrap_or_default();
    if tags.is_empty() {
        return iced::widget::space().height(0).into();
    }
    let mut chips = iced::widget::row![].spacing(mneme_desktop::design::SPACE_XS);
    for (tag, count) in tags.into_iter().take(TAG_CHIPS) {
        let is_active = state.navigation.tag.as_deref() == Some(tag.as_str());
        let label = format!("#{tag} {count}");
        chips = chips.push(
            iced::widget::button(iced::widget::text(label).size(mneme_desktop::design::TEXT_XS))
                .padding([2, 6])
                .style(mneme_desktop::design::selectable(if is_active {
                    mneme_desktop::design::Selected::Yes
                } else {
                    mneme_desktop::design::Selected::No
                }))
                .on_press(Message::Navigation(Action::FilterTag(
                    (!is_active).then_some(tag),
                ))),
        );
    }
    chips
        .wrap()
        .vertical_spacing(mneme_desktop::design::SPACE_XS)
        .into()
}

/// Tab titles are cut to this many characters.
pub(super) const TAB_TITLE_CHARS: usize = 24;

/// Back and forward, then one tab per open note.
pub(in crate::shell::desktop) fn tab_strip(state: &State) -> iced::Element<'static, Message> {
    let trail = &state.navigation.trail;
    let step = |label: &'static str, is_enabled: bool, message: Action| {
        iced::widget::button(iced::widget::text(label).size(mneme_desktop::design::TEXT_SM))
            .padding([4, 8])
            .style(mneme_desktop::design::ghost_button)
            .on_press_maybe(is_enabled.then_some(Message::Navigation(message)))
    };
    let mut strip = iced::widget::row![
        step("←", trail.can_go_back(), Action::Back),
        step("→", trail.can_go_forward(), Action::Forward),
    ]
    .spacing(2)
    .align_y(iced::Alignment::Center);
    let active = state.navigation.tabs.active();
    for document in state.navigation.tabs.open().iter().copied() {
        let title = state
            .notes
            .iter()
            .find(|note| note.document == document)
            .map_or_else(|| "note".to_owned(), |note| note.title.clone());
        let title: String = if title.chars().count() > TAB_TITLE_CHARS {
            title.chars().take(TAB_TITLE_CHARS).chain(['…']).collect()
        } else {
            title
        };
        let is_active = active == Some(document);
        strip = strip.push(
            iced::widget::row![
                iced::widget::button(
                    iced::widget::text(title)
                        .size(mneme_desktop::design::TEXT_SM)
                        .wrapping(iced::widget::text::Wrapping::None),
                )
                .padding([4, 8])
                .style(mneme_desktop::design::selectable(if is_active {
                    mneme_desktop::design::Selected::Yes
                } else {
                    mneme_desktop::design::Selected::No
                }))
                .on_press(Message::Navigation(Action::SelectTab(document))),
                iced::widget::button(iced::widget::text("×").size(mneme_desktop::design::TEXT_SM))
                    .padding([4, 6])
                    .style(mneme_desktop::design::ghost_button)
                    .on_press(Message::Navigation(Action::CloseTab(document))),
            ]
            .align_y(iced::Alignment::Center),
        );
    }
    // Tabs stay on one line and scroll sideways when they overflow.
    iced::widget::scrollable(strip)
        .direction(iced::widget::scrollable::Direction::Horizontal(
            iced::widget::scrollable::Scrollbar::new()
                .width(3)
                .scroller_width(3),
        ))
        .style(mneme_desktop::design::scrollable_style)
        .width(iced::Length::Fill)
        .into()
}

/// The open note's headings; choosing one moves the caret to it.
pub(in crate::shell::desktop) fn outline_section(state: &State) -> iced::Element<'_, Message> {
    let mut outline = iced::widget::column![
        iced::widget::text("Outline")
            .size(mneme_desktop::design::TEXT_MD)
            .font(mneme_desktop::design::typeface::support().bold()),
    ]
    .spacing(2);
    if state.headings.is_empty() {
        let reason = if state.preview_limited {
            "This note is too large to outline."
        } else {
            "This note has no headings."
        };
        return outline
            .push(
                iced::widget::text(reason)
                    .size(mneme_desktop::design::TEXT_SM)
                    .style(mneme_desktop::design::faint_text),
            )
            .into();
    }
    for heading in &state.headings {
        let indent = f32::from(heading.level.saturating_sub(1)).mul_add(12.0, 0.0);
        outline = outline.push(
            iced::widget::container(
                iced::widget::button(
                    iced::widget::text(heading.text.as_str())
                        .size(mneme_desktop::design::TEXT_BODY),
                )
                .width(iced::Length::Fill)
                .padding([3, 6])
                .style(mneme_desktop::design::ghost_button)
                .on_press(Message::Navigation(Action::JumpToLine(heading.line))),
            )
            .padding(iced::Padding {
                left: indent,
                ..iced::Padding::ZERO
            })
            .width(iced::Length::Fill),
        );
    }
    outline.into()
}

/// The delete button, while no deletion waits for confirmation.
pub(in crate::shell::desktop) fn delete_button(
    state: &State,
) -> Option<iced::Element<'static, Message>> {
    (!state.navigation.is_delete_armed).then(|| {
        iced::widget::button("Delete…")
            .padding([6, 12])
            .style(mneme_desktop::design::secondary_button)
            .on_press(Message::Navigation(Action::ArmDelete))
            .into()
    })
}

/// The confirmation a deletion asks for, on its own row under the actions.
pub(in crate::shell::desktop) fn delete_confirmation(
    state: &State,
) -> Option<iced::Element<'static, Message>> {
    if !state.navigation.is_delete_armed {
        return None;
    }
    let confirmation = iced::widget::row![
        iced::widget::text("Forget this note, its file and what was derived from it?")
            .size(mneme_desktop::design::TEXT_SM)
            .style(mneme_desktop::design::danger_text),
        iced::widget::button("Delete forever")
            .padding([6, 12])
            .style(mneme_desktop::design::danger_button)
            .on_press(Message::Navigation(Action::ConfirmDelete)),
        iced::widget::button("Cancel")
            .padding([6, 12])
            .style(mneme_desktop::design::secondary_button)
            .on_press(Message::Navigation(Action::CancelDelete)),
    ]
    .spacing(mneme_desktop::design::SPACE_SM)
    .align_y(iced::Alignment::Center);
    Some(confirmation.into())
}

/// The key presses an open picker takes: arrows move its selection.
pub(in crate::shell::desktop) fn picker_key(event: &iced::keyboard::Event) -> Option<Message> {
    let iced::keyboard::Event::KeyPressed { key, .. } = event else {
        return None;
    };
    let key = key.as_ref();
    if key == iced::keyboard::Key::Named(iced::keyboard::key::Named::ArrowDown) {
        return Some(Message::Navigation(Action::Move(Direction::Down)));
    }
    if key == iced::keyboard::Key::Named(iced::keyboard::key::Named::ArrowUp) {
        return Some(Message::Navigation(Action::Move(Direction::Up)));
    }
    None
}

/// The open picker drawn over the shell, if any.
pub(in crate::shell::desktop) fn picker_view(state: &State) -> Option<iced::Element<'_, Message>> {
    let picker = state.navigation.picker.as_ref()?;
    let placeholder = picker_placeholder(picker.kind);
    let list = picker_list(state, picker);
    let card = iced::widget::container(
        iced::widget::column![
            iced::widget::text_input(placeholder, &picker.query)
                .id(PICKER_INPUT)
                .on_input(|query| Message::Navigation(Action::Query(query)))
                .on_submit(Message::Navigation(Action::Choose(None)))
                .style(mneme_desktop::design::text_input_style),
            list,
            iced::widget::text("Enter opens · ↑/↓ select · Esc closes")
                .size(mneme_desktop::design::TEXT_XS)
                .style(mneme_desktop::design::faint_text),
        ]
        .spacing(mneme_desktop::design::SPACE_SM)
        .padding(mneme_desktop::design::SPACE_MD),
    )
    .width(iced::Length::Fixed(560.0))
    .style(mneme_desktop::design::raised_surface);
    // A press outside the card closes the picker.
    let backdrop = iced::widget::mouse_area(
        iced::widget::container(iced::widget::space())
            .width(iced::Length::Fill)
            .height(iced::Length::Fill),
    )
    .on_press(Message::Navigation(Action::ClosePicker));
    let placed = iced::widget::container(iced::widget::opaque(card))
        .center_x(iced::Length::Fill)
        .padding(iced::Padding {
            top: 80.0,
            ..iced::Padding::ZERO
        });
    Some(iced::widget::stack![backdrop, placed].into())
}

pub(in crate::shell::desktop) fn picker_placeholder(kind: PickerKind) -> &'static str {
    match kind {
        PickerKind::Switcher => "Open a note by title or path",
        PickerKind::Palette => "Run a command",
        PickerKind::TemplateForNew => "Choose a template",
        PickerKind::TemplateForInsert => "Choose a template to insert",
        PickerKind::TemplateTitle => "Title for the new note",
        PickerKind::DailyFolder => "Vault-relative daily folder (default: journal)",
        PickerKind::DailyDateFormat => "Date path format (default: YYYY-MM-DD)",
    }
}

pub(super) fn picker_list<'a>(state: &'a State, picker: &'a Picker) -> iced::Element<'a, Message> {
    let mut list = iced::widget::column![].spacing(2).width(iced::Length::Fill);
    let rows = picker_rows(state, picker);
    if rows.is_empty() {
        list = list.push(
            iced::widget::text("Nothing matches.")
                .size(mneme_desktop::design::TEXT_SM)
                .style(mneme_desktop::design::faint_text),
        );
    }
    for (position, (label, detail, _)) in rows.into_iter().enumerate() {
        let mut row =
            iced::widget::column![iced::widget::text(label).size(mneme_desktop::design::TEXT_BODY)];
        if !detail.is_empty() {
            row = row.push(
                iced::widget::text(detail)
                    .size(mneme_desktop::design::TEXT_XS)
                    .style(mneme_desktop::design::faint_text),
            );
        }
        list = list.push(
            iced::widget::button(row)
                .width(iced::Length::Fill)
                .padding([5, 10])
                .style(mneme_desktop::design::selectable(
                    if position == picker.selected {
                        mneme_desktop::design::Selected::Yes
                    } else {
                        mneme_desktop::design::Selected::No
                    },
                ))
                .on_press(Message::Navigation(Action::Choose(Some(position)))),
        );
    }
    list.into()
}
