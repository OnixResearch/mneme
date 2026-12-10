//! Picker rows, templates, daily notes, structured properties, and board moves.

use super::*;

/// The picker rows for the open picker: note titles or command labels, with
/// the message each row sends.
pub(in crate::shell::desktop) fn picker_rows(
    state: &State,
    picker: &Picker,
) -> Vec<(String, String, Message)> {
    match picker.kind {
        PickerKind::Switcher => state
            .index
            .as_ref()
            .map(|index| {
                mneme_notes::listing::ranking::summaries(index, &picker.query)
                    .into_iter()
                    .take(PICKER_ROWS)
                    .map(|note| {
                        (
                            note.title.clone(),
                            note.path.clone(),
                            Message::OpenNote(note.document),
                        )
                    })
                    .collect()
            })
            .unwrap_or_default(),
        PickerKind::Palette => palette_rows(state, &picker.query),
        PickerKind::TemplateForNew => template_rows(state, &picker.query, TemplateIntent::Create),
        PickerKind::TemplateForInsert => {
            template_rows(state, &picker.query, TemplateIntent::Insert)
        }
        PickerKind::TemplateTitle => {
            let title = picker.query.trim();
            if title.is_empty() {
                Vec::new()
            } else {
                vec![(
                    format!("Create note \"{title}\""),
                    "from the selected template".to_owned(),
                    Message::Navigation(Action::CreateFromTemplate {
                        title: title.to_owned(),
                    }),
                )]
            }
        }
        PickerKind::DailyFolder => daily_setting_row(
            picker,
            "Use daily folder",
            &state.daily_settings.folder,
            true,
        ),
        PickerKind::DailyDateFormat => daily_setting_row(
            picker,
            "Use daily date format",
            &state.daily_settings.date_format,
            false,
        ),
    }
}

/// The palette's commands ranked against `query`, at most a page of them.
pub(super) fn palette_rows(state: &State, query: &str) -> Vec<(String, String, Message)> {
    let mut entries: Vec<(String, Message)> = commands(state)
        .into_iter()
        .map(|command| {
            let label = command_label(&command);
            (label, command.message)
        })
        .collect();
    entries.extend(pointer_commands(state));
    entries.extend(theme_commands(state));
    entries.extend(plugins::palette(state));
    let order = {
        let labels: Vec<&str> = entries.iter().map(|(label, _)| label.as_str()).collect();
        mneme_notes::listing::ranking::labels(&labels, query)
    };
    let mut slots: Vec<Option<(String, Message)>> = entries.into_iter().map(Some).collect();
    order
        .into_iter()
        .take(PICKER_ROWS)
        .filter_map(|position| slots.get_mut(position)?.take())
        .map(|(label, message)| (label, String::new(), message))
        .collect()
}

