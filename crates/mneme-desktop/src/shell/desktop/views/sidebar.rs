//! Sidebar navigation, note list, folder view, search results, and replacement review.

use super::*;

pub(in crate::shell::desktop) fn sidebar(
    state: &State,
    layout: mneme_desktop::design::ShellLayout,
) -> iced::Element<'_, Message> {
    let archived_label = if state.show_archived {
        format!("Hide archived {}", state.archived_count)
    } else {
        format!("Archived {}", state.archived_count)
    };
    let summary = if state.notes_truncated {
        format!(
            "Showing {} of {} notes",
            state.notes.len(),
            state.notes_total
        )
    } else {
        format!("{} notes", state.notes_total)
    };
    let summary = match state.folder_name.as_deref() {
        Some(folder) => format!("{summary} · folder {folder}"),
        None => summary,
    };
    iced::widget::container(
        iced::widget::column![
            sidebar_header(state),
            iced::widget::text_input("Filter notes (Ctrl+P)", &state.note_filter)
                .id(FOCUS_NOTE_FILTER)
                .on_input(Message::NoteFilter)
                .on_submit(Message::SearchNotes)
                .style(mneme_desktop::design::text_input_style),
            iced::widget::row![
                iced::widget::button(
                    iced::widget::text("Search").size(mneme_desktop::design::TEXT_SM)
                )
                .padding([5, 9])
                .style(mneme_desktop::design::ghost_button)
                .on_press(Message::SearchNotes),
                sidebar_archive_button(state, archived_label),
                navigation::sidebar_modes(state),
            ]
            .spacing(mneme_desktop::design::SPACE_XS),
            navigation::tag_chips(state),
            if state.navigation.sidebar == navigation::SidebarMode::Search {
                iced::widget::space().height(0).into()
            } else {
                sidebar_search(state)
            },
            bookmarks_section(state),
            iced::widget::scrollable(match state.navigation.sidebar {
                navigation::SidebarMode::List => sidebar_note_rows(state),
                navigation::SidebarMode::Folders => sidebar_folder_rows(state),
                navigation::SidebarMode::Search => sidebar_search_mode(state),
            })
            .id(SIDEBAR_LIST)
            .on_scroll(Message::SidebarScrolled)
            .style(mneme_desktop::design::scrollable_style)
            .height(iced::Length::Fill),
            iced::widget::text(summary)
                .size(mneme_desktop::design::TEXT_SM)
                .style(mneme_desktop::design::faint_text),
            sidebar_folder_status(state),
            sidebar_new_note(state),
            sidebar_clip_form(state),
        ]
        .spacing(mneme_desktop::design::SPACE_SM)
        .padding(mneme_desktop::design::SPACE_MD),
    )
    .width(layout.sidebar_width())
    .height(iced::Length::Fill)
    .style(mneme_desktop::design::card)
    .into()
}

/// The Inbox button, with the number of proposals and note issues waiting.
pub(super) fn sidebar_inbox_button(state: &State) -> iced::Element<'static, Message> {
    let waiting = state
        .inbox
        .as_ref()
        .map_or(0, |inbox| inbox.proposals.total)
        .saturating_add(state.conflicts.len())
        .saturating_add(state.missing_files.len())
        .saturating_add(state.unmerged.len());
    let label = if waiting > 0 {
        format!("Inbox {waiting}")
    } else {
        "Inbox".to_owned()
    };
    iced::widget::button(iced::widget::text(label).size(mneme_desktop::design::TEXT_SM))
        .padding([4, 9])
        .style(mneme_desktop::design::selectable(
            if state.navigation.is_inbox_open {
                mneme_desktop::design::Selected::Yes
            } else {
                mneme_desktop::design::Selected::No
            },
        ))
        .on_press(Message::Navigation(if state.navigation.is_inbox_open {
            navigation::Action::CloseInbox
        } else {
            navigation::Action::OpenInbox
        }))
        .into()
}

