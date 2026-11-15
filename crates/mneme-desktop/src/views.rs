//! View construction for the desktop shell.
//!
//! The state machine, message loop and state type live in `main`; these items
//! only read `State` and build widgets.

use super::*;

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
    let row = iced::widget::row![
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
    let legend = iced::widget::text(SHORTCUT_HINT)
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

fn bold_font() -> iced::Font {
    mneme_desktop::typeface::support().bold()
}

/// Identify the revision and erasure generation a panel was built from.
///
/// Panels must use one revision or mark the difference, and a view of an
/// erased scope must name the generation it reflects (DesktopAudit-15).
fn metadata_label(metadata: &mneme_desktop::model::ViewMetadata, state: &State) -> String {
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

fn italic_font() -> iced::Font {
    mneme_desktop::typeface::support().italic()
}

fn monospace_font() -> iced::Font {
    mneme_desktop::typeface::support().monospace()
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
            sidebar_search(state),
            bookmarks_section(state),
            iced::widget::scrollable(match state.navigation.sidebar {
                navigation::SidebarMode::List => sidebar_note_rows(state),
                navigation::SidebarMode::Folders => sidebar_folder_rows(state),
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

/// The Inbox button, with the number of proposals, sync conflicts and
/// unfinished merges waiting.
fn sidebar_inbox_button(state: &State) -> iced::Element<'static, Message> {
    let waiting = state
        .inbox
        .as_ref()
        .map_or(0, |inbox| inbox.proposals.total)
        .saturating_add(state.conflicts.len())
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
            .font(mneme_desktop::typeface::support().bold()),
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
    if state.folder_status.is_empty() {
        return iced::widget::space().height(0).into();
    }
    iced::widget::text(&state.folder_status)
        .size(mneme_desktop::design::TEXT_XS)
        .style(mneme_desktop::design::faint_text)
        .into()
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
    iced::widget::column![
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
    .spacing(mneme_desktop::design::SPACE_SM)
    .into()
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
    search: &'a mneme_desktop::notes::NoteSearch,
    state: &State,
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
    if search.hits.is_empty() {
        results = results.push(
            iced::widget::text("No matches under the search bounds.")
                .size(mneme_desktop::design::TEXT_SM)
                .style(mneme_desktop::design::faint_text),
        );
    }
    for hit in &search.hits {
        let mut entry = iced::widget::column![
            iced::widget::text(hit.note.title.clone()).size(mneme_desktop::design::TEXT_BODY),
            iced::widget::text(format!("{} · {} match(es)", hit.kind.label(), hit.matches))
                .size(mneme_desktop::design::TEXT_XS)
                .style(mneme_desktop::design::faint_text),
        ]
        .spacing(1);
        if let Some(snippet) = &hit.snippet {
            entry = entry.push(
                iced::widget::text(snippet.clone())
                    .size(mneme_desktop::design::TEXT_XS)
                    .style(mneme_desktop::design::muted_text),
            );
        }
        if mneme_notes::linking::is_archived_path(&hit.note.path) {
            entry = entry.push(
                iced::widget::text(hit.note.path.clone())
                    .size(mneme_desktop::design::TEXT_XS)
                    .style(mneme_desktop::design::faint_text),
            );
        }
        results = results.push(
            iced::widget::button(entry)
                .width(iced::Length::Fill)
                .padding([5, 7])
                .style(mneme_desktop::design::selectable(
                    mneme_desktop::design::Selected::No,
                ))
                .on_press(Message::OpenNote(hit.note.document)),
        );
    }
    if !search.exhaustive {
        results = results.push(
            iced::widget::text("Bounded search: results may be incomplete.")
                .size(mneme_desktop::design::TEXT_XS)
                .style(mneme_desktop::design::faint_text),
        );
    }
    for skipped in &search.skipped {
        results = results.push(
            iced::widget::text(skipped.clone())
                .size(mneme_desktop::design::TEXT_XS)
                .style(mneme_desktop::design::faint_text),
        );
    }
    results.into()
}

pub(super) fn main_pane(
    state: &State,
    layout: mneme_desktop::design::ShellLayout,
) -> iced::Element<'_, Message> {
    if state.navigation.link_graph.is_some() {
        return graph_pane(state);
    }
    if state.navigation.is_inbox_open {
        return inbox_pane(state);
    }
    if state.context_tab == ContextTab::Engine {
        return memory_pane(state);
    }
    note_pane(state, layout)
}

/// The graph pane's title, counts, scope switch and way back.
fn graph_heading(state: &State) -> iced::Element<'static, Message> {
    let scope = state.navigation.link_graph;
    let scope_button = |label: &'static str, choice: navigation::GraphScope| {
        iced::widget::button(iced::widget::text(label).size(mneme_desktop::design::TEXT_SM))
            .padding([4, 9])
            .style(mneme_desktop::design::selectable(
                if scope == Some(choice) {
                    mneme_desktop::design::Selected::Yes
                } else {
                    mneme_desktop::design::Selected::No
                },
            ))
            .on_press(Message::Structured(navigation::Structured::SetGraphScope(
                choice,
            )))
    };
    let summary = match state.link_graph.as_ref() {
        Some(graph) if graph.is_truncated() => format!(
            "{} notes · {} links · the {} most linked of {}",
            graph.nodes.len(),
            graph.edges.len(),
            graph.nodes.len(),
            graph.total
        ),
        Some(graph) => format!("{} notes · {} links", graph.nodes.len(), graph.edges.len()),
        None => "Indexing the notes …".to_owned(),
    };
    let heading = iced::widget::row![
        iced::widget::column![
            iced::widget::text("Graph")
                .size(mneme_desktop::design::TEXT_XL)
                .font(bold_font()),
            iced::widget::text(summary)
                .size(mneme_desktop::design::TEXT_SM)
                .style(mneme_desktop::design::muted_text),
        ]
        .spacing(2)
        .width(iced::Length::Fill),
        scope_button("This note", navigation::GraphScope::Around),
        scope_button("Whole vault", navigation::GraphScope::Whole),
        iced::widget::button("Back to notes")
            .padding([5, 10])
            .style(mneme_desktop::design::secondary_button)
            .on_press(Message::Structured(navigation::Structured::CloseGraph)),
    ]
    .spacing(mneme_desktop::design::SPACE_SM)
    .align_y(iced::Alignment::Center);
    heading.into()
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

/// The link graph: the open note's neighbourhood or the most linked notes,
/// drawn on a canvas where a click opens a note.
fn graph_pane(state: &State) -> iced::Element<'_, Message> {
    let heading = graph_heading(state);
    let controls = graph_controls(state);
    let open = state
        .controller
        .as_ref()
        .map(|controller| controller.state().document);
    let body: iced::Element<'_, Message> = match state.link_graph.as_ref() {
        Some(graph) if !graph.nodes.is_empty() => graph_canvas(state, graph, open),
        Some(_) | None => iced::widget::text("No notes to draw yet.")
            .size(mneme_desktop::design::TEXT_SM)
            .style(mneme_desktop::design::muted_text)
            .into(),
    };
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
        .extend(inbox_unmerged(state));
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
                content = content.push(inspector_section(state));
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
    let mneme_desktop::model::ClaimInspector::Available {
        explanation,
        evidence,
        ..
    } = state.claim_inspector.as_ref()?
    else {
        return None;
    };
    let assertion = &explanation.assertion;
    let is_proposed = assertion.lifecycle == mneme_core::Lifecycle::Proposed;
    let mut card = review_card_claim(assertion, inbox, evidence);
    if is_proposed {
        card = card.push(
            iced::widget::text_input("Why (optional)", &state.proposal_rationale)
                .on_input(Message::ProposalRationale)
                .style(mneme_desktop::design::text_input_style),
        );
    }
    card = card.push(review_card_actions(state, is_proposed));
    if !state.proposal_message.is_empty() {
        card = card.push(
            iced::widget::text(state.proposal_message.as_str())
                .size(mneme_desktop::design::TEXT_SM)
                .style(mneme_desktop::design::muted_text),
        );
    }
    Some(
        iced::widget::container(card)
            .padding(mneme_desktop::design::SPACE_MD)
            .width(iced::Length::Fill)
            .style(mneme_desktop::design::raised_surface)
            .into(),
    )
}

/// The claim under review, who proposed it, and up to three quoted excerpts
/// of its evidence.
fn review_card_claim<'a>(
    assertion: &mneme_memory::AssertionView,
    inbox: &mneme_desktop::model::review::Inbox,
    evidence: &[mneme_desktop::model::ClaimEvidence],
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
    let settle = |label: &'static str, resolution| {
        iced::widget::button(iced::widget::text(label).size(mneme_desktop::design::TEXT_SM))
            .padding([4, 10])
            .style(mneme_desktop::design::secondary_button)
            .on_press(Message::Syncing(navigation::Syncing::Settle(
                copy.clone(),
                resolution,
            )))
    };
    let mut card = iced::widget::column![
        iced::widget::text(item.conflict.original.as_str())
            .size(mneme_desktop::design::TEXT_BODY)
            .font(bold_font()),
        iced::widget::text(format!("other version: {copy}"))
            .size(mneme_desktop::design::TEXT_XS)
            .style(mneme_desktop::design::faint_text),
        iced::widget::row![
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
        .spacing(mneme_desktop::design::SPACE_SM)
        .wrap(),
    ]
    .spacing(mneme_desktop::design::SPACE_XS);
    if is_compared {
        card = card.push(differences(&item.comparison));
    }
    iced::widget::container(card)
        .padding(mneme_desktop::design::SPACE_MD)
        .width(iced::Length::Fill)
        .style(mneme_desktop::design::raised_surface)
        .into()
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

fn memory_pane(state: &State) -> iced::Element<'_, Message> {
    iced::widget::container(
        iced::widget::column![
            iced::widget::row![
                iced::widget::column![
                    iced::widget::text("Engine workbench")
                        .size(mneme_desktop::design::TEXT_XL)
                        .font(bold_font()),
                    iced::widget::text("Bounded tables, graphs, evidence, checkpoints, and recall")
                        .size(mneme_desktop::design::TEXT_SM)
                        .style(mneme_desktop::design::muted_text),
                ]
                .spacing(2)
                .width(iced::Length::Fill),
                iced::widget::button("Back to note")
                    .padding([5, 10])
                    .style(mneme_desktop::design::secondary_button)
                    .on_press(Message::SetContextTab(ContextTab::Links)),
            ]
            .spacing(mneme_desktop::design::SPACE_MD)
            .align_y(iced::Alignment::Center),
            iced::widget::scrollable(memory_section(state))
                .style(mneme_desktop::design::scrollable_style)
                .height(iced::Length::Fill),
        ]
        .spacing(mneme_desktop::design::SPACE_MD)
        .padding(mneme_desktop::design::SPACE_LG),
    )
    .width(iced::Length::Fill)
    .height(iced::Length::Fill)
    .style(mneme_desktop::design::card)
    .into()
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
    document: &'a mneme_desktop::model::DocumentState,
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
        editing::find_bar(state),
        iced::widget::text_editor(&state.editor)
            .id(FOCUS_EDITOR)
            .placeholder(match format {
                mneme_notes::Format::AsciiDoc => "AsciiDoc source",
                mneme_notes::Format::Markdown => "Markdown source",
            })
            .wrapping(iced::widget::text::Wrapping::WordOrGlyph)
            .on_action(Message::Edit)
            .key_binding(editing::key_binding(state.editing.completion.is_some()))
            .highlight_with::<editing::SourceHighlighter>(format, editing::source_format)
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
pub(crate) fn rendered_parts(state: &State) -> iced::Element<'_, Message> {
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

/// One rendered part; a click opens its source. A part that renders nothing,
/// such as front matter or a comment, shows its source faintly.
fn rendered_part<'a>(
    state: &'a State,
    index: usize,
    part: &'a mneme_desktop::preview::Part,
) -> iced::Element<'a, Message> {
    let blocks = state.preview.get(part.blocks.clone()).unwrap_or_default();
    let content: iced::Element<'a, Message> = if blocks.is_empty() {
        iced::widget::text(source_excerpt(state, &part.lines))
            .size(mneme_desktop::design::TEXT_SM)
            .font(monospace_font())
            .style(mneme_desktop::design::faint_text)
            .into()
    } else {
        let mut rendered = iced::widget::column![].spacing(10);
        for block in blocks {
            rendered = rendered.push(preview_block(state, block));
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
            .key_binding(editing::key_binding(state.editing.completion.is_some()))
            .highlight_with::<editing::SourceHighlighter>(format, editing::source_format)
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
    inventory: &mneme_desktop::model::DraftInventory,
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
    candidate: &mneme_desktop::model::DraftCandidate,
) -> iced::Element<'_, Message> {
    let preview = candidate.draft.source.chars().take(160).collect::<String>();
    let identity = format!(
        "document {} · session {} · version {} · {}",
        candidate.draft.document,
        candidate.session_id.as_deref().unwrap_or("legacy"),
        candidate.version,
        match candidate.artifact {
            mneme_desktop::model::DraftArtifact::Final => "final",
            mneme_desktop::model::DraftArtifact::Temporary => "interrupted temporary",
            mneme_desktop::model::DraftArtifact::Quarantined => "quarantined",
        }
    );
    let mut row = iced::widget::column![
        iced::widget::text(identity)
            .size(mneme_desktop::design::TEXT_XS)
            .style(mneme_desktop::design::faint_text),
        iced::widget::text(format!("Preview: {preview}"))
            .size(mneme_desktop::design::TEXT_SM)
            .style(mneme_desktop::design::muted_text),
    ]
    .spacing(2);
    if candidate.artifact == mneme_desktop::model::DraftArtifact::Final {
        row = row.push(
            iced::widget::button("Recover this exact version")
                .padding([4, 9])
                .style(mneme_desktop::design::primary_button)
                .on_press(Message::RecoverDraft(candidate.clone())),
        );
    }
    row.into()
}

