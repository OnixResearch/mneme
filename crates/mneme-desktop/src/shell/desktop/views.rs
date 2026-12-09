//! View construction for the desktop shell.
//!
//! The state machine, message loop and state type live in `main`; these items
//! only read `State` and build widgets.

use super::*;

mod comments;
pub(super) mod engine;
pub(super) mod epistemics;
mod layouts;
mod media;
mod pages;
mod spatial;
pub(super) mod sync;
mod voice;

pub(super) fn canvas_pane(state: &State) -> iced::Element<'_, Message> {
    spatial::pane(state)
}

pub(super) fn header_bar(
    state: &State,
    layout: mneme_desktop::design::ShellLayout,
) -> iced::Element<'_, Message> {
    // The vault is named by its folder, then by its scope.
    let place = state.folder_name.clone().or_else(|| {
        state
            .vault
            .as_ref()
            .and_then(|vault| vault.root().file_name())
            .map(|name| name.to_string_lossy().into_owned())
    });
    let scope = state
        .vault
        .as_ref()
        .map(|vault| match place.as_deref() {
            Some(place) => format!("{place} · {}", vault.scope()),
            None => vault.scope().to_string(),
        })
        .unwrap_or_default();
    let theme_label = if state.dark {
        "Light mode"
    } else {
        "Dark mode"
    };
    let mut row = iced::widget::row![
        iced::widget::container(iced::widget::space())
            .width(10)
            .height(10)
            .style(mneme_desktop::design::brand_dot),
        iced::widget::text("Mneme")
            .size(mneme_desktop::design::TEXT_LG)
            .font(bold_font()),
        iced::widget::text(scope)
            .size(mneme_desktop::design::TEXT_SM)
            .style(mneme_desktop::design::muted_text),
        iced::widget::text(footer(state))
            .size(mneme_desktop::design::TEXT_SM)
            .width(iced::Length::Fill)
            .style(mneme_desktop::design::muted_text),
    ]
    .spacing(mneme_desktop::design::SPACE_MD)
    .align_y(iced::Alignment::Center);
    if let Some(cancel) = cancel_work_button(state) {
        row = row.push(cancel);
    }
    let legend = iced::widget::text(navigation::chords::shortcut_hint(state))
        .size(mneme_desktop::design::TEXT_XS)
        .style(mneme_desktop::design::faint_text);
    let theme_button =
        iced::widget::button(iced::widget::text(theme_label).size(mneme_desktop::design::TEXT_SM))
            .padding([5, 10])
            .style(mneme_desktop::design::secondary_button)
            .on_press(Message::ToggleTheme);
    let content: iced::Element<'_, Message> = match layout {
        mneme_desktop::design::ShellLayout::Wide => row.push(legend).push(theme_button).into(),
        // The legend takes its own line: beside the status text it would take
        // all the width and leave the status none.
        mneme_desktop::design::ShellLayout::Compact => {
            iced::widget::column![row.push(theme_button), legend.width(iced::Length::Fill),]
                .spacing(mneme_desktop::design::SPACE_XS)
                .into()
        }
    };
    iced::widget::container(content)
        .padding([10, 14])
        .style(mneme_desktop::design::header)
        .into()
}

/// The work a Cancel control would stop, if any is running.
pub(super) fn running_work(state: &State) -> Option<&'static str> {
    if state.work.command.instruction.is_some() {
        Some("Cancel command")
    } else if editing::voice::is_transcribing(state) {
        Some("Stop transcription")
    } else if state.work.load_wait != LoadWait::Idle {
        Some("Cancel load")
    } else {
        None
    }
}

/// The button that stops the work that is running.
fn cancel_work_button(state: &State) -> Option<iced::Element<'_, Message>> {
    let label = running_work(state)?;
    Some(
        iced::widget::button(iced::widget::text(label).size(mneme_desktop::design::TEXT_SM))
            .padding([5, 10])
            .style(mneme_desktop::design::secondary_button)
            .on_press(Message::CancelWork)
            .into(),
    )
}

pub(in crate::shell::desktop) fn bold_font() -> iced::Font {
    mneme_desktop::design::typeface::support().bold()
}

/// Identify the revision and erasure generation a panel was built from.
///
/// Panels must use one revision or mark the difference, and a view of an
/// erased scope must name the generation it reflects (DesktopAudit-15).
fn metadata_label(metadata: &mneme_desktop::model::views::ViewMetadata, state: &State) -> String {
    let mut label = format!(
        "revision {} · erasure generation {} · scope {}",
        metadata.revision, metadata.generation, metadata.scope
    );
    if let Some(current) = state
        .controller
        .as_ref()
        .map(|controller| controller.state())
        && (current.revision != metadata.revision || current.generation != metadata.generation)
    {
        label.push_str(&format!(
            " · differs from the open note (revision {} generation {})",
            current.revision, current.generation
        ));
    }
    label
}

fn monospace_font() -> iced::Font {
    mneme_desktop::design::typeface::support().monospace()
}

pub(super) fn sidebar(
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
fn sidebar_inbox_button(state: &State) -> iced::Element<'static, Message> {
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
fn sidebar_header(state: &State) -> iced::Element<'static, Message> {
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

fn sidebar_archive_button(state: &State, label: String) -> iced::Element<'static, Message> {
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
const SIDEBAR_ROW_HEIGHT: f32 = 32.0;
/// The list viewport assumed until the scrollable reports its own.
const SIDEBAR_INITIAL_VIEWPORT: f32 = 1600.0;

/// Search results and the search status, shown above the note list.
fn sidebar_search(state: &State) -> iced::Element<'_, Message> {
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

pub(super) fn bookmarks_section(state: &State) -> iced::Element<'_, Message> {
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
fn sidebar_search_mode(state: &State) -> iced::Element<'_, Message> {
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
fn sidebar_note_rows(state: &State) -> iced::Element<'_, Message> {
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
fn sidebar_folder_rows(state: &State) -> iced::Element<'_, Message> {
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
fn sidebar_folder_row(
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
fn sidebar_note_row(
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
fn sidebar_folder_status(state: &State) -> iced::Element<'_, Message> {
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

fn sidebar_new_note(state: &State) -> iced::Element<'_, Message> {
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

fn sidebar_clip_form(state: &State) -> iced::Element<'_, Message> {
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

fn search_results<'a>(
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

fn search_result_pager(total: usize, offset: usize, end: usize) -> iced::Element<'static, Message> {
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

fn search_completeness(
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

fn search_hit_lines<'a>(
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
fn search_passage(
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
fn replacement_controls(state: &State) -> iced::Element<'_, Message> {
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

fn replacement_review<'a>(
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

fn replacement_change_card(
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

fn replacement_review_actions() -> iced::Element<'static, Message> {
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

fn replacement_inputs(state: &State) -> iced::Element<'_, Message> {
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

pub(super) fn main_pane(
    state: &State,
    layout: mneme_desktop::design::ShellLayout,
) -> iced::Element<'_, Message> {
    if let Some(pane) = focused_editor_pane(state) {
        return pane;
    }
    if state.navigation.link_graph.is_some() {
        return graph_pane(state);
    }
    if state.plugins.is_panel_open {
        return plugins::panel(state);
    }
    if state.navigation.is_inbox_open {
        return inbox_pane(state);
    }
    if state.epistemics.is_open() {
        return epistemics::pane(state);
    }
    if state.sync_panel.is_open() {
        return sync::pane(state);
    }
    if state.context_tab == ContextTab::Engine {
        return engine::memory_pane(state);
    }
    note_pane(state, layout)
}

fn focused_editor_pane(state: &State) -> Option<iced::Element<'_, Message>> {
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

/// The graph pane's title, counts, scope switch and way back.
fn graph_heading(state: &State) -> iced::Element<'static, Message> {
    iced::widget::row![
        graph_title(state),
        graph_scope_button(
            state,
            "Clusters & Entities",
            navigation::GraphScope::Cluster
        ),
        graph_scope_button(state, "This note", navigation::GraphScope::Around),
        graph_scope_button(state, "Whole vault", navigation::GraphScope::Whole),
        iced::widget::button("Back to notes")
            .padding([5, 10])
            .style(mneme_desktop::design::secondary_button)
            .on_press(Message::Structured(navigation::Structured::CloseGraph)),
    ]
    .spacing(mneme_desktop::design::SPACE_SM)
    .align_y(iced::Alignment::Center)
    .into()
}

/// The heading's title and summary column.
fn graph_title(state: &State) -> iced::Element<'static, Message> {
    let is_cluster = state.navigation.link_graph == Some(navigation::GraphScope::Cluster);
    let title = if is_cluster {
        "Graph & Clusters"
    } else {
        "Graph"
    };
    graph_title_column(title, graph_summary(state, is_cluster))
}

/// The title and summary as one column.
fn graph_title_column(title: &'static str, summary: String) -> iced::Element<'static, Message> {
    iced::widget::column![
        iced::widget::text(title)
            .size(mneme_desktop::design::TEXT_XL)
            .font(bold_font()),
        iced::widget::text(summary)
            .size(mneme_desktop::design::TEXT_SM)
            .style(mneme_desktop::design::muted_text),
    ]
    .spacing(2)
    .width(iced::Length::Fill)
    .into()
}

/// The counts under the graph title, for the cluster or link graph scope.
fn graph_summary(state: &State, is_cluster: bool) -> String {
    if is_cluster {
        return cluster::summary_text(state);
    }
    match state.link_graph.as_ref() {
        Some(graph) if graph.is_truncated() => format!(
            "{} notes · {} links · the {} most linked of {}",
            graph.nodes.len(),
            graph.edges.len(),
            graph.nodes.len(),
            graph.total
        ),
        Some(graph) => format!("{} notes · {} links", graph.nodes.len(), graph.edges.len()),
        None => "Indexing the notes …".to_owned(),
    }
}

/// One graph scope switch button.
fn graph_scope_button(
    state: &State,
    label: &'static str,
    choice: navigation::GraphScope,
) -> iced::Element<'static, Message> {
    let is_selected = state.navigation.link_graph == Some(choice);
    iced::widget::button(iced::widget::text(label).size(mneme_desktop::design::TEXT_SM))
        .padding([4, 9])
        .style(mneme_desktop::design::selectable(if is_selected {
            mneme_desktop::design::Selected::Yes
        } else {
            mneme_desktop::design::Selected::No
        }))
        .on_press(Message::Structured(navigation::Structured::SetGraphScope(
            choice,
        )))
        .into()
}

/// The graph's filter, the orphan and archive switches, the groups, the
/// local graph's depth, and the legend of the groups drawn.
fn graph_controls(state: &State) -> iced::Element<'_, Message> {
    let lens = &state.navigation.graph_lens;
    let choice = |label: String, is_chosen: bool, message: navigation::Structured| {
        iced::widget::button(iced::widget::text(label).size(mneme_desktop::design::TEXT_XS))
            .padding([3, 8])
            .style(mneme_desktop::design::selectable(if is_chosen {
                mneme_desktop::design::Selected::Yes
            } else {
                mneme_desktop::design::Selected::No
            }))
            .on_press(Message::Structured(message))
    };
    let mut row = iced::widget::row![
        iced::widget::text_input("Filter: words, tag:name, path:text", &lens.query)
            .on_input(|query| Message::Structured(navigation::Structured::GraphFilter(query)))
            .size(mneme_desktop::design::TEXT_SM)
            .style(mneme_desktop::design::text_input_style)
            .width(iced::Length::Fixed(240.0)),
        iced::widget::checkbox(lens.should_show_orphans)
            .label("Orphans")
            .on_toggle(
                |is_shown| Message::Structured(navigation::Structured::GraphOrphans(is_shown))
            )
            .size(14)
            .text_size(mneme_desktop::design::TEXT_SM),
        iced::widget::checkbox(lens.should_show_archived)
            .label("Archived")
            .on_toggle(
                |is_shown| Message::Structured(navigation::Structured::GraphArchived(is_shown))
            )
            .size(14)
            .text_size(mneme_desktop::design::TEXT_SM),
    ]
    .spacing(mneme_desktop::design::SPACE_SM)
    .align_y(iced::Alignment::Center);
    for (label, grouping) in [
        ("One color", mneme_notes::listing::graph::Grouping::Plain),
        ("By tag", mneme_notes::listing::graph::Grouping::Tag),
        ("By folder", mneme_notes::listing::graph::Grouping::Folder),
    ] {
        row = row.push(choice(
            label.to_owned(),
            lens.grouping == grouping,
            navigation::Structured::GraphGroups(grouping),
        ));
    }
    if state.navigation.link_graph == Some(navigation::GraphScope::Around) {
        for depth in 1..=mneme_notes::listing::graph::DEPTH_LIMIT {
            row = row.push(choice(
                format!("{depth} link{}", if depth == 1 { "" } else { "s" }),
                state.navigation.graph_depth == depth,
                navigation::Structured::GraphDepth(depth),
            ));
        }
    }
    let mut controls = iced::widget::column![row.wrap()].spacing(mneme_desktop::design::SPACE_XS);
    if let Some(legend) = graph_legend(state) {
        controls = controls.push(legend);
    }
    controls.into()
}

/// Groups the graph's legend names at most.
const LEGEND_LIMIT: usize = 12;

/// The groups the graph draws, each with its color and count.
fn graph_legend(state: &State) -> Option<iced::Element<'_, Message>> {
    let graph = state.link_graph.as_ref()?;
    let groups = mneme_desktop::notes::graph::legend(graph);
    if groups.is_empty() {
        return None;
    }
    let mut legend = iced::widget::row![].spacing(mneme_desktop::design::SPACE_MD);
    for (group, color, count) in groups.iter().take(LEGEND_LIMIT) {
        legend = legend.push(
            iced::widget::rich_text([
                iced::widget::text::Span::<'static, String>::new("● ").color(*color),
                iced::widget::text::Span::new(format!("{group} · {count}")),
            ])
            .size(mneme_desktop::design::TEXT_XS),
        );
    }
    if groups.len() > LEGEND_LIMIT {
        legend = legend.push(
            iced::widget::text(format!("{} more groups", groups.len() - LEGEND_LIMIT))
                .size(mneme_desktop::design::TEXT_XS)
                .style(mneme_desktop::design::faint_text),
        );
    }
    Some(legend.wrap().into())
}

/// The link graph or SQLite-backed cluster & entity explorer, drawn on a
/// canvas where clicks open notes or inspect entity/edge provenance.
pub(in crate::shell::desktop) fn graph_pane(state: &State) -> iced::Element<'_, Message> {
    let heading = graph_heading(state);
    if state.navigation.link_graph == Some(navigation::GraphScope::Cluster) {
        return graph_cluster_pane(state, heading);
    }
    graph_canvas_pane(state, heading, graph_controls(state))
}

