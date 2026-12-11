//! Launch configuration and the command-line boundary.

pub(super) const USAGE: &str = "Mneme — local knowledge workspace\n\nUsage: mneme-desktop [OPTIONS]\n\nOptions:\n      --workspace <DIR>        Workspace root (default: $MNEME_WORKSPACE,\n                                $XDG_DATA_HOME/mneme, ~/.local/share/mneme,\n                                then ./mneme)\n      --folder <DIR>           Open a folder of Markdown or AsciiDoc files in\n                                place, keeping the workspace in DIR/.mneme\n      --scope <SCOPE>          Scope to show, CLASS:LOCAL (default: user:default)\n      --document <ID>          Open one document by canonical record ID\n      --render-shell <DIR>     Render the shell headlessly for DIR and print\n                                the region evidence, then exit\n      --audit-accessibility <DIR>\n                               Project and validate the semantic accessibility\n                                tree for DIR, then exit\n  -h, --help                   Print this help\n  -V, --version                Print version\n";

#[derive(Debug)]
pub(super) enum Startup {
    Run(Config, WorkspaceChoice),
    RenderShell(Config),
    AuditAccessibility(Config),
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
pub(super) fn parse_arguments(
    mut arguments: impl Iterator<Item = String>,
) -> Result<Startup, String> {
    let mut parsed = Arguments::empty();
    while let Some(argument) = arguments.next() {
        let (name, inline) = argument
            .split_once('=')
            .map_or((argument.as_str(), None), |pair| (pair.0, Some(pair.1)));
        match name {
            "-h" | "--help" => return Ok(Startup::Help),
            "-V" | "--version" => return Ok(Startup::Version),
            _ => parsed.apply(name, inline, &mut arguments)?,
        }
    }
    parsed.finish()
}

struct Arguments {
    workspace: Option<std::path::PathBuf>,
    scope: Option<String>,
    document: Option<String>,
    is_folder: bool,
    is_render_shell: bool,
    is_audit_accessibility: bool,
}

impl Arguments {
    const fn empty() -> Self {
        Self {
            workspace: None,
            scope: None,
            document: None,
            is_folder: false,
            is_render_shell: false,
            is_audit_accessibility: false,
        }
    }

    fn apply(
        &mut self,
        name: &str,
        inline: Option<&str>,
        arguments: &mut impl Iterator<Item = String>,
    ) -> Result<(), String> {
        let mut take_value = || {
            let value = inline
                .map(str::to_owned)
                .or_else(|| arguments.next())
                .ok_or_else(|| format!("{name} requires a value"))?;
            accept_value(name, value)
        };
        match name {
            "--workspace" | "--folder" | "--render-shell" | "--audit-accessibility" => {
                self.set_workspace(name, take_value()?)
            }
            "--scope" => self.scope = Some(take_value()?),
            "--document" => self.document = Some(take_value()?),
            other => return Err(format!("unknown argument {other:?}")),
        }
        Ok(())
    }

    fn set_workspace(&mut self, name: &str, path: String) {
        self.workspace = Some(path.into());
        self.is_folder |= name == "--folder";
        self.is_render_shell |= name == "--render-shell";
        self.is_audit_accessibility |= name == "--audit-accessibility";
    }

