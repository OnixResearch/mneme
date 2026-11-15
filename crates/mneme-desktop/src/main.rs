//! Mneme native workspace shell.
//!
//! The application owns drafts and presentation. Canonical source and entity
//! state remain in the Mneme workspace coordinator.
#![forbid(unsafe_code)]

mod commands;
mod editing;
mod navigation;
mod reads;
mod views;

const FOCUS_EDITOR: &str = "mneme.focus.editor";
/// The scrollable that holds the rendered view's parts.
const RENDERED_SCROLL: &str = "mneme.rendered";
const FOCUS_NOTE_FILTER: &str = "mneme.focus.note-filter";
const FOCUS_NEW_NOTE: &str = "mneme.focus.new-note";
const EXPORT_DESTINATION: &str = "mneme.export.destination";
const FOCUS_CLIP_URL: &str = "mneme.focus.clip-url";
/// The scrollable that holds the sidebar's note rows.
const SIDEBAR_LIST: &str = "mneme.sidebar.notes";
const FOCUS_PROPERTY_NAME: &str = "mneme.focus.property-name";
const FOCUS_PROPERTY_VALUE: &str = "mneme.focus.property-value";
const FOCUS_TABLE_FILTER: &str = "mneme.focus.table-filter";
const FOCUS_GRAPH_FILTER: &str = "mneme.focus.graph-filter";
const FOCUS_RECALL_QUERY: &str = "mneme.focus.recall-query";
const FOCUS_ASSISTANT_QUERY: &str = "mneme.focus.assistant-query";

/// Checkpoints shown before the "show more" control.
const CHECKPOINT_PAGE: usize = 10;
/// Assertions or evidence items shown per graph node before "show more".
const GRAPH_DETAIL_PAGE: usize = 8;
/// Backlinks shown before the "show more" control.
const BACKLINK_PAGE: usize = 20;
/// Characters of one recall candidate the panel renders.
const RECALL_TEXT_CHARS: usize = 240;
/// The actor every desktop command is attributed to.
const DESKTOP_ACTOR: &str = "desktop-user";
/// Maximum distinct pinned images considered by one native preview.
const MAX_PREVIEW_IMAGES: usize = 8;
/// Maximum total decoded pixel memory retained by one note preview.
const MAX_PREVIEW_IMAGE_BYTES: usize = 64 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FocusTarget {
    NoteFilter,
    NewNote,
    Editor,
    PropertyName,
    PropertyValue,
    TableFilter,
    GraphFilter,
    RecallQuery,
    AssistantQuery,
}