fn empty_note_content(state: &State) -> iced::Element<'_, Message> {
    let title = if state.vault_created && state.notes.is_empty() {
        "Your vault is ready"
    } else {
        "No note is open"
    };
    let mut content = iced::widget::column![
        iced::widget::text(title)
            .size(mneme_desktop::design::TEXT_XL)
            .font(bold_font())
    ]
    .spacing(10);
    if state.vault.is_none() {
        content = content.push(
            iced::widget::text(state.message.clone())
                .size(mneme_desktop::design::TEXT_BASE)
                .style(mneme_desktop::design::danger_text),
        );
    } else {
        content = content.push(
            iced::widget::text(if state.notes.is_empty() {
                "Create your first note in the sidebar."
            } else {
                "Choose a note from the sidebar, or create one with a title."
            })
            .size(mneme_desktop::design::TEXT_BASE)
            .style(mneme_desktop::design::muted_text),
        );
    }
    if let Some(vault) = state.vault.as_ref() {
        content = content.push(
            iced::widget::text(format!("Vault: {}", vault.root().display()))
                .size(mneme_desktop::design::TEXT_XS)
                .style(mneme_desktop::design::faint_text),
        );
        content = content.push(
            iced::widget::text("Press Ctrl+N to start writing, or use the new-note field.")
                .size(mneme_desktop::design::TEXT_SM)
                .style(mneme_desktop::design::faint_text),
        );
    }
    content.into()
}

fn footer(state: &State) -> String {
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
    };
    iced::widget::container(
        iced::widget::column![
            iced::widget::row![
                tab_button("Links", ContextTab::Links, state.context_tab),
                tab_button("Outline", ContextTab::Outline, state.context_tab),
                tab_button("Properties", ContextTab::Properties, state.context_tab),
                tab_button("Memory", ContextTab::Engine, state.context_tab),
                tab_button("Assistant", ContextTab::Assistant, state.context_tab),
            ]
            .spacing(4),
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
    links: &'a mneme_desktop::notes::NoteLinks,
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
    links: &'a mneme_desktop::notes::NoteLinks,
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
    content.into()
}

/// The bounded backlink list with its scan coverage.
fn backlinks<'a>(
    state: &'a State,
    links: &'a mneme_desktop::notes::NoteLinks,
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
    let named = |label: String| -> iced::Element<'a, Message> {
        iced::widget::text(label)
            .size(mneme_desktop::design::TEXT_SM)
            .style(mneme_desktop::design::muted_text)
            .into()
    };
    match block {
        mneme_desktop::preview::Block::Image { caption, .. } => named(format!("Image: {caption}")),
        mneme_desktop::preview::Block::Embed { target } => {
            named(format!("Embedded note: {target}"))
        }
        mneme_desktop::preview::Block::View { .. } => named("A table or board view".to_owned()),
        mneme_desktop::preview::Block::Heading { .. }
        | mneme_desktop::preview::Block::Paragraph(_)
        | mneme_desktop::preview::Block::List { .. }
        | mneme_desktop::preview::Block::Code { .. }
        | mneme_desktop::preview::Block::Quote(_)
        | mneme_desktop::preview::Block::Admonition { .. }
        | mneme_desktop::preview::Block::Rule
        | mneme_desktop::preview::Block::Table { .. } => block_element(state, block),
    }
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
    let kind = match property.kind {
        mneme_notes::vault::properties::Kind::Text => "text",
        mneme_notes::vault::properties::Kind::Number => "number",
        mneme_notes::vault::properties::Kind::Date => "date",
        mneme_notes::vault::properties::Kind::Checkbox => "checkbox",
        mneme_notes::vault::properties::Kind::List => "list",
    };
    let name = property.name.clone();
    let value: iced::Element<'a, Message> =
        if property.kind == mneme_notes::vault::properties::Kind::Checkbox {
            let document = state
                .controller
                .as_ref()
                .map(|controller| controller.state().document);
            let mut checkbox = iced::widget::checkbox(property.value == "true").size(14);
            if let Some(document) = document {
                let toggled = name.clone();
                checkbox = checkbox.on_toggle(move |is_checked| {
                    Message::Structured(navigation::Structured::MoveCard {
                        document,
                        name: toggled.clone(),
                        value: if is_checked { "true" } else { "false" }.to_owned(),
                    })
                });
            }
            checkbox.into()
        } else {
            let typed = name.clone();
            let committed = name.clone();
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
        };
    iced::widget::row![
        iced::widget::column![
            iced::widget::text(property.name.clone()).size(mneme_desktop::design::TEXT_SM),
            iced::widget::text(kind)
                .size(mneme_desktop::design::TEXT_XS)
                .style(mneme_desktop::design::faint_text),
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
        values = values.push(property_row(property));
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
        iced::widget::text(mneme_desktop::model::selection_label(selection))
            .size(mneme_desktop::design::TEXT_XS)
            .style(mneme_desktop::design::faint_text)
            .into(),
    )
}

