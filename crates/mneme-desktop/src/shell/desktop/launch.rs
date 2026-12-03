//! Launch configuration and the command-line boundary.

pub(super) const USAGE: &str = "Mneme — local knowledge workspace\n\nUsage: mneme-desktop [OPTIONS]\n\nOptions:\n      --workspace <DIR>        Workspace root (default: $MNEME_WORKSPACE,\n                                $XDG_DATA_HOME/mneme, ~/.local/share/mneme,\n                                then ./mneme)\n      --folder <DIR>           Open a folder of Markdown or AsciiDoc files in\n                                place, keeping the workspace in DIR/.mneme\n      --scope <SCOPE>          Scope to show, CLASS:LOCAL (default: user:default)\n      --document <ID>          Open one document by canonical record ID\n      --render-shell <DIR>     Render the shell headlessly for DIR and print\n                                the region evidence, then exit\n  -h, --help                   Print this help\n  -V, --version                Print version\n";

#[derive(Debug)]
pub(super) enum Startup {
    Run(Config, WorkspaceChoice),
    RenderShell(Config),
    Help,
    Version,
}

#[derive(Clone, Debug)]
pub(super) struct Config {
    pub(super) workspace: std::path::PathBuf,
    pub(super) scope: mneme_core::ScopeId,
    pub(super) document: Option<mneme_core::RecordId>,
    /// Whether `workspace` is a folder of notes opened in place.
    pub(super) is_folder: bool,
    /// Mneme's configuration directory, which keeps each vault's settings;
    /// without one, settings last only while the window is open.
    pub(super) settings: Option<std::path::PathBuf>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum WorkspaceChoice {
    DefaultPath,
    ExplicitPath,
}

/// The window the shell asks for.
///
/// The requested size is a preference: a tiling compositor assigns its own,
/// which is why the shell lays itself out per width (see [`super::view`]).
pub(super) fn window_settings() -> iced::window::Settings {
    // Every field other than size, minimum size and identity keeps the value
    // iced's own default gives it.
    iced::window::Settings {
        size: iced::Size::new(1360.0, 860.0),
        maximized: false,
        fullscreen: false,
        position: iced::window::Position::Default,
        min_size: Some(iced::Size::new(
            mneme_desktop::design::MIN_WINDOW_WIDTH,
            mneme_desktop::design::MIN_WINDOW_HEIGHT,
        )),
        max_size: None,
        visible: true,
        resizable: true,
        minimizable: true,
        closeable: true,
        decorations: true,
        transparent: false,
        blur: false,
        level: iced::window::Level::Normal,
        icon: None,
        exit_on_close_request: true,
        platform_specific: platform_window(),
    }
}

/// Name the window after the installed desktop entry, so launchers, task
/// switchers and compositor rules can match it.
#[cfg(target_os = "linux")]
fn platform_window() -> iced::window::settings::PlatformSpecific {
    iced::window::settings::PlatformSpecific {
        application_id: mneme_desktop::APP_ID.to_owned(),
        override_redirect: false,
    }
}

#[cfg(not(target_os = "linux"))]
fn platform_window() -> iced::window::settings::PlatformSpecific {
    iced::window::settings::PlatformSpecific::default()
}

#[allow(unknown_lints, ambient_env)] // process argument boundary for the launcher
pub(super) fn parse_args() -> Result<Startup, String> {
    parse_arguments(std::env::args().skip(1))
}

/// Parse the launcher arguments after the program name.
pub(super) fn parse_arguments(arguments: impl Iterator<Item = String>) -> Result<Startup, String> {
    let mut workspace: Option<std::path::PathBuf> = None;
    let mut scope = "user:default".to_owned();
    let mut document: Option<String> = None;
    let mut is_render_shell = false;
    let mut is_folder = false;
    let mut arguments = arguments;
    while let Some(argument) = arguments.next() {
        let (name, inline) = match argument.split_once('=') {
            Some((name, value)) => (name, Some(value.to_owned())),
            None => (argument.as_str(), None),
        };
        let mut take_value = |flag: &str| -> Result<String, String> {
            if let Some(value) = inline.clone() {
                return accept_value(flag, value);
            }
            let value = arguments
                .next()
                .ok_or_else(|| format!("{flag} requires a value"))?;
            accept_value(flag, value)
        };
        match name {
            "-h" | "--help" => return Ok(Startup::Help),
            "-V" | "--version" => return Ok(Startup::Version),
            "--workspace" => workspace = Some(std::path::PathBuf::from(take_value("--workspace")?)),
            "--folder" => {
                workspace = Some(std::path::PathBuf::from(take_value("--folder")?));
                is_folder = true;
            }
            "--scope" => scope = take_value("--scope")?,
            "--document" => document = Some(take_value("--document")?),
            "--render-shell" => {
                workspace = Some(std::path::PathBuf::from(take_value("--render-shell")?));
                is_render_shell = true;
            }
            other => return Err(format!("unknown argument {other:?}")),
        }
    }
    let scope = super::parse_scope(&scope)?;
    let document = match document {
        Some(document) => Some(super::parse_document(&document)?),
        None => None,
    };
    let choice = if workspace.is_none() {
        WorkspaceChoice::DefaultPath
    } else {
        WorkspaceChoice::ExplicitPath
    };
    let config = Config {
        workspace: workspace.unwrap_or_else(mneme_desktop::notes::default_workspace_path),
        scope,
        document,
        is_folder,
        settings: None,
    };
    Ok(if is_render_shell {
        Startup::RenderShell(config)
    } else {
        Startup::Run(config, choice)
    })
}

/// Validate one flag value.
///
/// A flag followed by another flag or an empty token is a missing value, not a
/// path: accepting it would create a workspace named `--help` in the launch
/// directory (DesktopAudit-12).
fn accept_value(flag: &str, value: String) -> Result<String, String> {
    if value.is_empty() {
        return Err(format!("{flag} requires a value"));
    }
    if value.starts_with('-') {
        return Err(format!("{flag} requires a value, not {value:?}"));
    }
    Ok(value)
}

/// The directory this launch remembers for its canvas, when it has one.
pub(super) fn canvas_directory(config: &Config) -> Option<std::path::PathBuf> {
    if config.is_folder {
        return Some(config.workspace.clone());
    }
    config.settings.as_deref().map(|directory| {
        mneme_desktop::model::canvas::Store::workspace_directory(directory, &config.workspace)
    })
}

/// The workspace the window opened at startup and its first note index.
struct Opened {
    vault: mneme_desktop::notes::Vault,
    index: Result<mneme_notes::vault::NoteIndex, String>,
}

/// Outcome of opening the workspace at startup.
pub(super) struct BootResult {
    root: std::path::PathBuf,
    /// The note named on the command line, if any.
    requested: Option<mneme_core::RecordId>,
    /// Whether no ledger existed before this start.
    was_missing: bool,
    initial_revision: Option<mneme_core::WorkspaceRevisionId>,
    opened: Result<Opened, String>,
    /// The first sync of a folder vault, when the vault keeps its notes in a
    /// folder.
    synced: Option<Result<mneme_desktop::notes::folder::Report, String>>,
    /// The vault's settings, when there is a configuration directory.
    prefs: Option<Result<mneme_desktop::notes::prefs::Store, String>>,
}

/// Open or create the workspace and index its notes.
///
/// This may run recovery over the whole workspace, so the running window calls
/// it off the UI thread.
pub(super) fn boot(config: Config, choice: WorkspaceChoice) -> BootResult {
    let is_folder = config.is_folder;
    let canvas_directory = canvas_directory(&config);
    let root = config.workspace;
    let ledger = if config.is_folder {
        root.join(mneme_store::FOLDER_WORKSPACE_DIRECTORY)
    } else {
        root.clone()
    };
    let was_missing = !ledger.join(mneme_store::LEDGER_FILE).exists();
    let vault = if is_folder {
        mneme_desktop::notes::Vault::ensure_folder(&root, super::DESKTOP_ACTOR, config.scope)
    } else {
        mneme_desktop::notes::Vault::ensure(&root, super::DESKTOP_ACTOR, config.scope)
    };
    let mut synced = None;
    let mut prefs = None;
    let mut initial_revision = None;
    let opened = vault.map_err(|error| error.to_string()).map(|vault| {
        let vault = match canvas_directory.as_deref() {
            Some(directory) if !is_folder => vault.with_canvas_directory(directory),
            Some(_) | None => vault,
        };
        prefs = config
            .settings
            .as_deref()
            .map(|directory| mneme_desktop::notes::prefs::Store::open(directory, vault.root()));
        if is_folder {
            let scan = mneme_desktop::notes::folder::Scan::empty();
            synced = Some(vault.sync_folder(&scan).map_err(|error| error.to_string()));
        }
        let index = vault.index().map_err(|error| error.to_string());
        let is_first_default_open = choice == WorkspaceChoice::DefaultPath
            && was_missing
            && !is_folder
            && config.document.is_none();
        if is_first_default_open && let Ok(index) = &index {
            initial_revision = super::onboarding::pristine_revision(&vault)
                .filter(|revision| *revision == index.key().revision);
        }
        Opened { vault, index }
    });
    BootResult {
        root,
        requested: config.document,
        was_missing,
        initial_revision,
        opened,
        synced,
        prefs,
    }
}

/// Adopt the opened workspace and load the first note.
pub(super) fn apply_boot(
    state: &mut super::State,
    result: BootResult,
) -> iced::Task<super::Message> {
    let root = result.root;
    let Opened { vault, index } = match result.opened {
        Ok(opened) => opened,
        Err(error) => {
            state.message = format!("workspace {}: {error}", root.display());
            return iced::Task::none();
        }
    };
    state.folder_open.complete_startup(result.initial_revision);
    super::adopt_vault_paths(state, &vault);
    state.message.clear();
    state.vault_created = result.was_missing;
    state.recovery = vault.recovery().map(str::to_owned);
    let synced = result
        .synced
        .map(|synced| super::apply_folder_report(state, synced));
    if let Some(Some(summary)) = synced.as_ref() {
        state.folder_status = summary.clone();
    }
    let settings_problem = super::navigation::remembered::adopt_prefs(state, result.prefs);
    super::plugins::load(state);
    let (spell_problem, inbox, first) = super::adopt_vault(state, vault, index);
    let Some(document) = result.requested.or(first) else {
        let headline = if result.was_missing {
            format!("workspace created at {}", root.display())
        } else if first.is_none() {
            "no notes yet".to_owned()
        } else {
            state.notes_message.clone()
        };
        apply_empty_boot(
            state,
            headline,
            StartupMessages {
                synced: synced.flatten(),
                settings_problem,
                spell_problem,
            },
        );
        return inbox;
    };
    // The startup recovery failure and the first folder sync survive the load
    // result, which owns the header message from here on.
    let suffix = [
        state
            .recovery
            .as_ref()
            .map(|recovery| format!("recovery: {recovery}")),
        synced.flatten(),
        settings_problem,
        spell_problem,
        (!state.keymap_problem.is_empty()).then(|| state.keymap_problem.clone()),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(" · ");
    let announcement = super::NoteAnnouncement {
        message: None,
        settings: None,
        suffix: (!suffix.is_empty()).then_some(suffix),
        is_focus_requested: false,
    };
    iced::Task::batch([super::begin_note_load(state, document, announcement), inbox])
}

impl BootResult {
    pub(super) fn folder_error(&self) -> Option<String> {
        let Err(error) = &self.opened else {
            return None;
        };
        Some(format!("{}: {error}", self.root.display()))
    }
}

struct StartupMessages {
    synced: Option<String>,
    settings_problem: Option<String>,
    spell_problem: Option<String>,
}

/// Report a boot that opened no note: why, plus every startup message.
fn apply_empty_boot(state: &mut super::State, headline: String, messages: StartupMessages) {
    state.message = headline;
    if let Some(recovery) = state.recovery.clone() {
        state.append_message(&format!("recovery: {recovery}"));
    }
    if let Some(synced) = messages.synced {
        state.append_message(&synced);
    }
    if let Some(problem) = messages.settings_problem {
        state.append_message(&problem);
    }
    if let Some(problem) = messages.spell_problem {
        state.append_message(&problem);
    }
    if !state.keymap_problem.is_empty() {
        let problem = std::mem::take(&mut state.keymap_problem);
        state.append_message(&problem);
        state.keymap_problem = problem;
    }
}