/// The sidebar title with the Graph and Inbox buttons.
pub(super) fn sidebar_header(state: &State) -> iced::Element<'static, Message> {
    iced::widget::row![
        iced::widget::text("Notes")
            .size(mneme_desktop::design::TEXT_MD)
            .font(bold_font())
            .width(iced::Length::Fill),
        iced::widget::button(iced::widget::text("Graph").size(mneme_desktop::design::TEXT_SM))
            .padding([4, 9])
            .style(mneme_desktop::design::selectable(
                if state.navigation.link_graph.is_some() {
                    mneme_desktop::design::Selected::Yes
                } else {
                    mneme_desktop::design::Selected::No
                }
            ))
            .on_press(Message::Structured(
                if state.navigation.link_graph.is_some() {
                    navigation::Structured::CloseGraph
                } else {
                    navigation::Structured::OpenGraph
                }
            )),
        sidebar_inbox_button(state),
    ]
    .align_y(iced::Alignment::Center)
    .into()
}

pub(super) fn sidebar_archive_button(
    state: &State,
    label: String,
) -> iced::Element<'static, Message> {
    iced::widget::button(iced::widget::text(label).size(mneme_desktop::design::TEXT_SM))
        .padding([5, 9])
        .style(mneme_desktop::design::selectable(if state.show_archived {
            mneme_desktop::design::Selected::Yes
        } else {
            mneme_desktop::design::Selected::No
        }))
        .on_press(Message::ToggleArchived)
        .into()
}

/// Height of one sidebar note row. Every row has exactly this height, so the
/// list renders only the rows in view and spaces out the rest.
pub(super) const SIDEBAR_ROW_HEIGHT: f32 = 32.0;
/// The list viewport assumed until the scrollable reports its own.
pub(super) const SIDEBAR_INITIAL_VIEWPORT: f32 = 1600.0;

/// Search results and the search status, shown above the note list.
pub(super) fn sidebar_search(state: &State) -> iced::Element<'_, Message> {
    let mut listing = iced::widget::column![].spacing(6);
    if let Some(search) = state.search.as_ref() {
        if state.panel_is_current(&search.metadata) {
            listing = listing.push(search_results(search, state));
        } else {
            listing = listing.push(
                iced::widget::text(
                    "Search results were cleared: they belong to an older revision.",
                )
                .size(mneme_desktop::design::TEXT_XS)
                .style(mneme_desktop::design::faint_text),
            );
        }
    }
    if !state.search_message.is_empty() {
        listing = listing.push(iced::widget::text(&state.search_message).size(11));
    }
    iced::widget::container(
        iced::widget::scrollable(listing).style(mneme_desktop::design::scrollable_style),
    )
    .max_height(320)
    .into()
}