/// Explicit draft reconciliation: rebase, save as a copy, or discard.
fn draft_controls(document: &mneme_desktop::model::DocumentState) -> iced::Element<'_, Message> {
    let behind = if document.draft_base_is_behind() {
        format!(
            " The draft is behind revision {}; rebase it, save it as a copy, or discard it.",
            document.revision
        )
    } else {
        " The draft is based on the current committed revision.".to_owned()
    };
    iced::widget::column![
        iced::widget::text(behind)
            .size(mneme_desktop::design::TEXT_SM)
            .style(mneme_desktop::design::muted_text),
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
        .spacing(mneme_desktop::design::SPACE_XS),
    ]
    .spacing(4)
    .into()
}

fn memory_section(state: &State) -> iced::Element<'_, Message> {
    iced::widget::column![
        table_section(state),
        graph_section(state),
        inspector_section(state),
        checkpoint_section(state),
        recall_section(state),
    ]
    .spacing(16)
    .into()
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
    let element = block_element(state, block);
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

fn block_element<'a>(
    state: &'a State,
    block: &'a mneme_desktop::preview::Block,
) -> iced::Element<'a, Message> {
    match block {
        mneme_desktop::preview::Block::Heading {
            level,
            text: heading,
        } => iced::widget::text(heading.clone())
            // Every heading stays bold and no smaller than body text, so the
            // hierarchy is never inverted below h3 (DesktopAudit-19).
            .size(match level {
                1 => mneme_desktop::design::TEXT_XL,
                2 => mneme_desktop::design::TEXT_LG,
                3 => mneme_desktop::design::TEXT_MD,
                _ => mneme_desktop::design::TEXT_BODY + 1.0,
            })
            .font(bold_font())
            .into(),
        mneme_desktop::preview::Block::Paragraph(spans) => rich_spans(spans),
        mneme_desktop::preview::Block::List { kind, items } => preview_list(*kind, items),
        mneme_desktop::preview::Block::Table {
            header,
            rows,
            is_truncated,
        } => preview_table(header.as_deref(), rows, *is_truncated),
        mneme_desktop::preview::Block::Code { language, lines } => {
            code_block(language.as_ref(), lines)
        }
        mneme_desktop::preview::Block::Quote(lines) => quote_block(lines),
        mneme_desktop::preview::Block::Admonition { kind, spans } => iced::widget::container(
            iced::widget::column![
                iced::widget::text(admonition_label(*kind))
                    .size(mneme_desktop::design::TEXT_SM)
                    .font(bold_font())
                    .style(mneme_desktop::design::accent_text),
                rich_spans(spans),
            ]
            .spacing(2),
        )
        .padding(mneme_desktop::design::SPACE_SM)
        .width(iced::Length::Fill)
        .style(mneme_desktop::design::admonition)
        .into(),
        mneme_desktop::preview::Block::Image {
            target,
            pin,
            caption,
        } => preview_image(state, target, pin.is_some(), caption),
        mneme_desktop::preview::Block::Rule => iced::widget::container(iced::widget::space())
            .height(iced::Length::Fixed(1.0))
            .width(iced::Length::Fill)
            .style(mneme_desktop::design::rule)
            .into(),
        mneme_desktop::preview::Block::Embed { target } => embed_block(state, target),
        mneme_desktop::preview::Block::View { definition } => view_block(state, definition),
    }
}

/// A table or board view: its notes from the committed index, each opening
/// its note; a board's cards move between lanes.
fn view_block<'a>(state: &'a State, definition: &'a str) -> iced::Element<'a, Message> {
    let content: iced::Element<'a, Message> = match state.views.get(definition) {
        Some(Ok(shown)) => match mneme_notes::listing::query::parse(definition) {
            Ok(view) => match view.layout {
                mneme_notes::listing::query::Layout::Table => view_table(shown),
                mneme_notes::listing::query::Layout::Board => {
                    board(shown, view.group.unwrap_or_default())
                }
                mneme_notes::listing::query::Layout::Tasks => {
                    task_view(state, shown, view.group.as_deref())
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
        iced::widget::text(task_count(shown.tasks.len(), shown.total))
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

fn task_count(shown: usize, total: usize) -> String {
    match (shown, total) {
        (_, 0) => "No tasks match this view.".to_owned(),
        (1, 1) => "1 task".to_owned(),
        (shown, total) if shown == total => format!("{total} tasks"),
        (shown, total) => format!("Showing {shown} of {total} tasks"),
    }
}

/// How many notes a view shows of how many matched.
fn view_count(shown_rows: usize, total: usize) -> String {
    match (shown_rows, total) {
        (_, 0) => "No notes match this view.".to_owned(),
        (1, 1) => "1 note".to_owned(),
        (shown, total) if shown == total => format!("{total} notes"),
        (shown, total) => format!("Showing {shown} of {total} notes"),
    }
}

/// A table: the title column, then one column per property.
fn view_table(shown: &mneme_notes::listing::query::Shown) -> iced::Element<'_, Message> {
    let cell = |text: String| {
        iced::widget::container(
            iced::widget::text(text)
                .size(mneme_desktop::design::TEXT_SM)
                .wrapping(iced::widget::text::Wrapping::None),
        )
        .width(iced::Length::FillPortion(1))
        .clip(true)
    };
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
    let mut table =
        iced::widget::column![header.spacing(mneme_desktop::design::SPACE_SM)].spacing(2);
    for row in &shown.rows {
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
        for value in &row.cells {
            line = line.push(cell(value.clone()));
        }
        table = table.push(line);
    }
    table
        .push(
            iced::widget::text(view_count(shown.rows.len(), shown.total))
                .size(mneme_desktop::design::TEXT_XS)
                .style(mneme_desktop::design::faint_text),
        )
        .into()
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
            shown.total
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

/// A bulleted or numbered list; a checklist item shows a box that toggles its
/// source line.
fn preview_list(
    kind: mneme_desktop::preview::ListKind,
    items: &[mneme_desktop::preview::ListItem],
) -> iced::Element<'static, Message> {
    let mut list = iced::widget::column![].spacing(mneme_desktop::design::SPACE_XS);
    for (index, item) in items.iter().enumerate() {
        let marker: iced::Element<'static, Message> = match (item.task, kind) {
            (Some(task), _) => iced::widget::checkbox(task.is_done)
                .on_toggle(move |_| Message::Editor(editing::EditorMessage::ToggleTask(task.line)))
                .size(14)
                .into(),
            (None, mneme_desktop::preview::ListKind::Bullets) => iced::widget::text("•")
                .size(mneme_desktop::design::TEXT_BODY)
                .style(mneme_desktop::design::muted_text)
                .into(),
            (None, mneme_desktop::preview::ListKind::Ordered) => {
                iced::widget::text(format!("{}.", index + 1))
                    .size(mneme_desktop::design::TEXT_BODY)
                    .style(mneme_desktop::design::muted_text)
                    .into()
            }
        };
        list = list.push(
            iced::widget::row![
                iced::widget::space().width(iced::Length::Fixed(item.depth as f32 * 18.0)),
                marker,
                rich_spans(&item.spans),
            ]
            .spacing(mneme_desktop::design::SPACE_XS + 2.0)
            .align_y(iced::Alignment::Center),
        );
    }
    list.into()
}

/// A table: a bold header row when the source marks one, then body rows, each
/// cell an equal share of the width.
fn preview_table(
    header: Option<&[Vec<mneme_desktop::preview::Span>]>,
    rows: &[Vec<Vec<mneme_desktop::preview::Span>>],
    is_truncated: bool,
) -> iced::Element<'static, Message> {
    let row_view = |cells: &[Vec<mneme_desktop::preview::Span>], is_header: bool| {
        let mut row = iced::widget::row![].spacing(mneme_desktop::design::SPACE_SM);
        for cell in cells {
            let content: iced::Element<'static, Message> = if is_header {
                let text: String = cell.iter().map(span_text).collect();
                iced::widget::text(text)
                    .size(mneme_desktop::design::TEXT_BODY)
                    .font(bold_font())
                    .into()
            } else {
                rich_spans(cell)
            };
            row = row.push(iced::widget::container(content).width(iced::Length::FillPortion(1)));
        }
        iced::widget::container(row)
            .padding([4, 6])
            .width(iced::Length::Fill)
            .style(mneme_desktop::design::table_cell)
    };
    let mut table = iced::widget::column![].spacing(0);
    if let Some(header) = header {
        table = table.push(row_view(header, true));
    }
    for row in rows {
        table = table.push(row_view(row, false));
    }
    if is_truncated {
        table = table.push(
            iced::widget::text(format!(
                "Table shortened to its first {} cells",
                mneme_desktop::preview::TABLE_CELL_LIMIT
            ))
            .size(mneme_desktop::design::TEXT_SM)
            .style(mneme_desktop::design::faint_text),
        );
    }
    table.into()
}

