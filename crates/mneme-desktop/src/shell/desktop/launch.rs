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