pub(super) fn template_rows(
    state: &State,
    query: &str,
    intent: TemplateIntent,
) -> Vec<(String, String, Message)> {
    state
        .index
        .as_ref()
        .map(|index| {
            mneme_notes::listing::ranking::summaries(index, query)
                .into_iter()
                .filter(|note| mneme_notes::vault::templates::is_path(&note.path))
                .take(PICKER_ROWS)
                .map(|note| {
                    (
                        note.title.clone(),
                        note.path.clone(),
                        Message::Navigation(Action::UseTemplate {
                            document: note.document,
                            intent,
                        }),
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}

pub(super) fn daily_setting_row(
    picker: &Picker,
    label: &str,
    current: &str,
    is_folder: bool,
) -> Vec<(String, String, Message)> {
    let value = picker.query.trim();
    if value.is_empty() {
        return Vec::new();
    }
    let action = if is_folder {
        Action::SetDailyFolder(value.to_owned())
    } else {
        Action::SetDailyDateFormat(value.to_owned())
    };
    vec![(
        format!("{label}: {value}"),
        format!("current: {current}"),
        Message::Navigation(action),
    )]
}

/// Apply one navigation message.
pub(in crate::shell::desktop) fn update(state: &mut State, message: Action) -> iced::Task<Message> {
    match message {
        Action::OpenSwitcher => open_picker(state, PickerKind::Switcher),
        Action::OpenPalette => {
            super::super::navigation::remembered::scan_themes(state);
            open_picker(state, PickerKind::Palette)
        }
        Action::OpenToday => open_today(state),
        Action::PreviousDay => move_daily(state, false),
        Action::NextDay => move_daily(state, true),
        Action::NewFromTemplate => open_picker(state, PickerKind::TemplateForNew),
        Action::InsertTemplate => begin_template_insertion(state),
        Action::UseTemplate { document, intent } => use_template(state, document, intent),
        Action::CreateFromTemplate { title } => create_from_template(state, title),
        Action::SetDailyFolder(folder) => edit_daily_folder(state, folder),
        Action::SetDailyDateFormat(format) => edit_daily_date_format(state, format),
        Action::Query(query) => set_query(state, query),
        Action::ClipUrl => open_clip_form(state),
        Action::Move(direction) => select(state, direction),
        Action::Choose(position) => choose(state, position),
        Action::ClosePicker => close_picker(state),
        Action::Back => step(state, Direction::Up),
        Action::Forward => step(state, Direction::Down),
        Action::SelectTab(document) => open_note(state, document),
        Action::CloseTab(document) => close_tab(state, document),
        Action::CloseActiveTab => match state.navigation.tabs.active() {
            Some(document) => close_tab(state, document),
            None => iced::Task::none(),
        },
        Action::SetSidebar(mode) => {
            let task = change(state, |navigator| navigator.sidebar = mode);
            super::super::navigation::remembered::remember_window(state);
            task
        }
        Action::ToggleFolder(path) => toggle_folder(state, path),
        Action::FilterTag(tag) => change(state, |navigator| navigator.tag = tag),
        Action::JumpToLine(line) => jump_to_line(state, line),
        Action::ArmDelete => arm_delete(state),
        Action::CancelDelete => change(state, |navigator| navigator.is_delete_armed = false),
        Action::ShowShortcuts => {
            state.message = super::super::navigation::chords::shortcut_legend(state);
            iced::Task::none()
        }
        Action::ConfirmDelete => delete_open_note(state),
        Action::OpenInbox => open_inbox(state),
        Action::CloseInbox => change(state, |navigator| navigator.is_inbox_open = false),
        Action::ReviewClaim(claim) => reads::begin_read(state, reads::ReadKind::Claim, Some(claim)),
        Action::ToggleAttachForm => change(state, |navigator| {
            navigator.is_attach_form_shown = !navigator.is_attach_form_shown;
        }),
        Action::ShowDraftVersions => {
            state.navigation.is_draft_versions_shown = true;
            super::super::update(state, Message::FindDrafts)
        }
        Action::ToggleInspectorDetails => change(state, |navigator| {
            navigator.is_inspector_expanded = !navigator.is_inspector_expanded;
        }),
    }
}

/// Filter the open picker by `query`, selecting its first row.
pub(super) fn set_query(state: &mut State, query: String) -> iced::Task<Message> {
    change(state, |navigator| {
        if let Some(picker) = navigator.picker.as_mut() {
            picker.query = query;
            picker.selected = 0;
        }
    })
}

/// Close the picker and forget a template waiting for a title.
pub(super) fn close_picker(state: &mut State) -> iced::Task<Message> {
    state.navigation.pending_template = None;
    change(state, |navigator| navigator.picker = None)
}

/// Collapse an expanded folder of the sidebar tree, or expand a collapsed one.
pub(super) fn toggle_folder(state: &mut State, path: String) -> iced::Task<Message> {
    change(state, |navigator| {
        if !navigator.collapsed.remove(&path) {
            navigator.collapsed.insert(path);
        }
    })
}

/// Ask to confirm deleting the open note, when one is open.
pub(super) fn arm_delete(state: &mut State) -> iced::Task<Message> {
    let has_note = state.controller.is_some();
    change(state, |navigator| {
        navigator.is_delete_armed = has_note;
        navigator.picker = None;
    })
}

pub(super) fn begin_template_insertion(state: &mut State) -> iced::Task<Message> {
    if state.controller.is_some() {
        open_picker(state, PickerKind::TemplateForInsert)
    } else {
        state.message = "open a note to insert a template".to_owned();
        iced::Task::none()
    }
}

pub(super) fn use_template(
    state: &mut State,
    document: mneme_core::RecordId,
    intent: TemplateIntent,
) -> iced::Task<Message> {
    match intent {
        TemplateIntent::Create => {
            state.navigation.pending_template = Some(document);
            open_picker(state, PickerKind::TemplateTitle)
        }
        TemplateIntent::Insert => insert_template(state, document),
    }
}

pub(super) fn create_from_template(state: &mut State, title: String) -> iced::Task<Message> {
    let Some(note) = prepare_templated_note(state, &title) else {
        return iced::Task::none();
    };
    commands::begin_command(
        state,
        commands::CommandInstruction::Note(commands::NoteInstruction::CreateFromTemplate(note)),
    )
}

pub(super) fn take_template_title(
    state: &mut State,
    title: &str,
) -> Option<(mneme_core::RecordId, String)> {
    let Some(document) = state.navigation.pending_template.take() else {
        state.message = "choose a template before entering a title".to_owned();
        return None;
    };
    let title = title.trim();
    if title.is_empty() {
        state.message = "enter a title for the new note".to_owned();
        return None;
    }
    Some((document, title.to_owned()))
}

pub(super) fn prepare_templated_note(
    state: &mut State,
    title: &str,
) -> Option<commands::TemplateNote> {
    let (document, title) = take_template_title(state, title)?;
    let Some((format, source)) = selected_template(state, document) else {
        state.message = "the selected template is no longer available".to_owned();
        return None;
    };
    let (date_time, is_utc_fallback) = local_time(state)?;
    let filled = mneme_notes::vault::templates::fill(&source, &title, date_time);
    Some(commands::TemplateNote {
        title,
        format,
        source: filled.text,
        unknown_variables: filled.unknown,
        is_utc_fallback,
    })
}

pub(super) fn selected_template(
    state: &State,
    document: mneme_core::RecordId,
) -> Option<(mneme_notes::Format, String)> {
    let index = state.index.as_ref()?;
    let note = index.notes().find(|note| {
        note.document == document && mneme_notes::vault::templates::is_path(&note.path)
    })?;
    let source = if state
        .controller
        .as_ref()
        .is_some_and(|controller| controller.state().document == document)
    {
        state.editor.text()
    } else {
        index.source(document)?.to_owned()
    };
    Some((mneme_notes::Format::of_path(&note.path), source))
}

pub(super) fn open_today(state: &mut State) -> iced::Task<Message> {
    if !state.daily_settings.is_valid() {
        state.message =
            "daily-note settings are invalid; edit them in the command palette".to_owned();
        return iced::Task::none();
    }
    let Some(note) = prepare_daily_note(state) else {
        return iced::Task::none();
    };
    commands::begin_command(
        state,
        commands::CommandInstruction::Note(commands::NoteInstruction::OpenDaily(note)),
    )
}

pub(super) fn prepare_daily_note(state: &mut State) -> Option<commands::DailyNote> {
    let (date_time, is_utc_fallback) = local_time(state)?;
    let Some(path) = state.daily_settings.date_path(date_time.date) else {
        state.message = "daily-note settings cannot name a safe path".to_owned();
        return None;
    };
    let title = date_time.date_text();
    let (source, unknown_variables) = daily_source(state, &title, date_time);
    Some(commands::DailyNote {
        title,
        path,
        source,
        unknown_variables,
        is_utc_fallback,
    })
}

pub(super) fn daily_source(
    state: &State,
    title: &str,
    date_time: mneme_notes::vault::calendar::DateTime,
) -> (String, Vec<String>) {
    if let Some(index) = state.index.as_ref()
        && let Some(template) = index.at_path("templates/Daily.md")
    {
        let source = if state
            .controller
            .as_ref()
            .is_some_and(|controller| controller.state().document == template.document)
        {
            Some(state.editor.text())
        } else {
            index.source(template.document).map(str::to_owned)
        };
        if let Some(source) = source {
            let filled = mneme_notes::vault::templates::fill(&source, title, date_time);
            return (filled.text, filled.unknown);
        }
    }
    (format!("# {title}\n"), Vec::new())
}

pub(super) fn move_daily(state: &mut State, is_next: bool) -> iced::Task<Message> {
    if !state.daily_settings.is_valid() {
        state.message =
            "daily-note settings are invalid; edit them in the command palette".to_owned();
        return iced::Task::none();
    }
    let current = state
        .controller
        .as_ref()
        .and_then(|controller| state.daily_settings.date_in_path(&controller.state().path));
    let (anchor, is_utc_fallback) = match current {
        Some(date) => (date, false),
        None => {
            let Some((date_time, is_utc_fallback)) = local_time(state) else {
                return iced::Task::none();
            };
            (date_time.date, is_utc_fallback)
        }
    };
    let target = state.index.as_ref().and_then(|index| {
        mneme_desktop::notes::daily::adjacent(
            index,
            &state.daily_settings,
            anchor,
            if is_next {
                mneme_desktop::notes::daily::Direction::Next
            } else {
                mneme_desktop::notes::daily::Direction::Previous
            },
        )
    });
    match target {
        Some(document) => {
            let path = state
                .index
                .as_ref()
                .and_then(|index| index.note(document))
                .map_or_else(String::new, |note| note.path.clone());
            super::super::open_daily_note(state, document, &path, is_utc_fallback)
        }
        None => {
            state.message = if is_next {
                "no later daily note exists".to_owned()
            } else {
                "no earlier daily note exists".to_owned()
            };
            if is_utc_fallback {
                state.append_message("local time zone unavailable; using UTC");
            }
            iced::Task::none()
        }
    }
}

pub(super) fn open_clip_form(state: &mut State) -> iced::Task<Message> {
    let Some(directory) = state.settings_dir.as_deref() else {
        state.message = "web clipping is not configured; create web-clipper.json in Mneme's configuration directory".to_owned();
        return iced::Task::none();
    };
    match mneme_desktop::notes::workers::clip::Settings::read(directory) {
        Ok(Some(_)) => {
            state.is_clip_form_open = true;
            state.clip_url.clear();
            state.clip_message.clear();
            iced::widget::operation::focus(super::super::FOCUS_CLIP_URL)
        }
        Ok(None) => {
            state.message = format!(
                "web clipping is not configured; create {} with an absolute fetcher executable and fixed arguments",
                directory.join("web-clipper.json").display()
            );
            iced::Task::none()
        }
        Err(error) => {
            state.message = format!("web clipper configuration is invalid: {error}");
            iced::Task::none()
        }
    }
}

pub(super) fn local_time(
    state: &mut State,
) -> Option<(mneme_notes::vault::calendar::DateTime, bool)> {
    let Some(local) = mneme_desktop::notes::daily::now() else {
        state.message = "the system clock is outside the supported calendar range".to_owned();
        return None;
    };
    let is_utc_fallback = should_report_utc_fallback(state, local.is_utc_fallback);
    Some((local.date_time, is_utc_fallback))
}

pub(in crate::shell::desktop) fn should_report_utc_fallback(
    state: &mut State,
    is_fallback: bool,
) -> bool {
    if !is_fallback || state.is_utc_fallback_reported {
        return false;
    }
    state.is_utc_fallback_reported = true;
    true
}

pub(super) fn insert_template(
    state: &mut State,
    document: mneme_core::RecordId,
) -> iced::Task<Message> {
    if state.controller.is_none() {
        state.message = "open a note to insert a template".to_owned();
        return iced::Task::none();
    }
    let Some((format, source)) = selected_template(state, document) else {
        state.message = "the selected template is no longer available".to_owned();
        return iced::Task::none();
    };
    let title = state.controller.as_ref().map_or_else(
        || "note".to_owned(),
        |controller| controller.state().title.clone(),
    );
    let Some((date_time, is_utc_fallback)) = local_time(state) else {
        return iced::Task::none();
    };
    let filled = mneme_notes::vault::templates::fill(&source, &title, date_time);
    let body = mneme_notes::vault::templates::body(&filled.text, format).to_owned();
    commands::insert_template(state, &body, &filled.unknown, is_utc_fallback)
}

pub(super) fn edit_daily_folder(state: &mut State, folder: String) -> iced::Task<Message> {
    if folder.is_empty() {
        open_picker(state, PickerKind::DailyFolder)
    } else {
        set_daily_folder(state, folder)
    }
}

pub(super) fn edit_daily_date_format(state: &mut State, format: String) -> iced::Task<Message> {
    if format.is_empty() {
        open_picker(state, PickerKind::DailyDateFormat)
    } else {
        set_daily_date_format(state, format)
    }
}

pub(super) fn set_daily_folder(state: &mut State, folder: String) -> iced::Task<Message> {
    let mut settings = state.daily_settings.clone();
    settings.folder = folder.trim().trim_end_matches('/').to_owned();
    save_daily_settings(state, settings)
}

pub(super) fn set_daily_date_format(state: &mut State, format: String) -> iced::Task<Message> {
    let mut settings = state.daily_settings.clone();
    settings.date_format = format.trim().to_owned();
    save_daily_settings(state, settings)
}

pub(super) fn save_daily_settings(
    state: &mut State,
    settings: mneme_desktop::notes::daily::Settings,
) -> iced::Task<Message> {
    if !settings.is_valid() {
        state.message =
            "daily folder must be a safe relative path; date format must include YYYY, MM and DD"
                .to_owned();
        return iced::Task::none();
    }
    let is_persisted = match state.prefs.as_mut() {
        Some(store) => match store.put("daily", &settings) {
            Ok(()) => true,
            Err(error) => {
                state.message = format!("daily-note settings were not saved: {error}");
                return iced::Task::none();
            }
        },
        None => false,
    };
    let folder = settings.folder.clone();
    let format = settings.date_format.clone();
    state.daily_settings = settings;
    state.message = if is_persisted {
        format!("daily-note settings saved · {folder} · {format}")
    } else {
        format!("daily-note settings apply for this session only · {folder} · {format}")
    };
    iced::Task::none()
}
/// Apply one property, view or graph action.
pub(in crate::shell::desktop) fn structured(
    state: &mut State,
    action: Structured,
) -> iced::Task<Message> {
    match action {
        Structured::PropertyValue(name, value) => {
            state.property_edits.insert(name, value);
            iced::Task::none()
        }
        Structured::CommitProperty(name) => {
            let value = state.property_edits.remove(&name).unwrap_or_default();
            write_property(state, &name, Some(&value))
        }
        Structured::ViewCellValue(document, name, value) => edit_cell(state, document, name, value),
        Structured::CommitViewCell(document, name) => commit_cell(state, document, name),
        Structured::CyclePropertyType(name) => cycle_property_type(state, &name),
        Structured::RemoveProperty(name) => {
            state.property_edits.remove(&name);
            write_property(state, &name, None)
        }
        Structured::NewPropertyName(name) => {
            state.new_property_name = name;
            iced::Task::none()
        }
        Structured::NewPropertyValue(value) => {
            state.new_property_value = value;
            iced::Task::none()
        }
        Structured::AddProperty => {
            let name = std::mem::take(&mut state.new_property_name);
            let value = std::mem::take(&mut state.new_property_value);
            write_property(state, &name, Some(&value))
        }
        Structured::InsertView(layout) => insert_view(state, layout, None),
        Structured::InsertAgendaView => insert_view(
            state,
            mneme_notes::listing::query::Layout::Tasks,
            Some("agenda"),
        ),
        Structured::MoveCard {
            document,
            name,
            value,
        } => move_card(state, document, name, value),
        Structured::ToggleTask(task) => toggle_task(state, task),
        Structured::OpenGraph => {
            let scope = if state.controller.is_some() {
                GraphScope::Around
            } else {
                GraphScope::Whole
            };
            show_graph(state, Some(scope))
        }
        Structured::CloseGraph => show_graph(state, None),
        Structured::SetGraphScope(scope) => show_graph(state, Some(scope)),
        Structured::GraphFilter(query) => adjust_graph(state, |lens, _| lens.query = query),
        Structured::GraphOrphans(is_shown) => {
            adjust_graph(state, |lens, _| lens.should_show_orphans = is_shown)
        }
        Structured::GraphArchived(is_shown) => {
            adjust_graph(state, |lens, _| lens.should_show_archived = is_shown)
        }
        Structured::GraphGroups(grouping) => {
            adjust_graph(state, |lens, _| lens.grouping = grouping)
        }
        Structured::GraphDepth(depth) => adjust_graph(state, |_, reach| {
            *reach = depth.clamp(1, mneme_notes::listing::graph::DEPTH_LIMIT);
        }),
    }
}

pub(super) fn edit_cell(
    state: &mut State,
    document: mneme_core::RecordId,
    name: String,
    value: String,
) -> iced::Task<Message> {
    state.view_cell_edits.insert((document, name), value);
    iced::Task::none()
}

pub(super) fn commit_cell(
    state: &mut State,
    document: mneme_core::RecordId,
    name: String,
) -> iced::Task<Message> {
    let key = (document, name.clone());
    let Some(value) = state.view_cell_edits.remove(&key) else {
        return iced::Task::none();
    };
    commit_view_cell(state, document, &name, &value)
}

/// The settings section that keeps a vault's graph filter, groups and depth.
pub(super) const GRAPH_SECTION: &str = "graph";

/// A vault's graph settings as they are kept.
#[derive(serde::Serialize, serde::Deserialize)]
pub(super) struct GraphPrefs {
    query: String,
    should_show_orphans: bool,
    should_show_archived: bool,
    /// `plain`, `tag` or `folder`.
    grouping: String,
    depth: u32,
}

/// Change the graph's lens or depth, draw it again and keep the settings.
pub(super) fn adjust_graph(
    state: &mut State,
    edit: impl FnOnce(&mut mneme_notes::listing::graph::Lens, &mut u32),
) -> iced::Task<Message> {
    edit(
        &mut state.navigation.graph_lens,
        &mut state.navigation.graph_depth,
    );
    refresh_link_graph(state);
    let lens = &state.navigation.graph_lens;
    let kept = GraphPrefs {
        query: lens.query.clone(),
        should_show_orphans: lens.should_show_orphans,
        should_show_archived: lens.should_show_archived,
        grouping: match lens.grouping {
            mneme_notes::listing::graph::Grouping::Plain => "plain",
            mneme_notes::listing::graph::Grouping::Tag => "tag",
            mneme_notes::listing::graph::Grouping::Folder => "folder",
        }
        .to_owned(),
        depth: state.navigation.graph_depth,
    };
    if let Some(store) = state.prefs.as_mut()
        && let Err(error) = store.put(GRAPH_SECTION, &kept)
    {
        state.message = format!("graph settings not saved: {error}");
    }
    iced::Task::none()
}

/// Take the graph settings the vault's settings keep, if any.
pub(in crate::shell::desktop) fn recall_graph(state: &mut State) {
    let Some(kept) = state
        .prefs
        .as_ref()
        .and_then(|store| store.section::<GraphPrefs>(GRAPH_SECTION))
    else {
        return;
    };
    state.navigation.graph_lens = mneme_notes::listing::graph::Lens {
        query: kept.query,
        should_show_orphans: kept.should_show_orphans,
        should_show_archived: kept.should_show_archived,
        grouping: match kept.grouping.as_str() {
            "tag" => mneme_notes::listing::graph::Grouping::Tag,
            "folder" => mneme_notes::listing::graph::Grouping::Folder,
            _ => mneme_notes::listing::graph::Grouping::Plain,
        },
    };
    state.navigation.graph_depth = kept
        .depth
        .clamp(1, mneme_notes::listing::graph::DEPTH_LIMIT);
}

/// Set (`Some`) or remove (`None`) one property of the open note, as one
/// undoable edit of its source.
pub(super) fn write_property(
    state: &mut State,
    name: &str,
    value: Option<&str>,
) -> iced::Task<Message> {
    if state.controller.is_none() {
        state.message = "open a note to change its properties".to_owned();
        return iced::Task::none();
    }
    if let Some(value) = value
        && let Err(error) = validate_property_value(state, name, value)
    {
        state.message = error;
        return iced::Task::none();
    }
    let source = state.editor.text();
    let format = open_note_format(state);
    let updated = match value {
        Some(value) => {
            let encoded = source_property_value(state, name, value);
            mneme_notes::vault::properties::set(&source, format, name, &encoded)
        }
        None => mneme_notes::vault::properties::remove(&source, format, name),
    };
    let Some(updated) = updated else {
        state.message =
            "a property is one line, named with letters, digits, spaces, - and _".to_owned();
        return iced::Task::none();
    };
    let caret = editing::caret(state.editor.cursor().position);
    editing::replace_source(state, &updated, caret)
}

pub(super) fn commit_view_cell(
    state: &mut State,
    document: mneme_core::RecordId,
    name: &str,
    value: &str,
) -> iced::Task<Message> {
    if let Err(error) = validate_property_value(state, name, value) {
        state.message = error;
        return iced::Task::none();
    }
    let is_open = state
        .controller
        .as_ref()
        .is_some_and(|controller| controller.state().document == document);
    if is_open {
        return write_property(state, name, Some(value));
    }
    let value = source_property_value(state, name, value);
    commands::begin_command(
        state,
        commands::CommandInstruction::Note(commands::NoteInstruction::SetProperty {
            document,
            name: name.to_owned(),
            value,
        }),
    )
}

pub(super) fn validate_property_value(
    state: &State,
    name: &str,
    value: &str,
) -> Result<(), String> {
    let kind = state
        .property_types
        .iter()
        .find(|(property, _)| property.eq_ignore_ascii_case(name))
        .and_then(|(_, kind)| parse_property_kind(kind));
    if let Some(kind) = kind {
        mneme_notes::vault::properties::validate(value, kind)
            .map_err(|reason| format!("{name} must be {}: {reason}", kind_label(kind)))
    } else {
        Ok(())
    }
}

pub(super) fn source_property_value(state: &State, name: &str, value: &str) -> String {
    let is_list = state
        .property_types
        .iter()
        .find(|(property, _)| property.eq_ignore_ascii_case(name))
        .and_then(|(_, kind)| parse_property_kind(kind))
        == Some(mneme_notes::vault::properties::Kind::List);
    if is_list && !(value.trim().starts_with('[') && value.trim().ends_with(']')) {
        format!("[{}]", value.trim())
    } else {
        value.to_owned()
    }
}

pub(super) fn cycle_property_type(state: &mut State, name: &str) -> iced::Task<Message> {
    let current = state
        .property_types
        .iter()
        .find(|(property, _)| property.eq_ignore_ascii_case(name))
        .and_then(|(_, kind)| parse_property_kind(kind));
    let next = match current {
        None => Some(mneme_notes::vault::properties::Kind::Text),
        Some(mneme_notes::vault::properties::Kind::Text) => {
            Some(mneme_notes::vault::properties::Kind::Number)
        }
        Some(mneme_notes::vault::properties::Kind::Number) => {
            Some(mneme_notes::vault::properties::Kind::Date)
        }
        Some(mneme_notes::vault::properties::Kind::Date) => {
            Some(mneme_notes::vault::properties::Kind::Checkbox)
        }
        Some(mneme_notes::vault::properties::Kind::Checkbox) => {
            Some(mneme_notes::vault::properties::Kind::List)
        }
        Some(mneme_notes::vault::properties::Kind::List) => {
            Some(mneme_notes::vault::properties::Kind::Link)
        }
        Some(mneme_notes::vault::properties::Kind::Link) => None,
    };
    let mut updated = state.property_types.clone();
    updated.retain(|property, _| !property.eq_ignore_ascii_case(name));
    if let Some(kind) = next {
        updated.insert(name.to_owned(), kind_label(kind).to_owned());
    }
    if let Some(store) = state.prefs.as_mut()
        && let Err(error) = store.put("property-types", &updated)
    {
        state.message = format!("property type not saved: {error}");
        return iced::Task::none();
    }
    state.property_types = updated;
    state.message = next.map_or_else(
        || format!("{name} uses its inferred type"),
        |kind| format!("{name} is declared as {}", kind_label(kind)),
    );
    iced::Task::none()
}

pub(in crate::shell::desktop) fn parse_property_kind(
    value: &str,
) -> Option<mneme_notes::vault::properties::Kind> {
    match value.to_ascii_lowercase().as_str() {
        "text" => Some(mneme_notes::vault::properties::Kind::Text),
        "number" => Some(mneme_notes::vault::properties::Kind::Number),
        "date" => Some(mneme_notes::vault::properties::Kind::Date),
        "checkbox" => Some(mneme_notes::vault::properties::Kind::Checkbox),
        "list" => Some(mneme_notes::vault::properties::Kind::List),
        "link" => Some(mneme_notes::vault::properties::Kind::Link),
        _ => None,
    }
}

pub(in crate::shell::desktop) fn kind_label(
    kind: mneme_notes::vault::properties::Kind,
) -> &'static str {
    match kind {
        mneme_notes::vault::properties::Kind::Text => "text",
        mneme_notes::vault::properties::Kind::Number => "number",
        mneme_notes::vault::properties::Kind::Date => "date",
        mneme_notes::vault::properties::Kind::Checkbox => "checkbox",
        mneme_notes::vault::properties::Kind::List => "list",
        mneme_notes::vault::properties::Kind::Link => "link",
    }
}

/// The block definition a new view starts from.
pub(super) fn view_template(
    layout: mneme_notes::listing::query::Layout,
    group: Option<&str>,
    month: Option<&str>,
) -> Option<String> {
    Some(match layout {
        mneme_notes::listing::query::Layout::Table => "```mneme-view\nlayout: table\nfrom: all\ncolumns: status, due\nsort: title\n```\n".to_owned(),
        mneme_notes::listing::query::Layout::Board => "```mneme-view\nlayout: board\nfrom: all\ngroup: status\nlanes: todo, doing, done\ncolumns: due\n```\n".to_owned(),
        mneme_notes::listing::query::Layout::Tasks if group == Some("agenda") => "```mneme-view\nlayout: tasks\nfrom: all\ngroup: agenda\n```\n".to_owned(),
        mneme_notes::listing::query::Layout::Tasks => "```mneme-view\nlayout: tasks\nfrom: all\n```\n".to_owned(),
        mneme_notes::listing::query::Layout::List => "```mneme-view\nlayout: list\nfrom: all\ncolumns: status, due\nsort: title\n```\n".to_owned(),
        mneme_notes::listing::query::Layout::Gallery => "```mneme-view\nlayout: gallery\nfrom: all\ncover: cover\ncolumns: status, due\n```\n".to_owned(),
        mneme_notes::listing::query::Layout::Calendar => {
            let month = month?;
            format!("```mneme-view\nlayout: calendar\nfrom: all\ndate: due\nmonth: {month}\ncolumns: status\n```\n")
        }
        mneme_notes::listing::query::Layout::Plugin => return None,
    })
}

/// Insert a view block before the caret's line of the open Markdown note.
pub(super) fn insert_view(
    state: &mut State,
    layout: mneme_notes::listing::query::Layout,
    group: Option<&str>,
) -> iced::Task<Message> {
    let month = state
        .local_today
        .as_deref()
        .and_then(|today| today.get(..7));
    let Some(template) = view_template(layout, group, month) else {
        state.message = "calendar needs the system's local date".to_owned();
        return iced::Task::none();
    };
    insert_view_block(state, &template)
}

/// Insert the view block `template` before the caret's line of the open
/// Markdown note.
pub(in crate::shell::desktop) fn insert_view_block(
    state: &mut State,
    template: &str,
) -> iced::Task<Message> {
    if state.controller.is_none() || open_note_format(state) != mneme_notes::Format::Markdown {
        state.message = "views are written in Markdown notes".to_owned();
        return iced::Task::none();
    }
    let source = state.editor.text();
    let line = state.editor.cursor().position.line;
    let at = source
        .split_inclusive('\n')
        .take(line)
        .map(str::len)
        .sum::<usize>()
        .min(source.len());
    let (before, after) = source.split_at(at);
    let separator = if before.is_empty() || before.ends_with("\n\n") {
        ""
    } else if before.ends_with('\n') {
        "\n"
    } else {
        "\n\n"
    };
    let updated = format!("{before}{separator}{template}{after}");
    let caret = mneme_notes::editing::Caret { line, column: 0 };
    editing::replace_source(state, &updated, caret)
}

/// Toggle one task row, editing the open note or committing through the vault.
pub(super) fn toggle_task(
    state: &mut State,
    row: mneme_notes::listing::query::TaskRow,
) -> iced::Task<Message> {
    let is_open = state
        .controller
        .as_ref()
        .is_some_and(|controller| controller.state().document == row.note.document);
    if is_open {
        let source = state.editor.text();
        let is_current = mneme_notes::editing::tasks::items(&source, open_note_format(state))
            .iter()
            .any(|item| item == &row.item);
        if !is_current {
            state.message = "this task changed; reload the note before ticking it".to_owned();
            return iced::Task::none();
        }
        return super::super::update(
            state,
            Message::Editor(editing::EditorMessage::ToggleTask(row.item.line)),
        );
    }
    commands::begin_command(
        state,
        commands::CommandInstruction::Note(commands::NoteInstruction::ToggleTask {
            document: row.note.document,
            task: row.item,
        }),
    )
}

/// Move a board card: set the note's group property to the lane's value.
pub(super) fn move_card(
    state: &mut State,
    document: mneme_core::RecordId,
    name: String,
    value: String,
) -> iced::Task<Message> {
    if let Err(error) = validate_property_value(state, &name, &value) {
        state.message = error;
        return iced::Task::none();
    }
    let is_open = state
        .controller
        .as_ref()
        .is_some_and(|controller| controller.state().document == document);
    if is_open {
        return write_property(state, &name, Some(&value));
    }
    let value = source_property_value(state, &name, &value);
    commands::begin_command(
        state,
        commands::CommandInstruction::Note(commands::NoteInstruction::SetProperty {
            document,
            name,
            value,
        }),
    )
}