/// The plain text of one inline span.
fn span_text(span: &mneme_desktop::preview::Span) -> String {
    match span {
        mneme_desktop::preview::Span::Text(text)
        | mneme_desktop::preview::Span::Strong(text)
        | mneme_desktop::preview::Span::Emphasis(text)
        | mneme_desktop::preview::Span::Code(text) => text.clone(),
        mneme_desktop::preview::Span::Link { label, .. } => label.clone(),
        mneme_desktop::preview::Span::LineBreak => " ".to_owned(),
    }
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

fn code_block<'a>(language: Option<&'a String>, lines: &'a [String]) -> iced::Element<'a, Message> {
    let mut body = iced::widget::column![].spacing(2);
    if let Some(language) = language {
        body = body.push(
            iced::widget::text(language.clone())
                .size(mneme_desktop::design::TEXT_XS)
                .style(mneme_desktop::design::faint_text),
        );
    }
    body = body.push(
        iced::widget::text(lines.join("\n"))
            .size(mneme_desktop::design::TEXT_BODY)
            .font(monospace_font()),
    );
    iced::widget::container(body)
        .padding(mneme_desktop::design::SPACE_SM)
        .width(iced::Length::Fill)
        .style(mneme_desktop::design::raised_surface)
        .into()
}

fn quote_block<'a>(lines: &'a [Vec<mneme_desktop::preview::Span>]) -> iced::Element<'a, Message> {
    let mut body = iced::widget::column![].spacing(4);
    for line in lines {
        body = body.push(rich_spans(line));
    }
    iced::widget::container(body)
        .padding([
            mneme_desktop::design::SPACE_XS,
            mneme_desktop::design::SPACE_MD,
        ])
        .width(iced::Length::Fill)
        .style(mneme_desktop::design::quote)
        .into()
}

fn admonition_label(kind: mneme_desktop::preview::AdmonitionKind) -> &'static str {
    kind.label()
}

/// Inline spans as rich text whose links open on click; a text with wiki
/// links also reports the one under the pointer for its hover card.
fn rich_spans(spans: &[mneme_desktop::preview::Span]) -> iced::Element<'static, Message> {
    let mut shown: Vec<iced::widget::text::Span<'static, String>> = Vec::with_capacity(spans.len());
    let mut watched: Vec<iced::widget::text::Span<'static, String>> =
        Vec::with_capacity(spans.len());
    let mut has_wiki_link = false;
    for span in spans {
        let plain = match span {
            mneme_desktop::preview::Span::Text(value) => {
                iced::widget::text::Span::new(value.clone())
            }
            mneme_desktop::preview::Span::Strong(value) => {
                iced::widget::text::Span::new(value.clone()).font(bold_font())
            }
            mneme_desktop::preview::Span::Emphasis(value) => {
                iced::widget::text::Span::new(value.clone()).font(italic_font())
            }
            mneme_desktop::preview::Span::Code(value) => {
                iced::widget::text::Span::new(value.clone()).font(monospace_font())
            }
            mneme_desktop::preview::Span::Link { label, .. } => {
                iced::widget::text::Span::new(label.clone()).underline(true)
            }
            mneme_desktop::preview::Span::LineBreak => iced::widget::text::Span::new("\n"),
        };
        let (linked, reported) = match span {
            mneme_desktop::preview::Span::Link { target, wiki, .. } => {
                has_wiki_link |= *wiki;
                let reported = if *wiki {
                    plain.clone().link(target.clone())
                } else {
                    plain.clone()
                };
                (plain.link(target.clone()), reported)
            }
            mneme_desktop::preview::Span::Text(_)
            | mneme_desktop::preview::Span::Strong(_)
            | mneme_desktop::preview::Span::Emphasis(_)
            | mneme_desktop::preview::Span::Code(_)
            | mneme_desktop::preview::Span::LineBreak => (plain.clone(), plain),
        };
        shown.push(linked);
        watched.push(reported);
    }
    let text = iced::widget::rich_text(shown)
        .size(mneme_desktop::design::TEXT_BODY)
        .width(iced::Length::Fill)
        .on_link_click(Message::OpenLink);
    if !has_wiki_link {
        return text.into();
    }
    mneme_desktop::preview::pointer::Watch::new(
        text,
        watched,
        mneme_desktop::design::TEXT_BODY,
        iced::Length::Fill,
        |left, entered| Message::Glance {
            left: left.map(navigation::Glance::Link),
            entered: entered.map(navigation::Glance::Link),
        },
    )
    .into()
}

pub(super) fn table_section(state: &State) -> iced::Element<'_, Message> {
    let mut section = iced::widget::column![table_controls(state)].spacing(6);
    let Some(page) = state.table.as_ref() else {
        section = section.push(iced::widget::text(if state.table_message.is_empty() {
            "No table page loaded."
        } else {
            &state.table_message
        }));
        return section.into();
    };
    section = section.push(iced::widget::text(page.coverage_label()));
    section = section.push(iced::widget::text(format!(
        "table {} · schema {} · rules {} · index {}",
        metadata_label(&page.metadata, state),
        page.metadata.schema_version,
        page.metadata.rule_version,
        page.metadata.index_version
    )));
    section = section.push(table_rows(state, page));
    if let Some(selection) = table_selection(state, page) {
        section = section.push(selection);
    }
    if !state.table_message.is_empty() {
        section = section.push(iced::widget::text(&state.table_message));
    }
    section.into()
}

fn table_controls(state: &State) -> iced::Element<'_, Message> {
    iced::widget::column![
        iced::widget::text("Entity table")
            .size(mneme_desktop::design::TEXT_MD)
            .font(bold_font()),
        iced::widget::text(
            "Bounded typed table; authored cells map to explicit property commands."
        ),
        iced::widget::row![
            iced::widget::text("Table filter"),
            iced::widget::text_input("filter label or cell text", &state.table_filter)
                .id(FOCUS_TABLE_FILTER)
                .on_input(Message::TableFilter)
                .on_submit(Message::ApplyTableFilter)
                .style(mneme_desktop::design::text_input_style)
                .width(320.0),
            iced::widget::button("Apply filter")
                .padding([4, 8])
                .style(mneme_desktop::design::secondary_button)
                .on_press(Message::ApplyTableFilter),
            iced::widget::button("Previous")
                .padding([4, 8])
                .style(mneme_desktop::design::secondary_button)
                .on_press(Message::TablePrev),
            iced::widget::button("Next")
                .padding([4, 8])
                .style(mneme_desktop::design::secondary_button)
                .on_press(Message::TableNext),
        ]
        .spacing(8),
    ]
    .spacing(6)
    .into()
}