/// The cluster explorer, with the graph heading above it.
fn graph_cluster_pane<'a>(
    state: &'a State,
    heading: iced::Element<'a, Message>,
) -> iced::Element<'a, Message> {
    iced::widget::container(
        iced::widget::column![heading, cluster::view(state)]
            .spacing(mneme_desktop::design::SPACE_MD)
            .padding(mneme_desktop::design::SPACE_LG),
    )
    .width(iced::Length::Fill)
    .height(iced::Length::Fill)
    .style(mneme_desktop::design::card)
    .into()
}

/// The link graph, with the heading, controls and canvas stacked.
fn graph_canvas_pane<'a>(
    state: &'a State,
    heading: iced::Element<'a, Message>,
    controls: iced::Element<'a, Message>,
) -> iced::Element<'a, Message> {
    let open = state
        .controller
        .as_ref()
        .map(|controller| controller.state().document);
    let body = graph_body(state, open);
    iced::widget::container(
        iced::widget::column![heading, controls, body]
            .spacing(mneme_desktop::design::SPACE_MD)
            .padding(mneme_desktop::design::SPACE_LG),
    )
    .width(iced::Length::Fill)
    .height(iced::Length::Fill)
    .style(mneme_desktop::design::card)
    .into()
}

/// The graph canvas, or the notice that there is nothing to draw.
fn graph_body<'a>(
    state: &'a State,
    open: Option<mneme_core::RecordId>,
) -> iced::Element<'a, Message> {
    match state.link_graph.as_ref() {
        Some(graph) if !graph.nodes.is_empty() => graph_canvas(state, graph, open),
        Some(_) | None => iced::widget::text("No notes to draw yet.")
            .size(mneme_desktop::design::TEXT_SM)
            .style(mneme_desktop::design::muted_text)
            .into(),
    }
}

/// The graph canvas, with the hover card of the note under the pointer in
/// its top right corner.
fn graph_canvas<'a>(
    state: &'a State,
    graph: &'a mneme_notes::listing::graph::Drawing,
    open: Option<mneme_core::RecordId>,
) -> iced::Element<'a, Message> {
    let canvas: iced::Element<'a, Message> = iced::widget::canvas(
        mneme_desktop::notes::graph::Canvas::new(graph, open, Message::OpenNote).on_hover(
            |left, entered| Message::Glance {
                left: left.map(navigation::Glance::Node),
                entered: entered.map(navigation::Glance::Node),
            },
        ),
    )
    .width(iced::Length::Fill)
    .height(iced::Length::Fill)
    .into();
    // The card is a layer of its own that is always there, so opening it
    // leaves the canvas, and the reader's pan and zoom, as they were.
    let card: iced::Element<'a, Message> = match state.navigation.glancing.card() {
        Some((navigation::Glance::Node(_), card)) => glance_card(state, card),
        Some(_) | None => iced::widget::space().into(),
    };
    let corner = iced::widget::container(card)
        .width(iced::Length::Fill)
        .align_x(iced::alignment::Horizontal::Right)
        .padding(mneme_desktop::design::SPACE_SM);
    iced::widget::stack![canvas, corner].into()
}

/// The inbox: proposals waiting for a decision, the inspector of the one
/// being reviewed, and what other actors recorded.
fn inbox_pane(state: &State) -> iced::Element<'_, Message> {
    let now =
        <mneme_store::SystemClock as mneme_store::Clock>::now(&mneme_store::SystemClock).nanos();
    let mut content =
        iced::widget::column![inbox_heading(state)].spacing(mneme_desktop::design::SPACE_MD);
    content = content
        .extend(inbox_conflicts(state))
        .extend(inbox_missing(state))
        .extend(inbox_unmerged(state))
        .extend(plugins::inbox_edits(state))
        .extend(comments::inbox_waiting(state));
    match state.inbox.as_ref() {
        Some(inbox) => {
            content = content.push(inbox_proposals(&inbox.proposals, now));
            match inbox_review_card(state, inbox) {
                Some(card) => content = content.push(card),
                None if !state.claim_message.is_empty() => {
                    content = content.push(
                        iced::widget::text(state.claim_message.as_str())
                            .size(mneme_desktop::design::TEXT_SM)
                            .style(mneme_desktop::design::muted_text),
                    );
                }
                None => {}
            }
            if state.navigation.is_inspector_expanded && state.claim_inspector.is_some() {
                content = content.push(engine::inspector_section(state));
            }
            content = content.push(inbox_activity(&inbox.activity, now));
        }
        None => {
            content = content.push(
                iced::widget::text(if state.inbox_message.is_empty() {
                    "Reading the inbox …"
                } else {
                    state.inbox_message.as_str()
                })
                .size(mneme_desktop::design::TEXT_SM)
                .style(mneme_desktop::design::muted_text),
            );
        }
    }
    iced::widget::container(
        iced::widget::scrollable(content.padding(mneme_desktop::design::SPACE_LG))
            .style(mneme_desktop::design::scrollable_style)
            .height(iced::Length::Fill),
    )
    .width(iced::Length::Fill)
    .height(iced::Length::Fill)
    .style(mneme_desktop::design::card)
    .into()
}

/// The proposal under review: its claim, who proposed it, its quoted evidence
/// and the decision; the full inspector is one click away.
fn inbox_review_card<'a>(
    state: &'a State,
    inbox: &'a mneme_desktop::model::review::Inbox,
) -> Option<iced::Element<'a, Message>> {
    let mneme_desktop::model::views::audit::ClaimInspector::Available {
        explanation,
        evidence,
        ..
    } = state.claim_inspector.as_ref()?
    else {
        return None;
    };
    let assertion = &explanation.assertion;
    let is_proposed = assertion.lifecycle == mneme_core::Lifecycle::Proposed;
    let card = review_card_claim(assertion, inbox, evidence);
    Some(review_card_container(review_card_body(
        state,
        card,
        is_proposed,
    )))
}

/// The rationale input, actions and message that follow the claim.
fn review_card_body<'a>(
    state: &'a State,
    mut card: iced::widget::Column<'a, Message>,
    is_proposed: bool,
) -> iced::widget::Column<'a, Message> {
    if is_proposed {
        card = card.push(review_rationale_input(state));
    }
    card = card.push(review_card_actions(state, is_proposed));
    if let Some(message) = review_card_message(state) {
        card = card.push(message);
    }
    card
}