pub(in crate::shell::desktop) fn bookmarks_section(state: &State) -> iced::Element<'_, Message> {
    let mut rows: iced::widget::Column<'_, Message> =
        iced::widget::column![].spacing(mneme_desktop::design::SPACE_XS);
    for (position, target) in state.bookmarks.iter().enumerate() {
        let label = mneme_desktop::notes::pins::label(target, state.index.as_deref());
        rows = rows.push(
            iced::widget::row![
                iced::widget::button(
                    iced::widget::text(label).size(mneme_desktop::design::TEXT_XS)
                )
                .width(iced::Length::Fill)
                .padding([3, 5])
                .style(mneme_desktop::design::ghost_button)
                .on_press(Message::OpenBookmark(position)),
                iced::widget::button("↑")
                    .padding([2, 4])
                    .style(mneme_desktop::design::ghost_button)
                    .on_press_maybe((position > 0).then_some(Message::MoveBookmark {
                        position,
                        direction: mneme_desktop::notes::pins::MoveDirection::Up,
                    })),
                iced::widget::button("↓")
                    .padding([2, 4])
                    .style(mneme_desktop::design::ghost_button)
                    .on_press_maybe(
                        (position.saturating_add(1) < state.bookmarks.len()).then_some(
                            Message::MoveBookmark {
                                position,
                                direction: mneme_desktop::notes::pins::MoveDirection::Down,
                            },
                        )
                    ),
                iced::widget::button("×")
                    .padding([2, 4])
                    .style(mneme_desktop::design::ghost_button)
                    .on_press(Message::RemoveBookmark(position)),
            ]
            .spacing(mneme_desktop::design::SPACE_XS)
            .align_y(iced::Alignment::Center),
        );
    }
    let content: iced::Element<'_, Message> = if state.bookmarks.is_empty() {
        iced::widget::text("No bookmarks yet")
            .size(mneme_desktop::design::TEXT_XS)
            .style(mneme_desktop::design::faint_text)
            .into()
    } else {
        iced::widget::scrollable(rows)
            .height(iced::Length::Fixed(136.0))
            .style(mneme_desktop::design::scrollable_style)
            .into()
    };
    let mut section = iced::widget::column![
        iced::widget::text("Bookmarks")
            .size(mneme_desktop::design::TEXT_MD)
            .font(mneme_desktop::design::typeface::support().bold()),
        content,
    ]
    .spacing(mneme_desktop::design::SPACE_XS);
    if !state.bookmarks_message.is_empty() {
        section = section.push(
            iced::widget::text(&state.bookmarks_message)
                .size(mneme_desktop::design::TEXT_XS)
                .style(mneme_desktop::design::faint_text),
        );
    }
    iced::widget::container(section)
        .padding(mneme_desktop::design::SPACE_SM)
        .style(mneme_desktop::design::card)
        .into()
}

/// Full-height search results shown when the sidebar's Search mode is selected.
pub(super) fn sidebar_search_mode(state: &State) -> iced::Element<'_, Message> {
    let mut content = iced::widget::column![
        iced::widget::text("Search results")
            .size(mneme_desktop::design::TEXT_SM)
            .style(mneme_desktop::design::muted_text),
        iced::widget::text(&state.search_message)
            .size(mneme_desktop::design::TEXT_XS)
            .style(mneme_desktop::design::faint_text),
    ]
    .spacing(mneme_desktop::design::SPACE_XS);
    if let Some(search) = state.search.as_ref() {
        if state.panel_is_current(&search.metadata) {
            content = content.push(search_results(search, state));
        } else {
            content = content.push(
                iced::widget::text("Search results belong to an older vault revision.")
                    .size(mneme_desktop::design::TEXT_XS)
                    .style(mneme_desktop::design::faint_text),
            );
        }
    }
    if !state.replacement_message.is_empty() {
        content = content.push(
            iced::widget::text(&state.replacement_message)
                .size(mneme_desktop::design::TEXT_XS)
                .style(mneme_desktop::design::faint_text),
        );
    }
    content.into()
}

/// The rows of the note list that intersect the viewport, between spacers
/// that keep the scroll extent of the whole list.
pub(super) fn sidebar_note_rows(state: &State) -> iced::Element<'_, Message> {
    let open = state
        .controller
        .as_ref()
        .map(|controller| controller.state().document);
    let rows = navigation::visible_positions(state, open);
    if rows.is_empty() {
        return iced::widget::text("No notes match.")
            .size(mneme_desktop::design::TEXT_SM)
            .style(mneme_desktop::design::faint_text)
            .into();
    }
    let viewport = state
        .sidebar_viewport
        .unwrap_or(mneme_notes::listing::Viewport {
            offset: 0.0,
            height: SIDEBAR_INITIAL_VIEWPORT,
        });
    let window = mneme_notes::listing::window(viewport, SIDEBAR_ROW_HEIGHT, rows.len());
    let mut note_rows = iced::widget::column![
        iced::widget::space().height(iced::Length::Fixed(window.space_before))
    ];
    for note in rows
        .get(window.first..window.end)
        .unwrap_or_default()
        .iter()
        .filter_map(|position| state.notes.get(*position))
    {
        note_rows = note_rows.push(sidebar_note_row(note, open == Some(note.document)));
    }
    note_rows
        .push(iced::widget::space().height(iced::Length::Fixed(window.space_after)))
        .into()
}