fn table_rows(
    state: &State,
    page: &mneme_desktop::model::TablePage,
) -> iced::Element<'static, Message> {
    let mut header = iced::widget::row![iced::widget::text("Row").width(220.0)];
    for column in &page.columns {
        let marker = match &state.table_sort {
            Some(sort) if sort.column == column.id && sort.descending => " ↓",
            Some(sort) if sort.column == column.id => " ↑",
            _ => "",
        };
        header = header.push(
            iced::widget::button(
                iced::widget::text(format!("{}{marker}", column.label))
                    .size(mneme_desktop::design::TEXT_SM),
            )
            .padding([3, 6])
            .style(mneme_desktop::design::ghost_button)
            .on_press(Message::TableSort(column.id.clone())),
        );
    }
    let mut rows = iced::widget::column![header].spacing(6);
    for table_row in &page.rows {
        let mut line = iced::widget::row![
            iced::widget::text(format!("{} · {}", table_row.label, table_row.canonical))
                .width(220.0)
        ];
        for cell in &table_row.cells {
            let column_label = page
                .columns
                .iter()
                .find(|column| column.id == cell.column)
                .map_or(cell.column.as_str(), |column| column.label.as_str());
            let label = if cell.mapping.is_some() {
                format!("{column_label}: {}", cell.display)
            } else {
                format!("{column_label}: {} [read-only]", cell.display)
            };
            line = line.push(
                iced::widget::button(
                    iced::widget::text(label).size(mneme_desktop::design::TEXT_SM),
                )
                .padding([3, 6])
                .style(mneme_desktop::design::selectable(
                    mneme_desktop::design::Selected::No,
                ))
                .on_press(Message::TableCell {
                    row: table_row.canonical,
                    column: cell.column.clone(),
                }),
            );
        }
        rows = rows.push(line);
    }
    rows.into()
}

fn table_selection<'a>(
    state: &'a State,
    page: &'a mneme_desktop::model::TablePage,
) -> Option<iced::Element<'a, Message>> {
    if let Some((row, column)) = &state.table_selection
        && let Some(cell) = page.cell(*row, column)
    {
        let mut selection =
            iced::widget::column![iced::widget::text(format!("Selected column {column}"))]
                .spacing(6);
        if let Some(explanation) = &cell.explanation {
            selection = selection.push(iced::widget::text(explanation));
        }
        if cell.mapping.is_some() {
            selection = selection.push(
                iced::widget::row![
                    iced::widget::text_input("typed string cell value", &state.table_value)
                        .on_input(Message::TableValue)
                        .style(mneme_desktop::design::text_input_style)
                        .width(320.0),
                    iced::widget::button("Commit cell")
                        .padding([4, 8])
                        .style(mneme_desktop::design::primary_button)
                        .on_press(Message::CommitTableCell),
                ]
                .spacing(8),
            );
        }
        Some(selection.into())
    } else {
        None
    }
}

pub(super) fn graph_section(state: &State) -> iced::Element<'_, Message> {
    let mut section = iced::widget::column![graph_intro()].spacing(6);
    let Some(graph) = state.graph.as_ref() else {
        section = section.push(iced::widget::text(if state.graph_message.is_empty() {
            "No graph page loaded."
        } else {
            &state.graph_message
        }));
        return section.into();
    };
    section = section.push(iced::widget::text(graph.coverage_label()));
    section = section.push(iced::widget::text(format!(
        "graph {} · schema {} · rules {} · index {}",
        metadata_label(&graph.metadata, state),
        graph.metadata.schema_version,
        graph.metadata.rule_version,
        graph.metadata.index_version
    )));
    section = section.push(graph_filter_control(state));
    let graph_filter = state.graph_filter.trim().to_lowercase();
    section = section.push(graph_nodes(graph, &graph_filter));
    section = section.push(graph_edges(graph, &graph_filter));
    if let Some(selection) = graph_selection_detail(state, graph) {
        section = section.push(selection);
    }
    if !state.graph_message.is_empty() {
        section = section.push(iced::widget::text(&state.graph_message));
    }
    section.into()
}

fn graph_intro() -> iced::Element<'static, Message> {
    iced::widget::column![
        iced::widget::text("Bounded graph")
            .size(mneme_desktop::design::TEXT_MD)
            .font(bold_font()),
        iced::widget::text(
            "Entity-only canonical relation view; omitted nodes or edges are not negative facts."
        ),
    ]
    .spacing(6)
    .into()
}

fn graph_filter_control(state: &State) -> iced::Element<'_, Message> {
    iced::widget::column![
        iced::widget::text("Graph filter"),
        iced::widget::text_input("filter node or edge labels", &state.graph_filter)
            .id(FOCUS_GRAPH_FILTER)
            .on_input(Message::GraphFilter)
            .style(mneme_desktop::design::text_input_style)
            .width(320.0),
    ]
    .spacing(6)
    .into()
}

fn graph_nodes(
    graph: &mneme_desktop::model::GraphPage,
    filter: &str,
) -> iced::Element<'static, Message> {
    let mut nodes = iced::widget::column![iced::widget::text(
        "Nodes (select to inspect entity and evidence)"
    )]
    .spacing(6);
    for node in &graph.nodes {
        if !filter.is_empty()
            && !format!("{} {}", node.label, node.canonical)
                .to_lowercase()
                .contains(filter)
        {
            continue;
        }
        nodes = nodes.push(
            iced::widget::button(
                iced::widget::text(format!(
                    "{} · {} · depth {}",
                    node.label, node.canonical, node.depth
                ))
                .size(mneme_desktop::design::TEXT_SM),
            )
            .width(iced::Length::Fill)
            .padding([3, 6])
            .style(mneme_desktop::design::selectable(
                mneme_desktop::design::Selected::No,
            ))
            .on_press(Message::GraphNode(node.canonical)),
        );
    }
    nodes.into()
}

fn graph_edges(
    graph: &mneme_desktop::model::GraphPage,
    filter: &str,
) -> iced::Element<'static, Message> {
    let mut edges =
        iced::widget::column![iced::widget::text("Edges (select to inspect provenance)")]
            .spacing(6);
    for edge in &graph.edges {
        if !filter.is_empty()
            && !format!(
                "{} {} {} {}",
                edge.provenance.relation_type, edge.canonical, edge.from, edge.to
            )
            .to_lowercase()
            .contains(filter)
        {
            continue;
        }
        let from = graph
            .nodes
            .iter()
            .find(|node| node.canonical == edge.from)
            .map_or_else(|| edge.from.to_string(), |node| node.label.clone());
        let to = graph
            .nodes
            .iter()
            .find(|node| node.canonical == edge.to)
            .map_or_else(|| edge.to.to_string(), |node| node.label.clone());
        edges = edges.push(
            iced::widget::button(
                iced::widget::text(format!(
                    "{from} --{}--> {to} · {}",
                    edge.provenance.relation_type, edge.canonical
                ))
                .size(mneme_desktop::design::TEXT_SM),
            )
            .width(iced::Length::Fill)
            .padding([3, 6])
            .style(mneme_desktop::design::selectable(
                mneme_desktop::design::Selected::No,
            ))
            .on_press(Message::GraphEdge(edge.canonical)),
        );
    }
    edges.into()
}

fn graph_selection_detail<'a>(
    state: &'a State,
    graph: &'a mneme_desktop::model::GraphPage,
) -> Option<iced::Element<'a, Message>> {
    match &state.graph_selection {
        Some(GraphSelection::Node(id)) => graph_node_detail(state, graph, *id),
        Some(GraphSelection::Edge(id)) => graph_edge_detail(graph, *id),
        None => None,
    }
}

fn graph_node_detail<'a>(
    state: &'a State,
    graph: &'a mneme_desktop::model::GraphPage,
    id: mneme_core::RecordId,
) -> Option<iced::Element<'a, Message>> {
    let node = graph.nodes.iter().find(|node| node.canonical == id)?;
    let mut detail = iced::widget::column![iced::widget::text(format!(
        "Entity {} · {} · depth {}",
        node.label, node.canonical, node.depth
    ))]
    .spacing(6);
    for property in &node.properties {
        detail = detail.push(property_row(property));
    }
    detail = detail.push(iced::widget::text(format!(
        "Bound documents: {}",
        if node.documents.is_empty() {
            "none in this bounded view".to_owned()
        } else {
            node.documents
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join(", ")
        }
    )));
    let shown_assertions = node.assertions.len().min(state.graph_detail_limit);
    let shown_evidence = node.evidence.len().min(state.graph_detail_limit);
    detail = detail.push(claims_detail(&node.assertions, shown_assertions));
    detail = detail.push(evidence_detail(&node.evidence, shown_evidence));
    if node.assertions.len() > shown_assertions || node.evidence.len() > shown_evidence {
        detail = detail.push(
            iced::widget::button("Show more claims and evidence")
                .padding([4, 8])
                .style(mneme_desktop::design::secondary_button)
                .on_press(Message::ShowMoreGraphDetail),
        );
    }
    Some(detail.into())
}