/// The optional rationale the reviewer types with the decision.
fn review_rationale_input(state: &State) -> iced::Element<'_, Message> {
    iced::widget::text_input("Why (optional)", &state.proposal_rationale)
        .on_input(Message::ProposalRationale)
        .style(mneme_desktop::design::text_input_style)
        .into()
}

/// The last decision's message, when there is one.
fn review_card_message(state: &State) -> Option<iced::Element<'_, Message>> {
    if state.proposal_message.is_empty() {
        return None;
    }
    Some(
        iced::widget::text(state.proposal_message.as_str())
            .size(mneme_desktop::design::TEXT_SM)
            .style(mneme_desktop::design::muted_text)
            .into(),
    )
}

/// Frame the review card as the raised surface of the inbox pane.
fn review_card_container<'a>(
    card: iced::widget::Column<'a, Message>,
) -> iced::Element<'a, Message> {
    iced::widget::container(card)
        .padding(mneme_desktop::design::SPACE_MD)
        .width(iced::Length::Fill)
        .style(mneme_desktop::design::raised_surface)
        .into()
}

/// The claim under review, who proposed it, and up to three quoted excerpts
/// of its evidence.
fn review_card_claim<'a>(
    assertion: &mneme_memory::AssertionView,
    inbox: &mneme_desktop::model::review::Inbox,
    evidence: &[mneme_desktop::model::views::audit::ClaimEvidence],
) -> iced::widget::Column<'a, Message> {
    let claim = inbox
        .proposals
        .items
        .iter()
        .find(|proposal| proposal.claim == assertion.record.record_id)
        .map_or_else(
            || {
                format!(
                    "{}: {}",
                    assertion.predicate,
                    mneme_core::text::render(&assertion.value)
                )
            },
            mneme_notes::listing::inbox::claim_text,
        );
    let mut card = iced::widget::column![
        iced::widget::text("Reviewing")
            .size(mneme_desktop::design::TEXT_XS)
            .style(mneme_desktop::design::faint_text),
        iced::widget::text(claim)
            .size(mneme_desktop::design::TEXT_MD)
            .font(bold_font()),
        iced::widget::text(format!(
            "proposed by {} · {}",
            assertion.asserted_by,
            assertion.lifecycle.symbol()
        ))
        .size(mneme_desktop::design::TEXT_XS)
        .style(mneme_desktop::design::faint_text),
    ]
    .spacing(mneme_desktop::design::SPACE_XS);
    if evidence.is_empty() {
        card = card.push(
            iced::widget::text("No evidence was attached to this proposal.")
                .size(mneme_desktop::design::TEXT_SM)
                .style(mneme_desktop::design::muted_text),
        );
    }
    for excerpt in evidence
        .iter()
        .filter_map(|item| item.explanation.excerpt.as_ref())
        .take(3)
    {
        card = card.push(
            iced::widget::container(
                iced::widget::text(String::from_utf8_lossy(&excerpt.bytes).into_owned())
                    .size(mneme_desktop::design::TEXT_SM),
            )
            .padding([4, 8])
            .width(iced::Length::Fill)
            .style(mneme_desktop::design::quote),
        );
    }
    card
}

/// Accept and Reject while the claim is proposed, and the details toggle.
fn review_card_actions(state: &State, is_proposed: bool) -> iced::Element<'static, Message> {
    let mut actions = iced::widget::row![].spacing(mneme_desktop::design::SPACE_SM);
    if is_proposed {
        actions = actions
            .push(
                iced::widget::button("Accept")
                    .padding([5, 14])
                    .style(mneme_desktop::design::primary_button)
                    .on_press(Message::AcceptProposal),
            )
            .push(
                iced::widget::button("Reject")
                    .padding([5, 14])
                    .style(mneme_desktop::design::secondary_button)
                    .on_press(Message::RejectProposal),
            );
    }
    actions
        .push(
            iced::widget::button(if state.navigation.is_inspector_expanded {
                "Hide details"
            } else {
                "Details"
            })
            .padding([5, 12])
            .style(mneme_desktop::design::ghost_button)
            .on_press(Message::Navigation(
                navigation::Action::ToggleInspectorDetails,
            )),
        )
        .into()
}

fn inbox_heading(state: &State) -> iced::Element<'_, Message> {
    let waiting = state
        .inbox
        .as_ref()
        .map_or(0, |inbox| inbox.proposals.total);
    let parts: Vec<String> = [
        match waiting {
            0 => None,
            1 => Some("one proposal waits for your review".to_owned()),
            count => Some(format!("{count} proposals wait for your review")),
        },
        match state.conflicts.len() {
            0 => None,
            1 => Some("one note changed on two devices".to_owned()),
            count => Some(format!("{count} notes changed on two devices")),
        },
        match state.unmerged.len() {
            0 => None,
            1 => Some("one merge is unfinished".to_owned()),
            count => Some(format!("{count} merges are unfinished")),
        },
        match state.missing_files.len() {
            0 => None,
            1 => Some("one file is missing".to_owned()),
            count => Some(format!("{count} files are missing")),
        },
        match state.plugins.pending.len() {
            0 => None,
            1 => Some("one plugin edit waits for your review".to_owned()),
            count => Some(format!("{count} plugin edits wait for your review")),
        },
        match state.inbox.as_ref().map_or(0, |inbox| inbox.comments.len()) {
            0 => None,
            1 => Some("one comment waits for your review".to_owned()),
            count => Some(format!("{count} comments wait for your review")),
        },
    ]
    .into_iter()
    .flatten()
    .collect();
    let summary = match parts.split_first() {
        None => "Nothing waits for your review.".to_owned(),
        Some((first, rest)) => {
            let mut sentence = first.clone();
            if let Some(initial) = sentence.get(..1).map(str::to_uppercase) {
                sentence.replace_range(..1, &initial);
            }
            rest.iter()
                .fold(sentence, |sentence, part| format!("{sentence}; {part}"))
                + "."
        }
    };
    iced::widget::row![
        iced::widget::column![
            iced::widget::text("Inbox")
                .size(mneme_desktop::design::TEXT_XL)
                .font(bold_font()),
            iced::widget::text(summary)
                .size(mneme_desktop::design::TEXT_SM)
                .style(mneme_desktop::design::muted_text),
        ]
        .spacing(2)
        .width(iced::Length::Fill),
        iced::widget::button("Back to notes")
            .padding([5, 10])
            .style(mneme_desktop::design::secondary_button)
            .on_press(Message::Navigation(navigation::Action::CloseInbox)),
    ]
    .spacing(mneme_desktop::design::SPACE_MD)
    .align_y(iced::Alignment::Center)
    .into()
}

/// Lines of differences one conflict card shows at most.
const DIFFERENCE_LINE_LIMIT: usize = 200;

/// Notes changed on two devices: each copy a file-sync tool kept, how it
/// differs, and what to keep.
fn inbox_conflicts(state: &State) -> Option<iced::Element<'_, Message>> {
    if state.conflicts.is_empty() {
        return None;
    }
    let mut section = iced::widget::column![
        iced::widget::text("Changed on two devices")
            .size(mneme_desktop::design::TEXT_MD)
            .font(bold_font()),
        iced::widget::text(
            "A sync tool kept the other device's version beside these notes. \
             Keep one version, or both as separate notes."
        )
        .size(mneme_desktop::design::TEXT_SM)
        .style(mneme_desktop::design::muted_text),
    ]
    .spacing(mneme_desktop::design::SPACE_XS);
    for item in &state.conflicts {
        section = section.push(conflict_card(state, item));
    }
    Some(section.into())
}

/// One conflict: the note, the copy, the differences when shown, and the
/// three ways to settle it.
fn conflict_card<'a>(
    state: &'a State,
    item: &'a mneme_desktop::notes::folder::Conflicted,
) -> iced::Element<'a, Message> {
    let copy = &item.conflict.copy;
    let is_compared = state.compared_copy.as_ref() == Some(copy);
    let mut card = iced::widget::column![
        iced::widget::text(item.conflict.original.as_str())
            .size(mneme_desktop::design::TEXT_BODY)
            .font(bold_font()),
        iced::widget::text(format!("other version: {copy}"))
            .size(mneme_desktop::design::TEXT_XS)
            .style(mneme_desktop::design::faint_text),
        iced::widget::button(
            iced::widget::text(if is_compared {
                "Hide differences"
            } else {
                "Show differences"
            })
            .size(mneme_desktop::design::TEXT_SM)
        )
        .padding([4, 10])
        .style(mneme_desktop::design::ghost_button)
        .on_press(Message::Syncing(navigation::Syncing::Compare(copy.clone()))),
    ]
    .spacing(mneme_desktop::design::SPACE_XS);
    if is_compared {
        if let Some(three_way) = item.three_way.as_ref() {
            card = card.push(three_way_hunks_view(three_way));
        } else if let Some(fallback) = item.merge_fallback.as_ref() {
            let notice = match fallback {
                mneme_desktop::notes::folder::merge::MergeFallback::AncestorForgottenOrErased => {
                    "Shared ancestor was forgotten or erased; reviewing as two-way conflict (no forgotten bytes resurrected).".to_owned()
                }
                mneme_desktop::notes::folder::merge::MergeFallback::NoPriorAncestor => {
                    "No prior committed ancestor revision; reviewing as two-way conflict.".to_owned()
                }
                mneme_desktop::notes::folder::merge::MergeFallback::MergeRefused(reason)
                | mneme_desktop::notes::folder::merge::MergeFallback::NotConcurrent(reason) => {
                    format!("Two-way review: {reason}.")
                }
            };
            card = card.push(
                iced::widget::text(notice)
                    .size(mneme_desktop::design::TEXT_XS)
                    .style(mneme_desktop::design::muted_text),
            );
        }
        card = card.push(differences(&item.comparison));
        if let Some(review) = item.review() {
            card = card.push(conflict_actions(review));
        }
    }
    iced::widget::container(card)
        .padding(mneme_desktop::design::SPACE_MD)
        .width(iced::Length::Fill)
        .style(mneme_desktop::design::raised_surface)
        .into()
}