/// The folder rows that intersect the viewport, between spacers that keep the
/// scroll extent of the whole tree.
pub(super) fn sidebar_folder_rows(state: &State) -> iced::Element<'_, Message> {
    let open = state
        .controller
        .as_ref()
        .map(|controller| controller.state().document);
    let rows = navigation::folder_rows(state);
    if rows.is_empty() {
        return iced::widget::text("No notes match.")
            .size(mneme_desktop::design::TEXT_SM)
            .style(mneme_desktop::design::faint_text)
            .into();
    }
    let viewport = state
        .sidebar_viewport
        .unwrap_or(mneme_notes::listing::Viewport {
            offset: 0.0,
            height: SIDEBAR_INITIAL_VIEWPORT,
        });
    let window = mneme_notes::listing::window(viewport, SIDEBAR_ROW_HEIGHT, rows.len());
    let mut tree = iced::widget::column![
        iced::widget::space().height(iced::Length::Fixed(window.space_before))
    ];
    for row in rows.get(window.first..window.end).unwrap_or_default() {
        let (row, depth) = match row {
            mneme_notes::listing::tree::Row::Folder {
                path,
                name,
                depth,
                is_collapsed,
                notes,
            } => (
                sidebar_folder_row(path, &format!("{name}  {notes}"), *is_collapsed),
                *depth,
            ),
            mneme_notes::listing::tree::Row::Note { summary, depth } => (
                sidebar_note_row(summary, open == Some(summary.document)),
                *depth,
            ),
        };
        tree = tree.push(
            iced::widget::container(row)
                .padding(iced::Padding {
                    left: f32::from(depth) * 14.0,
                    ..iced::Padding::ZERO
                })
                .width(iced::Length::Fill),
        );
    }
    tree.push(iced::widget::space().height(iced::Length::Fixed(window.space_after)))
        .into()
}

/// One fixed-height folder row that collapses or expands the folder.
pub(super) fn sidebar_folder_row(
    path: &str,
    label: &str,
    is_collapsed: bool,
) -> iced::Element<'static, Message> {
    let marker = if is_collapsed { "▸" } else { "▾" };
    iced::widget::button(
        iced::widget::text(format!("{marker} {label}"))
            .size(mneme_desktop::design::TEXT_BODY)
            .font(bold_font())
            .wrapping(iced::widget::text::Wrapping::None),
    )
    .width(iced::Length::Fill)
    .height(iced::Length::Fixed(SIDEBAR_ROW_HEIGHT))
    .padding([6, 8])
    .style(mneme_desktop::design::ghost_button)
    .on_press(Message::Navigation(navigation::Action::ToggleFolder(
        path.to_owned(),
    )))
    .into()
}

/// One fixed-height note row: title, then draft and archive marks.
pub(super) fn sidebar_note_row(
    note: &mneme_notes::vault::NoteSummary,
    is_active: bool,
) -> iced::Element<'static, Message> {
    let mut label = if is_active {
        format!("▸ {}", note.title)
    } else {
        note.title.clone()
    };
    if note.pending_draft {
        label.push_str(" · draft");
    }
    if mneme_notes::linking::is_archived_path(&note.path) {
        label.push_str(" · archived");
    }
    iced::widget::button(
        iced::widget::text(label)
            .size(mneme_desktop::design::TEXT_BODY)
            .wrapping(iced::widget::text::Wrapping::None),
    )
    .width(iced::Length::Fill)
    .height(iced::Length::Fixed(SIDEBAR_ROW_HEIGHT))
    .padding([6, 8])
    .style(mneme_desktop::design::selectable(if is_active {
        mneme_desktop::design::Selected::Yes
    } else {
        mneme_desktop::design::Selected::No
    }))
    .on_press(Message::OpenNote(note.document))
    .into()
}

