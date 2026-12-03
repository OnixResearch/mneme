//! A one-way first-launch choice, not a vault switcher. Once vault work
//! starts, opening another vault belongs to the launcher (`--folder`).

use super::*;

pub(super) const LABEL: &str = "Open existing folder…";
const INPUT: &str = "mneme.first-launch.folder";
const LIMIT: &str = "Open existing folder is only available before using a newly created default \
                     vault. To open a folder separately, launch Mneme with --folder DIR.";

#[derive(Default)]
pub(super) enum Session {
    #[default]
    Unavailable,
    AwaitingDefault,
    Initial {
        revision: mneme_core::WorkspaceRevisionId,
        dialog: Option<Dialog>,
    },
    Adopted,
}

pub(super) enum Dialog {
    Entry { path: String, error: String },
    Opening { path: String },
}

impl Session {
    pub(super) fn complete_startup(&mut self, revision: Option<mneme_core::WorkspaceRevisionId>) {
        if matches!(self, Self::AwaitingDefault) {
            *self = match revision {
                Some(revision) => Self::Initial {
                    revision,
                    dialog: None,
                },
                None => Self::Unavailable,
            };
        }
    }

    pub(super) fn is_initial(&self) -> bool {
        matches!(self, Self::Initial { .. })
    }

    pub(super) fn is_adopted(&self) -> bool {
        matches!(self, Self::Adopted)
    }

    pub(super) fn has_dialog(&self) -> bool {
        matches!(
            self,
            Self::Initial {
                dialog: Some(_),
                ..
            }
        )
    }
}

#[derive(Clone, Debug)]
pub(super) enum Action {
    Begin,
    Path(String),
    Submit,
    Cancel,
    Finished(Delivery<Result<BootResult, Refusal>>),
}

pub(super) enum Refusal {
    DefaultChanged,
    Folder(String),
}

/// Inspect the entire ledger, not the scoped/filtered list on screen. Treat
/// any UI participant directory (including an unknown or unreadable one) as
/// possible draft custody. This check never inventories or removes drafts.
pub(super) fn pristine_revision(
    vault: &mneme_desktop::notes::Vault,
) -> Option<mneme_core::WorkspaceRevisionId> {
    if vault.recovery().is_some() {
        return None;
    }
    let drafts = std::path::Path::new(mneme_desktop::model::DraftStore::INVENTORY_LOCATOR);
    let ui = vault.root().join(drafts.parent()?);
    if !ui
        .symlink_metadata()
        .is_err_and(|error| error.kind() == std::io::ErrorKind::NotFound)
    {
        return None;
    }
    let workspace = mneme_store::Workspace::open_read_only(
        vault.root(),
        mneme_store::WorkspaceConfig::new(
            Box::new(mneme_store::SystemClock),
            Box::new(mneme_store::NoFaults),
        ),
    )
    .ok()?;
    let status = workspace.status().ok()?;
    (status.sequence == 0
        && status.eligibility_generation == 1
        && status.record_count == 0
        && status.blob_count == 0
        && status.pending_publications == 0)
        .then_some(status.revision)
}

pub(super) fn is_offered(state: &State) -> bool {
    state.folder_open.is_initial()
        && state.controller.is_none()
        && state.work.load_wait == LoadWait::Idle
        && state.work.command.instruction.is_none()
}

/// Keep the choice available during passive window/navigation activity only.
/// Everything else permanently ends onboarding *before* it can hold text,
/// start a worker, or mutate the current vault, even if the action fails.
pub(super) fn observe(state: &mut State, message: &Message) {
    if matches!(
        state.folder_open,
        Session::AwaitingDefault | Session::Initial { .. }
    ) && !matches!(
        message,
        Message::Booted { .. }
            | Message::Keyboard(_)
            | Message::Escape
            | Message::Revalidate
            | Message::SidebarScrolled(_)
            | Message::Focus(_)
            | Message::FocusNext(_)
            | Message::Zoom(_)
            | Message::ToggleTheme
            | Message::Navigation(
                navigation::Action::OpenPalette
                    | navigation::Action::OpenSwitcher
                    | navigation::Action::Query(_)
                    | navigation::Action::Move(_)
                    | navigation::Action::Choose(_)
                    | navigation::Action::ClosePicker
                    | navigation::Action::SetSidebar(_)
                    | navigation::Action::ShowShortcuts
            )
    ) {
        state.folder_open = Session::Unavailable;
    }
}