fn three_way_hunks_view(
    three_way: &mneme_desktop::notes::folder::merge::ThreeWayConflict,
) -> iced::Element<'_, Message> {
    let mut section = iced::widget::column![
        iced::widget::text(format!(
            "Three-way merge: {} overlapping hunk(s) against ancestor {}",
            three_way.hunks.len(),
            three_way.ancestor_revision,
        ))
        .size(mneme_desktop::design::TEXT_SM)
        .font(bold_font()),
    ]
    .spacing(mneme_desktop::design::SPACE_XS);
    for hunk in three_way.hunks.iter().take(16) {
        let header = format!(
            "Hunk {} (ancestor lines {}..{})",
            hunk.index.saturating_add(1),
            hunk.ancestor_line_start.saturating_add(1),
            hunk.ancestor_line_end.saturating_add(1),
        );
        let ancestor = hunk.ancestor_lines.concat();
        let local = hunk.local_lines.concat();
        let remote = hunk.remote_lines.concat();
        section = section.push(
            iced::widget::container(
                iced::widget::column![
                    iced::widget::text(header)
                        .size(mneme_desktop::design::TEXT_XS)
                        .font(bold_font()),
                    iced::widget::text(format!("Ancestor: {}", ancestor.trim_end()))
                        .size(mneme_desktop::design::TEXT_XS)
                        .font(monospace_font())
                        .style(mneme_desktop::design::faint_text),
                    iced::widget::text(format!("Local:    {}", local.trim_end()))
                        .size(mneme_desktop::design::TEXT_XS)
                        .font(monospace_font()),
                    iced::widget::text(format!("Remote:   {}", remote.trim_end()))
                        .size(mneme_desktop::design::TEXT_XS)
                        .font(monospace_font())
                        .style(mneme_desktop::design::muted_text),
                ]
                .spacing(2),
            )
            .padding(mneme_desktop::design::SPACE_XS)
            .width(iced::Length::Fill)
            .style(mneme_desktop::design::card),
        );
    }
    section.into()
}

fn conflict_actions(
    review: &mneme_desktop::notes::folder::ConflictReview,
) -> iced::Element<'static, Message> {
    let settle = |label: &'static str, resolution: mneme_desktop::notes::folder::Resolution| {
        iced::widget::button(iced::widget::text(label).size(mneme_desktop::design::TEXT_SM))
            .padding([4, 10])
            .style(mneme_desktop::design::secondary_button)
            .on_press(Message::Syncing(navigation::Syncing::Settle(
                Box::new(review.clone()),
                resolution,
            )))
    };
    let mut row = iced::widget::row![
        settle(
            "Keep this version",
            mneme_desktop::notes::folder::Resolution::KeepCurrent
        ),
        settle(
            "Use the other version",
            mneme_desktop::notes::folder::Resolution::UseOther
        ),
        settle(
            "Keep both",
            mneme_desktop::notes::folder::Resolution::KeepBoth
        ),
    ]
    .spacing(mneme_desktop::design::SPACE_SM);
    if let Some(three_way) = review.three_way() {
        let keep_both_choices =
            vec![mneme_desktop::notes::folder::merge::HunkChoice::KeepBoth; three_way.hunks.len()];
        if let Ok(merged) = three_way.resolve_hunks(&keep_both_choices) {
            row = row.push(settle(
                "Merge hunks (keep both)",
                mneme_desktop::notes::folder::Resolution::UseMerged(merged),
            ));
        }
    }
    row.wrap().into()
}

/// The lines that differ between a note and its copy, removed lines marked
/// `-` and added ones `+`, with the unchanged lines between them counted.
fn differences(
    comparison: &Result<Vec<mneme_notes::vault::sync::Line>, String>,
) -> iced::Element<'_, Message> {
    let lines = match comparison {
        Ok(lines) => lines,
        Err(reason) => {
            return iced::widget::text(format!("Not compared: {reason}."))
                .size(mneme_desktop::design::TEXT_SM)
                .style(mneme_desktop::design::muted_text)
                .into();
        }
    };
    let changed = lines
        .iter()
        .filter(|line| line.change != mneme_notes::vault::sync::Change::Kept)
        .count();
    if changed == 0 {
        return iced::widget::text("The two versions hold the same lines.")
            .size(mneme_desktop::design::TEXT_SM)
            .style(mneme_desktop::design::muted_text)
            .into();
    }
    let mut column = iced::widget::column![].spacing(1);
    let mut unchanged: usize = 0;
    let mut shown: usize = 0;
    for line in lines {
        let (marker, style): (&str, fn(&iced::Theme) -> iced::widget::text::Style) = match line
            .change
        {
            mneme_notes::vault::sync::Change::Kept => {
                unchanged = unchanged.saturating_add(1);
                continue;
            }
            mneme_notes::vault::sync::Change::Removed => ("-", mneme_desktop::design::danger_text),
            mneme_notes::vault::sync::Change::Added => ("+", mneme_desktop::design::accent_text),
        };
        if unchanged > 0 {
            column = column.push(
                iced::widget::text(match unchanged {
                    1 => "··· 1 unchanged line".to_owned(),
                    count => format!("··· {count} unchanged lines"),
                })
                .size(mneme_desktop::design::TEXT_XS)
                .style(mneme_desktop::design::faint_text),
            );
            unchanged = 0;
        }
        if shown == DIFFERENCE_LINE_LIMIT {
            column = column.push(
                iced::widget::text(format!(
                    "Showing the first {DIFFERENCE_LINE_LIMIT} of {changed} changed lines."
                ))
                .size(mneme_desktop::design::TEXT_XS)
                .style(mneme_desktop::design::faint_text),
            );
            break;
        }
        column = column.push(
            iced::widget::text(format!("{marker} {}", line.text))
                .size(mneme_desktop::design::TEXT_SM)
                .font(monospace_font())
                .style(style),
        );
        shown = shown.saturating_add(1);
    }
    iced::widget::container(column)
        .padding([6, 10])
        .width(iced::Length::Fill)
        .style(mneme_desktop::design::quote)
        .into()
}

/// A missing file is recoverable until the reader explicitly forgets the note.
fn inbox_missing(state: &State) -> Option<iced::Element<'_, Message>> {
    if state.missing_files.is_empty() {
        return None;
    }
    let mut section = iced::widget::column![
        iced::widget::text("Missing from the folder")
            .size(mneme_desktop::design::TEXT_MD)
            .font(bold_font()),
        iced::widget::text("The committed notes are still in this vault.")
            .size(mneme_desktop::design::TEXT_SM),
    ]
    .spacing(mneme_desktop::design::SPACE_XS);
    for file in &state.missing_files {
        section = section.push(missing_card(state, file));
    }
    Some(section.into())
}

fn missing_card<'a>(
    state: &State,
    file: &'a mneme_desktop::notes::folder::MissingFile,
) -> iced::Element<'a, Message> {
    let action =
        |choice| Message::Syncing(navigation::Syncing::Missing(Box::new(file.clone()), choice));
    let actions = if state.missing_confirmation.as_deref() == Some(file) {
        iced::widget::row![
            iced::widget::button("Forget permanently")
                .style(mneme_desktop::design::danger_button)
                .on_press(action(navigation::MissingChoice::ConfirmForget)),
            iced::widget::button("Cancel")
                .style(mneme_desktop::design::secondary_button)
                .on_press(Message::Syncing(navigation::Syncing::CancelMissingForget)),
        ]
    } else {
        iced::widget::row![
            iced::widget::button("Restore file")
                .style(mneme_desktop::design::secondary_button)
                .on_press(action(navigation::MissingChoice::Restore)),
            iced::widget::button("Forget note…")
                .style(mneme_desktop::design::ghost_button)
                .on_press(action(navigation::MissingChoice::AskForget)),
        ]
    };
    let card = iced::widget::column![
        iced::widget::text(file.path()).size(mneme_desktop::design::TEXT_BODY)
    ]
    .spacing(mneme_desktop::design::SPACE_XS);
    if state.missing_confirmation.as_deref() == Some(file) {
        card.push(
            iced::widget::text("This erases the note, its history and what was derived from it.")
                .size(mneme_desktop::design::TEXT_SM)
                .style(mneme_desktop::design::danger_text),
        )
        .push(actions.spacing(mneme_desktop::design::SPACE_SM).wrap())
        .into()
    } else {
        card.push(actions.spacing(mneme_desktop::design::SPACE_SM).wrap())
            .into()
    }
}

/// Notes whose committed source holds an unfinished git merge.
fn inbox_unmerged(state: &State) -> Option<iced::Element<'_, Message>> {
    if state.unmerged.is_empty() {
        return None;
    }
    let mut section = iced::widget::column![
        iced::widget::text("Unfinished merges")
            .size(mneme_desktop::design::TEXT_MD)
            .font(bold_font()),
        iced::widget::text(
            "These notes still hold git's <<<<<<<, ======= and >>>>>>> lines. \
             Open one, keep the lines you want and delete the markers."
        )
        .size(mneme_desktop::design::TEXT_SM)
        .style(mneme_desktop::design::muted_text),
    ]
    .spacing(mneme_desktop::design::SPACE_XS);
    for note in &state.unmerged {
        section = section.push(
            iced::widget::row![
                iced::widget::column![
                    iced::widget::text(note.title.as_str()).size(mneme_desktop::design::TEXT_BODY),
                    iced::widget::text(note.path.as_str())
                        .size(mneme_desktop::design::TEXT_XS)
                        .style(mneme_desktop::design::faint_text),
                ]
                .spacing(1)
                .width(iced::Length::Fill),
                iced::widget::button("Open")
                    .padding([4, 10])
                    .style(mneme_desktop::design::secondary_button)
                    .on_press(Message::Syncing(navigation::Syncing::OpenUnmerged(
                        note.document
                    ))),
            ]
            .spacing(mneme_desktop::design::SPACE_SM)
            .align_y(iced::Alignment::Center),
        );
    }
    Some(section.into())
}

/// The proposals waiting for review, newest first.
fn inbox_proposals(
    proposals: &mneme_notes::listing::inbox::Bounded<mneme_notes::listing::inbox::Proposal>,
    now: i64,
) -> iced::Element<'_, Message> {
    let mut section = iced::widget::column![
        iced::widget::text("Waiting for review")
            .size(mneme_desktop::design::TEXT_MD)
            .font(bold_font()),
    ]
    .spacing(mneme_desktop::design::SPACE_XS);
    if proposals.items.is_empty() {
        section = section.push(
            iced::widget::text("No proposals wait.")
                .size(mneme_desktop::design::TEXT_SM)
                .style(mneme_desktop::design::faint_text),
        );
    }
    for proposal in &proposals.items {
        let evidence = match proposal.evidence {
            0 => "no evidence".to_owned(),
            1 => "1 piece of evidence".to_owned(),
            count => format!("{count} pieces of evidence"),
        };
        section = section.push(
            iced::widget::row![
                iced::widget::column![
                    iced::widget::text(mneme_notes::listing::inbox::claim_text(proposal))
                        .size(mneme_desktop::design::TEXT_BODY),
                    iced::widget::text(format!(
                        "proposed by {} · {} · {evidence}",
                        proposal.proposed_by,
                        mneme_notes::listing::inbox::ago(now, proposal.at_nanos)
                    ))
                    .size(mneme_desktop::design::TEXT_XS)
                    .style(mneme_desktop::design::faint_text),
                ]
                .spacing(1)
                .width(iced::Length::Fill),
                iced::widget::button("Review")
                    .padding([4, 10])
                    .style(mneme_desktop::design::secondary_button)
                    .on_press(Message::Navigation(navigation::Action::ReviewClaim(
                        proposal.claim,
                    ))),
            ]
            .spacing(mneme_desktop::design::SPACE_SM)
            .align_y(iced::Alignment::Center),
        );
    }
    if proposals.is_truncated() {
        section = section.push(
            iced::widget::text(format!(
                "Showing the newest {} of {} proposals.",
                proposals.items.len(),
                proposals.total
            ))
            .size(mneme_desktop::design::TEXT_XS)
            .style(mneme_desktop::design::faint_text),
        );
    }
    section.into()
}