/// The last folder sync's report, under the note count of a folder vault.
pub(super) fn sidebar_folder_status(state: &State) -> iced::Element<'_, Message> {
    let mut status = iced::widget::column![].spacing(mneme_desktop::design::SPACE_XS);
    if !state.folder_status.is_empty() {
        status = status.push(
            iced::widget::text(&state.folder_status)
                .size(mneme_desktop::design::TEXT_XS)
                .style(mneme_desktop::design::faint_text),
        );
    }
    if let Some(warning) = state
        .vault
        .as_ref()
        .and_then(mneme_desktop::notes::Vault::folder_warning)
    {
        status = status.push(
            iced::widget::text(warning)
                .size(mneme_desktop::design::TEXT_XS)
                .style(mneme_desktop::design::danger_text),
        );
    }
    status.into()
}

pub(super) fn sidebar_new_note(state: &State) -> iced::Element<'_, Message> {
    let chosen = new_note_format(state);
    let mut formats = iced::widget::row![
        iced::widget::text("Format")
            .size(mneme_desktop::design::TEXT_SM)
            .style(mneme_desktop::design::muted_text)
    ]
    .spacing(mneme_desktop::design::SPACE_XS)
    .align_y(iced::Alignment::Center);
    for format in mneme_notes::Format::ALL {
        formats = formats.push(
            iced::widget::button(
                iced::widget::text(format.label()).size(mneme_desktop::design::TEXT_SM),
            )
            .padding([3, 8])
            .style(mneme_desktop::design::selectable(if format == chosen {
                mneme_desktop::design::Selected::Yes
            } else {
                mneme_desktop::design::Selected::No
            }))
            .on_press(Message::NewNoteFormat(format)),
        );
    }
    let mut content = iced::widget::column![
        iced::widget::text_input("New note title (Ctrl+N)", &state.new_note_title)
            .id(FOCUS_NEW_NOTE)
            .on_input(Message::NewNoteTitle)
            .on_submit(Message::CreateNote)
            .style(mneme_desktop::design::text_input_style),
        formats,
        iced::widget::button(
            iced::widget::container(iced::widget::text("Create note")).center_x(iced::Length::Fill)
        )
        .width(iced::Length::Fill)
        .padding([7, 12])
        .style(mneme_desktop::design::primary_button)
        .on_press(Message::CreateNote),
        iced::widget::text(&state.notes_message)
            .size(mneme_desktop::design::TEXT_SM)
            .style(mneme_desktop::design::faint_text),
    ]
    .spacing(mneme_desktop::design::SPACE_SM);
    if let Some(kind) = state.import_kind {
        content = content.push(
            iced::widget::column![
                iced::widget::text(format!("Import {} from a folder", kind.label()))
                    .size(mneme_desktop::design::TEXT_SM)
                    .style(mneme_desktop::design::muted_text),
                iced::widget::text_input("Folder path", &state.import_path)
                    .on_input(Message::ImportPath)
                    .on_submit(Message::ImportGraph)
                    .style(mneme_desktop::design::text_input_style),
                iced::widget::row![
                    iced::widget::button("Import and open report")
                        .padding([6, 10])
                        .style(mneme_desktop::design::primary_button)
                        .on_press(Message::ImportGraph),
                    iced::widget::button("Cancel")
                        .padding([6, 10])
                        .style(mneme_desktop::design::ghost_button)
                        .on_press(Message::CancelImport),
                ]
                .spacing(mneme_desktop::design::SPACE_XS),
            ]
            .spacing(mneme_desktop::design::SPACE_XS),
        );
    }
    content.into()
}