/// The bounded claim rows of one graph node.
fn claims_detail(assertions: &[mneme_core::RecordId], shown: usize) -> iced::Element<'_, Message> {
    let mut detail = iced::widget::column![].spacing(6);
    detail = detail.push(iced::widget::text("Claims (select to inspect)"));
    if assertions.is_empty() {
        detail = detail.push(iced::widget::text("none in this bounded view"));
    }
    for assertion in assertions.iter().take(shown) {
        detail = detail.push(
            iced::widget::button(
                iced::widget::text(format!("Inspect claim {assertion}"))
                    .size(mneme_desktop::design::TEXT_SM),
            )
            .style(mneme_desktop::design::secondary_button)
            .on_press(Message::InspectClaim(*assertion)),
        );
    }
    if assertions.len() > shown {
        detail = detail.push(iced::widget::text(format!(
            "Showing {shown} of {} claims",
            assertions.len()
        )));
    }
    detail.into()
}

/// The bounded evidence rows of one graph node.
fn evidence_detail(evidence: &[mneme_core::RecordId], shown: usize) -> iced::Element<'_, Message> {
    let mut detail = iced::widget::column![].spacing(6);
    detail = detail.push(iced::widget::text("Evidence (select to inspect)"));
    if evidence.is_empty() {
        detail = detail.push(iced::widget::text("none in this bounded view"));
    }
    for record in evidence.iter().take(shown) {
        detail = detail.push(
            iced::widget::button(
                iced::widget::text(format!("Inspect evidence {record}"))
                    .size(mneme_desktop::design::TEXT_SM),
            )
            .style(mneme_desktop::design::secondary_button)
            .on_press(Message::InspectEvidence(*record)),
        );
    }
    if evidence.len() > shown {
        detail = detail.push(iced::widget::text(format!(
            "Showing {shown} of {} evidence records",
            evidence.len()
        )));
    }
    detail.into()
}

fn graph_edge_detail(
    graph: &mneme_desktop::model::GraphPage,
    id: mneme_core::RecordId,
) -> Option<iced::Element<'_, Message>> {
    let edge = graph.edges.iter().find(|edge| edge.canonical == id)?;
    Some(
        iced::widget::column![
            iced::widget::text(format!(
                "Relation {} · {} · revision {}",
                edge.canonical, edge.provenance.relation_type, edge.provenance.revision
            )),
            iced::widget::text(format!(
                "Recorded {} order {} · scope {}",
                edge.provenance.recorded.at(),
                edge.provenance.recorded.revision_order(),
                edge.provenance.scope
            )),
            iced::widget::text(format!(
                "Properties: {}",
                mneme_core::text::render(&edge.provenance.properties)
            )),
            iced::widget::text(&edge.provenance.explanation),
        ]
        .spacing(6)
        .into(),
    )
}

pub(super) fn inspector_section(state: &State) -> iced::Element<'_, Message> {
    let mut section = iced::widget::column![inspector_heading()].spacing(6);
    let Some(inspector) = state.claim_inspector.as_ref() else {
        if !state.claim_message.is_empty() {
            section = section.push(iced::widget::text(&state.claim_message));
        }
        if !state.proposal_message.is_empty() {
            section = section.push(iced::widget::text(&state.proposal_message));
        }
        return section.into();
    };
    section = section.push(
        iced::widget::row![
            iced::widget::button("Return to result (Alt+Left)")
                .style(mneme_desktop::design::secondary_button)
                .on_press(Message::ReturnToResult),
            iced::widget::text(
                "Alt+Left or Esc closes this inspector; the graph selection that opened it stays selected.",
            ),
        ]
        .spacing(8),
    );
    match inspector {
        mneme_desktop::model::ClaimInspector::Unavailable { target, reason, .. } => {
            section = section.push(iced::widget::text(format!(
                "Unavailable target {target}: {reason}"
            )));
        }
        mneme_desktop::model::ClaimInspector::Available { .. } => {
            section = section.push(inspector_available_content(state, inspector));
        }
    }
    if !state.claim_message.is_empty() {
        section = section.push(iced::widget::text(&state.claim_message));
    }
    if !state.proposal_message.is_empty() {
        section = section.push(iced::widget::text(&state.proposal_message));
    }
    section.into()
}

fn inspector_heading() -> iced::Element<'static, Message> {
    iced::widget::column![
        iced::widget::text("Claim and evidence inspector").size(mneme_desktop::design::TEXT_MD).font(bold_font()),
        iced::widget::text(
            "Valid time and recorded time are distinct. Exact bytes appear only when retained; unavailable sources are stated explicitly."
        ),
    ]
    .spacing(6)
    .into()
}

fn inspector_available_content<'a>(
    state: &'a State,
    inspector: &'a mneme_desktop::model::ClaimInspector,
) -> iced::Element<'a, Message> {
    let mneme_desktop::model::ClaimInspector::Available { explanation, .. } = inspector else {
        return iced::widget::column![].into();
    };
    let mut content = iced::widget::column![inspector_claim_summary(inspector)].spacing(6);
    if explanation.assertion.lifecycle == mneme_core::Lifecycle::Proposed
        && let Some(proposal) = inspector_proposal_controls(state, inspector)
    {
        content = content.push(proposal);
    }
    content = content.push(inspector_evidence_section(inspector));
    content = content.push(inspector_ancestry_section(inspector));
    content = content.push(inspector_derivation_section(inspector));
    content.into()
}

fn inspector_claim_summary(
    inspector: &mneme_desktop::model::ClaimInspector,
) -> iced::Element<'_, Message> {
    let mneme_desktop::model::ClaimInspector::Available { explanation, .. } = inspector else {
        return iced::widget::column![].into();
    };
    let assertion = &explanation.assertion;
    let stance = match assertion.stance {
        mneme_memory::Stance::Affirm => "affirm",
        mneme_memory::Stance::Deny => "deny",
        mneme_memory::Stance::Hypothesis => "hypothesis",
    };
    let mut summary = iced::widget::column![
        iced::widget::text(format!(
            "Claim {} · revision {} · lifecycle {} · stance {} · origin {}",
            assertion.record.record_id,
            assertion.record.revision_id,
            assertion.lifecycle.symbol(),
            stance,
            assertion.origin.symbol()
        )),
        iced::widget::text(format!(
            "Subject {} · predicate {} · value {}",
            assertion.subject,
            assertion.predicate,
            mneme_core::text::render(&assertion.value)
        )),
        iced::widget::text(format!(
            "Valid time: {} · Recorded time: {} order {} · asserted by {}",
            valid_time_label(&assertion.valid_time),
            assertion.record.recorded.at(),
            assertion.record.recorded.revision_order(),
            assertion.asserted_by
        )),
    ]
    .spacing(6);
    if let Some(superseded_by) = assertion.superseded_by {
        summary = summary.push(iced::widget::text(format!("Superseded by {superseded_by}")));
    }
    summary = summary.push(iced::widget::text("Decisions"));
    if explanation.decisions.is_empty() {
        summary = summary.push(iced::widget::text("none recorded"));
    }
    for decision in &explanation.decisions {
        summary = summary.push(iced::widget::text(format!(
            "{} · {} · by {} · {}",
            decision.decision_kind.name(),
            decision.outcome,
            decision.actor,
            decision.rationale
        )));
    }
    summary.into()
}

fn inspector_proposal_controls<'a>(
    state: &'a State,
    inspector: &mneme_desktop::model::ClaimInspector,
) -> Option<iced::Element<'a, Message>> {
    let mneme_desktop::model::ClaimInspector::Available {
        metadata,
        explanation,
        ..
    } = inspector
    else {
        return None;
    };
    let assertion = &explanation.assertion;
    if assertion.lifecycle != mneme_core::Lifecycle::Proposed {
        return None;
    }
    Some(
        iced::widget::column![
            iced::widget::text(format!(
                "Proposal base revision {} · affected entity {}",
                metadata.revision, assertion.subject
            )),
            iced::widget::text(inspector_proposal_validation(inspector)),
            iced::widget::text_input("decision rationale", &state.proposal_rationale)
                .on_input(Message::ProposalRationale)
                .style(mneme_desktop::design::text_input_style)
                .width(iced::Length::Fill),
            iced::widget::row![
                iced::widget::button("Accept proposal")
                    .style(mneme_desktop::design::primary_button)
                    .on_press(Message::AcceptProposal),
                iced::widget::button("Reject proposal")
                    .style(mneme_desktop::design::secondary_button)
                    .on_press(Message::RejectProposal),
            ]
            .spacing(8),
        ]
        .spacing(6)
        .into(),
    )
}