/// What other actors recorded, newest first.
fn inbox_activity(
    activity: &mneme_notes::listing::inbox::Bounded<mneme_notes::listing::inbox::Event>,
    now: i64,
) -> iced::Element<'_, Message> {
    let mut section = iced::widget::column![
        iced::widget::text("Recent activity")
            .size(mneme_desktop::design::TEXT_MD)
            .font(bold_font()),
    ]
    .spacing(mneme_desktop::design::SPACE_XS);
    if activity.items.is_empty() {
        section = section.push(
            iced::widget::text("No other actor has recorded anything in this vault.")
                .size(mneme_desktop::design::TEXT_SM)
                .style(mneme_desktop::design::faint_text),
        );
    }
    for event in &activity.items {
        let line = iced::widget::column![
            iced::widget::text(mneme_notes::listing::inbox::sentence(event))
                .size(mneme_desktop::design::TEXT_BODY),
            iced::widget::text(mneme_notes::listing::inbox::ago(now, event.at_nanos))
                .size(mneme_desktop::design::TEXT_XS)
                .style(mneme_desktop::design::faint_text),
        ]
        .spacing(1);
        let mut row = iced::widget::button(line)
            .width(iced::Length::Fill)
            .padding([4, 7])
            .style(mneme_desktop::design::ghost_button);
        if let Some(claim) = event.claim {
            row = row.on_press(Message::Navigation(navigation::Action::ReviewClaim(claim)));
        }
        section = section.push(row);
    }
    if activity.is_truncated() {
        section = section.push(
            iced::widget::text(format!(
                "Showing the newest {} of {} events.",
                activity.items.len(),
                activity.total
            ))
            .size(mneme_desktop::design::TEXT_XS)
            .style(mneme_desktop::design::faint_text),
        );
    }
    section.into()
}

fn note_pane(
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
fn note_heading<'a>(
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

fn image_attachment_controls(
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

/// The destination and optional site scope form drawn over the notes shell.
pub(super) fn export_dialog(state: &State) -> Option<iced::Element<'_, Message>> {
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

/// The suppression notice shown instead of the editor.
fn unavailable_note(reason: &str) -> iced::Element<'_, Message> {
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
fn note_path(state: &State) -> iced::Element<'_, Message> {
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
fn note_revision(state: &State) -> iced::Element<'_, Message> {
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

fn active_note_actions(state: &State) -> iced::Element<'static, Message> {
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

fn note_editor_body(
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
fn rendered_body(state: &State) -> iced::Element<'_, Message> {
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
fn is_title_part(state: &State, index: usize, part: &mneme_desktop::preview::Part) -> bool {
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
fn zoomed_parts(state: &State) -> Option<iced::Element<'_, Message>> {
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
fn rendered_part<'a>(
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
const SOURCE_EXCERPT_LINES: usize = 6;

/// The first lines of a part's source, with a mark when there are more.
fn source_excerpt(state: &State, lines: &std::ops::Range<usize>) -> String {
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
fn part_editor(state: &State) -> iced::Element<'_, Message> {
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
fn end_of_note(state: &State) -> iced::Element<'_, Message> {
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
fn draft_recovery_section(state: &State) -> iced::Element<'_, Message> {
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

fn draft_inventory_content(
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

fn draft_candidate_row(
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
fn draft_row_body<'a>(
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
fn draft_identity(candidate: &mneme_desktop::model::views::persistence::DraftCandidate) -> String {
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

fn empty_note_content(state: &State) -> iced::Element<'_, Message> {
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
fn empty_note_guidance(state: &State) -> iced::Element<'_, Message> {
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
fn empty_note_actions<'a>(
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
fn empty_note_vault_details<'a>(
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

pub(super) fn footer(state: &State) -> String {
    // The outcome-and-focus status is exactly the text this footer rendered
    // before work could be in progress; the progress statuses are only prefixes
    // while a command or a read runs.
    let status = match (state.message.is_empty(), state.focus_status.is_empty()) {
        (true, true) => String::new(),
        (true, false) => state.focus_status.clone(),
        (false, true) => state.message.clone(),
        (false, false) => format!("{} · {}", state.message, state.focus_status),
    };
    let mut parts: Vec<String> = Vec::with_capacity(3);
    if !state.work.command.status.is_empty() {
        parts.push(state.work.command.status.clone());
    }
    if !state.work.load_status.is_empty() {
        parts.push(state.work.load_status.clone());
    }
    if !status.is_empty() {
        parts.push(status);
    }
    parts.join(" · ")
}

fn tab_button(
    label: &'static str,
    tab: ContextTab,
    current: ContextTab,
) -> iced::Element<'static, Message> {
    let marker = if tab == current { "▸ " } else { "" };
    iced::widget::button(
        iced::widget::text(format!("{marker}{label}")).size(mneme_desktop::design::TEXT_SM),
    )
    .padding([5, 10])
    .style(mneme_desktop::design::selectable(if tab == current {
        mneme_desktop::design::Selected::Yes
    } else {
        mneme_desktop::design::Selected::No
    }))
    .on_press(Message::SetContextTab(tab))
    .into()
}

pub(super) fn context_pane(
    state: &State,
    layout: mneme_desktop::design::ShellLayout,
) -> iced::Element<'_, Message> {
    let content = match state.context_tab {
        ContextTab::Links => links_section(state),
        ContextTab::Outline => navigation::outline_section(state),
        ContextTab::Properties => properties_section(state),
        ContextTab::Engine => memory_hint(state),
        ContextTab::Assistant => assistant_section(state),
        ContextTab::History => history_section(state),
        ContextTab::Comments => comments::section(state),
        ContextTab::Media => media::section(state),
        ContextTab::Direction => super::direction::view(state),
    };
    iced::widget::container(
        iced::widget::column![
            iced::widget::row![
                tab_button("Links", ContextTab::Links, state.context_tab),
                tab_button("Outline", ContextTab::Outline, state.context_tab),
                tab_button("Properties", ContextTab::Properties, state.context_tab),
                tab_button("Memory", ContextTab::Engine, state.context_tab),
                tab_button("Assistant", ContextTab::Assistant, state.context_tab),
                tab_button("History", ContextTab::History, state.context_tab),
                tab_button("Comments", ContextTab::Comments, state.context_tab),
                tab_button("Media", ContextTab::Media, state.context_tab),
                tab_button("Direction", ContextTab::Direction, state.context_tab),
            ]
            .spacing(4)
            .wrap(),
            iced::widget::scrollable(content)
                .style(mneme_desktop::design::scrollable_style)
                .height(iced::Length::Fill),
        ]
        .spacing(mneme_desktop::design::SPACE_SM)
        .padding(mneme_desktop::design::SPACE_MD),
    )
    .width(layout.context_width())
    .height(iced::Length::Fill)
    .style(mneme_desktop::design::card)
    .into()
}

fn assistant_section(state: &State) -> iced::Element<'_, Message> {
    let mut section = iced::widget::column![
        iced::widget::text("Note assistant")
            .size(mneme_desktop::design::TEXT_MD)
            .font(bold_font()),
        iced::widget::text(
            "Questions use bounded note search. Summaries and drafts stay proposals until you insert them; inserted text is still an unsaved editor draft."
        )
        .size(mneme_desktop::design::TEXT_XS)
        .style(mneme_desktop::design::muted_text),
        iced::widget::text_input("Ask a question about this vault", &state.assistant.query)
            .id(FOCUS_ASSISTANT_QUERY)
            .on_input(Message::AssistantQuery)
            .on_submit(Message::AssistantAsk)
            .style(mneme_desktop::design::text_input_style),
        iced::widget::row![
            iced::widget::button("Ask")
                .style(mneme_desktop::design::primary_button)
                .on_press(Message::AssistantAsk),
            iced::widget::button("Summarize note")
                .style(mneme_desktop::design::secondary_button)
                .on_press(Message::AssistantSummarize),
            iced::widget::button("Draft selection")
                .style(mneme_desktop::design::secondary_button)
                .on_press(Message::AssistantDraftSelection),
        ]
        .spacing(4),
    ]
    .spacing(mneme_desktop::design::SPACE_SM);
    if state.assistant.is_running() {
        section = section.push(
            iced::widget::button("Cancel")
                .style(mneme_desktop::design::secondary_button)
                .on_press(Message::AssistantCancel),
        );
    }
    if let Some(problem) = state.assistant_config_problem.as_ref() {
        section = section.push(
            iced::widget::text(format!("Configuration error: {problem}"))
                .size(mneme_desktop::design::TEXT_XS)
                .style(mneme_desktop::design::danger_text),
        );
    }
    if !state.assistant.message.is_empty() {
        section = section.push(
            iced::widget::text(state.assistant.message.clone())
                .size(mneme_desktop::design::TEXT_XS)
                .style(mneme_desktop::design::muted_text),
        );
    }
    if let Some(output) = state.assistant.output.as_ref() {
        section = section.push(assistant_output(output));
    }
    section.into()
}

fn assistant_output(
    output: &mneme_desktop::notes::workers::assistant::Output,
) -> iced::Element<'_, Message> {
    let mut content = iced::widget::column![].spacing(mneme_desktop::design::SPACE_XS);
    match output {
        mneme_desktop::notes::workers::assistant::Output::Answer {
            text,
            sources,
            notice,
            coverage,
        } => {
            content = content.push(iced::widget::text("Answer").font(bold_font()));
            content = content.push(iced::widget::text(text.clone()));
            content = content.push(
                iced::widget::text(coverage.clone())
                    .size(mneme_desktop::design::TEXT_XS)
                    .style(mneme_desktop::design::muted_text),
            );
            if let Some(notice) = notice {
                content = content.push(
                    iced::widget::text(notice.clone())
                        .size(mneme_desktop::design::TEXT_XS)
                        .style(mneme_desktop::design::danger_text),
                );
            }
            content = content.push(assistant_source_rows(sources));
        }
        mneme_desktop::notes::workers::assistant::Output::Proposal {
            kind,
            text,
            sources,
        } => {
            let label = match kind {
                mneme_desktop::notes::workers::assistant::ProposalKind::Summary => {
                    "Summary proposal"
                }
                mneme_desktop::notes::workers::assistant::ProposalKind::Draft => "Draft proposal",
            };
            content = content.push(iced::widget::text(label).font(bold_font()));
            content = content.push(iced::widget::text(text.clone()));
            content = content.push(assistant_source_rows(sources));
            content = content.push(
                iced::widget::row![
                    iced::widget::button("Insert")
                        .style(mneme_desktop::design::primary_button)
                        .on_press(Message::AssistantInsert),
                    iced::widget::button("Discard")
                        .style(mneme_desktop::design::secondary_button)
                        .on_press(Message::AssistantDiscard),
                ]
                .spacing(6),
            );
        }
    }
    iced::widget::container(content)
        .padding(8)
        .width(iced::Length::Fill)
        .style(mneme_desktop::design::raised_surface)
        .into()
}

fn assistant_source_rows(
    sources: &[mneme_desktop::notes::workers::assistant::Source],
) -> iced::Element<'static, Message> {
    let mut rows = iced::widget::column![
        iced::widget::text("Sources")
            .size(mneme_desktop::design::TEXT_SM)
            .font(bold_font())
    ]
    .spacing(3);
    if sources.is_empty() {
        rows = rows.push(iced::widget::text("No source notes were retrieved."));
    }
    for source in sources {
        let status = if source.is_cited {
            "cited"
        } else {
            "retrieved, not cited"
        };
        let marker = if source.marker.is_empty() {
            "note".to_owned()
        } else {
            source.marker.clone()
        };
        rows = rows.push(
            iced::widget::button(iced::widget::text(format!(
                "{marker} · {} · {status}",
                source.title
            )))
            .width(iced::Length::Fill)
            .padding([3, 5])
            .style(mneme_desktop::design::ghost_button)
            .on_press(Message::AssistantOpenSource(source.document)),
        );
    }
    rows.into()
}

fn history_section(state: &State) -> iced::Element<'_, Message> {
    iced::widget::column![
        iced::widget::text("Committed history")
            .size(mneme_desktop::design::TEXT_MD)
            .font(bold_font()),
        iced::widget::text("Browse retained versions from workspace commits.")
            .size(mneme_desktop::design::TEXT_XS)
            .style(mneme_desktop::design::muted_text),
        history_page(state),
        history_comparison(state),
    ]
    .spacing(mneme_desktop::design::SPACE_SM)
    .into()
}

fn history_page(state: &State) -> iced::Element<'_, Message> {
    let mut content = iced::widget::column![].spacing(mneme_desktop::design::SPACE_XS);
    let Some(page) = state.history_pages.get(state.history_page_index) else {
        if state.controller.is_none() {
            content = content.push(
                iced::widget::text("Open a note to browse its committed versions.")
                    .size(mneme_desktop::design::TEXT_SM)
                    .style(mneme_desktop::design::muted_text),
            );
        }
        return content.into();
    };
    content = content.push(history_controls());
    content = content.push(
        iced::widget::text(format!(
            "Page {} of {} · revision {} · generation {}{}",
            state.history_page_index.saturating_add(1),
            state.history_pages.len(),
            page.revision,
            page.generation,
            if page.has_more {
                " · older versions available"
            } else {
                ""
            },
        ))
        .size(mneme_desktop::design::TEXT_XS)
        .style(mneme_desktop::design::faint_text),
    );
    for entry in &page.entries {
        content = content.push(history_entry(entry, state.history_selected_sequence));
    }
    if !state.history_message.is_empty() {
        content = content.push(
            iced::widget::text(state.history_message.clone())
                .size(mneme_desktop::design::TEXT_XS)
                .style(mneme_desktop::design::danger_text),
        );
    }
    content.into()
}

fn history_controls() -> iced::Element<'static, Message> {
    iced::widget::row![
        iced::widget::button("Newer")
            .padding([4, 8])
            .style(mneme_desktop::design::secondary_button)
            .on_press(Message::HistoryNewer),
        iced::widget::button("Older")
            .padding([4, 8])
            .style(mneme_desktop::design::secondary_button)
            .on_press(Message::HistoryOlder),
        iced::widget::button("Reload")
            .padding([4, 8])
            .style(mneme_desktop::design::secondary_button)
            .on_press(Message::HistoryReload),
    ]
    .spacing(4)
    .into()
}