pub(super) fn update(state: &mut State, action: Action) -> iced::Task<Message> {
    match action {
        Action::Begin => begin(state),
        Action::Submit => submit(state),
        Action::Finished(result) => result
            .take()
            .map_or_else(iced::Task::none, |result| finish(state, result)),
        Action::Path(input) => {
            if let Session::Initial {
                dialog: Some(Dialog::Entry { path, error }),
                ..
            } = &mut state.folder_open
            {
                *path = input;
                error.clear();
            }
            iced::Task::none()
        }
        Action::Cancel => {
            if let Session::Initial { dialog, .. } = &mut state.folder_open
                && matches!(dialog, Some(Dialog::Entry { .. }))
            {
                *dialog = None;
            }
            iced::Task::none()
        }
    }
}

fn begin(state: &mut State) -> iced::Task<Message> {
    if state.folder_open.has_dialog() {
        return iced::Task::none();
    }
    let Session::Initial { revision, .. } = state.folder_open else {
        state.message = LIMIT.to_owned();
        return iced::Task::none();
    };
    if !is_offered(state) || state.vault.as_ref().and_then(pristine_revision) != Some(revision) {
        return refuse_default(state);
    }
    state.navigation.picker = None;
    state.folder_open = Session::Initial {
        revision,
        dialog: Some(Dialog::Entry {
            path: String::new(),
            error: String::new(),
        }),
    };
    focus_input()
}

fn submit(state: &mut State) -> iced::Task<Message> {
    let Session::Initial {
        revision,
        dialog: Some(Dialog::Entry { path, error }),
    } = &mut state.folder_open
    else {
        return iced::Task::none();
    };
    let workspace = std::path::PathBuf::from(path.as_str());
    if !workspace.is_absolute() {
        *error = "Enter an absolute directory path.".to_owned();
        return focus_input();
    }
    let Some(source) = state.vault.as_ref() else {
        return refuse_default(state);
    };
    let config = Config {
        workspace,
        scope: source.scope().clone(),
        document: None,
        is_folder: true,
        settings: state.settings_dir.clone(),
    };
    let revision = *revision;
    state.folder_open = Session::Initial {
        revision,
        dialog: Some(Dialog::Opening {
            path: std::mem::take(path),
        }),
    };
    match state.work.dispatch {
        LoadDispatch::Inline => {
            let result = open(config, source, revision);
            finish(state, result)
        }
        LoadDispatch::Background => {
            let source = source.clone();
            iced::Task::perform(async move { open(config, &source, revision) }, |result| {
                Message::FolderOpen(Action::Finished(Delivery::new(result)))
            })
        }
    }
}

fn open(
    mut config: Config,
    source: &mneme_desktop::notes::Vault,
    revision: mneme_core::WorkspaceRevisionId,
) -> Result<BootResult, Refusal> {
    if pristine_revision(source) != Some(revision) {
        return Err(Refusal::DefaultChanged);
    }
    config.workspace = config.workspace.canonicalize().map_err(|error| {
        Refusal::Folder(format!(
            "Cannot open {}: {error}",
            config.workspace.display()
        ))
    })?;
    let root = source
        .root()
        .canonicalize()
        .map_err(|_| Refusal::DefaultChanged)?;
    let folder_root = config
        .workspace
        .join(mneme_store::FOLDER_WORKSPACE_DIRECTORY);
    if config.workspace.starts_with(&root)
        || root.starts_with(&config.workspace)
        || folder_root
            .canonicalize()
            .is_ok_and(|path| path.starts_with(&root) || root.starts_with(path))
    {
        return Err(Refusal::Folder(
            "Choose a folder that does not overlap the default vault.".to_owned(),
        ));
    }
    let result = boot(config, WorkspaceChoice::ExplicitPath);
    if let Err(error) = &result.opened {
        return Err(Refusal::Folder(format!(
            "{}: {error}",
            result.root.display()
        )));
    }
    Ok(result)
}

fn finish(state: &mut State, result: Result<BootResult, Refusal>) -> iced::Task<Message> {
    let Session::Initial {
        revision,
        dialog: Some(Dialog::Opening { .. }),
    } = state.folder_open
    else {
        return iced::Task::none();
    };
    if state.vault.as_ref().and_then(pristine_revision) != Some(revision) {
        return refuse_default(state);
    }
    match result {
        Ok(result) => {
            reset_vault_state(state);
            apply_boot(state, result)
        }
        Err(Refusal::DefaultChanged) => refuse_default(state),
        Err(Refusal::Folder(error)) => {
            if let Session::Initial {
                dialog: Some(dialog),
                ..
            } = &mut state.folder_open
                && let Dialog::Opening { path } = dialog
            {
                *dialog = Dialog::Entry {
                    path: std::mem::take(path),
                    error,
                };
            }
            focus_input()
        }
    }
}