pub(super) fn sidebar_clip_form(state: &State) -> iced::Element<'_, Message> {
    if !state.is_clip_form_open {
        return iced::widget::space().height(0).into();
    }
    iced::widget::column![
        iced::widget::text("Clip a web page")
            .size(mneme_desktop::design::TEXT_SM)
            .style(mneme_desktop::design::muted_text),
        iced::widget::text_input("https://example.org/article", &state.clip_url)
            .id(FOCUS_CLIP_URL)
            .on_input(Message::ClipUrl)
            .on_submit(Message::SubmitClip)
            .style(mneme_desktop::design::text_input_style),
        iced::widget::row![
            iced::widget::button("Fetch and create note")
                .padding([5, 8])
                .style(mneme_desktop::design::primary_button)
                .on_press(Message::SubmitClip),
            iced::widget::button("Cancel")
                .padding([5, 8])
                .style(mneme_desktop::design::secondary_button)
                .on_press(Message::CancelClip),
        ]
        .spacing(mneme_desktop::design::SPACE_XS),
        iced::widget::text(&state.clip_message)
            .size(mneme_desktop::design::TEXT_XS)
            .style(mneme_desktop::design::faint_text),
    ]
    .spacing(mneme_desktop::design::SPACE_XS)
    .into()
}

pub(super) fn search_results<'a>(
    search: &'a mneme_desktop::notes::query::NoteSearch,
    state: &'a State,
) -> iced::Element<'a, Message> {
    let mut results = iced::widget::column![
        iced::widget::text("Content search")
            .size(mneme_desktop::design::TEXT_SM)
            .style(mneme_desktop::design::muted_text),
        iced::widget::text(metadata_label(&search.metadata, state))
            .size(mneme_desktop::design::TEXT_XS)
            .style(mneme_desktop::design::faint_text),
    ]
    .spacing(mneme_desktop::design::SPACE_XS);
    let total = search.hits.len();
    let last_start = total.saturating_sub(1) / SEARCH_NOTE_PAGE_SIZE * SEARCH_NOTE_PAGE_SIZE;
    let offset = state.search_offset.min(last_start);
    let end = offset.saturating_add(SEARCH_NOTE_PAGE_SIZE).min(total);
    if total > SEARCH_NOTE_PAGE_SIZE {
        results = results.push(search_result_pager(total, offset, end));
    }
    if search.hits.is_empty() {
        results = results.push(
            iced::widget::text("No matching notes.")
                .size(mneme_desktop::design::TEXT_SM)
                .style(mneme_desktop::design::faint_text),
        );
    }
    results = results.push(search_hit_lines(search, offset));
    results = results.push(search_completeness(search));
    if state.navigation.sidebar == navigation::SidebarMode::Search {
        results = results.push(replacement_controls(state));
    }
    results.into()
}

pub(super) fn search_result_pager(
    total: usize,
    offset: usize,
    end: usize,
) -> iced::Element<'static, Message> {
    iced::widget::row![
        iced::widget::button("Previous")
            .padding([3, 7])
            .style(mneme_desktop::design::ghost_button)
            .on_press(Message::SearchResultsPage(false)),
        iced::widget::text(format!(
            "Results {}–{} of {total}",
            offset.saturating_add(1),
            end
        ))
        .size(mneme_desktop::design::TEXT_XS),
        iced::widget::button("Next")
            .padding([3, 7])
            .style(mneme_desktop::design::ghost_button)
            .on_press(Message::SearchResultsPage(true)),
    ]
    .spacing(mneme_desktop::design::SPACE_XS)
    .align_y(iced::Alignment::Center)
    .into()
}

pub(super) fn search_completeness(
    search: &mneme_desktop::notes::query::NoteSearch,
) -> iced::Element<'static, Message> {
    let mut status = iced::widget::column![];
    if !search.exhaustive {
        let reason = if search.index_truncated {
            format!(
                "index bound reached: at most {} of {} notes are indexed",
                mneme_notes::vault::INDEX_NOTE_LIMIT,
                search.total
            )
        } else if !search.skipped.is_empty() {
            format!("{} source(s) were skipped", search.skipped.len())
        } else {
            "search result bound reached; more matches may exist".to_owned()
        };
        status = status.push(
            iced::widget::text(format!("Search incomplete: {reason}."))
                .size(mneme_desktop::design::TEXT_XS)
                .style(mneme_desktop::design::faint_text),
        );
    }
    for skipped in &search.skipped {
        status = status.push(
            iced::widget::text(skipped.clone())
                .size(mneme_desktop::design::TEXT_XS)
                .style(mneme_desktop::design::faint_text),
        );
    }
    status.into()
}