impl FocusTarget {
    fn id(self) -> &'static str {
        match self {
            FocusTarget::NoteFilter => FOCUS_NOTE_FILTER,
            FocusTarget::NewNote => FOCUS_NEW_NOTE,
            FocusTarget::Editor => FOCUS_EDITOR,
            FocusTarget::PropertyName => FOCUS_PROPERTY_NAME,
            FocusTarget::PropertyValue => FOCUS_PROPERTY_VALUE,
            FocusTarget::TableFilter => FOCUS_TABLE_FILTER,
            FocusTarget::GraphFilter => FOCUS_GRAPH_FILTER,
            FocusTarget::RecallQuery => FOCUS_RECALL_QUERY,
            FocusTarget::AssistantQuery => FOCUS_ASSISTANT_QUERY,
        }
    }

    fn label(self) -> &'static str {
        match self {
            FocusTarget::NoteFilter => "note filter",
            FocusTarget::NewNote => "new note title",
            FocusTarget::Editor => "source editor",
            FocusTarget::PropertyName => "property name",
            FocusTarget::PropertyValue => "property value",
            FocusTarget::TableFilter => "table filter",
            FocusTarget::GraphFilter => "graph filter",
            FocusTarget::RecallQuery => "recall query",
            FocusTarget::AssistantQuery => "assistant question",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum ContextTab {
    #[default]
    Links,
    Outline,
    Properties,
    Engine,
    Assistant,
    History,
}

enum PreviewImage {
    Loading,
    Ready {
        handle: iced::widget::image::Handle,
        rgba_bytes: usize,
    },
    Unavailable,
}

const USAGE: &str = "Mneme — local knowledge workspace\n\nUsage: mneme-desktop [OPTIONS]\n\nOptions:\n      --workspace <DIR>        Workspace root (default: $MNEME_WORKSPACE,\n                                $XDG_DATA_HOME/mneme, ~/.local/share/mneme,\n                                then ./mneme)\n      --folder <DIR>           Open a folder of Markdown or AsciiDoc files in\n                                place, keeping the workspace in DIR/.mneme\n      --scope <SCOPE>          Scope to show, CLASS:LOCAL (default: user:default)\n      --document <ID>          Open one document by canonical record ID\n      --render-shell <DIR>     Render the shell headlessly for DIR and print\n                                the region evidence, then exit\n  -h, --help                   Print this help\n  -V, --version                Print version\n";

#[derive(Debug)]
enum Startup {
    Run(Config),
    RenderShell(Config),
    Help,
    Version,
}

fn main() -> iced::Result {
    let config = match parse_args() {
        Ok(Startup::Run(config)) => Config {
            settings: mneme_desktop::notes::prefs::Store::directory(),
            ..config
        },
        Ok(Startup::RenderShell(config)) => {
            match render_shell_report(&config) {
                Ok(report) => println!("{report}"),
                Err(error) => {
                    eprintln!("mneme-desktop: shell render failed: {error}");
                    std::process::exit(1);
                }
            }
            return Ok(());
        }
        Ok(Startup::Help) => {
            print!("{USAGE}");
            return Ok(());
        }
        Ok(Startup::Version) => {
            println!("mneme-desktop {}", env!("CARGO_PKG_VERSION"));
            return Ok(());
        }
        Err(error) => {
            eprintln!("mneme-desktop: {error}\n\n{USAGE}");
            std::process::exit(2);
        }
    };
    iced::application(move || State::start(config.clone()), update, view)
        .title("Mneme")
        .theme(window_theme)
        .window(window_settings())
        // The generic sans-serif family may resolve to no registered face; the
        // embedded face then keeps every label readable.
        .default_font(mneme_desktop::typeface::support().body())
        .scale_factor(|state: &State| state.zoom.factor())
        .subscription(subscription)
        .run()
}

/// The window the shell asks for.
///
/// The requested size is a preference: a tiling compositor assigns its own,
/// which is why the shell lays itself out per width (see [`view`]).
fn window_settings() -> iced::window::Settings {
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
fn parse_args() -> Result<Startup, String> {
    parse_arguments(std::env::args().skip(1))
}

/// Parse the launcher arguments after the program name.
fn parse_arguments(arguments: impl Iterator<Item = String>) -> Result<Startup, String> {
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
    let scope = parse_scope(&scope)?;
    let document = match document {
        Some(document) => Some(parse_document(&document)?),
        None => None,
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
        Startup::Run(config)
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

/// The periodic revalidation poll, the window's size and dropped files.
///
/// Key chords do not come through a subscription: a keyboard subscription only
/// sees presses no widget captured, and the text widgets capture every press
/// that carries text. The shell's key layer claims them instead (see [`view`]).
/// How often a resting pointer's hover card checks its delay.
const GLANCE_TICK: std::time::Duration = std::time::Duration::from_millis(100);
/// Search results are shown in small pages even when the vault index is large.
const SEARCH_NOTE_PAGE_SIZE: usize = 20;
/// The reviewed changes are paged so the UI stays responsive for large reviews.
const REPLACEMENT_REVIEW_PAGE_SIZE: usize = 20;

fn subscription(state: &State) -> iced::Subscription<Message> {
    let revalidate =
        iced::time::every(std::time::Duration::from_secs(2)).map(|_| Message::Revalidate);
    let has_draft = state
        .controller
        .as_ref()
        .is_some_and(|controller| controller.state().draft.is_some());
    let resized = iced::window::resize_events().map(|(_, size)| Message::WindowResized(size));
    let dropped = iced::event::listen_with(|event, _status, _window| {
        if let iced::Event::Window(iced::window::Event::FileDropped(path)) = event {
            Some(Message::FileDropped(path))
        } else {
            None
        }
    });
    let mut subscriptions = vec![revalidate, resized, dropped];
    // Autosave asks on a short timer only while there is a draft to save.
    if has_draft {
        subscriptions.push(
            iced::time::every(editing::AUTOSAVE_TICK)
                .map(|_| Message::Editor(editing::EditorMessage::AutosaveTick)),
        );
    }
    // A hover card waits on a short timer only while the pointer rests.
    if state.navigation.glancing.is_waiting() {
        subscriptions.push(iced::time::every(GLANCE_TICK).map(Message::GlanceTick));
    }
    iced::Subscription::batch(subscriptions)
}

#[derive(Clone, Debug)]
struct Config {
    workspace: std::path::PathBuf,
    scope: mneme_core::ScopeId,
    document: Option<mneme_core::RecordId>,
    /// Whether `workspace` is a folder of notes opened in place.
    is_folder: bool,
    /// Mneme's configuration directory, which keeps each vault's settings;
    /// without one, settings last only while the window is open.
    settings: Option<std::path::PathBuf>,
}

/// How the shell dispatches workspace reads.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum LoadDispatch {
    /// Reads run synchronously inside the update handler.
    ///
    /// Unit tests and `--render-shell` have no running executor, so a load
    /// completes before the handler returns and the result reaches the screen
    /// through the same apply function the background path uses.
    #[default]
    Inline,
    /// Reads run in an iced task and report back with their generation.
    Background,
}

/// The newest storage read this shell dispatched.
///
/// A result applies only while its generation is still the newest, so starting
/// another read, editing the table filter or pressing Escape supersedes a
/// running one (workspace-interface: cancellation for long operations).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum LoadWait {
    /// No read is running.
    #[default]
    Idle,
    /// A note load is running for this document.
    Note(mneme_core::RecordId),
    /// Panel reads are running for the open note.
    Panels,
}

/// Which panels one reload reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PanelScope {
    /// The table page only, after a filter, sort or page change.
    Table,
    /// Every panel and the link list, after a commit or a note load.
    All,
}

/// Status text shown while a note load runs.
const LOAD_STATUS_NOTE: &str =
    "loading the note and its panels · Esc cancels; another load supersedes this one";
/// Status text shown while a panel reload runs.
const LOAD_STATUS_PANELS: &str =
    "reloading panels · Esc cancels; a newer filter or load supersedes this one";

/// Storage work the shell dispatched and how each result is matched.
///
/// Nothing here is note content: it records how work is dispatched, which
/// result of each kind is still the newest, and the one command in flight.
#[derive(Default)]
struct Work {
    /// How this shell dispatches workspace reads and commands.
    dispatch: LoadDispatch,
    /// The newest load generation; an older result is dropped.
    load_generation: u64,
    /// The read that is currently allowed to change the screen.
    load_wait: LoadWait,
    /// Progress of the newest storage read, shown beside the outcome message.
    load_status: String,
    /// The newest generation of every background read kind.
    reads: reads::ReadGens,
    /// The command in flight and what applying its result needs.
    command: commands::InFlight,
}

#[derive(Default)]
struct Attachments {
    /// Bounded decoded handles keyed by the canonical pinned target.
    cache: std::collections::BTreeMap<String, PreviewImage>,
    /// Targets in the newest image-load request, avoiding duplicate work.
    pending: Vec<String>,
    path: String,
    caption: String,
    message: String,
    /// Images dropped or pasted while a command ran, imported together when
    /// it finishes.
    queue: Vec<commands::ImageSource>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ExportKind {
    NoteHtml,
    NotePdf,
    Site,
}

struct ExportForm {
    kind: ExportKind,
    destination: String,
    selection: String,
    message: String,
    is_running: bool,
}

#[derive(Default)]
struct AssistantPanel {
    query: String,
    message: String,
    output: Option<mneme_desktop::notes::workers::assistant::Output>,
    active: Option<AssistantRun>,
    next_id: u64,
}

#[derive(Clone)]
struct AssistantRun {
    id: u64,
    control: mneme_recall::inference::InvocationControl,
}

impl AssistantPanel {
    fn is_running(&self) -> bool {
        self.active.is_some()
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum CanvasMode {
    #[default]
    Closed,
    New,
    Open,
    Drawing,
}

#[derive(Default)]
struct CanvasPane {
    directory: Option<std::path::PathBuf>,
    mode: CanvasMode,
    path: String,
    document: Option<mneme_desktop::model::canvas::Document>,
    selected: Option<String>,
    note_query: String,
    text: iced::widget::text_editor::Content,
    undo: Vec<mneme_desktop::model::canvas::Document>,
    message: String,
}

#[derive(Default)]
struct State {
    dark: bool,
    vault_created: bool,
    vault: Option<mneme_desktop::notes::Vault>,
    /// The open vault's settings in the configuration directory, when there
    /// is one and it could be read.
    prefs: Option<mneme_desktop::notes::prefs::Store>,
    /// The window's own settings, which remember the zoom, theme and sidebar.
    window_prefs: Option<mneme_desktop::notes::prefs::Store>,
    /// Why the window settings could not be read, until the boot reports it.
    window_problem: Option<String>,
    /// Mneme's configuration directory, when there is one.
    settings_dir: Option<std::path::PathBuf>,
    /// Opt-in assistant worker settings loaded from the user config directory.
    assistant_settings: Option<mneme_desktop::notes::workers::assistant::Settings>,
    /// Why an assistant settings file could not be used, if present.
    assistant_config_problem: Option<String>,
    /// Spellcheck dictionary found in the system Hunspell paths, if any.
    dictionary: Option<std::sync::Arc<mneme_notes::editing::Dictionary>>,
    dictionary_location: Option<std::path::PathBuf>,
    dictionary_problem: Option<String>,
    /// Validated application shortcuts and any refused remap report.
    keymap: mneme_desktop::keys::Keymap,
    keymap_problem: String,
    /// Spellcheck setting and user words for the open vault.
    spelling: mneme_desktop::notes::prefs::Spelling,
    /// Shared snapshot for the editor highlighter, cloned only by pointer.
    spelling_words: std::sync::Arc<Vec<String>>,
    /// The theme file this vault uses, when it uses one.
    custom_theme: Option<mneme_desktop::design::Palettes>,
    /// The theme files found the last time the palette opened.
    themes_found: Vec<String>,
    /// Per-vault daily-note location and date pattern.
    daily_settings: mneme_desktop::notes::daily::Settings,
    /// Whether missing-zone UTC fallback has been reported this session.
    is_utc_fallback_reported: bool,
    /// The note index of the newest catalog read; listing, links, backlinks,
    /// search and link resolution are derived from it without another read.
    index: Option<std::sync::Arc<mneme_notes::vault::NoteIndex>>,
    notes: Vec<mneme_notes::vault::NoteSummary>,
    notes_total: usize,
    notes_truncated: bool,
    notes_message: String,
    note_filter: String,
    /// The sidebar list's scrolled viewport, once the list reported one.
    sidebar_viewport: Option<mneme_notes::listing::Viewport>,
    new_note_title: String,
    import_path: String,
    import_kind: Option<mneme_notes::vault::imports::SourceKind>,
    /// The last walk of a folder vault's files, so the next sync reads only
    /// changed files; `None` when the vault does not keep its notes in a folder.
    folder_scan: Option<mneme_desktop::notes::folder::Scan>,
    /// Revalidation ticks since the last folder sync.
    folder_ticks: u32,
    /// The name of the folder a folder vault keeps its notes in.
    folder_name: Option<String>,
    /// What the last folder sync that changed or found something reported.
    folder_status: String,
    /// Copies a file-sync tool left beside notes, as the last folder sync
    /// found them.
    conflicts: Vec<mneme_desktop::notes::folder::Conflicted>,
    /// The copy whose differences the inbox shows.
    compared_copy: Option<String>,
    /// How large the interface is drawn.
    zoom: mneme_desktop::design::Zoom,
    /// The window's logical size at 100% zoom, once the window reported it.
    unzoomed_window: Option<iced::Size>,
    /// Notes whose committed source holds an unfinished git merge.
    unmerged: Vec<mneme_notes::vault::NoteSummary>,
    /// The format the user picked for new notes; `None` follows the vault's
    /// preferred format.
    new_note_format: Option<mneme_notes::Format>,
    clip_url: String,
    is_clip_form_open: bool,
    clip_message: String,
    show_archived: bool,
    archived_count: usize,
    rename_title: String,
    rename_path: String,
    /// Whether the user edited the rename fields since they were populated.
    rename_dirty: bool,
    settings_message: String,
    search: Option<mneme_desktop::notes::NoteSearch>,
    search_message: String,
    /// Per-vault note, heading and search targets; in-memory without prefs.
    bookmarks: Vec<mneme_desktop::notes::pins::Target>,
    bookmarks_message: String,
    /// First note hit shown by the Search sidebar's current result page.
    search_offset: usize,
    replacement_find: String,
    replacement_text: String,
    replacement_preview: Option<std::sync::Arc<mneme_desktop::notes::ReplacementPreview>>,
    replacement_offset: usize,
    replacement_message: String,
    /// One-based result line to place under the editor caret after a note load.
    pending_search_line: Option<(mneme_core::RecordId, usize)>,
    controller: Option<mneme_desktop::model::WorkspaceController>,
    editor: iced::widget::text_editor::Content,
    preview: Vec<mneme_desktop::preview::Block>,
    /// The parts of the rendered view and the blocks each one renders.
    preview_parts: Vec<mneme_desktop::preview::Part>,
    /// Source text of the cached preview; an unchanged draft reuses the blocks.
    preview_source: String,
    /// The format the cached preview was read in.
    preview_format: Option<mneme_notes::Format>,
    /// Number of preview parses performed, so tests can prove reuse.
    preview_parses: usize,
    preview_limited: bool,
    attachments: Attachments,
    export_form: Option<ExportForm>,
    links: Option<mneme_desktop::notes::NoteLinks>,
    links_message: String,
    backlink_limit: usize,
    context_tab: ContextTab,
    /// Bounded pages of the open note's retained committed history.
    history_pages: Vec<mneme_desktop::notes::NoteHistoryPage>,
    history_page_index: usize,
    history_selected_sequence: Option<u64>,
    history_comparison: Option<mneme_desktop::notes::NoteHistoryComparison>,
    history_message: String,
    history_comparison_message: String,
    property_name: String,
    property_value: String,
    /// The projection selection the property form was populated from.
    property_selection: Option<mneme_desktop::model::Selection>,
    /// Whether the loaded control is read-only (unsupported typed value).
    property_read_only: bool,
    /// Whether the user changed the form since it was populated.
    property_dirty: bool,
    /// Set when the document changed under an edited form.
    property_stale: bool,
    table: Option<mneme_desktop::model::TablePage>,
    /// Whether the table, graph and checkpoint panels describe the open
    /// note's current view; they are read only while the Engine tab is shown.
    panels_loaded: bool,
    table_filter: String,
    table_sort: Option<mneme_desktop::model::TableSort>,
    table_offset: usize,
    table_limit: usize,
    table_selection: Option<(mneme_core::RecordId, String)>,
    table_value: String,
    table_message: String,
    graph: Option<mneme_desktop::model::GraphPage>,
    graph_selection: Option<GraphSelection>,
    graph_message: String,
    graph_filter: String,
    graph_detail_limit: usize,
    focus_status: String,
    focus_target: Option<FocusTarget>,
    focus_return: Option<FocusTarget>,
    claim_inspector: Option<mneme_desktop::model::ClaimInspector>,
    claim_message: String,
    proposal_rationale: String,
    proposal_message: String,
    checkpoints: Vec<mneme_desktop::model::CheckpointSummary>,
    checkpoint_limit: usize,
    checkpoint: Option<mneme_desktop::model::CheckpointInspection>,
    checkpoint_message: String,
    recall: mneme_desktop::model::RecallSession,
    recall_runner: Option<mneme_desktop::model::RecallRunner>,
    recall_query: String,
    recall_message: String,
    /// The optional note assistant panel and its one active bounded call.
    assistant: AssistantPanel,
    /// Workspace recovery report from startup, when recovery ran.
    recovery: Option<String>,
    /// Cached non-mutating inventory of this document's recoverable versions.
    draft_inventory: Option<mneme_desktop::model::DraftInventory>,
    draft_inventory_message: String,
    /// Storage work this shell dispatched and how its results are matched.
    work: Work,
    /// How many editor edits the user made; a command compares it on arrival.
    edit_sequence: u64,
    /// Undo history, find bar, link completion and autosave state.
    editing: editing::EditorState,
    /// Back and forward, tabs, the pickers, sidebar views and deletion.
    navigation: navigation::Navigator,
    /// What each `![[Note]]` embed of the preview shows, by target.
    embeds: std::collections::BTreeMap<String, mneme_desktop::preview::transclusion::Embedded>,
    /// The open note's headings, parsed with its preview.
    headings: Vec<mneme_notes::editing::outline::Heading>,
    /// The last inbox read: proposals waiting and other actors' activity.
    inbox: Option<mneme_desktop::model::review::Inbox>,
    inbox_message: String,
    /// The open note's properties, parsed with its preview.
    note_properties: Vec<mneme_notes::vault::properties::Property>,
    /// Property values typed but not yet applied, by property name.
    property_edits: std::collections::BTreeMap<String, String>,
    new_property_name: String,
    new_property_value: String,
    /// The spatial editor and its currently open JSON Canvas document.
    canvas: CanvasPane,
    /// What each view block of the preview shows, by its definition.
    views: std::collections::BTreeMap<String, mneme_desktop::preview::queries::Shown>,
    /// The system's local date for task agenda groups.
    local_today: Option<String>,
    /// Revalidation ticks since the agenda date was last checked.
    local_date_ticks: u8,
    /// The link graph the graph pane shows.
    link_graph: Option<mneme_notes::listing::graph::Drawing>,
    message: String,
}

impl State {
    fn initial() -> Self {
        let (dictionary, dictionary_location, dictionary_problem) = find_hunspell_dictionary();
        let (keymap, _) =
            mneme_desktop::keys::Keymap::resolve(mneme_desktop::keys::DEFAULT_SHORTCUTS, None);
        State {
            dark: true,
            backlink_limit: BACKLINK_PAGE,
            table_limit: mneme_desktop::model::TABLE_DEFAULT_LIMIT,
            graph_detail_limit: GRAPH_DETAIL_PAGE,
            checkpoint_limit: CHECKPOINT_PAGE,
            local_today: local_today_from_system_clock(),
            dictionary,
            dictionary_location,
            dictionary_problem,
            keymap,
            ..State::default()
        }
    }

    fn new(config: Config) -> Self {
        let (state, _task) = Self::with_dispatch(config, LoadDispatch::Inline);
        state
    }

    /// Start the running window: storage reads run in background tasks.
    fn start(config: Config) -> (Self, iced::Task<Message>) {
        let (state, task) = Self::with_dispatch(config, LoadDispatch::Background);
        // The window reports its size only when it changes, so the zoom bound
        // reads the size it opened with.
        let size = iced::window::latest()
            .and_then(iced::window::size)
            .map(Message::WindowResized);
        (state, iced::Task::batch([task, size]))
    }

    /// Build the window state and open the workspace as `dispatch` says.
    ///
    /// Opening a workspace may run recovery over all of it, so the running
    /// window dispatches it and shows its first frame at once; the inline path
    /// opens it before returning.
    fn with_dispatch(config: Config, dispatch: LoadDispatch) -> (Self, iced::Task<Message>) {
        let mut state = State::initial();
        state.work.dispatch = dispatch;
        state.canvas.directory = if config.is_folder {
            Some(config.workspace.clone())
        } else {
            config.settings.as_deref().map(|directory| {
                mneme_desktop::model::canvas::Store::workspace_directory(
                    directory,
                    &config.workspace,
                )
            })
        };
        if let Some(directory) = config.settings.as_deref() {
            recall_window(&mut state, directory);
        }
        state.settings_dir = config.settings.clone();
        load_assistant_settings(&mut state, config.settings.as_deref());
        match dispatch {
            LoadDispatch::Inline => {
                let task = apply_boot(&mut state, boot(config));
                (state, task)
            }
            LoadDispatch::Background => {
                state.message = format!("opening workspace {} …", config.workspace.display());
                let task =
                    iced::Task::perform(async move { boot(config) }, |result| Message::Booted {
                        result: Delivery::new(result),
                    });
                (state, task)
            }
        }
    }

    /// Append one clause to the header message.
    fn append_message(&mut self, text: &str) {
        self.message = if self.message.is_empty() {
            text.to_owned()
        } else {
            format!("{} · {text}", self.message)
        };
    }

    /// Record a new load generation, its status and the read that may apply.
    ///
    /// The progress status is kept apart from the outcome message so a load
    /// never overwrites the recorded result of the action that started it.
    fn begin_load(&mut self, wait: LoadWait, status: &str) -> u64 {
        self.work.load_generation = self.work.load_generation.saturating_add(1);
        self.work.load_wait = wait;
        self.work.load_status = status.to_owned();
        self.work.load_generation
    }

    fn sync_settings(&mut self) {
        if self.rename_dirty {
            return;
        }
        if let Some(controller) = self.controller.as_ref() {
            self.rename_title = controller.state().title.clone();
            self.rename_path = controller.state().path.clone();
        }
    }

    /// Populate the property form from a selection captured with the note load.
    fn load_property_form_from(
        &mut self,
        selection: Result<mneme_desktop::model::Selection, String>,
    ) {
        self.property_selection = None;
        self.property_read_only = false;
        self.property_dirty = false;
        self.property_stale = false;
        self.property_name.clear();
        self.property_value.clear();
        let control = self.controller.as_ref().and_then(|controller| {
            let state = controller.state();
            bound_entity(state).and_then(|entity| {
                entity
                    .editable_properties
                    .iter()
                    .find(|property| property.editable)
                    .or_else(|| entity.editable_properties.first())
                    .cloned()
            })
        });
        match selection {
            Ok(selection) => self.property_selection = Some(selection),
            Err(error) => self.settings_message = error,
        }
        if let Some(control) = control {
            self.property_name = control.name;
            self.property_value = property_input_text(&control.value);
            self.property_read_only = !control.editable;
        }
    }

    fn refresh_preview(&mut self) {
        let Some(controller) = self.controller.as_ref() else {
            self.preview.clear();
            self.preview_parts.clear();
            self.preview_source.clear();
            self.preview_limited = false;
            self.embeds.clear();
            self.headings.clear();
            self.note_properties.clear();
            self.views.clear();
            return;
        };
        let source = controller.draft_source();
        let format = mneme_notes::Format::of_path(&controller.state().path);
        if source.len() > mneme_desktop::preview::PREVIEW_SOURCE_LIMIT {
            self.preview.clear();
            self.preview_parts.clear();
            self.preview_source.clear();
            self.preview_limited = true;
            self.embeds.clear();
            self.headings.clear();
            self.note_properties.clear();
            self.views.clear();
            return;
        }
        if !self.preview_limited
            && self.preview_source == source
            && self.preview_format == Some(format)
        {
            // The draft text and its format are unchanged: reuse the parsed
            // blocks instead of re-parsing on every non-edit editor action
            // (DesktopAudit-6).
            return;
        }
        let rendered = mneme_desktop::preview::parse_parts(format, source);
        self.preview = rendered.blocks;
        self.preview_parts = rendered.parts;
        self.headings = mneme_notes::editing::outline::headings(source, format);
        self.note_properties = mneme_notes::vault::properties::of_source(source, format);
        self.preview_format = Some(format);
        self.preview_source.clear();
        self.preview_source.push_str(source);
        self.preview_parses = self.preview_parses.saturating_add(1);
        self.preview_limited = false;
        self.refresh_embeds();
    }

    /// Resolve every embed of the preview through the note index.
    fn refresh_embeds(&mut self) {
        match self.index.as_ref() {
            Some(index) => {
                self.embeds = mneme_desktop::preview::transclusion::of_blocks(index, &self.preview);
                self.views = mneme_desktop::preview::queries::of_blocks(index, &self.preview);
            }
            None => {
                self.embeds.clear();
                self.views.clear();
            }
        }
    }

    /// Whether a cached panel still belongs to the current document view.
    fn panel_is_current(&self, metadata: &mneme_desktop::model::ViewMetadata) -> bool {
        let Some(controller) = self.controller.as_ref() else {
            return false;
        };
        controller.panel_is_current(metadata)
    }
}

/// The projected entities bound to this document, when one is bound.
fn bound_entity(
    state: &mneme_desktop::model::DocumentState,
) -> Option<&mneme_desktop::model::ProjectedEntity> {
    let entity = state.entity?;
    state
        .cached_rows
        .iter()
        .find(|candidate| candidate.canonical == entity)
}

/// The form text for a typed value, without Preserves quoting.
fn property_input_text(value: &mneme_core::Value) -> String {
    match value {
        mneme_core::Value::String(text) => text.clone(),
        mneme_core::Value::Boolean(flag) => flag.to_string(),
        mneme_core::Value::SignedInteger(number) => number.as_bigint().to_string(),
        mneme_core::Value::Double(number) => number.value().to_string(),
        other => mneme_core::text::render(other),
    }
}

/// Parse form text into the control's original scalar type.
///
/// Typing is preserved: a boolean stays a boolean, an integer stays an
/// integer, and an unsupported value is never coerced into a string
/// (DesktopAudit-2).
fn parse_property_text(
    original: &mneme_core::Value,
    text: &str,
) -> Result<mneme_core::Value, String> {
    match original {
        mneme_core::Value::String(_) => Ok(mneme_core::Value::string(text.to_owned())),
        mneme_core::Value::Boolean(_) => match text.trim() {
            "true" => Ok(mneme_core::Value::Boolean(true)),
            "false" => Ok(mneme_core::Value::Boolean(false)),
            _ => Err("boolean property value must be true or false".to_owned()),
        },
        mneme_core::Value::SignedInteger(_) => text
            .trim()
            .parse::<num_bigint::BigInt>()
            .map(mneme_core::Value::integer)
            .map_err(|_| "integer property value is not a decimal integer".to_owned()),
        mneme_core::Value::Double(_) => text
            .trim()
            .parse::<f64>()
            .map(mneme_core::Value::double)
            .map_err(|_| "double property value is not a number".to_owned()),
        mneme_core::Value::ByteString(_)
        | mneme_core::Value::Symbol(_)
        | mneme_core::Value::Record(_)
        | mneme_core::Value::Sequence(_)
        | mneme_core::Value::Set(_)
        | mneme_core::Value::Dictionary(_)
        | mneme_core::Value::Embedded(_) => Err("property value type is not editable".to_owned()),
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum GraphSelection {
    Node(mneme_core::RecordId),
    Edge(mneme_core::RecordId),
}

#[derive(Debug, Clone)]
enum CanvasAction {
    New,
    Open,
    Close,
    Path(String),
    Create,
    Load,
    LoadPath(String),
    Undo,
    AddText,
    AddGroup,
    NoteQuery(String),
    AddNote,
    SelectText(String),
    OpenFile(String),
    Move {
        id: String,
        dx: i64,
        dy: i64,
    },
    Resize {
        id: String,
        width: i64,
        height: i64,
    },
    Connect {
        from: String,
        from_side: mneme_desktop::model::canvas::Side,
        to: String,
        to_side: mneme_desktop::model::canvas::Side,
    },
    TextEdit(iced::widget::text_editor::Action),
}

#[derive(Debug, Clone)]
enum Message {
    NoteFilter(String),
    SidebarScrolled(iced::widget::scrollable::Viewport),
    NewNoteTitle(String),
    ImportPath(String),
    StartImport(mneme_notes::vault::imports::SourceKind),
    ImportGraph,
    CancelImport,
    NewNoteFormat(mneme_notes::Format),
    ClipUrl(String),
    SubmitClip,
    CancelClip,
    ImagePath(String),
    ImageCaption(String),
    AttachImage,
    OpenExport(ExportKind),
    ExportDestination(String),
    ExportSelection(String),
    RunExport,
    CancelExport,
    ExportFinished(Result<String, String>),
    CreateNote,
    OpenNote(mneme_core::RecordId),
    OpenLink(String),
    /// The pointer left one link or note and moved onto another.
    Glance {
        left: Option<navigation::Glance>,
        entered: Option<navigation::Glance>,
    },
    /// The hover card's delay timer.
    GlanceTick(std::time::Instant),
    /// Use a theme file by name, or Mneme's own theme.
    UseTheme(Option<String>),
    LinkMention {
        target: mneme_core::RecordId,
        occurrence: mneme_notes::linking::mentions::Occurrence,
    },
    /// Switch between the rendered view and the whole source.
    ToggleSource,
    SetContextTab(ContextTab),
    HistorySelect(u64),
    HistoryOlder,
    HistoryNewer,
    HistoryReload,
    RestoreHistory,
    ToggleArchived,
    ToggleTheme,
    SearchNotes,
    AddBookmark(mneme_desktop::notes::pins::Target),
    OpenBookmark(usize),
    MoveBookmark {
        position: usize,
        direction: mneme_desktop::notes::pins::MoveDirection,
    },
    RemoveBookmark(usize),
    MoreSearchLines(mneme_core::RecordId),
    SearchResultsPage(bool),
    ReplacementReviewPage(bool),
    OpenSearchLine {
        document: mneme_core::RecordId,
        line: usize,
    },
    ReplacementFind(String),
    ReplacementText(String),
    PreviewReplace,
    CommitReplace,
    CancelReplacePreview,
    NextNote(bool),
    RenameTitle(String),
    RenamePath(String),
    RenameNote,
    ArchiveNote,
    RestoreNote,
    DiscardDraft,
    FindDrafts,
    RecoverDraft(mneme_desktop::model::DraftCandidate),
    RebaseDraft,
    SaveAsCopy,
    Edit(iced::widget::text_editor::Action),
    Editor(editing::EditorMessage),
    Canvas(CanvasAction),
    Navigation(navigation::Action),
    Structured(navigation::Structured),
    Syncing(navigation::Syncing),
    Zoom(ZoomChange),
    /// The window's logical size at the current zoom changed.
    WindowResized(iced::Size),
    /// A file was dropped on the window.
    FileDropped(std::path::PathBuf),
    Save,
    Refresh,
    Revalidate,
    Keyboard(iced::keyboard::Event),
    Focus(FocusTarget),
    FocusNext(bool),
    Escape,
    ReturnToResult,
    GraphFilter(String),
    GraphNextNode,
    GraphPrevNode,
    InspectSelectedResult,
    ShowMoreGraphDetail,
    ShowMoreCheckpoints,
    ShowMoreBacklinks,
    CommitForm,
    TableNextCell,
    TablePrevCell,
    PropertyName(String),
    PropertyValue(String),
    CommitProperty,
    ClearBinding,
    TableFilter(String),
    ApplyTableFilter,
    TableSort(String),
    TablePrev,
    TableNext,
    TableCell {
        row: mneme_core::RecordId,
        column: String,
    },
    TableValue(String),
    CommitTableCell,
    GraphNode(mneme_core::RecordId),
    GraphEdge(mneme_core::RecordId),
    InspectClaim(mneme_core::RecordId),
    InspectEvidence(mneme_core::RecordId),
    InspectCheckpoint(mneme_core::RecordId),
    RecallQuery(String),
    RunRecall,
    CancelRecall,
    RecallFinished {
        query_id: u64,
        query: String,
        result: Box<Result<mneme_recall::Response, String>>,
    },
    AssistantOpen,
    AssistantQuery(String),
    AssistantAsk,
    AssistantSummarize,
    AssistantDraftSelection,
    AssistantCancel,
    AssistantInsert,
    AssistantDiscard,
    AssistantOpenSource(mneme_core::RecordId),
    AssistantFinished {
        run_id: u64,
        result: Box<Result<mneme_desktop::notes::workers::assistant::Output, String>>,
    },
    Booted {
        result: Delivery<BootResult>,
    },
    NoteLoaded {
        result: Delivery<NoteLoadResult>,
        announcement: NoteAnnouncement,
    },
    PanelsLoaded {
        result: Delivery<PanelLoadResult>,
    },
    ReadFinished {
        result: Delivery<reads::ReadResult>,
    },
    CommandFinished {
        result: Delivery<commands::CommandResult>,
    },
    ProposalRationale(String),
    AcceptProposal,
    RejectProposal,
}

fn shortcut_for(event: &iced::keyboard::Event) -> Option<Message> {
    let iced::keyboard::Event::KeyPressed { key, modifiers, .. } = event else {
        return None;
    };
    let key = key.as_ref();
    if modifiers.control() && modifiers.alt() {
        if matches!(key, iced::keyboard::Key::Character(character) if character.eq_ignore_ascii_case("d"))
        {
            return Some(Message::Navigation(navigation::Action::OpenToday));
        }
        if key == iced::keyboard::Key::Named(iced::keyboard::key::Named::ArrowLeft) {
            return Some(Message::Navigation(navigation::Action::Back));
        }
        if key == iced::keyboard::Key::Named(iced::keyboard::key::Named::ArrowRight) {
            return Some(Message::Navigation(navigation::Action::Forward));
        }
    }
    if modifiers.alt() && key == iced::keyboard::Key::Named(iced::keyboard::key::Named::ArrowLeft) {
        return Some(Message::ReturnToResult);
    }
    if modifiers.alt() && key == iced::keyboard::Key::Named(iced::keyboard::key::Named::ArrowDown) {
        return Some(Message::NextNote(true));
    }
    if modifiers.alt() && key == iced::keyboard::Key::Named(iced::keyboard::key::Named::ArrowUp) {
        return Some(Message::NextNote(false));
    }
    if modifiers.alt() {
        if key == iced::keyboard::Key::Named(iced::keyboard::key::Named::Enter) {
            return Some(Message::InspectSelectedResult);
        }
        if let iced::keyboard::Key::Character(character) = key {
            match character.to_lowercase().as_str() {
                "1" => return Some(Message::SetContextTab(ContextTab::Links)),
                "2" => return Some(Message::SetContextTab(ContextTab::Properties)),
                "3" => return Some(Message::SetContextTab(ContextTab::Engine)),
                "4" => return Some(Message::SetContextTab(ContextTab::Outline)),
                "5" => return Some(Message::SetContextTab(ContextTab::Assistant)),
                "6" => return Some(Message::SetContextTab(ContextTab::History)),
                "a" => return Some(Message::AcceptProposal),
                "r" => return Some(Message::RejectProposal),
                "j" => return Some(Message::GraphNextNode),
                "k" => return Some(Message::GraphPrevNode),
                "n" => return Some(Message::TableNext),
                "p" => return Some(Message::TablePrev),
                "c" => return Some(Message::TableNextCell),
                "v" => return Some(Message::TablePrevCell),
                _ => {}
            }
        }
    }
    if key == iced::keyboard::Key::Named(iced::keyboard::key::Named::Escape) {
        return Some(Message::Escape);
    }
    if modifiers.control()
        && modifiers.shift()
        && key == iced::keyboard::Key::Named(iced::keyboard::key::Named::Enter)
    {
        return Some(Message::CommitForm);
    }
    if modifiers.control() {
        if key == iced::keyboard::Key::Named(iced::keyboard::key::Named::Enter) {
            return Some(Message::RunRecall);
        }
        if key == iced::keyboard::Key::Named(iced::keyboard::key::Named::Tab) {
            return Some(Message::FocusNext(!modifiers.shift()));
        }
        if let iced::keyboard::Key::Character(character) = key {
            return control_shortcut(&character.to_lowercase(), *modifiers);
        }
    }
    None
}

/// A change of the interface zoom.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ZoomChange {
    In,
    Out,
    Reset,
}

/// Zoom the interface in, out or back to 100%. Zooming in stops where the
/// window would no longer hold the narrowest supported layout.
fn change_zoom(state: &mut State, change: ZoomChange) {
    let zoom = match change {
        ZoomChange::In => state.zoom.larger(),
        ZoomChange::Out => state.zoom.smaller(),
        ZoomChange::Reset => mneme_desktop::design::Zoom::unscaled(),
    };
    let is_too_large = change == ZoomChange::In
        && state
            .unzoomed_window
            .is_some_and(|window| !zoom.fits(window.width, window.height));
    if is_too_large {
        state.message = format!(
            "zoom {}%: enlarge the window to zoom further",
            state.zoom.percent()
        );
        return;
    }
    state.zoom = zoom;
    state.message = format!("zoom {}%", state.zoom.percent());
}

/// The shortcut Ctrl and one character mean, with or without Shift.
fn control_shortcut(character: &str, modifiers: iced::keyboard::Modifiers) -> Option<Message> {
    match (character, modifiers.shift()) {
        ("=" | "+", _) => Some(Message::Zoom(ZoomChange::In)),
        ("-" | "_", _) => Some(Message::Zoom(ZoomChange::Out)),
        ("0", _) => Some(Message::Zoom(ZoomChange::Reset)),
        ("s", false) => Some(Message::Save),
        ("r", true) => Some(Message::Refresh),
        ("z", true) | ("y", _) => Some(Message::Editor(editing::EditorMessage::Redo)),
        ("z", false) => Some(Message::Editor(editing::EditorMessage::Undo)),
        ("f", _) => Some(Message::Editor(editing::EditorMessage::OpenFind)),
        ("p", false) => Some(Message::Focus(FocusTarget::NoteFilter)),
        ("p", true) | ("k", _) => Some(Message::Navigation(navigation::Action::OpenPalette)),
        ("o", _) => Some(Message::Navigation(navigation::Action::OpenSwitcher)),
        ("w", _) => Some(Message::Navigation(navigation::Action::CloseActiveTab)),
        ("n", _) => Some(Message::Focus(FocusTarget::NewNote)),
        ("e", _) => Some(Message::ToggleSource),
        ("1", _) => Some(Message::Focus(FocusTarget::Editor)),
        ("2", _) => Some(Message::Focus(FocusTarget::PropertyName)),
        ("3", _) => Some(Message::Focus(FocusTarget::PropertyValue)),
        ("4", _) => Some(Message::Focus(FocusTarget::TableFilter)),
        ("5", _) => Some(Message::Focus(FocusTarget::GraphFilter)),
        ("6", _) => Some(Message::Focus(FocusTarget::RecallQuery)),
        ("7", _) => Some(Message::Focus(FocusTarget::AssistantQuery)),
        _ => None,
    }
}

fn shortcut_for_keymap(
    event: &iced::keyboard::Event,
    keymap: &mneme_desktop::keys::Keymap,
    is_vim_normal: bool,
) -> Option<Message> {
    if is_vim_normal && is_control_r(event) {
        return Some(Message::Editor(editing::EditorMessage::Redo));
    }
    if let Some(command) = keymap.command_for(event) {
        return shortcut_message(command);
    }
    if keymap.is_suppressed(event) {
        return None;
    }
    shortcut_for(event)
}

fn is_control_r(event: &iced::keyboard::Event) -> bool {
    let iced::keyboard::Event::KeyPressed { key, modifiers, .. } = event else {
        return false;
    };
    modifiers.control()
        && !modifiers.alt()
        && !modifiers.shift()
        && key.as_ref() == iced::keyboard::Key::Character("r")
}

fn is_escape_key(event: &iced::keyboard::Event) -> bool {
    matches!(
        event,
        iced::keyboard::Event::KeyPressed {
            key: iced::keyboard::Key::Named(iced::keyboard::key::Named::Escape),
            ..
        }
    )
}

fn shortcut_message(command: &str) -> Option<Message> {
    match command {
        "back" => Some(Message::Navigation(navigation::Action::Back)),
        "forward" => Some(Message::Navigation(navigation::Action::Forward)),
        "open_today" => Some(Message::Navigation(navigation::Action::OpenToday)),
        "return_to_result" => Some(Message::ReturnToResult),
        "next_note" => Some(Message::NextNote(true)),
        "previous_note" => Some(Message::NextNote(false)),
        "inspect_selected_result" => Some(Message::InspectSelectedResult),
        "context_links" => Some(Message::SetContextTab(ContextTab::Links)),
        "context_properties" => Some(Message::SetContextTab(ContextTab::Properties)),
        "context_engine" => Some(Message::SetContextTab(ContextTab::Engine)),
        "context_outline" => Some(Message::SetContextTab(ContextTab::Outline)),
        "context_assistant" => Some(Message::SetContextTab(ContextTab::Assistant)),
        "context_history" => Some(Message::SetContextTab(ContextTab::History)),
        "accept_proposal" => Some(Message::AcceptProposal),
        "reject_proposal" => Some(Message::RejectProposal),
        "graph_next" => Some(Message::GraphNextNode),
        "graph_previous" => Some(Message::GraphPrevNode),
        "table_next" => Some(Message::TableNext),
        "table_previous" => Some(Message::TablePrev),
        "table_next_cell" => Some(Message::TableNextCell),
        "table_previous_cell" => Some(Message::TablePrevCell),
        "escape" => Some(Message::Escape),
        "commit_form" => Some(Message::CommitForm),
        "run_recall" => Some(Message::RunRecall),
        "focus_next" => Some(Message::FocusNext(true)),
        "focus_previous" => Some(Message::FocusNext(false)),
        "zoom_in" => Some(Message::Zoom(ZoomChange::In)),
        "zoom_out" => Some(Message::Zoom(ZoomChange::Out)),
        "zoom_reset" => Some(Message::Zoom(ZoomChange::Reset)),
        "save" => Some(Message::Save),
        "refresh" => Some(Message::Refresh),
        "redo" => Some(Message::Editor(editing::EditorMessage::Redo)),
        "undo" => Some(Message::Editor(editing::EditorMessage::Undo)),
        "find" => Some(Message::Editor(editing::EditorMessage::OpenFind)),
        "filter_notes" => Some(Message::Focus(FocusTarget::NoteFilter)),
        "open_palette" => Some(Message::Navigation(navigation::Action::OpenPalette)),
        "open_switcher" => Some(Message::Navigation(navigation::Action::OpenSwitcher)),
        "close_tab" => Some(Message::Navigation(navigation::Action::CloseActiveTab)),
        "new_note" => Some(Message::Focus(FocusTarget::NewNote)),
        "toggle_source" => Some(Message::ToggleSource),
        "focus_editor" => Some(Message::Focus(FocusTarget::Editor)),
        "focus_property_name" => Some(Message::Focus(FocusTarget::PropertyName)),
        "focus_property_value" => Some(Message::Focus(FocusTarget::PropertyValue)),
        "focus_table_filter" => Some(Message::Focus(FocusTarget::TableFilter)),
        "focus_graph_filter" => Some(Message::Focus(FocusTarget::GraphFilter)),
        "focus_recall_query" => Some(Message::Focus(FocusTarget::RecallQuery)),
        "focus_assistant_query" => Some(Message::Focus(FocusTarget::AssistantQuery)),
        _ => None,
    }
}

/// Owned inputs for one note load that runs off the UI thread.
struct NoteLoad {
    generation: u64,
    vault: mneme_desktop::notes::Vault,
    document: mneme_core::RecordId,
    panels: EnginePanels,
    table: mneme_desktop::model::TableQuery,
    checkpoint: Option<mneme_core::RecordId>,
}

/// Whether a load also reads the engine panels: the table, graph and
/// checkpoints the Engine tab shows. Each is a read of the whole snapshot, so
/// they are read only while that tab is visible.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum EnginePanels {
    Read,
    Deferred,
}

/// One note and every panel the shell shows for it, owned and `Send`.
struct LoadedNote {
    controller: mneme_desktop::model::WorkspaceController,
    selection: Result<mneme_desktop::model::Selection, String>,
    panels: PanelData,
}

/// Outcome of one note load.
struct NoteLoadResult {
    generation: u64,
    note: Result<LoadedNote, String>,
}

/// Owned inputs for one panel and link reload that runs off the UI thread.
struct PanelLoad {
    generation: u64,
    scope: PanelScope,
    reader: mneme_desktop::model::ViewReader,
    document: mneme_core::RecordId,
    entity: Option<mneme_core::RecordId>,
    table: mneme_desktop::model::TableQuery,
    checkpoint: Option<mneme_core::RecordId>,
}

/// One bounded panel read; `None` marks a panel this reload did not read.
///
/// Links are not a panel read: they come from the note index, which one
/// catalog read builds for every note at once.
struct PanelData {
    scope: PanelScope,
    table: Option<Result<mneme_desktop::model::TablePage, String>>,
    graph: Option<Result<Option<mneme_desktop::model::GraphPage>, String>>,
    checkpoints: Option<CheckpointData>,
}

/// Checkpoint summaries and the re-inspection of the selected checkpoint.
struct CheckpointData {
    summaries: Result<Vec<mneme_desktop::model::CheckpointSummary>, String>,
    selected: Option<Result<mneme_desktop::model::CheckpointInspection, String>>,
}

/// Outcome of one panel reload.
struct PanelLoadResult {
    generation: u64,
    document: mneme_core::RecordId,
    panels: PanelData,
}

/// Text a completed note load reports, chosen by the initiating handler.
#[derive(Clone, Debug)]
struct NoteAnnouncement {
    /// Header message; a title announcement is used when this is `None`.
    message: Option<String>,
    /// Note-settings message; the settings area is cleared when this is `None`.
    settings: Option<String>,
    /// Clause appended to the header message, such as the recovery report.
    suffix: Option<String>,
    /// Whether the initiating handler moves focus to the source editor.
    ///
    /// Only an action the user took focuses the editor: the startup load and a
    /// draft reconciliation leave the focus status alone.
    is_focus_requested: bool,
}

/// The announcement a note the user opened reports: title, no settings, focus.
fn open_announcement() -> NoteAnnouncement {
    NoteAnnouncement {
        message: None,
        settings: None,
        suffix: None,
        is_focus_requested: true,
    }
}

/// A one-shot cell that lets a `Clone` message deliver an owned result once.
///
/// iced requires every message to be `Clone`, but a completed storage read is
/// owned data that must reach the shell exactly once: a clone shares the cell,
/// so whichever copy is processed first takes the value and every later copy
/// takes `None` and does nothing (DesktopAudit-10).
struct Delivery<T>(std::sync::Arc<std::sync::Mutex<Option<T>>>);

impl<T> Delivery<T> {
    fn new(value: T) -> Self {
        Delivery(std::sync::Arc::new(std::sync::Mutex::new(Some(value))))
    }

    /// Take the delivered value, if no clone of this message took it already.
    ///
    /// A poisoned lock means another clone panicked while holding it; the value
    /// is then unavailable rather than replayed.
    fn take(&self) -> Option<T> {
        let Ok(mut slot) = self.0.lock() else {
            return None;
        };
        slot.take()
    }
}

impl<T> Clone for Delivery<T> {
    fn clone(&self) -> Self {
        Delivery(self.0.clone())
    }
}

impl<T> std::fmt::Debug for Delivery<T> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let Ok(slot) = self.0.lock() else {
            return formatter.write_str("Delivery { poisoned }");
        };
        formatter
            .debug_struct("Delivery")
            .field("is_pending", &slot.is_some())
            .finish()
    }
}

/// The table request the shell would send for one filter, sort and page.
fn table_query(
    filter: &str,
    sort: Option<mneme_desktop::model::TableSort>,
    offset: usize,
    limit: usize,
) -> mneme_desktop::model::TableQuery {
    let filter = if filter.trim().is_empty() {
        None
    } else {
        Some(mneme_desktop::model::TableFilter {
            text: filter.to_owned(),
        })
    };
    mneme_desktop::model::TableQuery {
        offset,
        limit,
        filter,
        sort,
    }
}

/// The bounded graph query for one entity root.
fn graph_query(root: mneme_core::RecordId) -> mneme_desktop::model::GraphQuery {
    mneme_desktop::model::GraphQuery::new(
        root,
        mneme_desktop::model::GRAPH_DEFAULT_NODES,
        mneme_desktop::model::GRAPH_DEFAULT_EDGES,
        mneme_desktop::model::GRAPH_DEFAULT_DEPTH,
    )
}

/// Capture the projection selection for the document's bound entity from the
/// rows the open document was loaded with, without reading another snapshot.
fn capture_selection_from(
    controller: &mneme_desktop::model::WorkspaceController,
) -> Result<mneme_desktop::model::Selection, String> {
    let loaded = controller.state();
    let entity = loaded
        .cached_rows
        .iter()
        .find(|entity| Some(entity.canonical) == loaded.entity)
        .ok_or_else(|| "document has no bound entity".to_owned())?;
    Ok(mneme_desktop::model::Selection {
        projection: entity.projection.clone(),
        canonical: entity.canonical,
        revision: loaded.revision,
        generation: loaded.generation,
    })
}

/// The workspace the window opened at startup and its first note index.
struct Opened {
    vault: mneme_desktop::notes::Vault,
    index: Result<mneme_notes::vault::NoteIndex, String>,
}

/// Outcome of opening the workspace at startup.
struct BootResult {
    root: std::path::PathBuf,
    /// The note named on the command line, if any.
    requested: Option<mneme_core::RecordId>,
    /// Whether no ledger existed before this start.
    was_missing: bool,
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
fn boot(config: Config) -> BootResult {
    let is_folder = config.is_folder;
    let settings = config.settings.clone();
    let root = config.workspace;
    let canvas_directory = if is_folder {
        Some(root.clone())
    } else {
        settings.as_deref().map(|directory| {
            mneme_desktop::model::canvas::Store::workspace_directory(directory, &root)
        })
    };
    let ledger = if config.is_folder {
        root.join(mneme_store::FOLDER_WORKSPACE_DIRECTORY)
    } else {
        root.clone()
    };
    let was_missing = !ledger.join(mneme_store::LEDGER_FILE).exists();
    let vault = if is_folder {
        mneme_desktop::notes::Vault::ensure_folder(&root, DESKTOP_ACTOR, config.scope)
    } else {
        mneme_desktop::notes::Vault::ensure(&root, DESKTOP_ACTOR, config.scope)
    };
    let mut synced = None;
    let mut prefs = None;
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
        Opened { vault, index }
    });
    BootResult {
        root,
        requested: config.document,
        was_missing,
        opened,
        synced,
        prefs,
    }
}

/// Adopt the opened workspace and load the first note.
fn apply_boot(state: &mut State, result: BootResult) -> iced::Task<Message> {
    let root = result.root;
    let Opened { vault, index } = match result.opened {
        Ok(opened) => opened,
        Err(error) => {
            state.message = format!("workspace {}: {error}", root.display());
            return iced::Task::none();
        }
    };
    adopt_vault_paths(state, &vault);
    state.message.clear();
    state.vault_created = result.was_missing;
    state.recovery = vault.recovery().map(str::to_owned);

    let synced = result
        .synced
        .map(|synced| apply_folder_report(state, synced));
    if let Some(Some(summary)) = synced.as_ref() {
        state.folder_status = summary.clone();
    }
    let settings_problem = adopt_prefs(state, result.prefs);
    let spell_problem = recall_spelling(state);
    state.vault = Some(vault);
    let inbox = reads::apply_notes(state, index);
    let first = state
        .notes
        .iter()
        .find(|note| !mneme_notes::vault::templates::is_path(&note.path))
        .map(|note| note.document);
    let has_note = first.is_some();
    let Some(document) = result.requested.or(first) else {
        apply_empty_boot(
            state,
            &root,
            result.was_missing,
            has_note,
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
    let announcement = NoteAnnouncement {
        message: None,
        settings: None,
        suffix: (!suffix.is_empty()).then_some(suffix),
        is_focus_requested: false,
    };
    iced::Task::batch([begin_note_load(state, document, announcement), inbox])
}

fn adopt_vault_paths(state: &mut State, vault: &mneme_desktop::notes::Vault) {
    state.canvas.directory = vault.canvas_directory().map(std::path::Path::to_path_buf);
    adopt_folder(state, vault);
}

struct StartupMessages {
    synced: Option<String>,
    settings_problem: Option<String>,
    spell_problem: Option<String>,
}

/// Report a boot that opened no note: why, plus every startup message.
fn apply_empty_boot(
    state: &mut State,
    root: &std::path::Path,
    was_missing: bool,
    has_note: bool,
    messages: StartupMessages,
) {
    state.message = if was_missing {
        format!("workspace created at {}", root.display())
    } else if !has_note {
        "no notes yet".to_owned()
    } else {
        state.notes_message.clone()
    };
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

/// The settings section that remembers the window between runs.
const WINDOW_SECTION: &str = "window";

/// Maximum directories and dictionary pairs inspected at startup.
const HUNSPELL_DIRECTORY_LIMIT: usize = 16;
const HUNSPELL_CANDIDATE_LIMIT: usize = 64;

/// Search the configured Hunspell directories and read the first usable pair.
#[allow(unknown_lints, ambient_env)] // the OS dictionary search boundary
fn find_hunspell_dictionary() -> (
    Option<std::sync::Arc<mneme_notes::editing::Dictionary>>,
    Option<std::path::PathBuf>,
    Option<String>,
) {
    let mut directories = std::env::var_os("DICPATH")
        .map(|paths| std::env::split_paths(&paths).collect::<Vec<_>>())
        .unwrap_or_default();
    directories.push(std::path::PathBuf::from("/usr/share/hunspell"));
    if let Some(home) = std::env::var_os("HOME").filter(|home| !home.is_empty()) {
        directories.push(std::path::PathBuf::from(home).join(".nix-profile/share/hunspell"));
    }
    directories.push(std::path::PathBuf::from(
        "/run/current-system/sw/share/hunspell",
    ));
    if let Some(user) = std::env::var_os("USER").filter(|user| !user.is_empty()) {
        directories.push(
            std::path::PathBuf::from("/etc/profiles/per-user")
                .join(user)
                .join("share/hunspell"),
        );
    }
    let mut seen = std::collections::BTreeSet::new();
    let mut candidates = 0usize;
    let mut failure = None;
    for directory in directories
        .into_iter()
        .filter(|directory| !directory.as_os_str().is_empty())
        .filter(|directory| seen.insert(directory.clone()))
        .take(HUNSPELL_DIRECTORY_LIMIT)
    {
        let Ok(entries) = std::fs::read_dir(&directory) else {
            continue;
        };
        let mut dictionaries: Vec<std::path::PathBuf> = entries
            .take(4_096)
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .filter(|path| {
                path.extension()
                    .and_then(std::ffi::OsStr::to_str)
                    .is_some_and(|extension| extension.eq_ignore_ascii_case("dic"))
            })
            .collect();
        dictionaries.sort();
        for path in dictionaries {
            if candidates >= HUNSPELL_CANDIDATE_LIMIT {
                break;
            }
            candidates = candidates.saturating_add(1);
            match read_hunspell_pair(&path) {
                Ok(dictionary) => {
                    return (Some(std::sync::Arc::new(dictionary)), Some(path), None);
                }
                Err(error) => failure.get_or_insert(error),
            };
        }
    }
    let message = failure.map_or_else(
        || "no Hunspell .dic/.aff dictionary was found".to_owned(),
        |error| format!("no usable Hunspell dictionary was found: {error}"),
    );
    (None, None, Some(message))
}

fn read_hunspell_pair(
    dictionary_path: &std::path::Path,
) -> Result<mneme_notes::editing::Dictionary, String> {
    let affix_path = dictionary_path.with_extension("aff");
    let affix = read_hunspell_file(&affix_path)?;
    let dictionary = read_hunspell_file(dictionary_path)?;
    mneme_notes::editing::Dictionary::parse_hunspell(&affix, &dictionary)
}

fn read_hunspell_file(path: &std::path::Path) -> Result<String, String> {
    let file = std::fs::File::open(path).map_err(|error| format!("{}: {error}", path.display()))?;
    let metadata = file
        .metadata()
        .map_err(|error| format!("{}: {error}", path.display()))?;
    if metadata.len() > mneme_notes::editing::SPELLING_FILE_LIMIT as u64 {
        return Err(format!(
            "{} exceeds the 4 MiB dictionary file limit",
            path.display()
        ));
    }
    let mut reader =
        std::io::Read::take(file, mneme_notes::editing::SPELLING_FILE_LIMIT as u64 + 1);
    let capacity =
        usize::try_from(metadata.len()).map_err(|error| format!("{}: {error}", path.display()))?;
    let mut bytes = Vec::with_capacity(capacity);
    std::io::Read::read_to_end(&mut reader, &mut bytes)
        .map_err(|error| format!("{}: {error}", path.display()))?;
    if bytes.len() > mneme_notes::editing::SPELLING_FILE_LIMIT {
        return Err(format!(
            "{} exceeds the 4 MiB dictionary file limit",
            path.display()
        ));
    }
    String::from_utf8(bytes).map_err(|error| format!("{}: {error}", path.display()))
}

/// What the window remembers between runs.
#[derive(serde::Serialize, serde::Deserialize)]
struct Remembered {
    zoom_percent: u16,
    is_dark: bool,
    /// `list` or `folders`.
    sidebar: String,
}

/// Apply the zoom, theme and sidebar the window settings remember; a damaged
/// settings file leaves the defaults and is reported once the vault opens.
fn recall_window(state: &mut State, directory: &std::path::Path) {
    match mneme_desktop::notes::prefs::Store::window(directory) {
        Ok(store) => {
            if let Some(remembered) = store.section::<Remembered>(WINDOW_SECTION) {
                if let Some(zoom) = mneme_desktop::design::Zoom::of_percent(remembered.zoom_percent)
                {
                    state.zoom = zoom;
                }
                state.dark = remembered.is_dark;
                state.navigation.sidebar = if remembered.sidebar == "folders" {
                    navigation::SidebarMode::Folders
                } else {
                    navigation::SidebarMode::List
                };
            }
            let shortcuts =
                store.section::<std::collections::BTreeMap<String, String>>("shortcuts");
            let (keymap, diagnostics) = mneme_desktop::keys::Keymap::resolve(
                mneme_desktop::keys::DEFAULT_SHORTCUTS,
                shortcuts.as_ref(),
            );
            state.keymap = keymap;
            state.keymap_problem = diagnostics.join("; ");
            let vim = store
                .section::<mneme_desktop::notes::prefs::Vim>("vim")
                .unwrap_or_default();
            state.editing.vim = if vim.is_enabled {
                state.editing.vim.enable()
            } else {
                state.editing.vim.disable()
            };
            state.window_prefs = Some(store);
        }
        Err(error) => {
            state.window_problem = Some(format!("{error}; the window starts with its defaults"));
        }
    }
}

/// Load the opt-in worker profile without making a missing file an error.
fn load_assistant_settings(state: &mut State, directory: Option<&std::path::Path>) {
    match mneme_desktop::notes::workers::assistant::Settings::load(directory) {
        Ok(settings) => state.assistant_settings = settings,
        Err(error) => state.assistant_config_problem = Some(error),
    }
}

/// Write the zoom, theme and sidebar to the window settings, when there are
/// any; a failed write is reported and the window keeps working.
fn remember_window(state: &mut State) {
    let remembered = Remembered {
        zoom_percent: state.zoom.percent(),
        is_dark: state.dark,
        sidebar: match state.navigation.sidebar {
            // Search results are not kept between runs, so a window left in
            // search mode reopens on the note list.
            navigation::SidebarMode::List | navigation::SidebarMode::Search => "list",
            navigation::SidebarMode::Folders => "folders",
        }
        .to_owned(),
    };
    let Some(store) = state.window_prefs.as_mut() else {
        return;
    };
    let result = store.put(WINDOW_SECTION, &remembered).and_then(|()| {
        store.put(
            "vim",
            &mneme_desktop::notes::prefs::Vim {
                is_enabled: state.editing.vim.is_enabled(),
            },
        )
    });
    if let Err(error) = result {
        state.message = format!("window settings not saved: {error}");
    }
}

fn remember_vim(state: &mut State) -> Option<String> {
    let Some(store) = state.window_prefs.as_mut() else {
        return Some("no window settings store; this change lasts for the session".to_owned());
    };
    store
        .put(
            "vim",
            &mneme_desktop::notes::prefs::Vim {
                is_enabled: state.editing.vim.is_enabled(),
            },
        )
        .err()
        .map(|error| format!("Vim setting not saved: {error}"))
}

/// The settings section that names the theme file a vault uses.
const THEME_SECTION: &str = "theme";
/// Theme files the palette lists at most.
const THEME_LIMIT: usize = 64;

/// The theme file a vault uses, by name.
#[derive(serde::Serialize, serde::Deserialize)]
struct ChosenTheme {
    name: String,
}

/// The window's theme: the vault's theme file's palette for the mode, or
/// Mneme's own.
fn window_theme(state: &State) -> iced::Theme {
    let mode = if state.dark {
        mneme_desktop::design::ThemeMode::Dark
    } else {
        mneme_desktop::design::ThemeMode::Light
    };
    match state.custom_theme.as_ref() {
        Some(palettes) => palettes.theme(mode),
        None => mneme_desktop::design::theme(mode),
    }
}

/// List the theme files in the configuration directory's `themes` folder,
/// by name, for the palette.
fn scan_themes(state: &mut State) {
    let found = state
        .settings_dir
        .as_ref()
        .and_then(|directory| std::fs::read_dir(directory.join("themes")).ok())
        .map(|entries| {
            let mut names: Vec<String> = entries
                .filter_map(Result::ok)
                .filter_map(|entry| {
                    let path = entry.path();
                    let is_theme = path
                        .extension()
                        .is_some_and(|extension| extension == "json");
                    is_theme
                        .then(|| path.file_stem()?.to_str().map(str::to_owned))
                        .flatten()
                })
                .take(THEME_LIMIT)
                .collect();
            names.sort();
            names
        });
    state.themes_found = found.unwrap_or_default();
}

/// Read and check the theme file `name` from the configuration directory.
fn load_theme(state: &State, name: &str) -> Result<mneme_desktop::design::Palettes, String> {
    if name.is_empty() || name.contains(['/', '\\']) || name.starts_with('.') {
        return Err(format!("{name:?} is not a theme file name"));
    }
    let directory = state
        .settings_dir
        .as_ref()
        .ok_or_else(|| "there is no configuration directory for theme files".to_owned())?;
    let path = directory.join("themes").join(format!("{name}.json"));
    let text = std::fs::read_to_string(&path)
        .map_err(|error| format!("theme {}: {error}", path.display()))?;
    mneme_desktop::design::Palettes::parse(&text)
        .map_err(|error| format!("theme {name} refused: {error}"))
}

/// Use the theme file `name`, or Mneme's own theme, for this vault, and keep
/// the choice in the vault's settings. A refused file leaves the theme as it
/// was.
fn use_theme(state: &mut State, name: Option<String>) -> iced::Task<Message> {
    let chosen = match name {
        Some(name) => match load_theme(state, &name) {
            Ok(palettes) => {
                state.custom_theme = Some(palettes);
                state.message = format!("using the theme {name}");
                Some(ChosenTheme { name })
            }
            Err(error) => {
                state.message = error;
                return iced::Task::none();
            }
        },
        None => {
            state.custom_theme = None;
            state.message = "using Mneme's theme".to_owned();
            None
        }
    };
    if let Some(store) = state.prefs.as_mut()
        && let Err(error) = store.put(THEME_SECTION, &chosen)
    {
        state.message = format!("theme not kept: {error}");
    }
    iced::Task::none()
}

/// Use the theme file the vault's settings name, or return why it was not.
fn recall_theme(state: &mut State) -> Option<String> {
    let chosen = state
        .prefs
        .as_ref()
        .and_then(|store| store.section::<Option<ChosenTheme>>(THEME_SECTION))
        .flatten()?;
    match load_theme(state, &chosen.name) {
        Ok(palettes) => {
            state.custom_theme = Some(palettes);
            None
        }
        Err(error) => Some(format!("{error}; using Mneme's theme")),
    }
}

/// Note a folder vault's folder name and start its scan from nothing.
fn adopt_folder(state: &mut State, vault: &mneme_desktop::notes::Vault) {
    if let Some(folder) = vault.folder() {
        state.folder_scan = Some(mneme_desktop::notes::folder::Scan::empty());
        state.folder_name = folder
            .file_name()
            .map(|name| name.to_string_lossy().into_owned());
    }
}

/// Keep the vault's settings store, and return why it, one of its sections
/// or the window's settings could not be read.
fn adopt_prefs(
    state: &mut State,
    prefs: Option<Result<mneme_desktop::notes::prefs::Store, String>>,
) -> Option<String> {
    state.daily_settings = mneme_desktop::notes::daily::Settings {
        folder: "journal".to_owned(),
        date_format: "YYYY-MM-DD".to_owned(),
    };
    let vault_problem = match prefs {
        Some(Ok(store)) => {
            let daily_problem = recall_daily(state, &store);
            state.bookmarks = store
                .section::<Vec<mneme_desktop::notes::pins::Target>>("bookmarks")
                .unwrap_or_default();
            state.prefs = Some(store);
            navigation::recall_graph(state);
            [daily_problem, recall_theme(state)]
                .into_iter()
                .flatten()
                .reduce(|first, second| format!("{first} · {second}"))
        }
        Some(Err(error)) => Some(format!("{error}; settings are kept for this session only")),
        None => None,
    };
    [vault_problem, state.window_problem.take()]
        .into_iter()
        .flatten()
        .reduce(|first, second| format!("{first} · {second}"))
}

/// Use the daily-note settings `store` keeps, or say why they are not used.
fn recall_daily(state: &mut State, store: &mneme_desktop::notes::prefs::Store) -> Option<String> {
    let saved = store.section::<mneme_desktop::notes::daily::Settings>("daily");
    let has_invalid = saved.as_ref().is_some_and(|settings| !settings.is_valid());
    if let Some(settings) = saved.filter(mneme_desktop::notes::daily::Settings::is_valid) {
        state.daily_settings = settings;
    }
    has_invalid.then(|| "saved daily-note settings were invalid; defaults are in use".to_owned())
}

/// Load the vault's spell setting and keep its user list bounded.
fn recall_spelling(state: &mut State) -> Option<String> {
    state.spelling = state
        .prefs
        .as_ref()
        .and_then(|store| store.section::<mneme_desktop::notes::prefs::Spelling>("spelling"))
        .unwrap_or_default();
    let mut seen = std::collections::BTreeSet::new();
    state.spelling.words = state
        .spelling
        .words
        .iter()
        .take(mneme_notes::editing::SPELLING_USER_WORD_LIMIT)
        .filter(|word| {
            !word.is_empty()
                && word.len() <= mneme_notes::editing::SPELLING_WORD_BYTES
                && word.chars().all(|character| {
                    character.is_alphanumeric() || matches!(character, '\'' | '’' | '-')
                })
                && seen.insert(word.to_lowercase())
        })
        .cloned()
        .collect();
    state.spelling_words = std::sync::Arc::new(state.spelling.words.clone());
    if state.spelling.is_enabled && state.dictionary.is_none() {
        state.spelling.is_enabled = false;
        let save_error = state
            .prefs
            .as_mut()
            .and_then(|store| store.put("spelling", &state.spelling).err());
        return Some(save_error.map_or_else(
            || "spellcheck unavailable: no Hunspell dictionary found; it remains off".to_owned(),
            |error| format!("spellcheck unavailable: {error}; it remains off for this session"),
        ));
    }
    state.dictionary_problem.clone()
}

/// Keep a folder sync's walk for the next sync and return its status line,
/// if it changed or found anything.
fn apply_folder_report(
    state: &mut State,
    synced: Result<mneme_desktop::notes::folder::Report, String>,
) -> Option<String> {
    match synced {
        Ok(report) => {
            let summary = report.summary();
            if state.compared_copy.as_ref().is_some_and(|copy| {
                !report
                    .conflicts
                    .iter()
                    .any(|item| item.conflict.copy == *copy)
            }) {
                state.compared_copy = None;
            }
            state.conflicts = report.conflicts;
            state.folder_scan = Some(report.scan);
            summary
        }
        Err(error) => Some(format!("folder not synced: {error}")),
    }
}

/// Read one note, its links and every panel. This runs off the UI thread.
fn load_note(input: NoteLoad) -> NoteLoadResult {
    let controller = match input.vault.open_note(input.document) {
        Ok(controller) => controller,
        Err(error) => {
            return NoteLoadResult {
                generation: input.generation,
                note: Err(error.to_string()),
            };
        }
    };
    let selection = capture_selection_from(&controller);
    let panels = match input.panels {
        EnginePanels::Read => read_panels(&PanelLoad {
            generation: input.generation,
            scope: PanelScope::All,
            reader: controller.reader(),
            document: input.document,
            entity: controller.state().entity,
            table: input.table,
            checkpoint: input.checkpoint,
        }),
        EnginePanels::Deferred => PanelData {
            scope: PanelScope::All,
            table: None,
            graph: None,
            checkpoints: None,
        },
    };
    NoteLoadResult {
        generation: input.generation,
        note: Ok(LoadedNote {
            controller,
            selection,
            panels,
        }),
    }
}

/// Read the panels one table, graph or commit change invalidated.
fn load_panels(input: PanelLoad) -> PanelLoadResult {
    PanelLoadResult {
        generation: input.generation,
        document: input.document,
        panels: read_panels(&input),
    }
}

/// Read the panels `input` names, keeping the reads the shell renders.
fn read_panels(input: &PanelLoad) -> PanelData {
    let table = input
        .reader
        .table(&input.table)
        .map_err(|error| error.to_string());
    match input.scope {
        PanelScope::Table => PanelData {
            scope: input.scope,
            table: Some(table),
            graph: None,
            checkpoints: None,
        },
        PanelScope::All => PanelData {
            scope: input.scope,
            table: Some(table),
            graph: Some(match input.entity {
                Some(root) => input
                    .reader
                    .graph(&graph_query(root))
                    .map(Some)
                    .map_err(|error| error.to_string()),
                None => Ok(None),
            }),
            checkpoints: Some(CheckpointData {
                summaries: input
                    .reader
                    .checkpoints()
                    .map_err(|error| error.to_string()),
                selected: input.checkpoint.map(|checkpoint| {
                    input
                        .reader
                        .checkpoint_inspector(checkpoint)
                        .map_err(|error| error.to_string())
                }),
            }),
        },
    }
}

/// Replace the editor buffer only when its text actually changes.
///
/// Rebuilding the `Content` moves the cursor to the start of the document, so
/// a background refresh that finds the same text must leave the buffer alone
/// (DesktopAudit-11).
fn replace_editor_text(editor: &mut iced::widget::text_editor::Content, text: &str) {
    if editor.text() != text {
        *editor = iced::widget::text_editor::Content::with_text(text);
    }
}

/// Reload the listing, the preview and every panel after a commit.
///
/// The listing and the preview are read in the handler; the links and the
/// table, graph and checkpoint pages are read by the dispatched load.
fn refresh_after_mutation(state: &mut State) -> iced::Task<Message> {
    reads::clear_history(state);
    state.refresh_preview();
    let notes = reads::begin_read(state, reads::ReadKind::Notes, None);
    if matches!(state.work.load_wait, LoadWait::Note(_)) {
        // A note load in flight already carries the panels of the note it will
        // show; dispatching a second read for the outgoing note would supersede
        // it and leave the old note on screen.
        return notes;
    }
    let images = reads::begin_images(state);
    if engine_panels(state) == EnginePanels::Deferred {
        // The engine panels describe an older revision now; the Engine tab
        // reloads them when it is shown. Links follow the index read above.
        state.panels_loaded = false;
        refresh_links(state);
        let history = reload_visible_history(state);
        return iced::Task::batch([notes, images, history]);
    }
    let panels = begin_panel_load(state, PanelScope::All);
    let history = reload_visible_history(state);
    iced::Task::batch([notes, panels, images, history])
}

fn reload_visible_history(state: &mut State) -> iced::Task<Message> {
    if state.context_tab == ContextTab::History && state.controller.is_some() {
        reads::begin_history_page(state, None, true)
    } else {
        iced::Task::none()
    }
}

/// Dispatch one note load, in the background or inline.
fn begin_note_load(
    state: &mut State,
    document: mneme_core::RecordId,
    announcement: NoteAnnouncement,
) -> iced::Task<Message> {
    if state.vault.is_none() {
        state.message = "no workspace is open".to_owned();
        return iced::Task::none();
    }
    if state
        .controller
        .as_ref()
        .is_none_or(|controller| controller.state().document != document)
    {
        state.draft_inventory = None;
        state.draft_inventory_message.clear();
    }
    // Reads for the outgoing note must not repopulate a pane afterwards.
    reads::cancel_all(state);
    state.attachments.cache.clear();
    state.attachments.pending.clear();
    state.attachments.message.clear();
    let generation = state.begin_load(LoadWait::Note(document), LOAD_STATUS_NOTE);
    let Some(input) = note_load_input(state, document, generation) else {
        return iced::Task::none();
    };
    match state.work.dispatch {
        LoadDispatch::Inline => {
            let result = load_note(input);
            apply_note_load(state, result, &announcement)
        }
        LoadDispatch::Background => {
            iced::Task::perform(async move { load_note(input) }, move |result| {
                Message::NoteLoaded {
                    result: Delivery::new(result),
                    announcement,
                }
            })
        }
    }
}

/// The note read the shell would dispatch for its current state.
fn note_load_input(
    state: &State,
    document: mneme_core::RecordId,
    generation: u64,
) -> Option<NoteLoad> {
    Some(NoteLoad {
        generation,
        vault: state.vault.clone()?,
        document,
        panels: engine_panels(state),
        table: table_query(
            &state.table_filter,
            state.table_sort.clone(),
            state.table_offset,
            state.table_limit,
        ),
        checkpoint: state
            .checkpoint
            .as_ref()
            .map(|inspection| inspection.checkpoint),
    })
}

/// Whether loads read the engine panels for the current context tab.
fn engine_panels(state: &State) -> EnginePanels {
    if state.context_tab == ContextTab::Engine {
        EnginePanels::Read
    } else {
        EnginePanels::Deferred
    }
}

/// Dispatch one panel reload, in the background or inline.
fn begin_panel_load(state: &mut State, scope: PanelScope) -> iced::Task<Message> {
    if state.controller.is_none() {
        match scope {
            PanelScope::Table => state.table = None,
            PanelScope::All => {
                state.table = None;
                state.graph = None;
                state.checkpoints.clear();
                state.checkpoint = None;
                state.claim_inspector = None;
                state.claim_message.clear();
            }
        }
        return iced::Task::none();
    }
    let generation = state.begin_load(LoadWait::Panels, LOAD_STATUS_PANELS);
    let Some(input) = panel_load_input(state, scope, generation) else {
        return iced::Task::none();
    };
    match state.work.dispatch {
        LoadDispatch::Inline => {
            let result = load_panels(input);
            apply_panel_load(state, result);
            iced::Task::none()
        }
        LoadDispatch::Background => {
            iced::Task::perform(async move { load_panels(input) }, |result| {
                Message::PanelsLoaded {
                    result: Delivery::new(result),
                }
            })
        }
    }
}

/// The panel read the shell would dispatch for its current state.
fn panel_load_input(state: &State, scope: PanelScope, generation: u64) -> Option<PanelLoad> {
    let controller = state.controller.as_ref()?;
    Some(PanelLoad {
        generation,
        scope,
        reader: controller.reader(),
        document: controller.state().document,
        entity: controller.state().entity,
        table: table_query(
            &state.table_filter,
            state.table_sort.clone(),
            state.table_offset,
            state.table_limit,
        ),
        checkpoint: state
            .checkpoint
            .as_ref()
            .map(|inspection| inspection.checkpoint),
    })
}

/// Read and apply one table page without dispatching it.
///
/// This is the inline table path the shell tests exercise; the running shell
/// dispatches the same read through [`begin_panel_load`] so it stays off the UI
/// thread.
#[cfg(test)]
fn reload_table(state: &mut State) {
    if state.controller.is_none() {
        state.table = None;
        return;
    }
    let generation = state.work.load_generation;
    let Some(input) = panel_load_input(state, PanelScope::Table, generation) else {
        return;
    };
    let result = load_panels(input);
    apply_panel_load(state, result);
}

/// Cancel the newest dispatched read; its result will be dropped.
fn cancel_load(state: &mut State) -> bool {
    if state.work.load_wait == LoadWait::Idle {
        return false;
    }
    state.work.load_generation = state.work.load_generation.saturating_add(1);
    state.work.load_wait = LoadWait::Idle;
    state.work.load_status = "cancelled the running load; its result will be discarded".to_owned();
    true
}

/// Cancel an in-flight panel read, so a newer filter cannot be overwritten.
fn cancel_pending_panels(state: &mut State) -> bool {
    if state.work.load_wait != LoadWait::Panels {
        return false;
    }
    state.work.load_generation = state.work.load_generation.saturating_add(1);
    state.work.load_wait = LoadWait::Idle;
    state.work.load_status.clear();
    true
}

/// Apply one completed note load, unless a newer load superseded it.
fn apply_note_load(
    state: &mut State,
    result: NoteLoadResult,
    announcement: &NoteAnnouncement,
) -> iced::Task<Message> {
    if result.generation != state.work.load_generation {
        // The result is dropped. When a newer load is still running its own
        // status stays on screen; otherwise the drop is reported.
        if state.work.load_wait == LoadWait::Idle {
            state.work.load_status = format!(
                "load {} was superseded and did not change the view",
                result.generation
            );
        }
        return iced::Task::none();
    }
    state.work.load_wait = LoadWait::Idle;
    state.work.load_status.clear();
    let loaded = match result.note {
        Ok(loaded) => loaded,
        Err(error) => {
            // A failed load never clears the note on screen or its draft.
            state.pending_search_line = None;
            state.message = error;
            append_announcement_suffix(state, announcement);
            return reads::begin_images(state);
        }
    };
    apply_loaded_note(state, loaded, announcement)
}

fn apply_loaded_note(
    state: &mut State,
    loaded: LoadedNote,
    announcement: &NoteAnnouncement,
) -> iced::Task<Message> {
    let title = loaded.controller.state().title.clone();
    let opened = loaded.controller.state().document;
    let generation = loaded.controller.state().generation;
    let is_generation_changed = state
        .controller
        .as_ref()
        .is_some_and(|previous| previous.state().generation != generation);
    reads::clear_history(state);
    if is_generation_changed {
        // Every other pane is replaced below. Recall responses are the one
        // cache a note load keeps, and these were read before the erasure
        // generation changed (DesktopAudit-1).
        state.recall = mneme_desktop::model::RecallSession::new();
        state.recall_message = "recall responses cleared: erasure generation changed".to_owned();
    }
    editing::load_source(state, loaded.controller.draft_source());
    clear_attachment_preview(state);
    state.preview_source.clear();
    state.recovery = loaded.controller.state().recovery.clone();
    state.recall_runner = Some(loaded.controller.recall_runner());
    state.controller = Some(loaded.controller);
    reset_note_panels(state);
    state.sync_settings();
    state.load_property_form_from(loaded.selection);
    state.settings_message.clear();
    state.refresh_preview();
    let pending_line = state
        .pending_search_line
        .take()
        .filter(|(document, _)| *document == opened)
        .map(|(_, line)| line);
    if let Some(line) = pending_line {
        let line = line
            .saturating_sub(1)
            .min(state.editor.line_count().saturating_sub(1));
        state.editor.move_to(iced::widget::text_editor::Cursor {
            position: iced::widget::text_editor::Position { line, column: 0 },
            selection: None,
        });
        open_rendered_part(state);
    }
    apply_panels(state, loaded.panels);
    finish_note_load(state, announcement, title, opened, pending_line.is_some())
}

fn finish_note_load(
    state: &mut State,
    announcement: &NoteAnnouncement,
    title: String,
    opened: mneme_core::RecordId,
    is_line_pending: bool,
) -> iced::Task<Message> {
    state.message = announcement
        .message
        .clone()
        .unwrap_or_else(|| format!("opened \"{title}\""));
    append_announcement_suffix(state, announcement);
    navigation::after_note_opened(state, opened);
    if let Some(settings) = announcement.settings.as_deref() {
        state.settings_message = settings.to_owned();
    }
    let mentions = reads::begin_mentions(state);
    if (announcement.is_focus_requested || is_line_pending)
        && state.editing.writing == editing::Writing::Source
    {
        let images = reads::begin_images(state);
        let history = begin_history_if_shown(state);
        return iced::Task::batch([focus_source_editor(state), images, mentions, history]);
    }
    if announcement.is_focus_requested && !is_line_pending {
        // The rendered view opens with every part rendered: nothing has focus.
        state.focus_target = None;
        state.focus_status.clear();
    }
    let images = reads::begin_images(state);
    let history = begin_history_if_shown(state);
    if is_line_pending {
        iced::Task::batch([focus_source_editor(state), images, mentions, history])
    } else {
        iced::Task::batch([images, mentions, history])
    }
}

/// Read the open note's first history page when the History tab is shown.
fn begin_history_if_shown(state: &mut State) -> iced::Task<Message> {
    if state.context_tab == ContextTab::History {
        reads::begin_history_page(state, None, true)
    } else {
        iced::Task::none()
    }
}

/// Clear the panels that belong to the previously open note.
fn reset_note_panels(state: &mut State) {
    state.table = None;
    state.table_selection = None;
    state.table_message.clear();
    state.graph = None;
    state.graph_selection = None;
    state.graph_message.clear();
    state.graph_detail_limit = GRAPH_DETAIL_PAGE;
    state.claim_inspector = None;
    state.claim_message.clear();
    state.proposal_message.clear();
    state.proposal_rationale.clear();
    state.checkpoint = None;
    state.checkpoint_limit = CHECKPOINT_PAGE;
    state.backlink_limit = BACKLINK_PAGE;
    state.search = None;
    state.search_message.clear();
    state.rename_dirty = false;
}

fn clear_attachment_preview(state: &mut State) {
    state.attachments.cache.clear();
    state.attachments.pending.clear();
    state.attachments.message.clear();
}

/// Apply one completed panel reload, unless a newer load superseded it.
fn apply_panel_load(state: &mut State, result: PanelLoadResult) {
    let is_same_document = state
        .controller
        .as_ref()
        .is_some_and(|controller| controller.state().document == result.document);
    if result.generation != state.work.load_generation || !is_same_document {
        if state.work.load_wait == LoadWait::Idle {
            state.work.load_status = format!(
                "panel reload {} was superseded and did not change the view",
                result.generation
            );
        }
        return;
    }
    state.work.load_wait = LoadWait::Idle;
    state.work.load_status.clear();
    apply_panels(state, result.panels);
}

/// Append the announcement's trailer clause to the header message.
fn append_announcement_suffix(state: &mut State, announcement: &NoteAnnouncement) {
    if let Some(suffix) = announcement.suffix.as_deref() {
        state.append_message(suffix);
    }
}

/// Explain a failed save, naming the reconciliation controls when the draft is
/// behind the committed revision (DesktopAudit-5).
fn save_failure_message(
    document: &mneme_desktop::model::DocumentState,
    error: &mneme_desktop::model::UiError,
) -> String {
    if document.draft.is_some() && document.draft_base_is_behind() {
        format!(
            "{error} · the draft is behind revision {}: rebase it, save it as a copy, or discard it",
            document.revision
        )
    } else {
        error.to_string()
    }
}

/// Drop every cached panel that rendered content from an older view.
///
/// Erased content must leave the screen even when the open note still loads:
/// search snippets, recall candidates, link targets, evidence excerpts, the
/// table and the graph all came from the previous generation
/// (DesktopAudit-1, DesktopAudit-15, SnapshotCompleteness-12).
fn invalidate_content_caches(state: &mut State, reason: &str) {
    // A read that started before the invalidation must not repopulate a pane
    // with content from the superseded generation: this covers the note and
    // panel load and every background read.
    cancel_load(state);
    reads::supersede_all(state);
    // The index holds committed source text of the superseded view, as do
    // the conflict comparisons, and the inbox holds its claims.
    state.index = None;
    state.unmerged.clear();
    state.conflicts.clear();
    state.compared_copy = None;
    reads::supersede_inbox(state, reason);
    state.navigation.is_inbox_stale = true;
    state.search = None;
    state.search_message = format!("search results cleared: {reason}");
    state.links = None;
    state.links_message = format!("links cleared: {reason}");
    state.claim_inspector = None;
    state.claim_message = format!("inspector cleared: {reason}");
    state.proposal_message.clear();
    state.panels_loaded = false;
    state.table = None;
    state.table_selection = None;
    state.table_message = format!("table page cleared: {reason}");
    state.graph = None;
    state.graph_selection = None;
    state.graph_message = format!("graph page cleared: {reason}");
    state.checkpoints.clear();
    state.checkpoint = None;
    state.checkpoint_message = format!("checkpoints cleared: {reason}");
    state.preview.clear();
    state.preview_parts.clear();
    state.preview_source.clear();
    state.editing.active_part = None;
    state.attachments.cache.clear();
    state.attachments.pending.clear();
    state.recall = mneme_desktop::model::RecallSession::new();
    state.recall_message = format!("recall responses cleared: {reason}");
}

/// Adopt a controller as the open note's state and say whether it comes from
/// another erasure generation.
///
/// A controller at another generation than the previous one means the cached
/// panes were read before an erasure or authorization change. Whichever path
/// notices first clears them: a command can observe the new generation before
/// the periodic poll does, and the poll then sees no difference
/// (DesktopAudit-1).
fn adopt_controller(
    state: &mut State,
    controller: mneme_desktop::model::WorkspaceController,
) -> bool {
    let generation = controller.state().generation;
    let is_generation_changed = state
        .controller
        .as_ref()
        .is_some_and(|previous| previous.state().generation != generation);
    let is_document_or_scope_changed = state.controller.as_ref().is_some_and(|previous| {
        previous.state().document != controller.state().document
            || previous.state().scope != controller.state().scope
    });
    state.controller = Some(controller);
    if is_generation_changed || is_document_or_scope_changed {
        invalidate_content_caches(state, "document, scope or erasure generation changed");
    }
    is_generation_changed
}

/// Apply one bounded panel read.
fn apply_panels(state: &mut State, panels: PanelData) {
    let is_full_read = panels.scope == PanelScope::All && panels.table.is_some();
    if let Some(table) = panels.table {
        apply_table(state, table);
    }
    if let Some(graph) = panels.graph {
        apply_graph(state, graph);
    }
    if let Some(checkpoints) = panels.checkpoints {
        apply_checkpoints(state, checkpoints);
    }
    if panels.scope == PanelScope::All {
        state.panels_loaded = is_full_read;
        refresh_links(state);
        state.claim_inspector = None;
        state.claim_message.clear();
    }
}

/// Derive the open note's links and backlinks from the note index.
///
/// Links are shown only from an index of exactly the open note's revision,
/// erasure generation and scope; any other index leaves the panel waiting for
/// the catalog read that the same change dispatched.
fn refresh_links(state: &mut State) {
    let Some(document) = state
        .controller
        .as_ref()
        .map(|controller| controller.state())
    else {
        state.links = None;
        state.links_message.clear();
        return;
    };
    let Some(index) = state.index.as_ref() else {
        state.links = None;
        state.links_message = "links load with the note index …".to_owned();
        return;
    };
    let key = index.key();
    if key.revision != document.revision
        || key.generation != document.generation
        || key.scope != document.scope
    {
        state.links = None;
        state.links_message = "updating links for this revision …".to_owned();
        return;
    }
    match index.links(document.document) {
        Some(report) => {
            let mentions = state
                .links
                .as_ref()
                .filter(|links| {
                    links.metadata.revision == key.revision
                        && links.metadata.generation == key.generation
                        && links.metadata.scope == key.scope
                        && links.mentions.target == document.document
                })
                .map(|links| links.mentions.clone());
            let mut links =
                mneme_desktop::notes::NoteLinks::from_report(index, document.document, report);
            if let Some(mentions) = mentions {
                links.mentions = mentions;
            }
            state.links = Some(links);
            state.links_message.clear();
        }
        None => {
            state.links = None;
            state.links_message = "this note is not in the authorized note index".to_owned();
        }
    }
}

/// Apply one table page, keeping a selection that survives on the new page.
fn apply_table(state: &mut State, page: Result<mneme_desktop::model::TablePage, String>) {
    match page {
        Ok(page) => {
            state.table_offset = page.offset;
            state.table_limit = page.limit;
            if let Some((row, column)) = &state.table_selection
                && page.cell(*row, column).is_none()
            {
                state.table_selection = None;
            }
            state.table = Some(page);
        }
        Err(error) => {
            state.table = None;
            state.table_message = error;
        }
    }
}

/// Apply one graph page, keeping a selection that survives on the new page.
fn apply_graph(state: &mut State, page: Result<Option<mneme_desktop::model::GraphPage>, String>) {
    match page {
        Ok(Some(graph)) => {
            let is_selection_present = match &state.graph_selection {
                Some(GraphSelection::Node(node)) => graph
                    .nodes
                    .iter()
                    .any(|candidate| candidate.canonical == *node),
                Some(GraphSelection::Edge(edge)) => graph
                    .edges
                    .iter()
                    .any(|candidate| candidate.canonical == *edge),
                None => true,
            };
            if !is_selection_present {
                state.graph_selection = None;
            }
            state.graph = Some(graph);
            state.graph_message.clear();
        }
        Ok(None) => {
            state.graph = None;
            state.graph_message = "Bind a document entity to open its bounded graph.".to_owned();
        }
        Err(error) => {
            state.graph = None;
            state.graph_message = error;
        }
    }
}

/// Apply checkpoint summaries and the re-inspection of the selected checkpoint.
fn apply_checkpoints(state: &mut State, data: CheckpointData) {
    let summaries = match data.summaries {
        Ok(summaries) => summaries,
        Err(error) => {
            state.checkpoints.clear();
            state.checkpoint = None;
            state.checkpoint_message = error;
            return;
        }
    };
    state.checkpoints = summaries;
    let selected = state
        .checkpoint
        .as_ref()
        .map(|inspection| inspection.checkpoint);
    let Some(selected) = selected else {
        return;
    };
    if !state
        .checkpoints
        .iter()
        .any(|summary| summary.checkpoint == selected)
    {
        state.checkpoint = None;
        state.checkpoint_message = "checkpoint is no longer available".to_owned();
        return;
    }
    match data.selected {
        Some(Ok(inspection)) => {
            state.checkpoint = Some(inspection);
            state.checkpoint_message.clear();
        }
        Some(Err(error)) => {
            state.checkpoint = None;
            state.checkpoint_message = error;
        }
        None => {}
    }
}

fn select_graph_node(state: &mut State, forward: bool) {
    let Some(graph) = state.graph.as_ref() else {
        state.graph_message = "no graph page is loaded".to_owned();
        return;
    };
    if graph.nodes.is_empty() {
        state.graph_message = "graph has no nodes".to_owned();
        return;
    }
    let current = match &state.graph_selection {
        Some(GraphSelection::Node(node)) => graph
            .nodes
            .iter()
            .position(|candidate| candidate.canonical == *node),
        _ => None,
    };
    let index = match (current, forward) {
        (Some(index), true) => (index + 1).checked_rem(graph.nodes.len()).unwrap_or(0),
        (Some(index), false) => (index + graph.nodes.len() - 1)
            .checked_rem(graph.nodes.len())
            .unwrap_or(0),
        (None, _) => 0,
    };
    let node = graph.nodes[index].canonical;
    state.graph_selection = Some(GraphSelection::Node(node));
    state.graph_message = format!("keyboard-selected graph node {node}");
    state.focus_status = "focus: graph node selection".to_owned();
}

fn move_table_cell(state: &mut State, forward: bool) {
    let Some(page) = state.table.as_ref() else {
        state.table_message = "no table page is loaded".to_owned();
        return;
    };
    let cells = page
        .rows
        .iter()
        .flat_map(|row| {
            row.cells.iter().map(move |cell| {
                (
                    row.canonical,
                    cell.column.clone(),
                    cell.display.clone(),
                    cell.mapping.is_some(),
                )
            })
        })
        .collect::<Vec<_>>();
    if cells.is_empty() {
        state.table_message = "table page has no cells".to_owned();
        return;
    }
    let current = state.table_selection.as_ref().and_then(|(row, column)| {
        cells
            .iter()
            .position(|(candidate, key, _, _)| candidate == row && key == column)
    });
    let index = match (current, forward) {
        (Some(index), true) => (index + 1).checked_rem(cells.len()).unwrap_or(0),
        (Some(index), false) => (index + cells.len() - 1)
            .checked_rem(cells.len())
            .unwrap_or(0),
        (None, _) => 0,
    };
    let (row, column, display, editable) = &cells[index];
    state.table_selection = Some((*row, column.clone()));
    state.table_value = if *editable {
        display.clone()
    } else {
        String::new()
    };
    state.table_message = if *editable {
        format!("keyboard-selected authored cell {column}")
    } else {
        format!("keyboard-selected read-only cell {column}")
    };
    state.focus_status = "focus: table cell selection".to_owned();
}

fn decide_proposal(state: &mut State, accept: bool) -> iced::Task<Message> {
    let Some(inspector) = state.claim_inspector.clone() else {
        state.proposal_message = "open a proposal before deciding".to_owned();
        return iced::Task::none();
    };
    if state.controller.is_none() {
        state.proposal_message = "no workspace is open".to_owned();
        return iced::Task::none();
    }
    navigation::before_decision(state, accept);
    commands::begin_command(
        state,
        commands::CommandInstruction::Document(commands::DocumentInstruction::DecideProposal {
            inspector: Box::new(inspector),
            rationale: state.proposal_rationale.clone(),
            decision: if accept {
                commands::ProposalDecision::Accept
            } else {
                commands::ProposalDecision::Reject
            },
        }),
    )
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum NoteSettingsAction {
    Rename,
    Archive,
    Restore,
}

fn apply_note_settings(state: &mut State, action: NoteSettingsAction) -> iced::Task<Message> {
    let Some(controller) = state.controller.as_ref() else {
        state.settings_message = "no note is open".to_owned();
        return iced::Task::none();
    };
    if controller.state().draft.is_some() {
        state.settings_message =
            "Save or discard the draft before renaming, archiving, or restoring.".to_owned();
        return iced::Task::none();
    }
    let instruction = match action {
        NoteSettingsAction::Rename => {
            commands::CommandInstruction::Note(commands::NoteInstruction::Rename {
                title: state.rename_title.clone(),
                path: state.rename_path.clone(),
            })
        }
        NoteSettingsAction::Archive => {
            commands::CommandInstruction::Note(commands::NoteInstruction::Archive)
        }
        NoteSettingsAction::Restore => {
            commands::CommandInstruction::Note(commands::NoteInstruction::Restore)
        }
    };
    commands::begin_command(state, instruction)
}

fn update(state: &mut State, message: Message) -> iced::Task<Message> {
    if let Message::ExportFinished(result) = message {
        commands::finish_export(state, result);
        return iced::Task::none();
    }
    if let Some(task) = update_export_form(state, &message) {
        return task;
    }
    if let Some(task) = update_background(state, &message) {
        return task;
    }
    update_other(state, message)
}

fn update_export_form(state: &mut State, message: &Message) -> Option<iced::Task<Message>> {
    if let Message::OpenExport(kind) = message {
        return Some(commands::open_export(state, *kind));
    }
    if let Message::ExportDestination(destination) = message {
        if let Some(form) = state.export_form.as_mut() {
            form.destination.clone_from(destination);
        }
        return Some(iced::Task::none());
    }
    if let Message::ExportSelection(selection) = message {
        if let Some(form) = state.export_form.as_mut() {
            form.selection.clone_from(selection);
        }
        return Some(iced::Task::none());
    }
    if let Message::RunExport = message {
        return Some(commands::start_export(state));
    }
    if let Message::CancelExport = message {
        state.export_form = None;
        return Some(iced::Task::none());
    }
    None
}

fn update_background(state: &mut State, message: &Message) -> Option<iced::Task<Message>> {
    if let Message::Booted { result } = message {
        return Some(match result.take() {
            Some(result) => apply_boot(state, result),
            None => iced::Task::none(),
        });
    }
    if let Message::NoteLoaded {
        result,
        announcement,
    } = message
    {
        return Some(match result.take() {
            Some(result) => apply_note_load(state, result, announcement),
            None => iced::Task::none(),
        });
    }
    if let Message::PanelsLoaded { result } = message {
        return Some(match result.take() {
            Some(result) => {
                apply_panel_load(state, result);
                iced::Task::none()
            }
            None => iced::Task::none(),
        });
    }
    if let Message::ReadFinished { result } = message {
        return Some(match result.take() {
            Some(result) => reads::apply_read(state, result),
            None => iced::Task::none(),
        });
    }
    if let Message::CommandFinished { result } = message {
        return Some(match result.take() {
            Some(result) => commands::apply_command(state, result),
            None => iced::Task::none(),
        });
    }
    None
}

fn update_other(state: &mut State, message: Message) -> iced::Task<Message> {
    match message {
        Message::Booted { .. }
        | Message::NoteLoaded { .. }
        | Message::PanelsLoaded { .. }
        | Message::ReadFinished { .. }
        | Message::CommandFinished { .. }
        | Message::ExportFinished(_)
        | Message::OpenExport(_)
        | Message::ExportDestination(_)
        | Message::ExportSelection(_)
        | Message::RunExport
        | Message::CancelExport => iced::Task::none(),
        Message::Keyboard(event) => handle_keyboard(state, event).unwrap_or_else(iced::Task::none),
        Message::Focus(target) => {
            handle_focus_target(state, target).unwrap_or_else(iced::Task::none)
        }
        Message::FocusNext(forward) => {
            handle_focus_next(state, forward).unwrap_or_else(iced::Task::none)
        }
        Message::Escape => handle_escape(state).unwrap_or_else(iced::Task::none),
        Message::ReturnToResult => handle_return_to_result(state).unwrap_or_else(iced::Task::none),
        Message::NextNote(forward) => open_next_note(state, forward),
        Message::CommitForm => handle_commit_form(state),
        Message::InspectSelectedResult => {
            handle_inspect_selected(state).unwrap_or_else(iced::Task::none)
        }
        Message::NoteFilter(text) => handle_note_filter(state, text),
        Message::SidebarScrolled(viewport) => handle_sidebar_scroll(state, viewport),
        Message::NewNoteTitle(title) => update_title_input(state, title),
        Message::NewNoteFormat(format) => update_format_input(state, format),
        Message::ImportPath(path) => handle_import_path(state, path),
        Message::StartImport(kind) => start_import(state, kind),
        Message::ImportGraph => handle_import_graph(state),
        Message::CancelImport => cancel_import(state),
        Message::CreateNote => handle_create_note(state).unwrap_or_else(iced::Task::none),
        Message::ClipUrl(url) => update_page_url(state, url),
        Message::SubmitClip => handle_clip_submit(state),
        Message::CancelClip => cancel_page_form(state),
        Message::OpenNote(document) => open_note(state, document),
        Message::OpenLink(target) => open_link(state, target),
        Message::Canvas(action) => update_canvas(state, action),
        Message::ToggleSource => toggle_source(state),
        Message::SetContextTab(tab) => handle_context_tab(state, tab),
        Message::ToggleArchived => {
            state.show_archived = !state.show_archived;
            scroll_sidebar_to_top(state)
        }
        _ => update_search(state, message),
    }
}

fn update_search(state: &mut State, message: Message) -> iced::Task<Message> {
    match message {
        Message::SearchNotes => handle_search_notes(state).unwrap_or_else(iced::Task::none),
        Message::MoreSearchLines(document) => handle_more_search_lines(state, document),
        Message::SearchResultsPage(forward) => handle_search_results_page(state, forward),
        Message::ReplacementReviewPage(forward) => handle_replacement_review_page(state, forward),
        Message::OpenSearchLine { document, line } => open_search_line(state, document, line),
        Message::ReplacementFind(find) => {
            state.replacement_find = find;
            state.replacement_preview = None;
            state.replacement_message.clear();
            iced::Task::none()
        }
        Message::ReplacementText(replacement) => {
            state.replacement_text = replacement;
            state.replacement_preview = None;
            state.replacement_message.clear();
            iced::Task::none()
        }
        Message::PreviewReplace => handle_preview_replace(state),
        Message::CommitReplace => handle_commit_replace(state),
        Message::CancelReplacePreview => {
            state.replacement_preview = None;
            state.replacement_message = "replacement review cancelled".to_owned();
            iced::Task::none()
        }
        _ => update_attachments(state, message),
    }
}

fn handle_link_mention(
    state: &mut State,
    target: mneme_core::RecordId,
    occurrence: mneme_notes::linking::mentions::Occurrence,
) -> iced::Task<Message> {
    commands::begin_command(
        state,
        commands::CommandInstruction::Note(commands::NoteInstruction::LinkMention {
            target,
            occurrence,
        }),
    )
}

fn update_title_input(state: &mut State, title: String) -> iced::Task<Message> {
    state.new_note_title = title;
    iced::Task::none()
}

fn handle_import_path(state: &mut State, path: String) -> iced::Task<Message> {
    state.import_path = path;
    iced::Task::none()
}

fn start_import(
    state: &mut State,
    kind: mneme_notes::vault::imports::SourceKind,
) -> iced::Task<Message> {
    state.import_kind = Some(kind);
    state.import_path.clear();
    state.message.clear();
    iced::Task::none()
}

fn cancel_import(state: &mut State) -> iced::Task<Message> {
    state.import_kind = None;
    state.import_path.clear();
    iced::Task::none()
}

fn update_format_input(state: &mut State, format: mneme_notes::Format) -> iced::Task<Message> {
    state.new_note_format = Some(format);
    iced::Task::none()
}

fn update_page_url(state: &mut State, url: String) -> iced::Task<Message> {
    state.clip_url = url;
    iced::Task::none()
}

fn cancel_page_form(state: &mut State) -> iced::Task<Message> {
    state.is_clip_form_open = false;
    state.clip_url.clear();
    state.clip_message.clear();
    iced::Task::none()
}

fn update_canvas(state: &mut State, action: CanvasAction) -> iced::Task<Message> {
    match action {
        CanvasAction::New => begin_canvas_prompt(state, CanvasMode::New),
        CanvasAction::Open => begin_canvas_prompt(state, CanvasMode::Open),
        CanvasAction::Close => {
            state.canvas.mode = CanvasMode::Closed;
            state.canvas.selected = None;
            iced::Task::none()
        }
        CanvasAction::Path(path) => {
            state.canvas.path = path;
            iced::Task::none()
        }
        CanvasAction::Create => create_canvas(state),
        CanvasAction::Load => load_canvas(state),
        CanvasAction::LoadPath(path) => {
            state.canvas.path = path;
            load_canvas(state)
        }
        CanvasAction::Undo => undo_canvas(state),
        CanvasAction::AddText => add_canvas_node(state, false),
        CanvasAction::AddGroup => add_canvas_node(state, true),
        CanvasAction::NoteQuery(query) => {
            state.canvas.note_query = query;
            iced::Task::none()
        }
        CanvasAction::AddNote => add_note_card(state),
        CanvasAction::SelectText(id) => select_canvas_text(state, &id),
        CanvasAction::OpenFile(path) => open_canvas_file(state, &path),
        CanvasAction::Move { id, dx, dy } => {
            edit_canvas(state, |document| document.move_node(&id, dx, dy))
        }
        CanvasAction::Resize { id, width, height } => {
            edit_canvas(state, |document| document.resize_node(&id, width, height))
        }
        CanvasAction::Connect {
            from,
            from_side,
            to,
            to_side,
        } => edit_canvas(state, |document| {
            document.connect(&from, from_side, &to, to_side).map(|_| ())
        }),
        CanvasAction::TextEdit(action) => edit_canvas_text(state, action),
    }
}

fn begin_canvas_prompt(state: &mut State, mode: CanvasMode) -> iced::Task<Message> {
    state.canvas.mode = mode;
    state.canvas.path = if mode == CanvasMode::New {
        "Canvas.canvas".to_owned()
    } else {
        String::new()
    };
    state.canvas.document = None;
    state.canvas.selected = None;
    state.canvas.undo.clear();
    state.canvas.message.clear();
    state.navigation.link_graph = None;
    state.navigation.is_inbox_open = false;
    iced::Task::none()
}

fn create_canvas(state: &mut State) -> iced::Task<Message> {
    let Some(directory) = state.canvas.directory.as_deref() else {
        state.canvas.message =
            "canvas storage is unavailable; configure a user settings directory".to_owned();
        return iced::Task::none();
    };
    let document = mneme_desktop::model::canvas::Document {
        nodes: Vec::new(),
        edges: Vec::new(),
        extra: std::collections::BTreeMap::new(),
    };
    match mneme_desktop::model::canvas::Store::create(directory, &state.canvas.path, &document) {
        Ok(_) => {
            state.canvas.document = Some(document);
            state.canvas.mode = CanvasMode::Drawing;
            state.canvas.undo.clear();
            state.canvas.selected = None;
            state.canvas.message = format!("Created {}", state.canvas.path);
        }
        Err(error) => state.canvas.message = error,
    }
    iced::Task::none()
}

fn load_canvas(state: &mut State) -> iced::Task<Message> {
    let Some(directory) = state.canvas.directory.as_deref() else {
        state.canvas.message =
            "canvas storage is unavailable; configure a user settings directory".to_owned();
        return iced::Task::none();
    };
    match mneme_desktop::model::canvas::Store::read(directory, &state.canvas.path) {
        Ok(document) => {
            state.canvas.document = Some(document);
            state.canvas.mode = CanvasMode::Drawing;
            state.canvas.undo.clear();
            state.canvas.selected = None;
            state.canvas.message = format!("Opened {}", state.canvas.path);
        }
        Err(error) => state.canvas.message = error,
    }
    iced::Task::none()
}

fn save_canvas_candidate(
    state: &mut State,
    document: mneme_desktop::model::canvas::Document,
) -> bool {
    let Some(directory) = state.canvas.directory.as_deref() else {
        state.canvas.message = "canvas storage is unavailable".to_owned();
        return false;
    };
    let Some(previous) = state.canvas.document.as_ref() else {
        state.canvas.message = "no canvas is open".to_owned();
        return false;
    };
    if previous == &document {
        return true;
    }
    if let Err(error) =
        mneme_desktop::model::canvas::Store::write(directory, &state.canvas.path, &document)
    {
        state.canvas.message = error;
        return false;
    }
    if state.canvas.undo.len() == 32 {
        state.canvas.undo.remove(0);
    }
    state.canvas.undo.push(previous.clone());
    state.canvas.document = Some(document);
    state.canvas.message = format!("Saved {}", state.canvas.path);
    true
}

fn undo_canvas(state: &mut State) -> iced::Task<Message> {
    let Some(previous) = state.canvas.undo.last().cloned() else {
        state.canvas.message = "nothing to undo".to_owned();
        return iced::Task::none();
    };
    let Some(directory) = state.canvas.directory.as_deref() else {
        state.canvas.message = "canvas storage is unavailable".to_owned();
        return iced::Task::none();
    };
    match mneme_desktop::model::canvas::Store::write(directory, &state.canvas.path, &previous) {
        Ok(()) => {
            state.canvas.undo.pop();
            state.canvas.document = Some(previous);
            state.canvas.selected = None;
            state.canvas.message = "Undid the last canvas change".to_owned();
        }
        Err(error) => state.canvas.message = error,
    }
    iced::Task::none()
}

fn add_canvas_node(state: &mut State, is_group: bool) -> iced::Task<Message> {
    let Some(mut document) = state.canvas.document.clone() else {
        state.canvas.message = "open a canvas before adding a card".to_owned();
        return iced::Task::none();
    };
    let added = if is_group {
        document.add_group()
    } else {
        document.add_text()
    };
    let mut task = iced::Task::none();
    match added {
        Ok(id) => {
            if save_canvas_candidate(state, document) && !is_group {
                task = select_canvas_text(state, &id);
            }
        }
        Err(error) => state.canvas.message = error,
    }
    task
}

fn add_note_card(state: &mut State) -> iced::Task<Message> {
    let Some(index) = state.index.as_ref() else {
        state.canvas.message = "the note index is not ready".to_owned();
        return iced::Task::none();
    };
    let document_id = match index.resolve(&state.canvas.note_query) {
        mneme_notes::linking::Resolution::Resolved(document) => document,
        mneme_notes::linking::Resolution::Unresolved => {
            state.canvas.message = "no note matches that title or path".to_owned();
            return iced::Task::none();
        }
        mneme_notes::linking::Resolution::Ambiguous => {
            state.canvas.message = "more than one note matches; enter its full path".to_owned();
            return iced::Task::none();
        }
    };
    let Some(path) = index
        .notes()
        .find(|note| note.document == document_id)
        .map(|note| note.path.clone())
    else {
        state.canvas.message = "the note is not in the current index".to_owned();
        return iced::Task::none();
    };
    let Some(mut document) = state.canvas.document.clone() else {
        state.canvas.message = "open a canvas before adding a card".to_owned();
        return iced::Task::none();
    };
    match document.add_file(&path) {
        Ok(_) => {
            save_canvas_candidate(state, document);
            state.canvas.note_query.clear();
        }
        Err(error) => state.canvas.message = error,
    }
    iced::Task::none()
}

fn select_canvas_text(state: &mut State, id: &str) -> iced::Task<Message> {
    let text = state
        .canvas
        .document
        .as_ref()
        .and_then(|document| document.node(id))
        .filter(|node| node.kind == "text")
        .and_then(|node| node.text.as_deref())
        .unwrap_or_default();
    state.canvas.selected = Some(id.to_owned());
    state.canvas.text = iced::widget::text_editor::Content::with_text(text);
    iced::Task::none()
}

fn open_canvas_file(state: &mut State, path: &str) -> iced::Task<Message> {
    let Some(index) = state.index.as_ref() else {
        state.canvas.message = "the note index is not ready".to_owned();
        return iced::Task::none();
    };
    match index.resolve(path) {
        mneme_notes::linking::Resolution::Resolved(document) => {
            state.canvas.mode = CanvasMode::Closed;
            open_note(state, document)
        }
        mneme_notes::linking::Resolution::Unresolved => {
            state.canvas.message = format!("note {path:?} is not in this vault");
            iced::Task::none()
        }
        mneme_notes::linking::Resolution::Ambiguous => {
            state.canvas.message = format!("note path {path:?} is ambiguous");
            iced::Task::none()
        }
    }
}

fn edit_canvas(
    state: &mut State,
    change: impl FnOnce(&mut mneme_desktop::model::canvas::Document) -> Result<(), String>,
) -> iced::Task<Message> {
    let Some(mut document) = state.canvas.document.clone() else {
        state.canvas.message = "open a canvas before changing it".to_owned();
        return iced::Task::none();
    };
    match change(&mut document) {
        Ok(()) => {
            save_canvas_candidate(state, document);
        }
        Err(error) => state.canvas.message = error,
    }
    iced::Task::none()
}

fn edit_canvas_text(
    state: &mut State,
    action: iced::widget::text_editor::Action,
) -> iced::Task<Message> {
    let is_edit = action.is_edit();
    state.canvas.text.perform(action);
    if !is_edit {
        return iced::Task::none();
    }
    let Some(id) = state.canvas.selected.clone() else {
        return iced::Task::none();
    };
    let text = state.canvas.text.text();
    edit_canvas(state, |document| document.set_text(&id, text))
}
/// Record the sidebar viewport so the list renders the rows in view.
fn handle_sidebar_scroll(
    state: &mut State,
    viewport: iced::widget::scrollable::Viewport,
) -> iced::Task<Message> {
    state.sidebar_viewport = Some(mneme_notes::listing::Viewport {
        offset: viewport.absolute_offset().y,
        height: viewport.bounds().height,
    });
    iced::Task::none()
}

/// Show a context tab, reading the engine panels the first time the Engine tab
/// is shown for the current revision.
fn handle_context_tab(state: &mut State, tab: ContextTab) -> iced::Task<Message> {
    if state.context_tab == ContextTab::History && tab != ContextTab::History {
        reads::clear_history(state);
    }
    state.context_tab = tab;
    if tab == ContextTab::Engine && !state.panels_loaded && state.controller.is_some() {
        return begin_panel_load(state, PanelScope::All);
    }
    if tab == ContextTab::History
        && state.history_pages.is_empty()
        && !state.history_message.starts_with("loading note history")
        && state.controller.is_some()
    {
        return reads::begin_history_page(state, None, true);
    }
    iced::Task::none()
}

fn handle_history_select(state: &mut State, sequence: u64) -> iced::Task<Message> {
    if !state
        .history_pages
        .iter()
        .any(|page| page.entries.iter().any(|entry| entry.sequence == sequence))
    {
        state.history_message = "select a version from the loaded history page".to_owned();
        return iced::Task::none();
    }
    reads::clear_history_comparison(state);
    state.history_selected_sequence = Some(sequence);
    let current_text = state.editor.text();
    let edit_sequence = state.edit_sequence;
    reads::begin_history_comparison(state, sequence, current_text, edit_sequence)
}

fn handle_history_older(state: &mut State) -> iced::Task<Message> {
    if state.history_page_index.saturating_add(1) < state.history_pages.len() {
        state.history_page_index = state.history_page_index.saturating_add(1);
        return iced::Task::none();
    }
    let Some(page) = state.history_pages.last() else {
        return reads::begin_history_page(state, None, true);
    };
    if !page.has_more {
        state.history_message = "there are no older retained versions".to_owned();
        return iced::Task::none();
    }
    match page.next_before_sequence {
        Some(before_sequence) => reads::begin_history_page(state, Some(before_sequence), false),
        None => {
            state.history_message = "the history page has no older-page cursor".to_owned();
            iced::Task::none()
        }
    }
}

fn handle_history_newer(state: &mut State) -> iced::Task<Message> {
    if state.history_page_index > 0 {
        state.history_page_index -= 1;
    }
    iced::Task::none()
}

fn handle_history_reload(state: &mut State) -> iced::Task<Message> {
    reads::clear_history(state);
    reads::begin_history_page(state, None, true)
}

fn handle_history_restore(state: &mut State) -> iced::Task<Message> {
    if state.work.command.instruction.is_some() {
        state.history_comparison_message =
            "wait for the current workspace command to finish before restoring a version"
                .to_owned();
        return iced::Task::none();
    }
    let Some(comparison) = state.history_comparison.as_ref() else {
        state.history_comparison_message = "select a retained version before restoring".to_owned();
        return iced::Task::none();
    };
    let Some(controller) = state.controller.as_ref() else {
        state.history_comparison_message = "no note is open".to_owned();
        return iced::Task::none();
    };
    let current_text = state.editor.text();
    if controller.state().draft.is_some() || controller.draft_source() != current_text.as_str() {
        state.history_comparison_message =
            "save or discard the unsaved note changes before restoring a version".to_owned();
        return iced::Task::none();
    }
    if comparison.revision != controller.state().revision
        || comparison.generation != controller.state().generation
        || state.history_selected_sequence != Some(comparison.sequence)
    {
        reads::clear_history(state);
        state.history_message = "history changed; reload it before restoring a version".to_owned();
        return iced::Task::none();
    }
    let sequence = comparison.sequence;
    let revision = comparison.revision;
    let generation = comparison.generation;
    let edit_sequence = state.edit_sequence;
    reads::begin_history_restore(state, sequence, revision, generation, edit_sequence)
}

fn update_attachments(state: &mut State, message: Message) -> iced::Task<Message> {
    match message {
        Message::ImagePath(path) => {
            state.attachments.path = path;
            iced::Task::none()
        }
        Message::ImageCaption(caption) => {
            state.attachments.caption = caption;
            iced::Task::none()
        }
        Message::AttachImage => handle_attach_image(state),
        Message::LinkMention { target, occurrence } => {
            handle_link_mention(state, target, occurrence)
        }
        Message::ToggleTheme => {
            state.dark = !state.dark;
            remember_window(state);
            iced::Task::none()
        }
        Message::Glance { left, entered } => navigation::glance(state, left, entered),
        Message::GlanceTick(now) => navigation::glance_tick(state, now),
        Message::UseTheme(name) => use_theme(state, name),
        _ => update_navigation(state, message),
    }
}

/// Graph and table navigation, selection and bounded paging messages.
fn update_navigation(state: &mut State, message: Message) -> iced::Task<Message> {
    match message {
        Message::AddBookmark(target) => add_bookmark(state, target),
        Message::OpenBookmark(position) => open_bookmark(state, position),
        Message::MoveBookmark {
            position,
            direction,
        } => move_bookmark(state, position, direction),
        Message::RemoveBookmark(position) => remove_bookmark(state, position),
        Message::GraphFilter(filter) => {
            state.graph_filter = filter;
            iced::Task::none()
        }
        Message::ShowMoreGraphDetail => {
            state.graph_detail_limit = state.graph_detail_limit.saturating_add(GRAPH_DETAIL_PAGE);
            iced::Task::none()
        }
        Message::ShowMoreCheckpoints => {
            state.checkpoint_limit = state.checkpoint_limit.saturating_add(CHECKPOINT_PAGE);
            iced::Task::none()
        }
        Message::ShowMoreBacklinks => {
            state.backlink_limit = state.backlink_limit.saturating_add(BACKLINK_PAGE);
            iced::Task::none()
        }
        Message::GraphNextNode => {
            select_graph_node(state, true);
            iced::Task::none()
        }
        Message::GraphPrevNode => {
            select_graph_node(state, false);
            iced::Task::none()
        }
        Message::TableNextCell => {
            move_table_cell(state, true);
            iced::Task::none()
        }
        Message::TablePrevCell => {
            move_table_cell(state, false);
            iced::Task::none()
        }
        _ => update_middle(state, message),
    }
}

fn update_middle(state: &mut State, message: Message) -> iced::Task<Message> {
    match message {
        Message::RenameTitle(title) => {
            state.rename_title = title;
            state.rename_dirty = true;
            iced::Task::none()
        }
        Message::RenamePath(path) => {
            state.rename_path = path;
            state.rename_dirty = true;
            iced::Task::none()
        }
        Message::RenameNote => apply_note_settings(state, NoteSettingsAction::Rename),
        Message::ArchiveNote => apply_note_settings(state, NoteSettingsAction::Archive),
        Message::RestoreNote => apply_note_settings(state, NoteSettingsAction::Restore),
        Message::DiscardDraft => handle_draft_action(state, DraftAction::Discard),
        Message::FindDrafts => handle_find_drafts(state),
        Message::RecoverDraft(candidate) => handle_recover_draft(state, candidate),
        Message::RebaseDraft => handle_draft_action(state, DraftAction::Rebase),
        Message::SaveAsCopy => handle_draft_action(state, DraftAction::SaveAsCopy),
        Message::Edit(action) => handle_edit(state, action),
        Message::Editor(message) => editing::update(state, message),
        Message::Navigation(message) => navigation::update(state, message),
        Message::Structured(message) => navigation::structured(state, message),
        Message::Syncing(message) => navigation::syncing(state, message),
        Message::Zoom(change) => {
            change_zoom(state, change);
            remember_window(state);
            iced::Task::none()
        }
        Message::FileDropped(path) => handle_drop(state, path),
        Message::WindowResized(size) => {
            let factor = state.zoom.factor();
            state.unzoomed_window =
                Some(iced::Size::new(size.width * factor, size.height * factor));
            iced::Task::none()
        }
        Message::Save => handle_save(state),
        Message::Refresh => handle_refresh(state),
        Message::Revalidate => handle_revalidate(state),
        Message::HistorySelect(sequence) => handle_history_select(state, sequence),
        Message::HistoryOlder => handle_history_older(state),
        Message::HistoryNewer => handle_history_newer(state),
        Message::HistoryReload => handle_history_reload(state),
        Message::RestoreHistory => handle_history_restore(state),
        Message::PropertyName(name) => {
            state.property_name = name;
            state.property_dirty = true;
            iced::Task::none()
        }
        Message::PropertyValue(value) => {
            state.property_value = value;
            state.property_dirty = true;
            iced::Task::none()
        }
        Message::CommitProperty => handle_commit_property(state).unwrap_or_else(iced::Task::none),
        Message::ClearBinding => handle_clear_binding(state).unwrap_or_else(iced::Task::none),
        _ => update_table(state, message),
    }
}

/// Table filter, sort, paging and cell messages.
fn update_table(state: &mut State, message: Message) -> iced::Task<Message> {
    match message {
        Message::TableFilter(text) => handle_table_filter(state, text),
        Message::ApplyTableFilter => begin_panel_load(state, PanelScope::Table),
        Message::TableSort(column) => handle_table_sort(state, column),
        Message::TablePrev => handle_table_prev(state),
        Message::TableNext => handle_table_next(state),
        Message::TableCell { row, column } => {
            handle_table_cell(state, row, column);
            iced::Task::none()
        }
        _ => update_tail(state, message),
    }
}

fn update_tail(state: &mut State, message: Message) -> iced::Task<Message> {
    match message {
        Message::TableValue(value) => {
            state.table_value = value;
            iced::Task::none()
        }
        Message::CommitTableCell => {
            handle_commit_table_cell(state).unwrap_or_else(iced::Task::none)
        }
        Message::GraphNode(node) => {
            handle_graph_node(state, node);
            iced::Task::none()
        }
        Message::GraphEdge(edge) => {
            handle_graph_edge(state, edge);
            iced::Task::none()
        }
        Message::InspectClaim(claim) => handle_inspect_claim(state, claim),
        Message::InspectEvidence(evidence) => handle_inspect_evidence(state, evidence),
        Message::InspectCheckpoint(checkpoint) => handle_inspect_checkpoint(state, checkpoint),
        Message::RecallQuery(query) => {
            state.recall_query = query;
            iced::Task::none()
        }
        Message::RunRecall => handle_run_recall(state).unwrap_or_else(iced::Task::none),
        Message::CancelRecall => {
            handle_cancel_recall(state);
            iced::Task::none()
        }
        Message::RecallFinished {
            query_id,
            query,
            result,
        } => {
            handle_recall_finished(state, query_id, query, result);
            iced::Task::none()
        }
        Message::AssistantOpen => open_assistant(state),
        Message::AssistantQuery(query) => {
            state.assistant.query = query;
            iced::Task::none()
        }
        Message::AssistantAsk => start_assistant_ask(state),
        Message::AssistantSummarize => start_assistant_summary(state),
        Message::AssistantDraftSelection => start_assistant_draft(state),
        Message::AssistantCancel => {
            cancel_assistant(state);
            iced::Task::none()
        }
        Message::AssistantInsert => insert_assistant_proposal(state),
        Message::AssistantDiscard => {
            state.assistant.output = None;
            state.assistant.message = "proposal discarded".to_owned();
            iced::Task::none()
        }
        Message::AssistantOpenSource(document) => open_note(state, document),
        Message::AssistantFinished { run_id, result } => {
            finish_assistant(state, run_id, *result);
            iced::Task::none()
        }
        Message::ProposalRationale(rationale) => {
            state.proposal_rationale = rationale;
            iced::Task::none()
        }
        Message::AcceptProposal => decide_proposal(state, true),
        Message::RejectProposal => decide_proposal(state, false),
        _ => iced::Task::none(),
    }
}

fn open_note(state: &mut State, document: mneme_core::RecordId) -> iced::Task<Message> {
    state.pending_search_line = None;
    if state
        .controller
        .as_ref()
        .is_some_and(|controller| controller.state().document == document)
    {
        if matches!(state.work.load_wait, LoadWait::Note(_)) {
            // A pending load for another note must not replace the currently
            // open note after the user returns to it through this refresh path.
            cancel_load(state);
            state.work.load_status.clear();
        }
        return commands::begin_command(
            state,
            commands::CommandInstruction::Document(commands::DocumentInstruction::Refresh(
                commands::RefreshCause::Requested,
            )),
        );
    }
    begin_note_load(state, document, open_announcement())
}

pub(crate) fn open_daily_note(
    state: &mut State,
    document: mneme_core::RecordId,
    path: &str,
    is_utc_fallback: bool,
) -> iced::Task<Message> {
    let announcement = NoteAnnouncement {
        message: Some(format!("opened daily note · {path}")),
        settings: None,
        suffix: is_utc_fallback.then(|| "local time zone unavailable; using UTC".to_owned()),
        is_focus_requested: false,
    };
    begin_note_load(state, document, announcement)
}

/// Open the note a link names. A `#Heading` part moves the caret to that
/// heading once the note is open; a link of only `#Heading` stays in this note.
fn open_link(state: &mut State, target: String) -> iced::Task<Message> {
    let (note, heading) = match target.split_once('#') {
        Some((note, heading)) => (
            note.trim().to_owned(),
            Some(heading.trim().to_owned()).filter(|heading| !heading.is_empty()),
        ),
        None => (target, None),
    };
    let open = state
        .controller
        .as_ref()
        .map(|controller| controller.state().document);
    let resolved = if note.is_empty() {
        open.ok_or_else(|| "no note is open".to_owned())
    } else {
        resolve_link(state, &note)
    };
    match resolved {
        Ok(document) if Some(document) == open && heading.is_some() => {
            navigation::jump_to_heading(state, heading.as_deref().unwrap_or_default())
        }
        Ok(document) => {
            state.navigation.pending_heading = heading.map(navigation::PendingHeading::Link);
            open_note(state, document)
        }
        Err(message) => {
            state.message = message;
            iced::Task::none()
        }
    }
}

/// Resolve a link, including one typed in an unsaved draft, against every
/// committed note in the note index, without reading storage.
fn resolve_link(state: &State, target: &str) -> Result<mneme_core::RecordId, String> {
    let Some(index) = state.index.as_ref() else {
        return Err("the note index is still loading; open the link again in a moment".to_owned());
    };
    match index.resolve(target) {
        mneme_notes::linking::Resolution::Resolved(document) => Ok(document),
        mneme_notes::linking::Resolution::Ambiguous => Err(format!(
            "link \"{target}\" is ambiguous between more than one note"
        )),
        mneme_notes::linking::Resolution::Unresolved => {
            Err(format!("link \"{target}\" does not resolve to a note"))
        }
    }
}

fn handle_keyboard(state: &mut State, event: iced::keyboard::Event) -> Option<iced::Task<Message>> {
    let is_vim_normal = state.editing.vim.is_enabled()
        && state.editing.vim.mode() != mneme_notes::editing::VimMode::Insert
        && state.editing.is_editor_focused;
    if let Some(shortcut) = shortcut_for_keymap(&event, &state.keymap, is_vim_normal) {
        // A proposal decision is only legal while the inspector is visible.
        if matches!(shortcut, Message::AcceptProposal | Message::RejectProposal)
            && state.claim_inspector.is_none()
        {
            state.proposal_message = "open a proposal before deciding".to_owned();
            return Some(iced::Task::none());
        }
        return Some(update(state, shortcut));
    }
    None
}

/// The focusable controls the current tab actually renders.
fn available_focus_targets(state: &State) -> Vec<FocusTarget> {
    let mut targets = vec![FocusTarget::NoteFilter, FocusTarget::NewNote];
    let has_note = state
        .controller
        .as_ref()
        .is_some_and(|controller| controller.state().unavailable.is_none());
    match state.context_tab {
        ContextTab::Links | ContextTab::Outline | ContextTab::History => {
            if has_note {
                targets.insert(0, FocusTarget::Editor);
            }
        }
        ContextTab::Properties => {
            if has_note {
                targets.insert(0, FocusTarget::Editor);
                targets.push(FocusTarget::PropertyName);
                if !state.property_read_only {
                    targets.push(FocusTarget::PropertyValue);
                }
            }
        }
        ContextTab::Engine => {
            targets.push(FocusTarget::TableFilter);
            if state.graph.is_some() {
                targets.push(FocusTarget::GraphFilter);
            }
            targets.push(FocusTarget::RecallQuery);
        }
        ContextTab::Assistant => targets.push(FocusTarget::AssistantQuery),
    }
    targets
}

fn handle_focus_target(state: &mut State, target: FocusTarget) -> Option<iced::Task<Message>> {
    if !available_focus_targets(state).contains(&target) {
        // Naming a control that this tab does not render would leave the user
        // with a focus claim and no focused widget (DesktopAudit-7).
        state.message = format!("the {} control is not visible in this tab", target.label());
        return Some(iced::Task::none());
    }
    if target == FocusTarget::Editor {
        open_rendered_part(state);
    }
    state.focus_target = Some(target);
    state.focus_status = format!("focus: {}", target.label());
    Some(iced::widget::operation::focus(target.id()))
}

/// Focus the source editor when the active tab renders it; in the rendered
/// view, open the part that holds the caret first.
///
/// The Engine tab replaces the writing pane, so the status names that limit
/// instead of claiming a control that is not on screen (DesktopAudit-7).
fn focus_source_editor(state: &mut State) -> iced::Task<Message> {
    if available_focus_targets(state).contains(&FocusTarget::Editor) {
        open_rendered_part(state);
        state.focus_target = Some(FocusTarget::Editor);
        state.focus_status = "focus: source editor".to_owned();
        iced::widget::operation::focus(FocusTarget::Editor.id())
    } else {
        state.focus_status = "focus: none (the Engine tab hides the source editor)".to_owned();
        iced::Task::none()
    }
}

fn handle_focus_next(state: &mut State, forward: bool) -> Option<iced::Task<Message>> {
    let targets = available_focus_targets(state);
    if targets.is_empty() {
        state.message = "no focusable control is visible".to_owned();
        return Some(iced::Task::none());
    }
    let current = state
        .focus_target
        .and_then(|target| targets.iter().position(|candidate| *candidate == target));
    let index = match (current, forward) {
        (Some(index), true) => (index + 1).checked_rem(targets.len()).unwrap_or(0),
        (Some(index), false) => (index + targets.len() - 1)
            .checked_rem(targets.len())
            .unwrap_or(0),
        (None, _) => 0,
    };
    let target = targets[index];
    if target == FocusTarget::Editor {
        open_rendered_part(state);
    }
    state.focus_target = Some(target);
    state.focus_status = format!("focus: {}", target.label());
    Some(iced::widget::operation::focus(target.id()))
}

/// Escape cancels a running recall, closes an inspector, or does nothing.
fn handle_escape(state: &mut State) -> Option<iced::Task<Message>> {
    if state.export_form.take().is_some() {
        return Some(iced::Task::none());
    }
    if state.navigation.picker.take().is_some() {
        return Some(iced::Task::none());
    }
    if state.is_clip_form_open {
        state.is_clip_form_open = false;
        state.clip_url.clear();
        state.clip_message.clear();
        return Some(iced::Task::none());
    }
    if state.assistant.is_running() {
        cancel_assistant(state);
        return Some(iced::Task::none());
    }
    if state.editing.active_part.is_some() {
        editing::leave_part(state);
        return Some(iced::Task::none());
    }
    if state.navigation.is_delete_armed {
        state.navigation.is_delete_armed = false;
        state.message = "deletion cancelled".to_owned();
        return Some(iced::Task::none());
    }
    // Escape is the cancellation for a running load: the handler records a new
    // generation, so the read that was in flight discards its result instead of
    // replacing the note or its draft (workspace-interface: cancellation).
    reads::cancel_all(state);
    if cancel_load(state) {
        return Some(iced::Task::none());
    }
    if state.recall.is_running() {
        handle_cancel_recall(state);
        return Some(iced::Task::none());
    }
    if state.claim_inspector.is_none() && state.navigation.is_inbox_open {
        state.navigation.is_inbox_open = false;
        return Some(iced::Task::none());
    }
    if state.navigation.link_graph.take().is_some() {
        return Some(iced::Task::none());
    }
    if state.claim_inspector.is_none() {
        state.message = "nothing to return from".to_owned();
        return Some(iced::Task::none());
    }
    handle_return_to_result(state)
}

fn handle_return_to_result(state: &mut State) -> Option<iced::Task<Message>> {
    let was_open = state.claim_inspector.is_some();
    let target = state.focus_return;
    state.claim_inspector = None;
    state.claim_message = if was_open {
        "inspector closed; the originating graph selection is still shown".to_owned()
    } else {
        String::new()
    };
    if !was_open {
        state.message = "nothing to return from".to_owned();
        return Some(iced::Task::none());
    }
    let Some(target) = target.filter(|target| available_focus_targets(state).contains(target))
    else {
        state.focus_status = "focus: graph node selection".to_owned();
        return Some(iced::Task::none());
    };
    state.focus_status = format!("focus: {}", target.label());
    Some(iced::widget::operation::focus(target.id()))
}

/// Open the next or previous note in sidebar order.
fn open_next_note(state: &mut State, forward: bool) -> iced::Task<Message> {
    let Some(controller) = state.controller.as_ref() else {
        state.message = "no note is open".to_owned();
        return iced::Task::none();
    };
    let current = controller.state().document;
    let notes: Vec<mneme_core::RecordId> = state
        .notes
        .iter()
        .filter(|note| state.show_archived || !mneme_notes::linking::is_archived_path(&note.path))
        .filter(|note| {
            state.navigation.sidebar != navigation::SidebarMode::List
                || !mneme_notes::vault::templates::is_path(&note.path)
        })
        .map(|note| note.document)
        .collect();
    let Some(index) = notes.iter().position(|document| *document == current) else {
        state.message = "the open note is not in the visible list".to_owned();
        return iced::Task::none();
    };
    if notes.len() < 2 {
        state.message = "no other visible note to open".to_owned();
        return iced::Task::none();
    }
    let next = if forward {
        (index + 1).checked_rem(notes.len()).unwrap_or(0)
    } else {
        (index + notes.len() - 1)
            .checked_rem(notes.len())
            .unwrap_or(0)
    };
    open_note(state, notes[next])
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DraftAction {
    Discard,
    Rebase,
    SaveAsCopy,
}

/// Apply one explicit draft reconciliation action.
fn handle_draft_action(state: &mut State, action: DraftAction) -> iced::Task<Message> {
    let instruction = match action {
        DraftAction::Discard => {
            commands::CommandInstruction::Document(commands::DocumentInstruction::DiscardDraft)
        }
        DraftAction::Rebase => {
            commands::CommandInstruction::Document(commands::DocumentInstruction::RebaseDraft)
        }
        DraftAction::SaveAsCopy => {
            commands::CommandInstruction::Document(commands::DocumentInstruction::SaveAsCopy)
        }
    };
    commands::begin_command(state, instruction)
}

/// Inventory candidates off the UI thread; view rendering only uses the cache.
fn handle_find_drafts(state: &mut State) -> iced::Task<Message> {
    state.draft_inventory_message = "finding recoverable drafts …".to_owned();
    commands::begin_command(
        state,
        commands::CommandInstruction::Document(commands::DocumentInstruction::ListDrafts),
    )
}

/// Recover one exact candidate only when no newer editor input arrived.
fn handle_recover_draft(
    state: &mut State,
    candidate: mneme_desktop::model::DraftCandidate,
) -> iced::Task<Message> {
    if state
        .controller
        .as_ref()
        .is_some_and(|controller| controller.state().draft.is_some())
    {
        state.draft_inventory_message =
            "save or discard the current draft before recovering another session".to_owned();
        return iced::Task::none();
    }
    commands::begin_command(
        state,
        commands::CommandInstruction::Document(commands::DocumentInstruction::RecoverDraft(
            candidate,
        )),
    )
}

/// Commit the focused form: a property in Properties, a cell in the Engine tab.
fn handle_commit_form(state: &mut State) -> iced::Task<Message> {
    match state.context_tab {
        ContextTab::Properties if state.controller.is_some() => {
            handle_commit_property(state).unwrap_or_else(iced::Task::none)
        }
        ContextTab::Engine if state.table_selection.is_some() => {
            handle_commit_table_cell(state).unwrap_or_else(iced::Task::none)
        }
        _ => {
            state.message =
                "select a property or table cell before committing with Ctrl+Shift+Enter"
                    .to_owned();
            iced::Task::none()
        }
    }
}

fn handle_inspect_selected(state: &mut State) -> Option<iced::Task<Message>> {
    let Some(graph) = state.graph.as_ref() else {
        state.graph_message = "no graph page is loaded".to_owned();
        return Some(iced::Task::none());
    };
    let Some(GraphSelection::Node(node_id)) = &state.graph_selection else {
        state.graph_message = "select a graph node before opening its claim/evidence".to_owned();
        return Some(iced::Task::none());
    };
    let Some(node) = graph.nodes.iter().find(|node| node.canonical == *node_id) else {
        state.graph_message = "selected graph node is no longer loaded".to_owned();
        return Some(iced::Task::none());
    };
    if let Some(claim) = node.assertions.first() {
        return Some(update(state, Message::InspectClaim(*claim)));
    }
    if let Some(evidence) = node.evidence.first() {
        return Some(update(state, Message::InspectEvidence(*evidence)));
    }
    state.graph_message = "selected graph node has no linked claim or evidence".to_owned();
    None
}

fn handle_note_filter(state: &mut State, text: String) -> iced::Task<Message> {
    state.note_filter = text;
    state.search = None;
    state.search_message.clear();
    state.search_offset = 0;
    state.replacement_preview = None;
    state.replacement_offset = 0;
    state.replacement_message.clear();
    scroll_sidebar_to_top(state)
}

/// Show the top of the sidebar list after the set of visible rows changed.
fn scroll_sidebar_to_top(state: &mut State) -> iced::Task<Message> {
    if let Some(viewport) = state.sidebar_viewport.as_mut() {
        viewport.offset = 0.0;
    }
    iced::widget::operation::scroll_to(
        SIDEBAR_LIST,
        iced::widget::scrollable::AbsoluteOffset {
            x: None,
            y: Some(0.0),
        },
    )
}

fn handle_create_note(state: &mut State) -> Option<iced::Task<Message>> {
    // The field is cleared when the note exists: a refused title stays so it
    // can be corrected.
    let title = state.new_note_title.trim().to_owned();
    let format = new_note_format(state);
    Some(commands::begin_command(
        state,
        commands::CommandInstruction::Note(commands::NoteInstruction::Create { title, format }),
    ))
}

fn handle_clip_submit(state: &mut State) -> iced::Task<Message> {
    let url = state.clip_url.trim().to_owned();
    if url.is_empty() {
        state.clip_message = "enter a page URL".to_owned();
        return iced::Task::none();
    }
    let Some(directory) = state.settings_dir.as_deref() else {
        state.clip_message = "web clipping needs Mneme's configuration directory".to_owned();
        return iced::Task::none();
    };
    let settings = match mneme_desktop::notes::workers::clip::Settings::read(directory) {
        Ok(Some(settings)) => settings,
        Ok(None) => {
            state.clip_message = format!(
                "create {} before clipping",
                directory.join("web-clipper.json").display()
            );
            return iced::Task::none();
        }
        Err(error) => {
            state.clip_message = format!("web clipper configuration is invalid: {error}");
            return iced::Task::none();
        }
    };
    state.is_clip_form_open = false;
    state.clip_message.clear();
    commands::begin_command(
        state,
        commands::CommandInstruction::WebClip { url, settings },
    )
}

fn handle_import_graph(state: &mut State) -> iced::Task<Message> {
    let Some(kind) = state.import_kind else {
        state.message = "choose a graph or export format first".to_owned();
        return iced::Task::none();
    };
    let directory = state.import_path.trim();
    if directory.is_empty() {
        state.message = "enter the folder path to import".to_owned();
        return iced::Task::none();
    }
    state.import_kind = None;
    commands::begin_command(
        state,
        commands::CommandInstruction::Note(commands::NoteInstruction::ImportGraph {
            kind,
            directory: std::path::PathBuf::from(directory),
        }),
    )
}

/// The format a new note is created in: the user's pick, otherwise the
/// vault's preferred format once the index is loaded, otherwise AsciiDoc.
fn new_note_format(state: &State) -> mneme_notes::Format {
    state
        .new_note_format
        .or_else(|| state.index.as_ref().map(|index| index.preferred_format()))
        .unwrap_or(mneme_notes::Format::AsciiDoc)
}

/// The format of the open note, read from its path.
fn open_note_format(state: &State) -> mneme_notes::Format {
    state
        .controller
        .as_ref()
        .map_or(mneme_notes::Format::AsciiDoc, |controller| {
            mneme_notes::Format::of_path(&controller.state().path)
        })
}

/// Switch between the rendered view and the whole source; the caret stays
/// where it is, so the rendered view opens the part that holds it.
fn toggle_source(state: &mut State) -> iced::Task<Message> {
    state.editing.writing = match state.editing.writing {
        editing::Writing::Rendered => editing::Writing::Source,
        editing::Writing::Source => editing::Writing::Rendered,
    };
    match state.editing.writing {
        editing::Writing::Source => {
            editing::leave_part(state);
            state.message = "editing the source".to_owned();
        }
        editing::Writing::Rendered => {
            state.message = "editing the rendered note".to_owned();
        }
    }
    focus_source_editor(state)
}

/// In the rendered view, open the part that holds the source caret so the
/// editor a focus request names is on screen.
fn open_rendered_part(state: &mut State) {
    let is_editable = state
        .controller
        .as_ref()
        .is_some_and(|controller| controller.state().unavailable.is_none());
    if state.editing.writing == editing::Writing::Rendered && is_editable {
        editing::follow_caret(state);
    }
}

fn handle_search_notes(state: &mut State) -> Option<iced::Task<Message>> {
    let outcome = match state.index.as_ref() {
        Some(index) => mneme_notes::search::run(
            index,
            &state.note_filter,
            mneme_notes::search::SEARCH_RESULT_LIMIT,
        )
        .map(|report| mneme_desktop::notes::NoteSearch::from_report(index, report))
        .map_err(|refusal| refusal.reason()),
        None => Err("search unavailable: the note index is still loading".to_owned()),
    };
    reads::apply_search(state, outcome);
    state.search_offset = 0;
    state.replacement_preview = None;
    state.replacement_message.clear();
    state.navigation.sidebar = navigation::SidebarMode::Search;
    Some(iced::Task::none())
}

fn add_bookmark(
    state: &mut State,
    target: mneme_desktop::notes::pins::Target,
) -> iced::Task<Message> {
    if state.bookmarks.contains(&target) {
        state.message = "That bookmark is already in the sidebar".to_owned();
        return iced::Task::none();
    }
    let label = mneme_desktop::notes::pins::label(&target, state.index.as_deref());
    let next = mneme_desktop::notes::pins::inserted(&state.bookmarks, target);
    if replace_bookmarks(state, next) {
        state.message = format!("Bookmark added: {label}");
    }
    iced::Task::none()
}

fn replace_bookmarks(
    state: &mut State,
    bookmarks: Vec<mneme_desktop::notes::pins::Target>,
) -> bool {
    if bookmarks == state.bookmarks {
        return false;
    }
    let persisted = match state.prefs.as_mut() {
        Some(store) => store.put("bookmarks", &bookmarks),
        None => Ok(()),
    };
    match persisted {
        Ok(()) => {
            state.bookmarks = bookmarks;
            state.bookmarks_message = if state.prefs.is_some() {
                String::new()
            } else {
                "Bookmarks last for this session without a settings directory".to_owned()
            };
            true
        }
        Err(error) => {
            state.bookmarks_message = format!("Bookmarks were not saved: {error}");
            false
        }
    }
}

fn open_bookmark(state: &mut State, position: usize) -> iced::Task<Message> {
    let Some(target) = state.bookmarks.get(position).cloned() else {
        return iced::Task::none();
    };
    match &target {
        mneme_desktop::notes::pins::Target::Document { .. } => {
            open_bookmarked_note(state, &target, None)
        }
        mneme_desktop::notes::pins::Target::Heading {
            heading,
            level,
            occurrence,
            ..
        } => open_bookmarked_note(state, &target, Some((heading, *level, *occurrence))),
        mneme_desktop::notes::pins::Target::Search { query, mode } => {
            let scroll = handle_note_filter(state, query.clone());
            if *mode == mneme_desktop::notes::pins::SearchMode::Content {
                let search = handle_search_notes(state).unwrap_or_else(iced::Task::none);
                iced::Task::batch([scroll, search])
            } else {
                scroll
            }
        }
    }
}

fn open_bookmarked_note(
    state: &mut State,
    target: &mneme_desktop::notes::pins::Target,
    heading: Option<(&str, u8, usize)>,
) -> iced::Task<Message> {
    let Some(index) = state.index.as_deref() else {
        state.message = "Bookmark is waiting for the note index".to_owned();
        return iced::Task::none();
    };
    let Some(document) = mneme_desktop::notes::pins::resolve_document(target, Some(index)) else {
        state.message = "Bookmark note is missing or archived".to_owned();
        return iced::Task::none();
    };
    if let Some((text, level, occurrence)) = heading {
        if state
            .controller
            .as_ref()
            .is_some_and(|controller| controller.state().document == document)
        {
            return navigation::jump_to_bookmarked_heading(state, text, level, occurrence);
        }
        state.navigation.pending_heading = Some(navigation::PendingHeading::Bookmark {
            text: text.to_owned(),
            level,
            occurrence,
        });
    } else {
        state.navigation.pending_heading = None;
    }
    open_note(state, document)
}

fn move_bookmark(
    state: &mut State,
    position: usize,
    direction: mneme_desktop::notes::pins::MoveDirection,
) -> iced::Task<Message> {
    let Some(bookmarks) = mneme_desktop::notes::pins::moved(&state.bookmarks, position, direction)
    else {
        return iced::Task::none();
    };
    if replace_bookmarks(state, bookmarks) {
        state.message = "Bookmarks reordered".to_owned();
    }
    iced::Task::none()
}

fn remove_bookmark(state: &mut State, position: usize) -> iced::Task<Message> {
    let Some(bookmarks) = mneme_desktop::notes::pins::removed(&state.bookmarks, position) else {
        return iced::Task::none();
    };
    if replace_bookmarks(state, bookmarks) {
        state.message = "Bookmark removed".to_owned();
    }
    iced::Task::none()
}

fn handle_more_search_lines(
    state: &mut State,
    document: mneme_core::RecordId,
) -> iced::Task<Message> {
    let Some(search) = state.search.as_ref() else {
        state.search_message = "search results are no longer available".to_owned();
        return iced::Task::none();
    };
    let Some(index) = state.index.as_ref() else {
        state.search_message = "search index is no longer available".to_owned();
        return iced::Task::none();
    };
    let Some(hit) = search.hits.iter().find(|hit| hit.note.document == document) else {
        state.search_message = "that note is not in the current search results".to_owned();
        return iced::Task::none();
    };
    if hit.lines.len() >= hit.lines_total {
        return iced::Task::none();
    }
    let query = search.query.clone();
    let offset = hit.lines.len();
    let title = hit.note.title.clone();
    let page = mneme_notes::search::lines_for(
        index,
        document,
        &query,
        offset,
        mneme_notes::search::SEARCH_LINE_PAGE_SIZE,
    );
    match page {
        Ok(lines) if !lines.is_empty() => {
            if let Some(hit) = state.search.as_mut().and_then(|search| {
                search
                    .hits
                    .iter_mut()
                    .find(|hit| hit.note.document == document)
            }) {
                hit.lines.extend(lines);
            }
        }
        Ok(_) => {
            state.search_message = format!("could not load more matching lines for {title}");
        }
        Err(refusal) => {
            state.search_message = format!(
                "could not load more matching lines for {}: {}",
                title,
                refusal.reason()
            );
        }
    }
    iced::Task::none()
}

fn handle_search_results_page(state: &mut State, forward: bool) -> iced::Task<Message> {
    let total = state.search.as_ref().map_or(0, |search| search.hits.len());
    let last_start = total.saturating_sub(1) / SEARCH_NOTE_PAGE_SIZE * SEARCH_NOTE_PAGE_SIZE;
    state.search_offset = if forward {
        state
            .search_offset
            .saturating_add(SEARCH_NOTE_PAGE_SIZE)
            .min(last_start)
    } else {
        state.search_offset.saturating_sub(SEARCH_NOTE_PAGE_SIZE)
    };
    scroll_sidebar_to_top(state)
}

fn handle_replacement_review_page(state: &mut State, forward: bool) -> iced::Task<Message> {
    let total = state
        .replacement_preview
        .as_ref()
        .map_or(0, |preview| preview.changes.len());
    let last_start =
        total.saturating_sub(1) / REPLACEMENT_REVIEW_PAGE_SIZE * REPLACEMENT_REVIEW_PAGE_SIZE;
    state.replacement_offset = if forward {
        state
            .replacement_offset
            .saturating_add(REPLACEMENT_REVIEW_PAGE_SIZE)
            .min(last_start)
    } else {
        state
            .replacement_offset
            .saturating_sub(REPLACEMENT_REVIEW_PAGE_SIZE)
    };
    scroll_sidebar_to_top(state)
}

fn handle_preview_replace(state: &mut State) -> iced::Task<Message> {
    let Some(search) = state.search.as_ref() else {
        state.replacement_message = "run Search before previewing a replacement".to_owned();
        return iced::Task::none();
    };
    let query = search.query.clone();
    if query != state.note_filter.trim() {
        state.replacement_message = "run Search again to refresh the current query".to_owned();
        return iced::Task::none();
    }
    if state.replacement_find.is_empty() {
        state.replacement_message = "enter the literal text to find".to_owned();
        return iced::Task::none();
    }
    state.replacement_preview = None;
    state.replacement_offset = 0;
    state.replacement_message = "building an exhaustive replacement review …".to_owned();
    let find = state.replacement_find.clone();
    let replacement = state.replacement_text.clone();
    let instruction =
        commands::CommandInstruction::Note(commands::NoteInstruction::PreviewReplace {
            query,
            find,
            replacement,
        });
    commands::begin_command(state, instruction)
}

fn handle_commit_replace(state: &mut State) -> iced::Task<Message> {
    let Some(preview) = state.replacement_preview.clone() else {
        state.replacement_message = "preview the replacement before committing it".to_owned();
        return iced::Task::none();
    };
    state.replacement_message = "committing all reviewed changes as one revision …".to_owned();
    commands::begin_command(
        state,
        commands::CommandInstruction::Note(commands::NoteInstruction::CommitReplace(preview)),
    )
}

fn open_search_line(
    state: &mut State,
    document: mneme_core::RecordId,
    line: usize,
) -> iced::Task<Message> {
    if state
        .controller
        .as_ref()
        .is_some_and(|controller| controller.state().document == document)
    {
        state.pending_search_line = None;
        if matches!(state.work.load_wait, LoadWait::Note(_)) {
            cancel_load(state);
            state.work.load_status.clear();
        }
        let line = line
            .saturating_sub(1)
            .min(state.editor.line_count().saturating_sub(1));
        state.editor.move_to(iced::widget::text_editor::Cursor {
            position: iced::widget::text_editor::Position { line, column: 0 },
            selection: None,
        });
        open_rendered_part(state);
        return focus_source_editor(state);
    }
    state.pending_search_line = Some((document, line));
    begin_note_load(state, document, open_announcement())
}

fn handle_edit(
    state: &mut State,
    action: iced::widget::text_editor::Action,
) -> iced::Task<Message> {
    let is_edit = action.is_edit();
    editing::perform(state, action);
    if !is_edit {
        // Focus, click, drag, scroll, selection and cursor moves change the
        // editor view only; they must never persist a draft (DesktopAudit-9).
        return iced::Task::none();
    }
    let task = persist_editor_text(state);
    editing::refresh_completion(state);
    task
}

/// Persist the editor's text as the open note's draft after a change.
///
/// Typing, undo and redo, replacements, completions and checklist toggles all
/// change the text through this one path.
fn persist_editor_text(state: &mut State) -> iced::Task<Message> {
    // A command in flight compares this counter, not the text: an edit made
    // while it ran must never be replaced by the command result (DesktopAudit-11).
    state.edit_sequence = state.edit_sequence.saturating_add(1);
    let text = state.editor.text();
    let outcome = {
        let Some(controller) = state.controller.as_mut() else {
            return iced::Task::none();
        };
        if controller.state().unavailable.is_some() {
            Err("the document is unavailable; the draft was not saved".to_owned())
        } else if text == controller.state().source {
            // The buffer is back to the committed text: there is no draft.
            if controller.state().draft.is_some() {
                controller
                    .discard_draft()
                    .map(|()| "editor matches the committed source".to_owned())
                    .map_err(|error| error.to_string())
            } else {
                Ok(String::new())
            }
        } else {
            controller
                .set_draft(text.as_str())
                .map(|()| String::new())
                .map_err(|error| error.to_string())
        }
    };
    if state.history_selected_sequence.is_some() {
        reads::clear_history_comparison(state);
    }
    match outcome {
        Ok(message) => {
            if !message.is_empty() {
                state.message = message;
            }
            state.refresh_preview();
            if state.editing.active_part.is_some() {
                editing::follow_caret(state);
            }
            reads::begin_images(state)
        }
        Err(message) => {
            state.message = message;
            iced::Task::none()
        }
    }
}

fn handle_attach_image(state: &mut State) -> iced::Task<Message> {
    if state.work.command.instruction.is_some() {
        state.attachments.message = "wait for the current workspace command to finish".to_owned();
        return iced::Task::none();
    }
    let Some(document) = state
        .controller
        .as_ref()
        .map(|controller| controller.state())
    else {
        state.attachments.message = "open a note before attaching an image".to_owned();
        return iced::Task::none();
    };
    if document.unavailable.is_some() {
        state.attachments.message =
            "the current note is unavailable; image import was not started".to_owned();
        return iced::Task::none();
    }
    let path = state.attachments.path.trim();
    if path.is_empty() {
        state.attachments.message = "enter a local image path".to_owned();
        return iced::Task::none();
    }
    let path = std::path::PathBuf::from(path);
    let caption = state.attachments.caption.clone();
    if caption
        .chars()
        .take(mneme_doc::images::MAX_CAPTION_CHARS + 1)
        .count()
        > mneme_doc::images::MAX_CAPTION_CHARS
        || caption
            .chars()
            .any(|character| character == '\n' || character == '\r')
    {
        state.attachments.message = format!(
            "caption must be one line and at most {} characters",
            mneme_doc::images::MAX_CAPTION_CHARS
        );
        return iced::Task::none();
    }
    let base = document.revision;
    let scope = document.scope.clone();
    let Ok(nonce) = mneme_store::payload::random_bytes() else {
        state.attachments.message =
            "a fresh command identity is unavailable; image import was not started".to_owned();
        return iced::Task::none();
    };
    let key = format!(
        "desktop-image-{}",
        mneme_core::RecordId::from_bytes(nonce).to_hex()
    );
    state.attachments.message = "importing the local image off the UI thread …".to_owned();
    commands::begin_command(
        state,
        commands::CommandInstruction::ImageImport {
            images: vec![commands::ImageSource {
                origin: commands::ImageOrigin::File(path),
                caption,
            }],
            scope,
            base,
            key,
        },
    )
}

/// The caption a dropped image takes: its file name without the extension,
/// cut to the caption bound.
fn dropped_caption(path: &std::path::Path) -> String {
    path.file_stem()
        .map(|stem| stem.to_string_lossy().replace(['\n', '\r'], " "))
        .unwrap_or_default()
        .chars()
        .take(mneme_doc::images::MAX_CAPTION_CHARS)
        .collect()
}

/// Take in a file dropped on the window: an image is attached to the open
/// note, a note file in this vault's folder opens and one from elsewhere is
/// imported as a new note; anything else is refused with a reason.
fn handle_drop(state: &mut State, path: std::path::PathBuf) -> iced::Task<Message> {
    match mneme_desktop::notes::intake::transfer::classify(&path) {
        mneme_desktop::notes::intake::transfer::Dropped::Image => {
            let caption = dropped_caption(&path);
            state.attachments.queue.push(commands::ImageSource {
                origin: commands::ImageOrigin::File(path),
                caption,
            });
            start_queued_images(state)
        }
        mneme_desktop::notes::intake::transfer::Dropped::Note => open_dropped_note(state, path),
        mneme_desktop::notes::intake::transfer::Dropped::Other => {
            state.message = format!(
                "{} is not a PNG or JPEG image or a Markdown or AsciiDoc note",
                path.display()
            );
            iced::Task::none()
        }
    }
}

/// Open a dropped note file that this folder vault already holds, or import
/// it as a new note.
fn open_dropped_note(state: &mut State, path: std::path::PathBuf) -> iced::Task<Message> {
    let folder = state
        .vault
        .as_ref()
        .and_then(mneme_desktop::notes::Vault::folder);
    let held = folder
        .zip(std::fs::canonicalize(&path).ok())
        .and_then(|(folder, file)| {
            file.strip_prefix(&folder)
                .ok()
                .map(|relative| relative.to_string_lossy().replace('\\', "/"))
        });
    if let Some(relative) = held {
        let document = state
            .index
            .as_ref()
            .and_then(|index| index.at_path(&relative))
            .map(|note| note.document);
        return match document {
            Some(document) => open_note(state, document),
            None => {
                state.message = format!(
                    "{relative} is in this vault's folder; the next folder sync imports it"
                );
                iced::Task::none()
            }
        };
    }
    commands::begin_command(
        state,
        commands::CommandInstruction::Note(commands::NoteInstruction::ImportFile(path)),
    )
}

/// Import the images waiting in the queue, together, when no command runs and
/// a note can take them.
fn start_queued_images(state: &mut State) -> iced::Task<Message> {
    if state.attachments.queue.is_empty() || state.work.command.instruction.is_some() {
        return iced::Task::none();
    }
    let Some(document) = state
        .controller
        .as_ref()
        .map(|controller| controller.state())
        .filter(|document| document.unavailable.is_none())
    else {
        state.attachments.queue.clear();
        state.message = "open a note to attach images to it".to_owned();
        return iced::Task::none();
    };
    let base = document.revision;
    let scope = document.scope.clone();
    let Ok(nonce) = mneme_store::payload::random_bytes() else {
        state.attachments.queue.clear();
        state.attachments.message =
            "a fresh command identity is unavailable; image import was not started".to_owned();
        return iced::Task::none();
    };
    let key = format!(
        "desktop-image-{}",
        mneme_core::RecordId::from_bytes(nonce).to_hex()
    );
    let images = std::mem::take(&mut state.attachments.queue);
    let message = match images.len() {
        1 => "importing the image off the UI thread …".to_owned(),
        count => format!("importing {count} images off the UI thread …"),
    };
    commands::report_image(state, message);
    commands::begin_command(
        state,
        commands::CommandInstruction::ImageImport {
            images,
            scope,
            base,
            key,
        },
    )
}

fn handle_save(state: &mut State) -> iced::Task<Message> {
    commands::begin_command(
        state,
        commands::CommandInstruction::Document(commands::DocumentInstruction::SaveDraft),
    )
}

fn handle_refresh(state: &mut State) -> iced::Task<Message> {
    commands::begin_command(
        state,
        commands::CommandInstruction::Document(commands::DocumentInstruction::Refresh(
            commands::RefreshCause::Requested,
        )),
    )
}

/// Today's local calendar date for the agenda, from the daily notes' clock
/// (the local zone's TZif offset, or UTC when no zone can be read).
fn local_today_from_system_clock() -> Option<String> {
    let local = mneme_desktop::notes::daily::now()?;
    mneme_notes::editing::tasks::parse_date(&local.date_time.date_text())
}

/// Revalidate through a background metadata read.
///
/// The read never opens the workspace on the UI thread; its result decides
/// whether a refresh command is dispatched (DesktopAudit-1, DesktopAudit-10).
fn handle_revalidate(state: &mut State) -> iced::Task<Message> {
    state.local_date_ticks = state.local_date_ticks.saturating_add(1);
    if state.local_date_ticks >= LOCAL_DATE_CHECK_TICKS {
        state.local_date_ticks = 0;
        let today = local_today_from_system_clock();
        if state.local_today != today {
            state.local_today = today;
            state.refresh_embeds();
        }
    }
    if let Some(sync) = begin_folder_sync(state) {
        return sync;
    }
    if state.controller.is_none() {
        // There is no open note to compare: the poll stays silent.
        return iced::Task::none();
    }
    if state.work.command.instruction.is_some() {
        // The command's own result refreshes the shell; the automatic poll is
        // skipped while one is in flight.
        return iced::Task::none();
    }
    reads::begin_read(state, reads::ReadKind::Metadata, None)
}

/// Revalidation ticks between two syncs of a folder vault: about six seconds.
const FOLDER_SYNC_TICKS: u32 = 3;
/// Thirty two-second revalidation ticks keep agenda dates current.
const LOCAL_DATE_CHECK_TICKS: u8 = 30;

/// Start a sync of a folder vault every [`FOLDER_SYNC_TICKS`] revalidations
/// while no command runs.
fn begin_folder_sync(state: &mut State) -> Option<iced::Task<Message>> {
    let scan = state.folder_scan.clone()?;
    if state.work.command.instruction.is_some() {
        return None;
    }
    state.folder_ticks = state.folder_ticks.saturating_add(1);
    if state.folder_ticks < FOLDER_SYNC_TICKS {
        return None;
    }
    state.folder_ticks = 0;
    Some(commands::begin_command(
        state,
        commands::CommandInstruction::FolderSync(Box::new(scan)),
    ))
}

fn handle_commit_property(state: &mut State) -> Option<iced::Task<Message>> {
    let Some(selection) = state.property_selection.clone() else {
        state.message = "document has no bound entity".to_owned();
        return Some(iced::Task::none());
    };
    if state.property_stale {
        state.message = "the property form is stale; reload the note before committing".to_owned();
        return Some(iced::Task::none());
    }
    if state.property_read_only {
        state.message =
            "this property value is read-only; unsupported typed values are not edited".to_owned();
        return Some(iced::Task::none());
    }
    if state.property_name.trim().is_empty() {
        state.message = "property name is required".to_owned();
        return Some(iced::Task::none());
    }
    let name = state.property_name.trim().to_owned();
    let Some(original) = state
        .controller
        .as_ref()
        .and_then(|controller| bound_entity(controller.state()))
        .and_then(|entity| {
            entity
                .editable_properties
                .iter()
                .find(|property| property.name == name)
        })
        .map(|property| property.value.clone())
    else {
        state.message = "the property form no longer matches this entity".to_owned();
        return Some(iced::Task::none());
    };
    let value = match parse_property_text(&original, &state.property_value) {
        Ok(value) => value,
        Err(error) => {
            state.message = error;
            return Some(iced::Task::none());
        }
    };
    Some(commands::begin_command(
        state,
        commands::CommandInstruction::Document(commands::DocumentInstruction::EditProperty {
            selection,
            name,
            value,
        }),
    ))
}

fn handle_clear_binding(state: &mut State) -> Option<iced::Task<Message>> {
    let Some(selection) = state.property_selection.clone() else {
        state.message = "document has no bound entity".to_owned();
        return Some(iced::Task::none());
    };
    Some(commands::begin_command(
        state,
        commands::CommandInstruction::Document(commands::DocumentInstruction::ChangeBinding {
            selection,
            entity: None,
        }),
    ))
}

fn handle_table_filter(state: &mut State, text: String) -> iced::Task<Message> {
    let was_empty = state.table_filter.trim().is_empty();
    state.table_filter = text;
    state.table_offset = 0;
    state.table_selection = None;
    // A keystroke must not re-read the workspace: applying the filter is an
    // explicit submit. It still supersedes a running reload, so a page read for
    // the previous filter text is discarded instead of overwriting the field
    // the user is typing in (DesktopAudit-10).
    cancel_pending_panels(state);
    // Clearing the filter restores the full page at once.
    if state.table_filter.trim().is_empty() && !was_empty {
        return begin_panel_load(state, PanelScope::Table);
    }
    state.table_message = "filter edited; press Enter or Apply filter to reload".to_owned();
    iced::Task::none()
}

fn handle_table_sort(state: &mut State, column: String) -> iced::Task<Message> {
    state.table_sort = Some(match &state.table_sort {
        Some(sort) if sort.column == column => mneme_desktop::model::TableSort {
            column,
            descending: !sort.descending,
        },
        _ => mneme_desktop::model::TableSort {
            column,
            descending: false,
        },
    });
    state.table_offset = 0;
    state.table_selection = None;
    begin_panel_load(state, PanelScope::Table)
}

fn handle_table_prev(state: &mut State) -> iced::Task<Message> {
    state.table_offset = state.table_offset.saturating_sub(state.table_limit);
    state.table_selection = None;
    begin_panel_load(state, PanelScope::Table)
}

fn handle_table_next(state: &mut State) -> iced::Task<Message> {
    if let Some(page) = state.table.as_ref()
        && page.offset + page.rows.len() < page.total_matching
    {
        state.table_offset = state.table_offset.saturating_add(page.limit);
        state.table_selection = None;
        return begin_panel_load(state, PanelScope::Table);
    }
    iced::Task::none()
}

fn handle_table_cell(state: &mut State, row: mneme_core::RecordId, column: String) {
    state.table_selection = Some((row, column.clone()));
    state.table_value.clear();
    if let Some(cell) = state
        .table
        .as_ref()
        .and_then(|page| page.cell(row, &column))
        .cloned()
    {
        state.table_message = if cell.mapping.is_some() {
            state.table_value = cell.display;
            "authored cell selected; edit the typed cell value".to_owned()
        } else {
            cell.explanation
                .unwrap_or_else(|| "cell is read-only".to_owned())
        };
    }
}

fn handle_commit_table_cell(state: &mut State) -> Option<iced::Task<Message>> {
    let Some(page) = state.table.clone() else {
        state.table_message = "no table page is loaded".to_owned();
        return Some(iced::Task::none());
    };
    let Some((row, column)) = state.table_selection.clone() else {
        state.table_message = "select a table cell first".to_owned();
        return Some(iced::Task::none());
    };
    let value = match page.cell(row, &column) {
        Some(cell) => match cell.value_from_text(&state.table_value) {
            Ok(value) => value,
            Err(error) => {
                state.table_message = error.to_string();
                return Some(iced::Task::none());
            }
        },
        None => {
            state.table_message = "selected cell is not on this page".to_owned();
            return Some(iced::Task::none());
        }
    };
    Some(commands::begin_command(
        state,
        commands::CommandInstruction::Document(commands::DocumentInstruction::EditTableCell {
            page: Box::new(page),
            row,
            column,
            value,
        }),
    ))
}

fn handle_graph_node(state: &mut State, node: mneme_core::RecordId) {
    state.graph_selection = Some(GraphSelection::Node(node));
    state.graph_message =
        "entity selected; associated documents and evidence are shown below".to_owned();
}

fn handle_graph_edge(state: &mut State, edge: mneme_core::RecordId) {
    state.graph_selection = Some(GraphSelection::Edge(edge));
    state.graph_message =
        "edge selected; available canonical relation provenance is shown below".to_owned();
}

fn handle_inspect_claim(state: &mut State, claim: mneme_core::RecordId) -> iced::Task<Message> {
    reads::begin_read(state, reads::ReadKind::Claim, Some(claim))
}

fn handle_inspect_evidence(
    state: &mut State,
    evidence: mneme_core::RecordId,
) -> iced::Task<Message> {
    reads::begin_read(state, reads::ReadKind::Evidence, Some(evidence))
}

fn handle_inspect_checkpoint(
    state: &mut State,
    checkpoint: mneme_core::RecordId,
) -> iced::Task<Message> {
    reads::begin_read(state, reads::ReadKind::Checkpoint, Some(checkpoint))
}

fn handle_run_recall(state: &mut State) -> Option<iced::Task<Message>> {
    let Some(runner) = state.recall_runner.clone() else {
        state.recall_message = "no workspace is open".to_owned();
        return Some(iced::Task::none());
    };
    let query = state.recall_query.trim().to_owned();
    if query.is_empty() {
        state.recall_message = "enter a recall query".to_owned();
        return Some(iced::Task::none());
    }
    let (query_id, cancellation) = state.recall.begin(query.clone());
    state.recall_message = format!("query {query_id} running");
    let task_query = query.clone();
    Some(iced::Task::perform(
        async move {
            runner
                .recall(&task_query, 500, cancellation)
                .map_err(|error| error.to_string())
        },
        move |result| Message::RecallFinished {
            query_id,
            query,
            result: Box::new(result),
        },
    ))
}

fn handle_cancel_recall(state: &mut State) {
    if state.recall.cancel() {
        state.recall_message = "cancellation requested".to_owned();
    } else {
        state.recall_message = "no recall query is running".to_owned();
    }
}

fn handle_recall_finished(
    state: &mut State,
    query_id: u64,
    query: String,
    result: Box<Result<mneme_recall::Response, String>>,
) {
    let is_accepted = state.recall.finish(
        query_id,
        query,
        (*result).map_err(mneme_desktop::model::UiError::State),
    );
    if is_accepted {
        state.recall_message = format!("query {query_id} finished");
    } else {
        state.recall_message =
            format!("query {query_id} was superseded and did not replace the active view");
    }
}

fn assistant_setup_message(state: &State) -> String {
    let path = state.settings_dir.as_ref().map_or_else(
        || {
            "$XDG_CONFIG_HOME/mneme/note-assistant.json (or ~/.config/mneme/note-assistant.json)"
                .to_owned()
        },
        |directory| directory.join("note-assistant.json").display().to_string(),
    );
    format!(
        "Assistant is off. Create {path} as JSON with settings, model.{{adapter_id, adapter_version, model_id, model_revision, artifact_digest, tokenizer_id, tokenizer_digest}}, worker.{{executable, args}}, and limits.{{max_input_bytes, max_output_bytes, max_wall_time_ms}}; use profile mneme-note-assistant-v1 and restart Mneme."
    )
}

fn assistant_is_configured(state: &mut State) -> bool {
    if let Some(problem) = state.assistant_config_problem.as_ref() {
        state.assistant.message = format!("assistant configuration unavailable: {problem}");
        return false;
    }
    if state.assistant_settings.is_none() {
        state.assistant.message = assistant_setup_message(state);
        return false;
    }
    true
}

fn open_assistant(state: &mut State) -> iced::Task<Message> {
    state.context_tab = ContextTab::Assistant;
    state.assistant.output = None;
    state.assistant.message.clear();
    if !assistant_is_configured(state) {
        return iced::Task::none();
    }
    iced::widget::operation::focus(FOCUS_ASSISTANT_QUERY)
}

fn start_assistant_ask(state: &mut State) -> iced::Task<Message> {
    state.context_tab = ContextTab::Assistant;
    if !assistant_is_configured(state) {
        return iced::Task::none();
    }
    let query = state.assistant.query.trim().to_owned();
    if query.is_empty() {
        state.assistant.message = "enter a question for your notes".to_owned();
        return iced::Task::none();
    }
    start_assistant(
        state,
        mneme_desktop::notes::workers::assistant::Request::Ask(query),
    )
}

fn start_assistant_summary(state: &mut State) -> iced::Task<Message> {
    state.context_tab = ContextTab::Assistant;
    if !assistant_is_configured(state) {
        return iced::Task::none();
    }
    let Some(controller) = state.controller.as_ref() else {
        state.assistant.message = "open a note before asking for a summary".to_owned();
        return iced::Task::none();
    };
    if controller.state().unavailable.is_some() {
        state.assistant.message = "the open note is unavailable".to_owned();
        return iced::Task::none();
    }
    let document = controller.state().document;
    let title = controller.state().title.clone();
    let source = mneme_desktop::notes::workers::assistant::SelectedSource {
        document,
        title,
        text: state.editor.text(),
    };
    start_assistant(
        state,
        mneme_desktop::notes::workers::assistant::Request::Summarize(source),
    )
}

fn start_assistant_draft(state: &mut State) -> iced::Task<Message> {
    state.context_tab = ContextTab::Assistant;
    if !assistant_is_configured(state) {
        return iced::Task::none();
    }
    let Some(controller) = state.controller.as_ref() else {
        state.assistant.message = "open a note and select text before drafting".to_owned();
        return iced::Task::none();
    };
    if controller.state().unavailable.is_some() {
        state.assistant.message = "the open note is unavailable".to_owned();
        return iced::Task::none();
    }
    let document = controller.state().document;
    let title = controller.state().title.clone();
    let selection = match state.editing.writing {
        editing::Writing::Source => state.editor.selection(),
        editing::Writing::Rendered if state.editing.active_part.is_some() => {
            state.editing.part_editor.selection()
        }
        editing::Writing::Rendered => None,
    };
    let Some(selection) = selection.filter(|text| !text.trim().is_empty()) else {
        state.assistant.message = "select text in the note before drafting".to_owned();
        return iced::Task::none();
    };
    start_assistant(
        state,
        mneme_desktop::notes::workers::assistant::Request::Draft {
            document,
            title,
            selection,
        },
    )
}

fn start_assistant(
    state: &mut State,
    request: mneme_desktop::notes::workers::assistant::Request,
) -> iced::Task<Message> {
    let Some(settings) = state.assistant_settings.clone() else {
        state.assistant.message = assistant_setup_message(state);
        return iced::Task::none();
    };
    let Some(vault) = state.vault.clone() else {
        state.assistant.message = "no workspace is open".to_owned();
        return iced::Task::none();
    };
    if let Some(active) = state.assistant.active.as_ref() {
        active.control.cancel();
    }
    state.assistant.next_id = state.assistant.next_id.saturating_add(1);
    let run_id = state.assistant.next_id;
    let control = mneme_recall::inference::InvocationControl::new();
    state.assistant.active = Some(AssistantRun {
        id: run_id,
        control: control.clone(),
    });
    state.assistant.output = None;
    state.assistant.message = "assistant request running · Esc cancels".to_owned();
    iced::Task::perform(
        async move {
            mneme_desktop::notes::workers::assistant::run(
                &vault,
                Some(&settings),
                request,
                &control,
            )
        },
        move |result| Message::AssistantFinished {
            run_id,
            result: Box::new(result),
        },
    )
}

fn cancel_assistant(state: &mut State) {
    if let Some(active) = state.assistant.active.as_ref() {
        active.control.cancel();
        state.assistant.message = "cancellation requested".to_owned();
    } else {
        state.assistant.message = "no assistant request is running".to_owned();
    }
}

fn finish_assistant(
    state: &mut State,
    run_id: u64,
    result: Result<mneme_desktop::notes::workers::assistant::Output, String>,
) {
    if !state
        .assistant
        .active
        .as_ref()
        .is_some_and(|active| active.id == run_id)
    {
        return;
    }
    state.assistant.active = None;
    match result {
        Ok(output) => {
            state.assistant.output = Some(output);
            state.assistant.message = "assistant result ready".to_owned();
        }
        Err(error) => {
            state.assistant.output = None;
            state.assistant.message = format!("assistant request failed: {error}");
        }
    }
}

fn insert_assistant_proposal(state: &mut State) -> iced::Task<Message> {
    let proposal = match state.assistant.output.as_ref() {
        Some(mneme_desktop::notes::workers::assistant::Output::Proposal {
            text, sources, ..
        }) => sources
            .first()
            .map(|source| (text.clone(), source.document)),
        Some(mneme_desktop::notes::workers::assistant::Output::Answer { .. }) | None => None,
    };
    let Some((text, document)) = proposal else {
        state.assistant.message = "there is no text proposal to insert".to_owned();
        return iced::Task::none();
    };
    let Some(controller) = state.controller.as_ref() else {
        state.assistant.message = "open the proposal's source note before inserting".to_owned();
        return iced::Task::none();
    };
    if controller.state().document != document {
        state.assistant.message = "open the proposal's source note before inserting".to_owned();
        return iced::Task::none();
    }
    if controller.state().unavailable.is_some() {
        state.assistant.message = "the open note is unavailable; proposal not inserted".to_owned();
        return iced::Task::none();
    }
    state.assistant.output = None;
    state.assistant.message =
        "inserted as one undoable edit; the note remains an unsaved draft".to_owned();
    if state.editing.writing == editing::Writing::Source {
        let cursor = state.editor.cursor();
        state.editor.move_to(iced::widget::text_editor::Cursor {
            position: cursor.position,
            selection: None,
        });
        return handle_edit(
            state,
            iced::widget::text_editor::Action::Edit(iced::widget::text_editor::Edit::Paste(
                std::sync::Arc::new(text),
            )),
        );
    }
    insert_assistant_part(state, &text)
}

fn insert_assistant_part(state: &mut State, text: &str) -> iced::Task<Message> {
    let line = state.editing.active_part.as_ref().map_or_else(
        || state.editor.line_count().saturating_sub(1),
        |part| part.start,
    );
    let source = state.editor.text();
    let (updated, inserted_line) =
        mneme_notes::editing::outline::insert_part(&source, open_note_format(state), line, text);
    editing::leave_part(state);
    editing::replace_source(
        state,
        &updated,
        mneme_notes::editing::Caret {
            line: inserted_line,
            column: 0,
        },
    )
}

fn view(state: &State) -> iced::Element<'_, Message> {
    // The pane arrangement follows the width the compositor actually gives the
    // window, not the width it asked for.
    let shell = iced::widget::responsive(move |size| {
        let layout = mneme_desktop::design::ShellLayout::for_width(size.width);
        mneme_desktop::design::shell_frame(
            layout,
            views::header_bar(state, layout),
            views::sidebar(state, layout),
            views::main_pane(state, layout),
            views::context_pane(state, layout),
        )
    });
    let is_picker_open = state.navigation.picker.is_some();
    let keymap = state.keymap.clone();
    let vim_routing = VimKeyRouting {
        is_insert: state.editing.vim.is_enabled()
            && state.editing.vim.mode() == mneme_notes::editing::VimMode::Insert
            && state.editing.is_editor_focused
            && !is_picker_open,
        is_normal: state.editing.vim.is_enabled()
            && state.editing.vim.mode() != mneme_notes::editing::VimMode::Insert
            && state.editing.is_editor_focused,
    };
    let content: iced::Element<'_, Message> =
        match (navigation::picker_view(state), views::export_dialog(state)) {
            (Some(picker), Some(export)) => iced::widget::stack![shell, picker, export].into(),
            (Some(picker), None) => iced::widget::stack![shell, picker].into(),
            (None, Some(export)) => iced::widget::stack![shell, export].into(),
            (None, None) => shell.into(),
        };
    mneme_desktop::keys::KeyLayer::new(content, move |event| {
        if is_picker_open && let Some(message) = navigation::picker_key(event) {
            return Some(mneme_desktop::keys::Claim::Take(message));
        }
        claim_key(event, &keymap, vim_routing)
    })
    .into()
}

#[derive(Clone, Copy)]
struct VimKeyRouting {
    is_insert: bool,
    is_normal: bool,
}

/// Claim the key chords the shell uses as shortcuts before any widget sees
/// them, so a chord works in every focus state and is never typed into a field.
///
/// Escape is shared: the shell cancels or returns, and a focused widget still
/// releases its focus.
fn claim_key(
    event: &iced::keyboard::Event,
    keymap: &mneme_desktop::keys::Keymap,
    vim: VimKeyRouting,
) -> Option<mneme_desktop::keys::Claim<Message>> {
    if vim.is_insert && is_escape_key(event) {
        return None;
    }
    let shortcut = shortcut_for_keymap(event, keymap, vim.is_normal)?;
    let message = Message::Keyboard(event.clone());
    Some(
        if matches!(shortcut, Message::Escape) && is_escape_key(event) {
            mneme_desktop::keys::Claim::Share(message)
        } else {
            mneme_desktop::keys::Claim::Take(message)
        },
    )
}

fn shortcut_hint(state: &State) -> String {
    [
        ("open_switcher", "open"),
        ("open_palette", "commands"),
        ("filter_notes", "filter"),
        ("save", "save"),
    ]
    .into_iter()
    .filter_map(|(command, label)| {
        let chords = state.keymap.chords_for(command);
        (!chords.is_empty()).then(|| format!("{} {label}", chords.join(" / ")))
    })
    .collect::<Vec<_>>()
    .join(" · ")
}

fn shortcut_legend(state: &State) -> String {
    const ENTRIES: &[(&str, &str)] = &[
        ("open_switcher", "open note"),
        ("open_palette", "commands"),
        ("open_today", "today's note"),
        ("back", "back"),
        ("forward", "forward"),
        ("close_tab", "close tab"),
        ("filter_notes", "filter notes"),
        ("new_note", "new note"),
        ("save", "save"),
        ("undo", "undo"),
        ("redo", "redo"),
        ("find", "find"),
        ("toggle_source", "source or preview"),
        ("zoom_in", "zoom in"),
        ("zoom_out", "zoom out"),
        ("zoom_reset", "reset zoom"),
        ("context_links", "links"),
        ("context_properties", "properties"),
        ("context_engine", "engine"),
        ("context_outline", "outline"),
        ("context_assistant", "assistant"),
        ("context_history", "history"),
        ("previous_note", "previous note"),
        ("next_note", "next note"),
        ("accept_proposal", "accept proposal"),
        ("reject_proposal", "reject proposal"),
        ("commit_form", "commit form"),
        ("escape", "cancel or return"),
        ("focus_next", "next field"),
    ];
    let mut entries = Vec::with_capacity(ENTRIES.len().saturating_add(1));
    for (command, label) in ENTRIES {
        let chords = state.keymap.chords_for(command);
        if !chords.is_empty() {
            entries.push(format!("{} {label}", chords.join(" / ")));
        }
    }
    if !state.keymap_problem.is_empty() {
        entries.push(state.keymap_problem.clone());
    }
    entries.join(" · ")
}

/// Width of the shell render evidence surface.
const SHELL_RENDER_WIDTH: u32 = 1200;
/// Height of the shell render evidence surface.
const SHELL_RENDER_HEIGHT: u32 = 800;
/// Width of the shell digest surface used by content-presence checks.
#[cfg(test)]
const SHELL_DIGEST_WIDTH: u32 = 960;
/// Height of the shell digest surface used by content-presence checks.
#[cfg(test)]
const SHELL_DIGEST_HEIGHT: u32 = 640;

/// Render the whole application shell headlessly and report what it drew.
///
/// This is the evidence path for `ui/render` and `ui/visual`: it renders the
/// real three-pane shell (not a specimen widget) in both themes, fails when a
/// pane produced no content, and prints the region ink so a caller can see that
/// the sidebar, editor and context panes were painted (DesktopAudit-8,
/// EvalSuitesAudit-11).
fn render_shell_report(config: &Config) -> Result<String, String> {
    let state = State::new(config.clone());
    let render =
        mneme_desktop::design::render_shell(SHELL_RENDER_WIDTH, SHELL_RENDER_HEIGHT, || {
            view(&state)
        })?;
    Ok(format!(
        "shell {SHELL_RENDER_WIDTH}x{SHELL_RENDER_HEIGHT} dark={} light={} header={} sidebar={} main={} context={} preview_parses={}",
        render.dark_digest,
        render.light_digest,
        render.dark_ink.header,
        render.dark_ink.sidebar,
        render.dark_ink.main,
        render.dark_ink.context,
        state.preview_parses,
    ))
}

/// Digest of one shell render of a model state.
#[cfg(test)]
fn shell_digest(state: &State) -> Result<String, String> {
    let theme = window_theme(state);
    let mut surface = iced_widgets::headless::HeadlessSurface::new(
        SHELL_DIGEST_WIDTH,
        SHELL_DIGEST_HEIGHT,
        theme.palette().background,
    )
    .map_err(|error| format!("headless surface: {error:?}"))?;
    let capture = surface.render::<Message>(view(state), &theme);
    Ok(capture.blake3())
}

fn parse_document(text: &str) -> Result<mneme_core::RecordId, String> {
    mneme_core::RecordId::from_hex(text).map_err(|message| message.to_owned())
}

fn parse_scope(text: &str) -> Result<mneme_core::ScopeId, String> {
    let (class, local) = text
        .split_once(':')
        .ok_or_else(|| "scope must be class:local".to_owned())?;
    let class =
        mneme_core::ScopeClass::parse(class).ok_or_else(|| "unknown scope class".to_owned())?;
    mneme_core::ScopeId::new(class, local).map_err(|message| message.to_owned())
}

#[cfg(test)]
mod tests;