fn refuse_default(state: &mut State) -> iced::Task<Message> {
    state.folder_open = Session::Unavailable;
    state.message = LIMIT.to_owned();
    iced::Task::none()
}

/// Re-create every vault-scoped field. Only the window and process-wide
/// configuration carry across, not tabs, drafts, job IDs, or cache contents.
fn reset_vault_state(state: &mut State) {
    let mut next = State {
        dark: state.dark,
        zoom: state.zoom,
        unzoomed_window: state.unzoomed_window,
        window_prefs: state.window_prefs.take(),
        settings_dir: state.settings_dir.take(),
        assistant_settings: state.assistant_settings.take(),
        assistant_config_problem: state.assistant_config_problem.take(),
        dictionary: state.dictionary.take(),
        dictionary_location: state.dictionary_location.take(),
        dictionary_problem: state.dictionary_problem.take(),
        keymap: std::mem::take(&mut state.keymap),
        keymap_problem: std::mem::take(&mut state.keymap_problem),
        local_today: state.local_today.take(),
        work: Work {
            dispatch: state.work.dispatch,
            ..Work::default()
        },
        folder_open: Session::Adopted,
        ..State::shell_defaults()
    };
    next.navigation.sidebar = state.navigation.sidebar;
    if state.editing.vim.is_enabled() {
        next.editing.vim = next.editing.vim.enable();
    }
    *state = next;
}

fn focus_input() -> iced::Task<Message> {
    iced::widget::operation::focus(INPUT)
}

pub(super) fn view(state: &State) -> Option<iced::Element<'_, Message>> {
    let Session::Initial {
        dialog: Some(dialog),
        ..
    } = &state.folder_open
    else {
        return None;
    };
    let heading = iced::widget::text(LABEL).size(mneme_desktop::design::TEXT_XL);
    let body = match dialog {
        Dialog::Entry { path, error } => entry(heading, std::path::Path::new(path), error),
        Dialog::Opening { path } => {
            iced::widget::column![heading, iced::widget::text(format!("Opening {path} …"))]
        }
    };
    let card = iced::widget::container(body.spacing(mneme_desktop::design::SPACE_SM))
        .padding(mneme_desktop::design::SPACE_MD)
        .width(iced::Length::Fixed(560.0))
        .style(mneme_desktop::design::raised_surface);
    let content = iced::widget::container(card)
        .center_x(iced::Length::Fill)
        .padding(iced::Padding {
            top: 80.0,
            ..iced::Padding::ZERO
        });
    Some(
        mneme_desktop::keys::KeyLayer::new(content, |event| {
            navigation::chords::is_escape_key(event)
                .then_some(mneme_desktop::keys::Claim::Take(Message::Escape))
        })
        .into(),
    )
}

fn entry<'a>(
    heading: iced::widget::Text<'a>,
    path: &std::path::Path,
    error: &'a str,
) -> iced::widget::Column<'a, Message> {
    let path = path.to_str().unwrap_or_default();
    let mut body = iced::widget::column![
        heading,
        iced::widget::text(
            "Enter an absolute path to an existing folder. Notes stay where they are."
        ),
        iced::widget::text_input("Absolute directory path", path)
            .id(INPUT)
            .style(mneme_desktop::design::text_input_style)
            .on_input(|path| Message::FolderOpen(Action::Path(path)))
            .on_submit(Message::FolderOpen(Action::Submit)),
    ];
    if !error.is_empty() {
        body = body.push(iced::widget::text(error).style(mneme_desktop::design::danger_text));
    }
    body.push(
        iced::widget::row![
            iced::widget::button("Open folder")
                .style(mneme_desktop::design::primary_button)
                .on_press(Message::FolderOpen(Action::Submit)),
            iced::widget::button("Cancel")
                .style(mneme_desktop::design::secondary_button)
                .on_press(Message::FolderOpen(Action::Cancel)),
            iced::widget::text("Enter opens · Esc cancels")
                .size(mneme_desktop::design::TEXT_XS)
                .style(mneme_desktop::design::faint_text),
        ]
        .spacing(mneme_desktop::design::SPACE_SM)
        .align_y(iced::Alignment::Center),
    )
}