fn inspector_proposal_validation(inspector: &mneme_desktop::model::ClaimInspector) -> String {
    let mneme_desktop::model::ClaimInspector::Available {
        explanation,
        evidence,
        ..
    } = inspector
    else {
        return String::new();
    };
    let mut validation = Vec::with_capacity(evidence.len());
    if evidence.is_empty() {
        validation.push("no supporting evidence records".to_owned());
    }
    for item in evidence {
        if !item.explanation.eligible || item.explanation.withdrawn {
            validation.push(format!(
                "evidence {} is not eligible to support the proposal",
                item.evidence
            ));
        }
        if item.explanation.availability.name() != "retained" {
            validation.push(format!(
                "source {} is {}",
                item.explanation.source,
                item.explanation.availability.name()
            ));
        }
    }
    if explanation.truncated {
        validation.push("explanation is truncated; validation context is incomplete".to_owned());
    }
    if validation.is_empty() {
        "Validation: no issues detected in the bounded proposal context".to_owned()
    } else {
        format!("Validation issues: {}", validation.join("; "))
    }
}

fn inspector_evidence_section(
    inspector: &mneme_desktop::model::ClaimInspector,
) -> iced::Element<'_, Message> {
    let mneme_desktop::model::ClaimInspector::Available { evidence, .. } = inspector else {
        return iced::widget::column![].into();
    };
    let mut section =
        iced::widget::column![iced::widget::text("Evidence and exact sources")].spacing(6);
    if evidence.is_empty() {
        section = section.push(iced::widget::text("no evidence records in the explanation"));
    }
    for item in evidence {
        let detail = &item.explanation;
        section = section.push(iced::widget::text(format!(
            "Evidence {} · {} · origin {} · source {} revision {} · availability {}",
            item.evidence,
            item.relation,
            item.origin,
            detail.source,
            detail.source_revision,
            detail.availability.name()
        )));
        section = section.push(match (detail.span_start, detail.span_end) {
            (Some(start), Some(end)) => {
                iced::widget::text(format!("Exact span: bytes {start}..={end}"))
            }
            _ => iced::widget::text("Exact span: not recorded"),
        });
        if let Some(excerpt) = &detail.excerpt {
            let text_value = String::from_utf8(excerpt.bytes.clone()).unwrap_or_else(|_| {
                format!(
                    "[{} exact bytes; the excerpt is not valid UTF-8]",
                    excerpt.bytes.len()
                )
            });
            section = section.push(iced::widget::text(format!(
                "Exact excerpt{}:\n{text_value}",
                if excerpt.truncated {
                    " (truncated)"
                } else {
                    ""
                }
            )));
        } else {
            section = section.push(iced::widget::text(
                "No exact excerpt is available for this evidence state.",
            ));
        }
        section = section.push(iced::widget::text(format!(
            "withdrawn {} · eligible {} · ancestry roots {}",
            detail.withdrawn,
            detail.eligible,
            detail.ancestry_roots.len()
        )));
    }
    section.into()
}

fn inspector_ancestry_section(
    inspector: &mneme_desktop::model::ClaimInspector,
) -> iced::Element<'_, Message> {
    let mneme_desktop::model::ClaimInspector::Available {
        explanation,
        ancestry_roots,
        ..
    } = inspector
    else {
        return iced::widget::column![].into();
    };
    let mut section =
        iced::widget::column![iced::widget::text("Deduplicated ancestry roots")].spacing(6);
    if ancestry_roots.is_empty() {
        section = section.push(iced::widget::text("none recorded"));
    }
    for (source, revision) in ancestry_roots {
        section = section.push(iced::widget::text(format!("{source}@{revision}")));
    }
    section = section.push(iced::widget::text(format!(
        "Corroboration: {} independent supports · shared ancestry {}",
        explanation.corroboration.independent_supports, explanation.corroboration.shared_ancestry
    )));
    for (source, revision) in &explanation.corroboration.roots {
        section = section.push(iced::widget::text(format!("root {source}@{revision}")));
    }
    section.into()
}

fn inspector_derivation_section(
    inspector: &mneme_desktop::model::ClaimInspector,
) -> iced::Element<'_, Message> {
    let mneme_desktop::model::ClaimInspector::Available { explanation, .. } = inspector else {
        return iced::widget::column![].into();
    };
    let mut section = iced::widget::column![iced::widget::text("Derivation support")].spacing(6);
    if explanation.derivations.is_empty() {
        section = section.push(iced::widget::text("none recorded"));
    }
    for derivation in &explanation.derivations {
        section = section.push(iced::widget::text(format!(
            "rule {} version {} · eligible {} · {}",
            derivation.rule_id,
            derivation.rule_version,
            derivation.eligible,
            derivation.reasons.join("; ")
        )));
    }
    if explanation.truncated {
        section = section.push(iced::widget::text(
            "Explanation is truncated at the configured node/excerpt limit.",
        ));
    }
    section.into()
}

fn valid_time_label(valid: &mneme_core::ValidTime) -> String {
    match valid {
        mneme_core::ValidTime::Unknown => "unknown".to_owned(),
        mneme_core::ValidTime::Bounded {
            start: None,
            end: None,
        } => "always".to_owned(),
        mneme_core::ValidTime::Bounded { start, end } => format!(
            "{}..{}",
            start
                .as_ref()
                .map_or_else(|| "open".to_owned(), ToString::to_string),
            end.as_ref()
                .map_or_else(|| "open".to_owned(), ToString::to_string)
        ),
    }
}

pub(super) fn checkpoint_section(state: &State) -> iced::Element<'_, Message> {
    let mut section =
        iced::widget::column![checkpoint_heading(), checkpoint_list(state)].spacing(6);
    if let Some(detail) = checkpoint_detail(state) {
        section = section.push(detail);
    }
    section.into()
}

fn checkpoint_heading() -> iced::Element<'static, Message> {
    iced::widget::column![
        iced::widget::text("Checkpoint / resume context")
            .size(mneme_desktop::design::TEXT_MD)
            .font(bold_font()),
        iced::widget::text("Opening a checkpoint is read-only; resume never executes an action."),
    ]
    .spacing(6)
    .into()
}

fn checkpoint_list(state: &State) -> iced::Element<'_, Message> {
    let mut list = iced::widget::column![].spacing(6);
    if state.checkpoints.is_empty() {
        list = list.push(iced::widget::text(
            "No checkpoints in the current authorized scope.",
        ));
    }
    let shown = state.checkpoints.len().min(state.checkpoint_limit);
    for summary in state.checkpoints.iter().take(shown) {
        list = list.push(
            iced::widget::button(
                iced::widget::text(format!(
                    "{} · {} · {}",
                    summary.goal, summary.state, summary.checkpoint
                ))
                .size(mneme_desktop::design::TEXT_SM),
            )
            .width(iced::Length::Fill)
            .padding([3, 6])
            .style(mneme_desktop::design::selectable(
                mneme_desktop::design::Selected::No,
            ))
            .on_press(Message::InspectCheckpoint(summary.checkpoint)),
        );
    }
    if state.checkpoints.len() > shown {
        list = list.push(iced::widget::text(format!(
            "Showing {shown} of {} checkpoints",
            state.checkpoints.len()
        )));
        list = list.push(
            iced::widget::button("Show more checkpoints")
                .padding([4, 8])
                .style(mneme_desktop::design::secondary_button)
                .on_press(Message::ShowMoreCheckpoints),
        );
    }
    list.into()
}

fn checkpoint_detail(state: &State) -> Option<iced::Element<'_, Message>> {
    let Some(checkpoint) = state.checkpoint.as_ref() else {
        return if state.checkpoint_message.is_empty() {
            None
        } else {
            Some(iced::widget::text(&state.checkpoint_message).into())
        };
    };
    let mut detail = iced::widget::column![
        checkpoint_snapshot(checkpoint),
        checkpoint_episodes(checkpoint),
        checkpoint_outcomes(checkpoint),
    ]
    .spacing(6);
    if !state.checkpoint_message.is_empty() {
        detail = detail.push(iced::widget::text(&state.checkpoint_message));
    }
    Some(detail.into())
}

fn checkpoint_snapshot(
    checkpoint: &mneme_desktop::model::CheckpointInspection,
) -> iced::Element<'_, Message> {
    let mut snapshot = iced::widget::column![iced::widget::text(format!(
        "Task {} · state {} · checkpoint revision {} · current revision {}",
        checkpoint.goal,
        checkpoint.state,
        checkpoint.checkpoint_revision,
        checkpoint.current_revision
    ))]
    .spacing(6);
    if checkpoint.revision_changed {
        snapshot = snapshot.push(iced::widget::text(
            "Revision changed since this checkpoint; preconditions require review.",
        ));
    }
    if let Some(note) = &checkpoint.note {
        snapshot = snapshot.push(iced::widget::text(format!("Note: {note}")));
    }
    if checkpoint.has_unresolved_attempts() {
        snapshot = snapshot.push(iced::widget::text(format!(
            "Uncertain attempts (no verified outcome): {}",
            checkpoint
                .unresolved_attempts
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join(", ")
        )));
        snapshot = snapshot.push(iced::widget::text(
            "Resume displays this uncertainty only; the uncertain action is not rerun.",
        ));
    }
    snapshot.into()
}