fn history_entry(
    entry: &mneme_desktop::notes::revisions::NoteHistoryEntry,
    selected_sequence: Option<u64>,
) -> iced::Element<'static, Message> {
    let timestamp = entry.committed_at_ns;
    let time = format!(
        "Unix {}.{:09} s",
        timestamp.div_euclid(1_000_000_000),
        timestamp.rem_euclid(1_000_000_000),
    );
    let label = iced::widget::column![
        iced::widget::text(format!("Revision {} · {}", entry.sequence, time))
            .size(mneme_desktop::design::TEXT_XS),
        iced::widget::text(format!(
            "{} · current − version {:+} B",
            entry.actor, entry.current_minus_revision_bytes,
        ))
        .size(mneme_desktop::design::TEXT_XS)
        .style(mneme_desktop::design::muted_text),
    ]
    .spacing(2);
    let is_selected = selected_sequence == Some(entry.sequence);
    iced::widget::button(label)
        .width(iced::Length::Fill)
        .padding([6, 8])
        .style(mneme_desktop::design::selectable(if is_selected {
            mneme_desktop::design::Selected::Yes
        } else {
            mneme_desktop::design::Selected::No
        }))
        .on_press(Message::HistorySelect(entry.sequence))
        .into()
}

fn history_comparison(state: &State) -> iced::Element<'_, Message> {
    let Some(comparison) = state.history_comparison.as_ref() else {
        let (message, style): (&str, fn(&iced::Theme) -> iced::widget::text::Style) =
            if state.history_comparison_message.is_empty() {
                (
                    "Select a retained version to compare it with the current note.",
                    mneme_desktop::design::faint_text,
                )
            } else {
                (
                    state.history_comparison_message.as_str(),
                    mneme_desktop::design::danger_text,
                )
            };
        return iced::widget::text(message)
            .size(mneme_desktop::design::TEXT_XS)
            .style(style)
            .into();
    };
    let mut content = iced::widget::column![
        iced::widget::text(format!(
            "Compare revision {} with current text",
            comparison.sequence
        ))
        .size(mneme_desktop::design::TEXT_SM)
        .font(bold_font()),
        history_diff(comparison),
    ]
    .spacing(mneme_desktop::design::SPACE_XS);
    if history_has_unsaved_changes(state) {
        content = content.push(
            iced::widget::text("Save or discard unsaved changes before restoring.")
                .size(mneme_desktop::design::TEXT_XS)
                .style(mneme_desktop::design::danger_text),
        );
    }
    if !state.history_comparison_message.is_empty() {
        content = content.push(
            iced::widget::text(state.history_comparison_message.clone())
                .size(mneme_desktop::design::TEXT_XS)
                .style(mneme_desktop::design::danger_text),
        );
    }
    content = content.push(
        iced::widget::button("Restore as new revision")
            .padding([5, 10])
            .style(mneme_desktop::design::primary_button)
            .on_press(Message::RestoreHistory),
    );
    content.into()
}

fn history_diff(
    comparison: &mneme_desktop::notes::revisions::NoteHistoryComparison,
) -> iced::Element<'static, Message> {
    let mut lines = iced::widget::column![].spacing(1);
    for line in &comparison.lines {
        let (marker, style): (&str, fn(&iced::Theme) -> iced::widget::text::Style) = match line.kind
        {
            mneme_notes::listing::revisions::Kind::Unchanged => {
                ("  ", mneme_desktop::design::faint_text)
            }
            mneme_notes::listing::revisions::Kind::Removed => {
                ("− ", mneme_desktop::design::danger_text)
            }
            mneme_notes::listing::revisions::Kind::Added => {
                ("+ ", mneme_desktop::design::accent_text)
            }
        };
        lines = lines.push(
            iced::widget::text(format!("{marker}{}", line.text))
                .size(mneme_desktop::design::TEXT_XS)
                .font(monospace_font())
                .style(style),
        );
    }
    lines.into()
}

fn history_has_unsaved_changes(state: &State) -> bool {
    state.controller.as_ref().is_some_and(|controller| {
        controller.state().draft.is_some()
            || controller.draft_source() != state.editor.text().as_str()
    })
}

fn memory_hint(state: &State) -> iced::Element<'_, Message> {
    iced::widget::column![
        iced::widget::text("Engine workbench")
            .size(mneme_desktop::design::TEXT_MD)
            .font(bold_font()),
        iced::widget::text(
            "The bounded table, graph, claim/evidence inspector, checkpoint context, and recall execution open in the main pane at full width."
        )
        .size(mneme_desktop::design::TEXT_SM)
        .style(mneme_desktop::design::muted_text),
        iced::widget::text(format!(
            "Scope {} · revision {} · erasure generation {}",
            state
                .vault
                .as_ref()
                .map(|vault| vault.scope().to_string())
                .unwrap_or_default(),
            state
                .controller
                .as_ref()
                .map(|controller| controller.state().revision.to_string())
                .unwrap_or_else(|| "none".to_owned()),
            state
                .controller
                .as_ref()
                .map(|controller| controller.state().generation.to_string())
                .unwrap_or_else(|| "none".to_owned()),
        ))
        .size(mneme_desktop::design::TEXT_XS)
        .style(mneme_desktop::design::faint_text),
    ]
    .spacing(mneme_desktop::design::SPACE_SM)
    .into()
}

fn links_section(state: &State) -> iced::Element<'_, Message> {
    let mut content = iced::widget::column![].spacing(8);
    let current = state
        .links
        .as_ref()
        .filter(|links| state.panel_is_current(&links.metadata));
    if state.links.is_some() && current.is_none() {
        content = content.push(
            iced::widget::text("Links were cleared: they belong to an older revision.")
                .size(11)
                .style(mneme_desktop::design::faint_text),
        );
    }
    match current {
        Some(links) => {
            content = content.push(outgoing_links(state, links));
            content = content.push(backlinks(state, links));
            content = content.push(unlinked_mentions(state, links));
        }
        None => {
            content = content.push(
                iced::widget::text(if state.controller.is_none() {
                    "Open or create a note to see links."
                } else {
                    "Links unavailable."
                })
                .size(mneme_desktop::design::TEXT_SM)
                .style(mneme_desktop::design::muted_text),
            );
        }
    }
    content = content.push(iced::widget::text(state.links_message.clone()).size(11));
    content.into()
}