pub(super) fn search_hit_lines<'a>(
    search: &'a mneme_desktop::notes::query::NoteSearch,
    offset: usize,
) -> iced::Element<'a, Message> {
    let mut hits = iced::widget::column![];
    for hit in search.hits.iter().skip(offset).take(SEARCH_NOTE_PAGE_SIZE) {
        hits = hits.push(
            iced::widget::button(iced::widget::column![
                iced::widget::text(hit.note.title.clone()).size(mneme_desktop::design::TEXT_BODY),
                iced::widget::text(format!(
                    "{} · {} match(es) · {}",
                    hit.kind.label(),
                    hit.matches,
                    hit.note.path
                ))
                .size(mneme_desktop::design::TEXT_XS)
                .style(mneme_desktop::design::faint_text),
            ])
            .width(iced::Length::Fill)
            .padding([5, 7])
            .style(mneme_desktop::design::selectable(
                mneme_desktop::design::Selected::No,
            ))
            .on_press(Message::OpenNote(hit.note.document)),
        );
        for line in &hit.lines {
            hits = hits.push(
                iced::widget::button(
                    iced::widget::text(format!("L{}  {}", line.line, line.text))
                        .size(mneme_desktop::design::TEXT_XS)
                        .style(mneme_desktop::design::muted_text),
                )
                .width(iced::Length::Fill)
                .padding([3, 7])
                .style(mneme_desktop::design::ghost_button)
                .on_press(Message::OpenSearchLine {
                    document: hit.note.document,
                    line: line.line,
                }),
            );
        }
        if hit.lines.len() < hit.lines_total {
            hits = hits.push(
                iced::widget::button(iced::widget::text(format!(
                    "Show more lines ({} remaining)",
                    hit.lines_total.saturating_sub(hit.lines.len())
                )))
                .padding([3, 7])
                .style(mneme_desktop::design::ghost_button)
                .on_press(Message::MoreSearchLines(hit.note.document)),
            );
        }
        for passage in &hit.passages {
            hits = hits.push(search_passage(hit.note.document, passage));
        }
        if hit.passages.len() < hit.passages_total {
            hits = hits.push(
                iced::widget::button(iced::widget::text(format!(
                    "Show more passages ({} remaining)",
                    hit.passages_total.saturating_sub(hit.passages.len())
                )))
                .padding([3, 7])
                .style(mneme_desktop::design::ghost_button)
                .on_press(Message::MoreSearchPassages(hit.note.document)),
            );
        }
    }
    hits.into()
}

/// One recognized passage: where it lies in its original, whether a person
/// corrected it, and its text. Choosing it opens the note's Media tab there.
pub(super) fn search_passage(
    document: mneme_core::RecordId,
    passage: &mneme_notes::search::PassageMatch,
) -> iced::Element<'static, Message> {
    let location = passage
        .location
        .as_ref()
        .and_then(mneme_notes::ports::Location::media);
    let provenance = if passage.is_corrected {
        "corrected"
    } else {
        "machine recognition"
    };
    iced::widget::button(
        iced::widget::text(format!(
            "{} · {provenance}  {}",
            media::location_label(location.as_ref()),
            passage.excerpt
        ))
        .size(mneme_desktop::design::TEXT_XS)
        .style(mneme_desktop::design::muted_text),
    )
    .width(iced::Length::Fill)
    .padding([3, 7])
    .style(mneme_desktop::design::ghost_button)
    .on_press(Message::Media(editing::media::Event::Open(
        editing::media::Target {
            document,
            capture: passage.media,
            location,
        },
    )))
    .into()
}