fn checkpoint_episodes(
    checkpoint: &mneme_desktop::model::CheckpointInspection,
) -> iced::Element<'_, Message> {
    let mut episodes_view = iced::widget::column![].spacing(6);
    for (label, episodes) in [
        ("Planned / intent", &checkpoint.planned),
        ("Attempted", &checkpoint.attempts),
        ("Observed", &checkpoint.observations),
        ("Outcomes", &checkpoint.outcomes),
        ("Other episodes", &checkpoint.other),
    ] {
        episodes_view = episodes_view.push(iced::widget::text(label));
        if episodes.is_empty() {
            episodes_view = episodes_view.push(iced::widget::text("none in this checkpoint"));
        }
        for episode in episodes {
            episodes_view = episodes_view.push(iced::widget::text(format!(
                "{} · {} · occurred {} · recorded {} order {} · {} · verified {}",
                episode.record,
                episode.episode_type,
                valid_time_label(&episode.occurred),
                episode.recorded.at(),
                episode.recorded.revision_order(),
                episode.summary,
                episode.verified
            )));
            if let Some(source) = episode.source {
                episodes_view = episodes_view.push(iced::widget::text(format!("source {source}")));
            }
            if !episode.related.is_empty() {
                episodes_view = episodes_view.push(iced::widget::text(format!(
                    "related {}",
                    episode
                        .related
                        .iter()
                        .map(ToString::to_string)
                        .collect::<Vec<_>>()
                        .join(", ")
                )));
            }
        }
    }
    episodes_view.into()
}

fn checkpoint_outcomes(
    checkpoint: &mneme_desktop::model::CheckpointInspection,
) -> iced::Element<'_, Message> {
    iced::widget::text(format!(
        "Verified outcomes: {}",
        if checkpoint.verified_outcomes.is_empty() {
            "none".to_owned()
        } else {
            checkpoint
                .verified_outcomes
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join(", ")
        }
    ))
    .into()
}

pub(super) fn recall_section(state: &State) -> iced::Element<'_, Message> {
    let mut section = iced::widget::column![recall_controls(state)].spacing(6);
    if let Some(active) = recall_active_execution(state) {
        section = section.push(active);
    }
    if let Some(current) = recall_current_execution(state) {
        section = section.push(current);
    }
    if let Some(superseded) = recall_superseded_responses(state) {
        section = section.push(superseded);
    }
    if !state.recall_message.is_empty() {
        section = section.push(iced::widget::text(&state.recall_message));
    }
    section.into()
}

fn recall_controls(state: &State) -> iced::Element<'_, Message> {
    iced::widget::column![
        iced::widget::text("Recall execution").size(mneme_desktop::design::TEXT_MD).font(bold_font()),
        iced::widget::text("Execution status is separate from ranked result coverage; a top-k result never establishes absence."),
        iced::widget::row![
            iced::widget::text("Recall query"),
            iced::widget::text_input("recall query", &state.recall_query)
                .id(FOCUS_RECALL_QUERY)
                .on_input(Message::RecallQuery)
                .on_submit(Message::RunRecall)
                .style(mneme_desktop::design::text_input_style)
                .width(iced::Length::Fill),
            iced::widget::button("Run recall")
                .style(mneme_desktop::design::primary_button)
                .on_press(Message::RunRecall),
            iced::widget::button("Cancel")
                .style(mneme_desktop::design::secondary_button)
                .on_press(Message::CancelRecall),
        ]
        .spacing(8),
    ]
    .spacing(6)
    .into()
}

fn recall_active_execution(state: &State) -> Option<iced::Element<'_, Message>> {
    state.recall.active_query().map(|(query_id, query)| {
        iced::widget::text(format!(
            "Execution: running · query {query_id} · {query} · cancellation available"
        ))
        .into()
    })
}

fn recall_current_execution(state: &State) -> Option<iced::Element<'_, Message>> {
    let outcome = state.recall.current()?;
    let mut current = iced::widget::column![iced::widget::text(format!(
        "Execution status: {} · query {} · {}",
        outcome.status.name(),
        outcome.query_id,
        outcome.query
    ))]
    .spacing(6);
    if let Some(error) = &outcome.error {
        current = current.push(iced::widget::text(format!("Failure: {error}")));
    }
    if let Some(response) = &outcome.response {
        current = current.push(recall_response(response));
    }
    Some(current.into())
}

fn recall_response(response: &mneme_recall::Response) -> iced::Element<'_, Message> {
    let mut details = iced::widget::column![iced::widget::text(format!(
        "Coverage: served revision {} · erasure generation {} · exhaustive {} · absence established {} · truncated {} · omissions {}",
        response.context.served_revision,
        response.context.eligibility_generation,
        response.exhaustive,
        response.absence_established,
        response.truncated,
        response.omissions.len()
    ))]
    .spacing(6);
    let modes = response
        .modes
        .iter()
        .map(|mode| format!("{}:{}", mode.mode.name(), mode.status.name()))
        .collect::<Vec<_>>()
        .join(", ");
    details = details.push(iced::widget::text(recall_budget_label(&response.budget)));
    if !modes.is_empty() {
        details = details.push(iced::widget::text(format!("Modes: {modes}")));
    }
    details = details.push(iced::widget::text(recall_candidates_label(response)));
    for candidate in &response.candidates {
        details = details.push(iced::widget::text(recall_candidate_line(candidate)));
    }
    if response.exhaustive {
        details = details.push(iced::widget::text(
            "The query reports exhaustive results; this is still a ranked recall response.",
        ));
    } else {
        details = details.push(iced::widget::text(
            "Coverage is ranked top-k, not all matching facts.",
        ));
    }
    details.into()
}

/// State the used and allowed amount of every limit the response reports.
pub(super) fn recall_budget_label(budget: &mneme_recall::BudgetUse) -> String {
    format!(
        "Budget: items {}/{} · text bytes {}/{} · excerpt bytes {}/{} · time {}ms/{}ms · work {}/{}",
        budget.items_used,
        budget.items_allowed,
        budget.text_bytes_used,
        budget.text_bytes_allowed,
        budget.excerpt_bytes_used,
        budget.excerpt_bytes_allowed,
        budget.elapsed_ms_used,
        budget.elapsed_ms_allowed,
        budget.work_used,
        budget.work_allowed
    )
}

/// State how many candidates the panel renders and what the response reported.
pub(super) fn recall_candidates_label(response: &mneme_recall::Response) -> String {
    format!(
        "Showing {} of {} candidates the response returned · response truncated {} · omissions {}",
        response.candidates.len(),
        response.candidates.len(),
        response.truncated,
        response.omissions.len()
    )
}

/// One candidate line, marking text the panel itself cut.
pub(super) fn recall_candidate_line(candidate: &mneme_recall::Candidate) -> String {
    let text_value = candidate
        .text
        .chars()
        .take(RECALL_TEXT_CHARS)
        .collect::<String>();
    let is_cut = candidate.text.chars().count() > RECALL_TEXT_CHARS;
    format!(
        "{} · score {:.3} · independent {} · truncated {}{}{}",
        candidate.content_kind.name(),
        candidate.score,
        candidate.independent_support,
        candidate.text_truncated,
        if is_cut {
            format!(" · text cut by the panel after {RECALL_TEXT_CHARS} characters: ")
        } else {
            " · ".to_owned()
        },
        text_value,
    )
}

fn recall_superseded_responses(state: &State) -> Option<iced::Element<'_, Message>> {
    if state.recall.superseded().is_empty() {
        return None;
    }
    let mut section = iced::widget::column![iced::widget::text(
        "Superseded responses retained (not displayed as current)",
    )]
    .spacing(6);
    for outcome in state.recall.superseded() {
        let coverage = outcome.response.as_ref().map_or_else(
            || "no response".to_owned(),
            |response| {
                format!(
                    "revision {} · exhaustive {} · truncated {}",
                    response.context.served_revision, response.exhaustive, response.truncated
                )
            },
        );
        section = section.push(iced::widget::text(format!(
            "query {} · {} · status {} · {coverage}",
            outcome.query_id,
            outcome.query,
            outcome.status.name()
        )));
    }
    Some(section.into())
}

fn property_row(
    property: &mneme_desktop::model::PropertyControl,
) -> iced::Element<'static, Message> {
    let status = if property.editable {
        "editable"
    } else {
        "read-only"
    };
    iced::widget::text(format!(
        "{}: {} · {}{}",
        property.name,
        mneme_desktop::model::property_text(&property.value),
        status,
        property
            .reason
            .as_ref()
            .map(|reason| format!(" · {reason}"))
            .unwrap_or_default()
    ))
    .into()
}