/// Unlinked title and alias matches in other committed notes.
fn unlinked_mentions<'a>(
    state: &'a State,
    links: &'a mneme_desktop::notes::query::NoteLinks,
) -> iced::Element<'a, Message> {
    let report = &links.mentions;
    let mut content = iced::widget::column![
        iced::widget::text(format!("Unlinked mentions · {}", report.occurrences.len())).size(14)
    ]
    .spacing(8);
    if let Some(status) = mention_status(report) {
        content = content.push(
            iced::widget::text(status)
                .size(12)
                .style(mneme_desktop::design::faint_text),
        );
    }
    let target = state
        .controller
        .as_ref()
        .map(|controller| controller.state().document);
    for occurrence in &report.occurrences {
        content = content.push(mention_row(target, occurrence));
    }
    content.into()
}

fn mention_row<'a>(
    target: Option<mneme_core::RecordId>,
    occurrence: &'a mneme_notes::linking::mentions::Occurrence,
) -> iced::Element<'a, Message> {
    let details = iced::widget::column![
        iced::widget::text(occurrence.note.title.clone()).size(mneme_desktop::design::TEXT_BODY),
        iced::widget::text(format!("Line {} · {}", occurrence.line, occurrence.excerpt))
            .size(mneme_desktop::design::TEXT_XS)
            .style(mneme_desktop::design::faint_text),
        iced::widget::text(occurrence.note.path.clone())
            .size(mneme_desktop::design::TEXT_XS)
            .style(mneme_desktop::design::faint_text),
    ]
    .spacing(1);
    let row = if let Some(target) = target {
        iced::widget::row![
            details.width(iced::Length::Fill),
            iced::widget::button("Link")
                .padding([4, 8])
                .style(mneme_desktop::design::secondary_button)
                .on_press(Message::LinkMention {
                    target,
                    occurrence: occurrence.clone(),
                }),
        ]
        .spacing(8)
        .align_y(iced::Alignment::Center)
    } else {
        iced::widget::row![details.width(iced::Length::Fill)]
    };
    iced::widget::container(row)
        .width(iced::Length::Fill)
        .padding([5, 7])
        .style(mneme_desktop::design::card)
        .into()
}

fn mention_status(report: &mneme_notes::linking::mentions::ScanReport) -> Option<String> {
    if report.occurrences.is_empty() {
        if report.exhaustive {
            Some("No unlinked mentions.".to_owned())
        } else if report.scanned == 0 && report.skipped.is_empty() {
            Some("Scanning committed notes for mentions …".to_owned())
        } else {
            Some("No matches found in all readable notes; the scan is incomplete.".to_owned())
        }
    } else if report.truncated {
        Some(format!(
            "Showing the first {} mentions; more may exist.",
            report.occurrences.len()
        ))
    } else if !report.exhaustive {
        Some(mention_coverage(report))
    } else {
        None
    }
}

fn mention_coverage(report: &mneme_notes::linking::mentions::ScanReport) -> String {
    format!(
        "Checked {} of {} notes; {} source(s) could not be scanned.",
        report.scanned,
        report.total_in_scope,
        report.skipped.len()
    )
}

/// The note's outgoing links, or the read failure that stopped the scan.
fn outgoing_links<'a>(
    state: &'a State,
    links: &'a mneme_desktop::notes::query::NoteLinks,
) -> iced::Element<'a, Message> {
    let mut content = iced::widget::column![].spacing(8);
    content = content.push(iced::widget::text("Outgoing links").size(14));
    if links.outgoing_unavailable.is_some() {
        // A source that could not be read is a failure, never evidence
        // that the note has no links.
        content = content.push(
            iced::widget::text("Outgoing links unavailable: the note source could not be read")
                .size(12)
                .style(mneme_desktop::design::danger_text),
        );
    } else if links.outgoing.is_empty() {
        content = content.push(
            iced::widget::text("No [[wiki links]] in this note.")
                .size(12)
                .style(mneme_desktop::design::faint_text),
        );
    }
    for link in &links.outgoing {
        content = content.push(link_row(state, link));
    }
    // A block link whose block is gone, or whose `((id))` names no single
    // block, is listed with the reason.
    let broken: Vec<(&str, String)> = links
        .blocks
        .iter()
        .filter_map(|checked| {
            checked
                .found
                .problem(&checked.reference)
                .map(|problem| (checked.reference.text.as_str(), problem))
        })
        .collect();
    if !broken.is_empty() {
        content = content
            .push(iced::widget::text(format!("Broken block links · {}", broken.len())).size(14));
    }
    for (text, problem) in broken {
        content = content.push(
            iced::widget::column![
                iced::widget::text(text.to_owned()).size(mneme_desktop::design::TEXT_BODY),
                iced::widget::text(problem)
                    .size(mneme_desktop::design::TEXT_XS)
                    .style(mneme_desktop::design::danger_text),
            ]
            .spacing(1),
        );
    }
    content.into()
}

/// The bounded backlink list with its scan coverage.
fn backlinks<'a>(
    state: &'a State,
    links: &'a mneme_desktop::notes::query::NoteLinks,
) -> iced::Element<'a, Message> {
    let mut content = iced::widget::column![].spacing(8);
    content =
        content.push(iced::widget::text(format!("Backlinks · {}", links.backlinks.len())).size(14));
    if links.backlinks.is_empty() {
        content = content.push(iced::widget::text("No committed note links here.").size(12));
    }
    let shown = links.backlinks.len().min(state.backlink_limit);
    for note in links.backlinks.iter().take(shown) {
        content = content.push(glance_area(
            state,
            iced::widget::button(
                iced::widget::column![
                    iced::widget::text(note.title.clone()).size(mneme_desktop::design::TEXT_BODY),
                    iced::widget::text(note.path.clone())
                        .size(mneme_desktop::design::TEXT_XS)
                        .style(mneme_desktop::design::faint_text),
                ]
                .spacing(1),
            )
            .width(iced::Length::Fill)
            .padding([5, 7])
            .style(mneme_desktop::design::selectable(
                mneme_desktop::design::Selected::No,
            ))
            .on_press(Message::OpenNote(note.document)),
            navigation::Glance::Note(note.document),
        ));
    }
    if links.backlinks.len() > shown {
        content = content.push(
            iced::widget::text(format!(
                "Showing {shown} of {} backlinks",
                links.backlinks.len()
            ))
            .size(11)
            .style(mneme_desktop::design::faint_text),
        );
        content = content.push(
            iced::widget::button("Show more backlinks")
                .padding([4, 8])
                .style(mneme_desktop::design::secondary_button)
                .on_press(Message::ShowMoreBacklinks),
        );
    }
    // A partial scan never reads as "no other note links here".
    let coverage = if links.exhaustive {
        format!("All {} notes were checked.", links.total_in_scope)
    } else {
        format!(
            "Checked {} of {} notes; more may link here.",
            links.scanned, links.total_in_scope
        )
    };
    content = content.push(
        iced::widget::text(coverage)
            .size(11)
            .style(mneme_desktop::design::faint_text),
    );
    if links.truncated {
        content = content.push(
            iced::widget::text("Backlink scan limit reached; this list may be incomplete").size(11),
        );
    }
    for skipped in &links.skipped {
        content = content.push(iced::widget::text(skipped.clone()).size(11));
    }
    content.into()
}

fn link_row<'a>(
    state: &'a State,
    link: &'a mneme_notes::linking::NoteLink,
) -> iced::Element<'a, Message> {
    let status = match (&link.resolved, &link.problem) {
        (Some(document), _) => state
            .index
            .as_ref()
            .and_then(|index| index.note(*document))
            .map_or_else(
                || "opens a note".to_owned(),
                |note| format!("→ {}", note.title),
            ),
        (None, Some(mneme_notes::linking::LinkProblem::Ambiguous)) => {
            "more than one note has this name".to_owned()
        }
        _ => "no note has this name".to_owned(),
    };
    let entry = iced::widget::button(
        iced::widget::column![
            iced::widget::text(format!("[[{}]]", link.target))
                .size(mneme_desktop::design::TEXT_BODY),
            iced::widget::text(status)
                .size(mneme_desktop::design::TEXT_XS)
                .style(mneme_desktop::design::faint_text),
        ]
        .spacing(1),
    )
    .width(iced::Length::Fill)
    .padding([5, 7])
    .style(mneme_desktop::design::selectable(
        mneme_desktop::design::Selected::No,
    ));
    match link.resolved {
        Some(document) => glance_area(
            state,
            entry.on_press(Message::OpenNote(document)),
            navigation::Glance::Note(document),
        ),
        None => entry.into(),
    }
}

/// `element` reporting when the pointer rests on it, showing the hover card
/// of `glance` beside the pointer once it is open.
fn glance_area<'a>(
    state: &'a State,
    element: impl Into<iced::Element<'a, Message>>,
    glance: navigation::Glance,
) -> iced::Element<'a, Message> {
    let card = state
        .navigation
        .glancing
        .card_for(&glance)
        .map(|card| glance_card(state, card));
    let area = iced::widget::mouse_area(element)
        .on_enter(Message::Glance {
            left: None,
            entered: Some(glance.clone()),
        })
        .on_exit(Message::Glance {
            left: Some(glance),
            entered: None,
        });
    hover_card(area, card)
}

/// `element` with `card` floating beside the pointer while it is over it.
///
/// The tooltip is there with or without a card, so opening the card keeps the
/// state of `element`, which is what reports the pointer leaving it.
fn hover_card<'a>(
    element: impl Into<iced::Element<'a, Message>>,
    card: Option<iced::Element<'a, Message>>,
) -> iced::Element<'a, Message> {
    let card = card.unwrap_or_else(|| iced::widget::space().into());
    iced::widget::tooltip(element, card, iced::widget::tooltip::Position::FollowCursor)
        .gap(mneme_desktop::design::SPACE_MD)
        .into()
}

