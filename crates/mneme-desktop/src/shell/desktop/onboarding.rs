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

// Every dialog variant must render its own controls.
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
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
// Every available picker action requires an explicit transition.
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub(super) enum Action {
    Begin,
    Path(String),
    Submit,
    Cancel,
    Finished(Delivery<Result<super::launch::BootResult, Refusal>>),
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
    if has_ui_participant_directory(vault)? {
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
    status_is_pristine(&status).then_some(status.revision)
}

/// Whether a UI participant directory exists beside the ledger.
///
/// `None` when the inventory locator has no parent directory; an unknown
/// custody location is not pristine either.
fn has_ui_participant_directory(vault: &mneme_desktop::notes::Vault) -> Option<bool> {
    let drafts = std::path::Path::new(
        mneme_desktop::model::views::persistence::DraftStore::INVENTORY_LOCATOR,
    );
    let ui = vault.root().join(drafts.parent()?);
    Some(
        !ui.symlink_metadata()
            .is_err_and(|error| error.kind() == std::io::ErrorKind::NotFound),
    )
}

/// The empty-ledger shape a first-launch default vault must have.
fn status_is_pristine(status: &mneme_store::WorkspaceStatus) -> bool {
    status.sequence == 0
        && status.eligibility_generation == 1
        && status.record_count == 0
        && status.blob_count == 0
        && status.pending_publications == 0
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
            | Message::Accessibility(
                accessibility::Action::StepFocus(_)
                    | accessibility::Action::FocusControl(_)
                    | accessibility::Action::ClearNonTextFocus,
            )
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
    if !default_is_pristine(state, revision) {
        return refuse_default(state);
    }
    open_entry_dialog(state, revision)
}

/// Whether the offered default vault is still the pristine ledger.
fn default_is_pristine(state: &State, revision: mneme_core::WorkspaceRevisionId) -> bool {
    is_offered(state) && state.vault.as_ref().and_then(pristine_revision) == Some(revision)
}

/// Show the folder entry dialog for the still-offered default.
fn open_entry_dialog(
    state: &mut State,
    revision: mneme_core::WorkspaceRevisionId,
) -> iced::Task<Message> {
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
    let Some(read) = read_entry(state) else {
        return iced::Task::none();
    };
    let Ok((workspace, revision)) = read else {
        return focus_input();
    };
    let Some(config) = folder_config(state, workspace) else {
        return refuse_default(state);
    };
    begin_opening(state);
    dispatch_open(state, config, revision)
}

/// The folder-open configuration in the default vault's scope.
fn folder_config(state: &State, workspace: std::path::PathBuf) -> Option<Config> {
    Some(Config {
        workspace,
        scope: state.vault.as_ref()?.scope().clone(),
        document: None,
        is_folder: true,
        settings: state.settings_dir.clone(),
    })
}

/// Read and validate the entry dialog's absolute path.
///
/// `None` when the entry dialog is not showing; `Err` has already recorded
/// the refusal in the dialog.
fn read_entry(
    state: &mut State,
) -> Option<Result<(std::path::PathBuf, mneme_core::WorkspaceRevisionId), ()>> {
    let Session::Initial {
        revision,
        dialog: Some(Dialog::Entry { path, error }),
    } = &mut state.folder_open
    else {
        return None;
    };
    let workspace = std::path::PathBuf::from(path.as_str());
    if !workspace.is_absolute() {
        *error = "Enter an absolute directory path.".to_owned();
        return Some(Err(()));
    }
    Some(Ok((workspace, *revision)))
}

/// Mark the entry dialog as opening the folder the read accepted.
fn begin_opening(state: &mut State) {
    let Session::Initial {
        revision,
        dialog: Some(Dialog::Entry { path, .. }),
    } = &mut state.folder_open
    else {
        return;
    };
    let revision = *revision;
    let path = std::mem::take(path);
    state.folder_open = Session::Initial {
        revision,
        dialog: Some(Dialog::Opening { path }),
    };
}

/// Open the chosen folder inline, or in the background with its result fenced.
fn dispatch_open(
    state: &mut State,
    config: Config,
    revision: mneme_core::WorkspaceRevisionId,
) -> iced::Task<Message> {
    let dispatch = state.work.dispatch;
    dispatch.dispatch_with(
        state,
        config,
        |state, config| {
            let Some(source) = state.vault.as_ref() else {
                return refuse_default(state);
            };
            finish(state, open(config, source, revision))
        },
        |state, config| open_folder_background(state, config, revision),
    )
}

/// Open the chosen folder off the UI thread and report its fenced result.
fn open_folder_background(
    state: &mut State,
    config: Config,
    revision: mneme_core::WorkspaceRevisionId,
) -> iced::Task<Message> {
    let Some(source) = state.vault.clone() else {
        return refuse_default(state);
    };
    iced::Task::perform(async move { open(config, &source, revision) }, |result| {
        Message::FolderOpen(Action::Finished(Delivery::new(result)))
    })
}

fn open(
    mut config: Config,
    source: &mneme_desktop::notes::Vault,
    revision: mneme_core::WorkspaceRevisionId,
) -> Result<super::launch::BootResult, Refusal> {
    if pristine_revision(source) != Some(revision) {
        return Err(Refusal::DefaultChanged);
    }
    config.workspace = canonical_folder(&config.workspace)?;
    let root = source
        .root()
        .canonicalize()
        .map_err(|_| Refusal::DefaultChanged)?;
    refuse_overlap(&config.workspace, &root)?;
    open_folder(config)
}

/// Canonicalize the picked folder, naming it in the refusal.
fn canonical_folder(folder: &std::path::Path) -> Result<std::path::PathBuf, Refusal> {
    folder
        .canonicalize()
        .map_err(|error| Refusal::Folder(format!("Cannot open {}: {error}", folder.display())))
}

/// Refuse a folder that contains or sits inside the default vault.
fn refuse_overlap(folder: &std::path::Path, root: &std::path::Path) -> Result<(), Refusal> {
    let folder_root = folder.join(mneme_store::FOLDER_WORKSPACE_DIRECTORY);
    if folder.starts_with(root)
        || root.starts_with(folder)
        || folder_root
            .canonicalize()
            .is_ok_and(|path| path.starts_with(root) || root.starts_with(path))
    {
        return Err(Refusal::Folder(
            "Choose a folder that does not overlap the default vault.".to_owned(),
        ));
    }
    Ok(())
}

/// Boot the validated folder and report the folder that opened.
fn open_folder(config: Config) -> Result<super::launch::BootResult, Refusal> {
    let result = super::launch::boot(config, WorkspaceChoice::ExplicitPath);
    if let Some(error) = result.folder_error() {
        return Err(Refusal::Folder(error));
    }
    Ok(result)
}

fn finish(
    state: &mut State,
    result: Result<super::launch::BootResult, Refusal>,
) -> iced::Task<Message> {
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
    finish_result(state, result)
}

/// Apply one folder-open result to the shell.
fn finish_result(
    state: &mut State,
    result: Result<super::launch::BootResult, Refusal>,
) -> iced::Task<Message> {
    match result {
        Ok(result) => {
            reset_vault_state(state);
            super::launch::apply_boot(state, result)
        }
        Err(Refusal::DefaultChanged) => refuse_default(state),
        Err(Refusal::Folder(error)) => reopen_entry(state, error),
    }
}

/// Return the dialog to entry with the folder refusal shown.
fn reopen_entry(state: &mut State, error: String) -> iced::Task<Message> {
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
        ..carried_process_state(state)
    };
    next.navigation.sidebar = state.navigation.sidebar;
    if state.editing.vim.is_enabled() {
        next.editing.vim = next.editing.vim.enable();
    }
    *state = next;
}