    fn finish(self) -> Result<Startup, String> {
        let document = self
            .document
            .as_deref()
            .map(super::parse_document)
            .transpose()?;
        let (workspace, choice) = workspace_choice(self.workspace);
        let scope = match self.scope.as_deref() {
            Some(explicit) => super::parse_scope(explicit)?,
            None => detect_default_scope(&workspace, self.is_folder)?,
        };
        let config = Config {
            workspace,
            scope,
            document,
            is_folder: self.is_folder,
            settings: None,
        };
        if self.is_audit_accessibility {
            Ok(Startup::AuditAccessibility(config))
        } else {
            Ok(startup_from(self.is_render_shell, config, choice))
        }
    }
}

/// Inspect committed scopes in `workspace` strictly read-only, returning
/// `(scope, document_count)` pairs sorted by document count descending then
/// scope string ascending.
pub(super) fn list_workspace_scopes(
    workspace: &std::path::Path,
) -> Vec<(mneme_core::ScopeId, u32)> {
    if !workspace.join(mneme_store::LEDGER_FILE).exists() {
        return Vec::new();
    }
    let config = mneme_store::WorkspaceConfig::new(
        Box::new(mneme_store::FixedClock::new(
            mneme_core::Timestamp::from_nanos(0),
        )),
        Box::new(mneme_store::NoFaults),
    );
    let Ok(ws) = mneme_store::Workspace::open_read_only(workspace, config) else {
        return Vec::new();
    };
    let mut doc_counts: std::collections::BTreeMap<mneme_core::ScopeId, u32> =
        std::collections::BTreeMap::new();
    let mut query = mneme_store::DocumentQuery {
        scope: None,
        path: None,
        after: None,
        limit: Some(mneme_store::MAX_METADATA_PAGE_SIZE),
    };
    for _ in 0..32 {
        let Ok(page) = ws.query_documents(&query) else {
            break;
        };
        for item in page.items {
            let entry = doc_counts.entry(item.scope).or_insert(0);
            *entry = entry.saturating_add(1);
        }
        if !page.has_more {
            break;
        }
        query.after = page.next_after;
    }
    if doc_counts.is_empty() {
        let ent_query = mneme_store::EntityQuery {
            scope: None,
            entity_type: None,
            external_id: None,
            after: None,
            limit: Some(mneme_store::MAX_METADATA_PAGE_SIZE),
        };
        if let Ok(page) = ws.query_entities(&ent_query) {
            for item in page.items {
                doc_counts.entry(item.scope).or_insert(0);
            }
        }
    }
    let mut out: Vec<(mneme_core::ScopeId, u32)> = doc_counts.into_iter().collect();
    out.sort_by(|(a_scope, a_cnt), (b_scope, b_cnt)| {
        b_cnt
            .cmp(a_cnt)
            .then_with(|| a_scope.to_string().cmp(&b_scope.to_string()))
    });
    out
}

/// When `--scope` is omitted, prefer `user:default` if it has documents;
/// otherwise auto-select the most populated committed scope in `workspace`.
pub(super) fn detect_default_scope(
    workspace: &std::path::Path,
    is_folder: bool,
) -> Result<mneme_core::ScopeId, String> {
    let default_scope = super::parse_scope("user:default")?;
    if is_folder {
        return Ok(default_scope);
    }
    let scopes = list_workspace_scopes(workspace);
    if scopes
        .iter()
        .any(|(scope, count)| *scope == default_scope && *count > 0)
    {
        return Ok(default_scope);
    }
    if let Some((best, _)) = scopes.into_iter().next() {
        return Ok(best);
    }
    Ok(default_scope)
}

/// Resolve an explicit workspace path, or the default path for a fresh start.
fn workspace_choice(
    workspace: Option<std::path::PathBuf>,
) -> (std::path::PathBuf, WorkspaceChoice) {
    workspace.map_or_else(
        || {
            (
                mneme_desktop::notes::default_workspace_path(std::env::var_os),
                WorkspaceChoice::DefaultPath,
            )
        },
        |path| (path, WorkspaceChoice::ExplicitPath),
    )
}

fn startup_from(is_render_shell: bool, config: Config, choice: WorkspaceChoice) -> Startup {
    if is_render_shell {
        Startup::RenderShell(config)
    } else {
        Startup::Run(config, choice)
    }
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
    index: Result<mneme_notes::vault::NoteIndex, super::reads::NotesFailure>,
    synced: Option<Result<mneme_desktop::notes::folder::Report, String>>,
    prefs: Option<Result<mneme_desktop::notes::prefs::Store, String>>,
}

impl Opened {
    fn pristine_revision(&self) -> Option<mneme_core::WorkspaceRevisionId> {
        let index = self.index.as_ref().ok()?;
        super::onboarding::pristine_revision(&self.vault)
            .filter(|revision| *revision == index.key().revision)
    }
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
}

/// Open or create the workspace and index its notes.
///
/// This may run recovery over the whole workspace, so the running window calls
/// it off the UI thread.
pub(super) fn boot(config: Config, choice: WorkspaceChoice) -> BootResult {
    let was_missing = ledger_missing(&config);
    let is_first_open = is_first_default_open(&config, choice, was_missing);
    let attempt = open_workspace(config);
    let initial_revision = attempt
        .opened
        .as_ref()
        .ok()
        .filter(|_| is_first_open)
        .and_then(Opened::pristine_revision);
    BootResult {
        root: attempt.root,
        requested: attempt.requested,
        was_missing,
        initial_revision,
        opened: attempt.opened,
    }
}

struct OpenAttempt {
    root: std::path::PathBuf,
    requested: Option<mneme_core::RecordId>,
    opened: Result<Opened, String>,
}

fn open_workspace(config: Config) -> OpenAttempt {
    let canvas = canvas_directory(&config);
    let opened = ensure_vault(&config.workspace, config.scope, config.is_folder).map(|vault| {
        read_initial_state(
            vault,
            config.is_folder,
            canvas.as_deref(),
            config.settings.as_deref(),
        )
    });
    OpenAttempt {
        root: config.workspace,
        requested: config.document,
        opened,
    }
}

/// Only a fresh default workspace may establish a pristine revision at boot.
fn is_first_default_open(config: &Config, choice: WorkspaceChoice, was_missing: bool) -> bool {
    choice == WorkspaceChoice::DefaultPath
        && was_missing
        && !config.is_folder
        && config.document.is_none()
}

fn ledger_missing(config: &Config) -> bool {
    let ledger = if config.is_folder {
        config
            .workspace
            .join(mneme_store::FOLDER_WORKSPACE_DIRECTORY)
            .join(mneme_store::LEDGER_FILE)
    } else {
        config.workspace.join(mneme_store::LEDGER_FILE)
    };
    !ledger.exists()
}

fn ensure_vault(
    root: &std::path::Path,
    scope: mneme_core::ScopeId,
    is_folder: bool,
) -> Result<mneme_desktop::notes::Vault, String> {
    let result = if is_folder {
        mneme_desktop::notes::Vault::ensure_folder(root, super::DESKTOP_ACTOR, scope)
    } else {
        mneme_desktop::notes::Vault::ensure(root, super::DESKTOP_ACTOR, scope)
    };
    result.map_err(|error| error.to_string())
}

fn read_initial_state(
    mut vault: mneme_desktop::notes::Vault,
    is_folder: bool,
    canvas: Option<&std::path::Path>,
    settings: Option<&std::path::Path>,
) -> Opened {
    if !is_folder && let Some(directory) = canvas {
        vault = vault.with_canvas_directory(directory);
    }
    let prefs =
        settings.map(|directory| mneme_desktop::notes::prefs::Store::open(directory, vault.root()));
    let synced = is_folder.then(|| {
        vault
            .sync_folder(&mneme_desktop::notes::folder::Scan::empty())
            .map_err(|error| error.to_string())
    });
    let index = vault.index().map_err(super::reads::NotesFailure::from);
    Opened {
        vault,
        index,
        synced,
        prefs,
    }
}

/// Adopt the opened workspace and load the first note.
pub(super) fn apply_boot(
    state: &mut super::State,
    result: BootResult,
) -> iced::Task<super::Message> {
    let opened = match result.opened {
        Ok(opened) => opened,
        Err(error) => return report_open_error(state, &result.root, &error),
    };
    state.folder_open.complete_startup(result.initial_revision);
    state.vault_created = result.was_missing;
    let (first, inbox, messages) = adopt_opened(state, opened);
    if let Some(document) = result.requested.or(first) {
        return open_first_note(state, document, inbox, messages);
    }
    let headline = empty_headline(&result.root, result.was_missing);
    apply_empty_boot(state, headline, messages);
    if state.context_tab == super::ContextTab::Explore {
        return iced::Task::batch([inbox, super::explore::on_note_or_boot_ready(state)]);
    }
    inbox
}

fn report_open_error(
    state: &mut super::State,
    root: &std::path::Path,
    error: &str,
) -> iced::Task<super::Message> {
    state.message = format!("workspace {}: {error}", root.display());
    iced::Task::none()
}

fn empty_headline(root: &std::path::Path, was_missing: bool) -> String {
    if was_missing {
        format!("workspace created at {}", root.display())
    } else {
        "no notes yet".to_owned()
    }
}

fn adopt_opened(
    state: &mut super::State,
    opened: Opened,
) -> (
    Option<mneme_core::RecordId>,
    iced::Task<super::Message>,
    StartupMessages,
) {
    super::adopt_vault_paths(state, &opened.vault);
    state.message.clear();
    state.recovery = opened.vault.recovery().map(str::to_owned);
    let synced = adopt_folder_sync(state, opened.synced);
    let settings_problem = super::navigation::remembered::adopt_prefs(state, opened.prefs);
    super::plugins::load(state);
    let (spell_problem, inbox, first) = super::adopt_vault(state, opened.vault, opened.index);
    (
        first,
        inbox,
        StartupMessages {
            synced,
            settings_problem,
            spell_problem,
        },
    )
}

fn adopt_folder_sync(
    state: &mut super::State,
    synced: Option<Result<mneme_desktop::notes::folder::Report, String>>,
) -> Option<String> {
    let synced = synced.and_then(|synced| super::apply_folder_report(state, synced));
    if let Some(summary) = synced.as_ref() {
        state.folder_status = summary.clone();
    }
    synced
}

fn open_first_note(
    state: &mut super::State,
    document: mneme_core::RecordId,
    inbox: iced::Task<super::Message>,
    messages: StartupMessages,
) -> iced::Task<super::Message> {
    // The startup recovery failure and the first folder sync survive the load
    // result, which owns the header message from here on.
    let announcement = super::NoteAnnouncement {
        message: None,
        settings: None,
        suffix: messages.load_suffix(state),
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

impl StartupMessages {
    fn into_clauses(self) -> [Option<String>; 3] {
        [self.synced, self.settings_problem, self.spell_problem]
    }

    fn load_suffix(self, state: &super::State) -> Option<String> {
        let keymap = (!state.keymap_problem.is_empty()).then_some(state.keymap_problem.as_str());
        let mut clauses = recovery_clause(state)
            .into_iter()
            .chain(self.into_clauses().into_iter().flatten());
        let Some(mut suffix) = clauses.next() else {
            return keymap.map(str::to_owned);
        };
        for clause in clauses {
            append_clause(&mut suffix, &clause);
        }
        if let Some(clause) = keymap {
            append_clause(&mut suffix, clause);
        }
        (!suffix.is_empty()).then_some(suffix)
    }
}

fn append_clause(message: &mut String, clause: &str) {
    message.push_str(" · ");
    message.push_str(clause);
}

fn recovery_clause(state: &super::State) -> Option<String> {
    state
        .recovery
        .as_ref()
        .map(|recovery| format!("recovery: {recovery}"))
}

/// Report a boot that opened no note: why, plus every startup message.
fn apply_empty_boot(state: &mut super::State, headline: String, messages: StartupMessages) {
    state.message = headline;
    if let Some(clause) = recovery_clause(state) {
        state.append_message(&clause);
    }
    for problem in messages.into_clauses().into_iter().flatten() {
        state.append_message(&problem);
    }
    if !state.keymap_problem.is_empty() {
        let problem = std::mem::take(&mut state.keymap_problem);
        state.append_message(&problem);
        state.keymap_problem = problem;
    }
}