/// A hover card: the start of a linked note, rendered and bounded in size,
/// or why the link shows no note.
fn glance_card<'a>(
    state: &'a State,
    card: &'a mneme_desktop::preview::transclusion::Embedded,
) -> iced::Element<'a, Message> {
    let mut content = iced::widget::column![].spacing(mneme_desktop::design::SPACE_SM);
    match card {
        mneme_desktop::preview::transclusion::Embedded::Note { title, blocks } => {
            // A note that opens with its own title as a heading shows it once.
            let is_titled = matches!(
                blocks.first(),
                Some(mneme_desktop::preview::Block::Heading { text, .. })
                    if mneme_notes::linking::normalize(text) == mneme_notes::linking::normalize(title)
            );
            if !is_titled {
                content = content.push(
                    iced::widget::text(title.as_str())
                        .size(mneme_desktop::design::TEXT_MD)
                        .font(bold_font()),
                );
            }
            let mut body = iced::widget::column![].spacing(mneme_desktop::design::SPACE_SM);
            for block in blocks {
                body = body.push(card_block(state, block));
            }
            content = content.push(
                iced::widget::container(body)
                    .max_height(GLANCE_CARD_HEIGHT)
                    .clip(true),
            );
            content = content.push(
                iced::widget::text("Committed text · click to open in a tab")
                    .size(mneme_desktop::design::TEXT_XS)
                    .style(mneme_desktop::design::faint_text),
            );
        }
        mneme_desktop::preview::transclusion::Embedded::Missing(reason) => {
            content = content.push(
                iced::widget::text(reason.as_str())
                    .size(mneme_desktop::design::TEXT_SM)
                    .style(mneme_desktop::design::muted_text),
            );
        }
    }
    iced::widget::container(content)
        .padding(mneme_desktop::design::SPACE_MD)
        .max_width(GLANCE_CARD_WIDTH)
        .style(mneme_desktop::design::popover)
        .into()
}

/// One block of a hover card. Images, embeds and views are named rather than
/// loaded, so a card never starts a read.
fn card_block<'a>(
    state: &'a State,
    block: &'a mneme_desktop::preview::Block,
) -> iced::Element<'a, Message> {
    match card_block_label(block) {
        Some(label) => card_named(label),
        None => block_element(state, block),
    }
}

/// The hover card's own name for a block it does not load, when it has one.
fn card_block_label(block: &mneme_desktop::preview::Block) -> Option<String> {
    match block {
        mneme_desktop::preview::Block::Image { .. } => card_image_label(block),
        mneme_desktop::preview::Block::Embed { target } => Some(format!("Embedded note: {target}")),
        mneme_desktop::preview::Block::View { .. } => Some("A table or board view".to_owned()),
        mneme_desktop::preview::Block::Heading { .. }
        | mneme_desktop::preview::Block::Paragraph(_)
        | mneme_desktop::preview::Block::List { .. }
        | mneme_desktop::preview::Block::Code { .. }
        | mneme_desktop::preview::Block::Math { .. }
        | mneme_desktop::preview::Block::Diagram { .. }
        | mneme_desktop::preview::Block::Footnotes { .. }
        | mneme_desktop::preview::Block::Fallback { .. }
        | mneme_desktop::preview::Block::Quote(_)
        | mneme_desktop::preview::Block::Admonition { .. }
        | mneme_desktop::preview::Block::Rule
        | mneme_desktop::preview::Block::Query { .. }
        | mneme_desktop::preview::Block::Table { .. } => None,
    }
}

/// The one-line name of an image block.
fn card_image_label(block: &mneme_desktop::preview::Block) -> Option<String> {
    let mneme_desktop::preview::Block::Image {
        caption, target, ..
    } = block
    else {
        return None;
    };
    Some(
        if mneme_desktop::model::media::ink::parse_target(target).is_ok() {
            format!("Editable ink: {caption}")
        } else if mneme_notes::linking::media::is_audio_target(target) {
            format!("Audio: {caption}")
        } else if mneme_notes::linking::media::is_pages_target(target) {
            format!("Retained pages: {caption}")
        } else {
            format!("Image: {caption}")
        },
    )
}

/// One muted line of text in a hover card.
fn card_named(label: String) -> iced::Element<'static, Message> {
    iced::widget::text(label)
        .size(mneme_desktop::design::TEXT_SM)
        .style(mneme_desktop::design::muted_text)
        .into()
}

/// The note's own properties: front matter fields or header attributes, each
/// editable in place, and a row to add one.
fn note_properties_section(state: &State) -> iced::Element<'_, Message> {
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
fn note_property_row<'a>(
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

fn property_kind_name(kind: mneme_notes::vault::properties::Kind) -> &'static str {
    match kind {
        mneme_notes::vault::properties::Kind::Text => "text",
        mneme_notes::vault::properties::Kind::Number => "number",
        mneme_notes::vault::properties::Kind::Date => "date",
        mneme_notes::vault::properties::Kind::Checkbox => "checkbox",
        mneme_notes::vault::properties::Kind::List => "list",
        mneme_notes::vault::properties::Kind::Link => "link",
    }
}

fn property_type_label(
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

fn property_value_input<'a>(
    state: &'a State,
    property: &'a mneme_notes::vault::properties::Property,
) -> iced::Element<'a, Message> {
    if property.kind == mneme_notes::vault::properties::Kind::Checkbox {
        checkbox_property_input(state, property)
    } else {
        text_property_input(state, property)
    }
}

fn checkbox_property_input<'a>(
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

fn text_property_input<'a>(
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

fn properties_section(state: &State) -> iced::Element<'_, Message> {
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

fn property_settings_section(state: &State) -> iced::Element<'_, Message> {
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

fn property_metadata_section(state: &State) -> Option<iced::Element<'_, Message>> {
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

fn property_entity_values(state: &State) -> Option<iced::Element<'_, Message>> {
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

fn property_edit_form(state: &State) -> iced::Element<'_, Message> {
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
fn property_value_controls(state: &State) -> iced::Element<'_, Message> {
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

fn property_selection_label(state: &State) -> Option<iced::Element<'_, Message>> {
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
fn draft_controls(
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
fn draft_behind_message(document: &mneme_desktop::model::views::runtime::DocumentState) -> String {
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
fn draft_action_row() -> iced::widget::Row<'static, Message> {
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
const GLANCE_CARD_WIDTH: f32 = 420.0;
/// The tallest a hover card's note text grows; longer notes are cut off at
/// the bottom, above the card's footer.
const GLANCE_CARD_HEIGHT: f32 = 280.0;

/// One rendered block, with the hover card of a link in it once the pointer
/// has rested on that link.
fn preview_block<'a>(
    state: &'a State,
    block: &'a mneme_desktop::preview::Block,
) -> iced::Element<'a, Message> {
    with_glance(state, block, block_element(state, block))
}

/// One block of the open note: a Markdown list edits as an outline, every
/// other block renders as its preview.
fn note_block<'a>(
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
fn with_glance<'a>(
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

pub(super) fn block_element<'a>(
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
pub(super) fn datalog_empty_rows_message(
    outcome: &mneme_doc::datalog::QueryOutcome,
) -> &'static str {
    if outcome.exhaustive && outcome.absence_established && !outcome.truncated {
        "No matching rows."
    } else {
        "No matching rows found within budget (incomplete/non-exhaustive — absence not established)"
    }
}

/// Coverage and honesty status pills shown for an inline `[mneme-query]` outcome.
pub(super) fn datalog_status_pills(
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
fn datalog_status_pill(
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
pub(super) fn datalog_metadata_line(outcome: &mneme_doc::datalog::QueryOutcome) -> String {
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
fn datalog_query_block<'a>(state: &'a State, key: &'a str) -> iced::Element<'a, Message> {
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
fn datalog_pending(state: &State) -> iced::Element<'static, Message> {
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
fn datalog_outcome<'a>(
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
fn datalog_outcome_header<'a>(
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
fn datalog_pills_row(
    outcome: &mneme_doc::datalog::QueryOutcome,
) -> iced::Element<'static, Message> {
    let mut row = iced::widget::row![].spacing(mneme_desktop::design::SPACE_XS);
    for (label, role) in datalog_status_pills(outcome) {
        row = row.push(mneme_desktop::design::badge(label, role));
    }
    row.wrap().into()
}

/// The diagnostic line of a failed query.
fn datalog_diagnostic_line(diagnostic: &mneme_doc::Diagnostic) -> iced::Element<'static, Message> {
    iced::widget::text(format!("{}: {}", diagnostic.code, diagnostic.message))
        .size(mneme_desktop::design::TEXT_SM)
        .style(mneme_desktop::design::danger_text)
        .into()
}

/// Append the query's empty notice or rows to `column`.
fn datalog_rows<'a>(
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
fn datalog_empty_rows(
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
fn datalog_table_rows<'a>(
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
fn datalog_table_header(outcome: &mneme_doc::datalog::QueryOutcome) -> iced::Element<'_, Message> {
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
fn datalog_table_row<'a>(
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
fn datalog_list_rows<'a>(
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
fn datalog_list_row<'a>(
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

fn datalog_cell_element<'a>(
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
fn datalog_cell_target(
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
fn view_block<'a>(state: &'a State, definition: &'a str) -> iced::Element<'a, Message> {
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
fn task_view<'a>(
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

fn task_agenda<'a>(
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

fn task_header() -> iced::Element<'static, Message> {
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

fn task_line<'a>(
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

fn task_dates(item: &mneme_notes::editing::tasks::Item) -> String {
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

fn task_count(shown: usize, total: usize, incomplete: Option<&str>) -> String {
    let count = match (shown, total) {
        (_, 0) => "No tasks match this view.".to_owned(),
        (1, 1) => "1 task".to_owned(),
        (shown, total) if shown == total => format!("{total} tasks"),
        (shown, total) => format!("Showing {shown} of {total} tasks"),
    };
    match incomplete {
        Some(reason) => format!("{count} · incomplete: {reason}"),
        None => count,
    }
}

/// How many notes a view shows of how many matched.
fn view_count(shown_rows: usize, total: usize, incomplete: Option<&str>) -> String {
    let count = match (shown_rows, total) {
        (_, 0) => "No notes match this view.".to_owned(),
        (1, 1) => "1 note".to_owned(),
        (shown, total) if shown == total => format!("{total} notes"),
        (shown, total) => format!("Showing {shown} of {total} notes"),
    };
    match incomplete {
        Some(reason) => format!("{count} · incomplete: {reason}"),
        None => count,
    }
}

/// A board: one lane per value of `group`, cards that open their note and
/// move to the neighbouring lane.
fn board(shown: &mneme_notes::listing::query::Shown, group: String) -> iced::Element<'_, Message> {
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
fn board_card<'a>(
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
fn embed_block<'a>(state: &'a State, target: &'a str) -> iced::Element<'a, Message> {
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
fn embed_link<'a>(target: &'a str, reason: &str) -> iced::Element<'a, Message> {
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
fn preview_audio<'a>(caption: &str) -> iced::Element<'a, Message> {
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

fn preview_image<'a>(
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