/// The process-wide configuration that carries across a vault change.
fn carried_process_state(state: &mut State) -> State {
    State {
        settings_dir: state.settings_dir.take(),
        assistant_settings: state.assistant_settings.take(),
        assistant_config_problem: state.assistant_config_problem.take(),
        dictionary: state.dictionary.take(),
        dictionary_location: state.dictionary_location.take(),
        dictionary_problem: state.dictionary_problem.take(),
        keymap: std::mem::take(&mut state.keymap),
        keymap_problem: std::mem::take(&mut state.keymap_problem),
        local_today: state.local_today.take(),
        work: carried_work(state),
        folder_open: Session::Adopted,
        ..State::shell_defaults()
    }
}

/// The work dispatch mode a new vault keeps.
fn carried_work(state: &State) -> Work {
    Work {
        dispatch: state.work.dispatch,
        ..Work::default()
    }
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
    let body = dialog_body(heading, dialog);
    Some(escape_layer(dialog_card(body)))
}

/// The centered raised card the dialog sits in.
fn dialog_card<'a>(body: iced::widget::Column<'a, Message>) -> iced::Element<'a, Message> {
    let card = iced::widget::container(body.spacing(mneme_desktop::design::SPACE_SM))
        .padding(mneme_desktop::design::SPACE_MD)
        .width(iced::Length::Fixed(560.0))
        .style(mneme_desktop::design::raised_surface);
    iced::widget::container(card)
        .center_x(iced::Length::Fill)
        .padding(iced::Padding {
            top: 80.0,
            ..iced::Padding::ZERO
        })
        .into()
}

/// The dialog's body for the phase it reports.
fn dialog_body<'a>(
    heading: iced::widget::Text<'a>,
    dialog: &'a Dialog,
) -> iced::widget::Column<'a, Message> {
    match dialog {
        Dialog::Entry { path, error } => entry(heading, std::path::Path::new(path), error),
        Dialog::Opening { path } => {
            iced::widget::column![heading, iced::widget::text(format!("Opening {path} …"))]
        }
    }
}

/// Let Escape cancel the dialog before any widget sees the key.
fn escape_layer<'a>(content: iced::Element<'a, Message>) -> iced::Element<'a, Message> {
    mneme_desktop::keys::KeyLayer::new(content, |event| {
        navigation::chords::is_escape_key(event)
            .then_some(mneme_desktop::keys::Claim::Take(Message::Escape))
    })
    .into()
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
    body.push(entry_actions())
}

/// The entry dialog's buttons and the key hint.
fn entry_actions<'a>() -> iced::widget::Row<'a, Message> {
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
    .align_y(iced::Alignment::Center)
}