/// Literal replace input or the paged, line-by-line review of every change.
pub(super) fn replacement_controls(state: &State) -> iced::Element<'_, Message> {
    let heading = iced::widget::text("Replace in notes")
        .size(mneme_desktop::design::TEXT_SM)
        .style(mneme_desktop::design::muted_text);
    let body = if let Some(preview) = state.replacement_preview.as_ref() {
        replacement_review(state, preview)
    } else {
        replacement_inputs(state)
    };
    iced::widget::column![heading, body]
        .spacing(mneme_desktop::design::SPACE_XS)
        .into()
}

pub(super) fn replacement_review<'a>(
    state: &'a State,
    preview: &'a mneme_desktop::notes::replace::ReplacementPreview,
) -> iced::Element<'a, Message> {
    let total = preview.changes.len();
    let last_start =
        total.saturating_sub(1) / REPLACEMENT_REVIEW_PAGE_SIZE * REPLACEMENT_REVIEW_PAGE_SIZE;
    let offset = state.replacement_offset.min(last_start);
    let end = offset
        .saturating_add(REPLACEMENT_REVIEW_PAGE_SIZE)
        .min(total);
    let mut review = iced::widget::column![iced::widget::text(format!(
        "Reviewing {} line change(s) across {} note(s) · changes {}–{} of {}",
        total,
        preview.sources.len(),
        offset.saturating_add(1),
        end,
        total
    ))]
    .spacing(mneme_desktop::design::SPACE_XS);
    if total > REPLACEMENT_REVIEW_PAGE_SIZE {
        review = review.push(
            iced::widget::row![
                iced::widget::button("Previous changes")
                    .padding([3, 7])
                    .style(mneme_desktop::design::ghost_button)
                    .on_press(Message::ReplacementReviewPage(false)),
                iced::widget::button("Next changes")
                    .padding([3, 7])
                    .style(mneme_desktop::design::ghost_button)
                    .on_press(Message::ReplacementReviewPage(true)),
            ]
            .spacing(mneme_desktop::design::SPACE_XS),
        );
    }
    for change in preview
        .changes
        .iter()
        .skip(offset)
        .take(REPLACEMENT_REVIEW_PAGE_SIZE)
    {
        review = review.push(replacement_change_card(change));
    }
    review = review.push(replacement_review_actions());
    review.into()
}

pub(super) fn replacement_change_card(
    change: &mneme_desktop::notes::replace::ReplacementChange,
) -> iced::Element<'_, Message> {
    iced::widget::container(
        iced::widget::column![
            iced::widget::text(format!(
                "{} · {} · line {}",
                change.title, change.path, change.line
            )),
            iced::widget::text(format!("Before: {}", change.before)),
            iced::widget::text(format!("After: {}", change.after)),
        ]
        .spacing(2),
    )
    .padding(6)
    .style(mneme_desktop::design::card)
    .into()
}

pub(super) fn replacement_review_actions() -> iced::Element<'static, Message> {
    iced::widget::column![
        iced::widget::button("Commit all as one revision")
            .width(iced::Length::Fill)
            .padding([5, 8])
            .style(mneme_desktop::design::primary_button)
            .on_press(Message::CommitReplace),
        iced::widget::button("Cancel")
            .width(iced::Length::Fill)
            .padding([5, 8])
            .style(mneme_desktop::design::ghost_button)
            .on_press(Message::CancelReplacePreview),
    ]
    .spacing(mneme_desktop::design::SPACE_XS)
    .into()
}

pub(super) fn replacement_inputs(state: &State) -> iced::Element<'_, Message> {
    iced::widget::column![
        iced::widget::text_input("Find literal text", &state.replacement_find)
            .on_input(Message::ReplacementFind)
            .style(mneme_desktop::design::text_input_style),
        iced::widget::text_input("Replace with", &state.replacement_text)
            .on_input(Message::ReplacementText)
            .style(mneme_desktop::design::text_input_style),
        iced::widget::button("Replace in notes…")
            .padding([5, 8])
            .style(mneme_desktop::design::primary_button)
            .on_press(Message::PreviewReplace),
    ]
    .into()
}
