//! Mneme native workspace shell.
//!
//! The application owns drafts and presentation. Canonical source and entity
//! state remain in the Mneme workspace coordinator.
#![forbid(unsafe_code)]

mod views;

const FOCUS_EDITOR: &str = "mneme.focus.editor";
const FOCUS_NOTE_FILTER: &str = "mneme.focus.note-filter";
const FOCUS_NEW_NOTE: &str = "mneme.focus.new-note";
const FOCUS_PROPERTY_NAME: &str = "mneme.focus.property-name";
const FOCUS_PROPERTY_VALUE: &str = "mneme.focus.property-value";
const FOCUS_TABLE_FILTER: &str = "mneme.focus.table-filter";
const FOCUS_GRAPH_FILTER: &str = "mneme.focus.graph-filter";
const FOCUS_RECALL_QUERY: &str = "mneme.focus.recall-query";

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
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ContextTab {
    Links,
    Properties,
    Engine,
}

const USAGE: &str = "Mneme — local knowledge workspace\n\nUsage: mneme-desktop [OPTIONS]\n\nOptions:\n      --workspace <DIR>        Workspace root (default: $MNEME_WORKSPACE,\n                                $XDG_DATA_HOME/mneme, ~/.local/share/mneme,\n                                then ./mneme)\n      --scope <SCOPE>          Scope to show, CLASS:LOCAL (default: user:default)\n      --document <ID>          Open one document by canonical record ID\n      --render-shell <DIR>     Render the shell headlessly for DIR and print\n                                the region evidence, then exit\n  -h, --help                   Print this help\n  -V, --version                Print version\n";

#[derive(Debug)]
enum Startup {
    Run(Config),
    RenderShell(Config),
    Help,
    Version,
}

fn main() -> iced::Result {
    let config = match parse_args() {
        Ok(Startup::Run(config)) => config,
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
        .theme(|state: &State| {
            mneme_desktop::design::theme(if state.dark {
                mneme_desktop::design::ThemeMode::Dark
            } else {
                mneme_desktop::design::ThemeMode::Light
            })
        })
        .window_size((1360.0, 860.0))
        // The generic sans-serif family may resolve to no registered face; the
        // embedded face then keeps every label readable.
        .default_font(mneme_desktop::typeface::support().body())
        .subscription(subscription)
        .run()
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

fn subscription(_state: &State) -> iced::Subscription<Message> {
    iced::Subscription::batch([
        iced::time::every(std::time::Duration::from_secs(2)).map(|_| Message::Revalidate),
        iced::keyboard::listen().map(Message::Keyboard),
    ])
}

#[derive(Clone, Debug)]
struct Config {
    workspace: std::path::PathBuf,
    scope: mneme_core::ScopeId,
    document: Option<mneme_core::RecordId>,
}

/// How the shell dispatches workspace reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LoadDispatch {
    /// Reads run synchronously inside the update handler.
    ///
    /// Unit tests and `--render-shell` have no running executor, so a load
    /// completes before the handler returns and the result reaches the screen
    /// through the same apply function the background path uses.
    Inline,
    /// Reads run in an iced task and report back with their generation.
    Background,
}

/// The newest storage read this shell dispatched.
///
/// A result applies only while its generation is still the newest, so starting
/// another read, editing the table filter or pressing Escape supersedes a
/// running one (workspace-interface: cancellation for long operations).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LoadWait {
    /// No read is running.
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

struct State {
    dark: bool,
    vault_created: bool,
    vault: Option<mneme_desktop::notes::Vault>,
    notes: Vec<mneme_desktop::notes::NoteSummary>,
    notes_total: usize,
    notes_truncated: bool,
    notes_message: String,
    note_filter: String,
    new_note_title: String,
    show_archived: bool,
    archived_count: usize,
    rename_title: String,
    rename_path: String,
    /// Whether the user edited the rename fields since they were populated.
    rename_dirty: bool,
    settings_message: String,
    search: Option<mneme_desktop::notes::NoteSearch>,
    search_message: String,
    controller: Option<mneme_desktop::model::WorkspaceController>,
    editor: iced::widget::text_editor::Content,
    preview: Vec<mneme_desktop::preview::Block>,
    /// Source text of the cached preview; an unchanged draft reuses the blocks.
    preview_source: String,
    /// Number of preview parses performed, so tests can prove reuse.
    preview_parses: usize,
    preview_limited: bool,
    show_preview: bool,
    links: Option<mneme_desktop::notes::NoteLinks>,
    links_message: String,
    backlink_limit: usize,
    context_tab: ContextTab,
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
    /// Workspace recovery report from startup, when recovery ran.
    recovery: Option<String>,
    /// How this shell dispatches workspace reads.
    dispatch: LoadDispatch,
    /// The newest load generation; an older result is dropped.
    load_generation: u64,
    /// The read that is currently allowed to change the screen.
    load_wait: LoadWait,
    /// Progress of the newest storage read, shown beside the outcome message.
    load_status: String,
    message: String,
}

impl Default for State {
    fn default() -> Self {
        State {
            dark: true,
            vault_created: false,
            vault: None,
            notes: Vec::new(),
            notes_total: 0,
            notes_truncated: false,
            notes_message: String::new(),
            note_filter: String::new(),
            new_note_title: String::new(),
            show_archived: false,
            archived_count: 0,
            rename_title: String::new(),
            rename_path: String::new(),
            rename_dirty: false,
            settings_message: String::new(),
            search: None,
            search_message: String::new(),
            controller: None,
            editor: iced::widget::text_editor::Content::new(),
            preview: Vec::new(),
            preview_source: String::new(),
            preview_parses: 0,
            preview_limited: false,
            show_preview: true,
            links: None,
            links_message: String::new(),
            backlink_limit: BACKLINK_PAGE,
            context_tab: ContextTab::Links,
            property_name: String::new(),
            property_value: String::new(),
            property_selection: None,
            property_read_only: false,
            property_dirty: false,
            property_stale: false,
            table: None,
            table_filter: String::new(),
            table_sort: None,
            table_offset: 0,
            table_limit: mneme_desktop::model::TABLE_DEFAULT_LIMIT,
            table_selection: None,
            table_value: String::new(),
            table_message: String::new(),
            graph: None,
            graph_selection: None,
            graph_message: String::new(),
            graph_filter: String::new(),
            graph_detail_limit: GRAPH_DETAIL_PAGE,
            focus_status: String::new(),
            focus_target: None,
            focus_return: None,
            claim_inspector: None,
            claim_message: String::new(),
            proposal_rationale: String::new(),
            proposal_message: String::new(),
            checkpoints: Vec::new(),
            checkpoint_limit: CHECKPOINT_PAGE,
            checkpoint: None,
            checkpoint_message: String::new(),
            recall: mneme_desktop::model::RecallSession::new(),
            recall_runner: None,
            recall_query: String::new(),
            recall_message: String::new(),
            recovery: None,
            dispatch: LoadDispatch::Inline,
            load_generation: 0,
            load_wait: LoadWait::Idle,
            load_status: String::new(),
            message: String::new(),
        }
    }
}

impl State {
    fn new(config: Config) -> Self {
        let (state, _task) = Self::with_dispatch(config, LoadDispatch::Inline);
        state
    }

    /// Start the running window: storage reads run in background tasks.
    fn start(config: Config) -> (Self, iced::Task<Message>) {
        Self::with_dispatch(config, LoadDispatch::Background)
    }

    fn with_dispatch(config: Config, dispatch: LoadDispatch) -> (Self, iced::Task<Message>) {
        let mut state = State {
            dispatch,
            ..State::default()
        };
        let root = config.workspace;
        let is_created = !root.join(mneme_store::LEDGER_FILE).exists();
        let vault = match mneme_desktop::notes::Vault::ensure(&root, DESKTOP_ACTOR, config.scope) {
            Ok(vault) => vault,
            Err(error) => {
                state.message = format!("workspace {}: {error}", root.display());
                return (state, iced::Task::none());
            }
        };
        state.vault_created = is_created;
        state.recovery = vault.recovery().map(str::to_owned);
        state.vault = Some(vault);
        state.reload_notes();
        let requested = config.document;
        let document = requested.or_else(|| state.notes.first().map(|note| note.document));
        let Some(document) = document else {
            state.message = if is_created {
                format!("workspace created at {}", root.display())
            } else if state.notes.is_empty() {
                "no notes yet".to_owned()
            } else {
                state.notes_message.clone()
            };
            if let Some(recovery) = state.recovery.clone() {
                state.append_message(&format!("recovery: {recovery}"));
            }
            return (state, iced::Task::none());
        };
        // The startup recovery failure survives the load result, which owns the
        // header message from here on.
        let announcement = NoteAnnouncement {
            message: None,
            settings: None,
            suffix: state
                .recovery
                .as_ref()
                .map(|recovery| format!("recovery: {recovery}")),
            is_focus_requested: false,
        };
        let task = begin_note_load(&mut state, document, announcement);
        (state, task)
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
        self.load_generation = self.load_generation.saturating_add(1);
        self.load_wait = wait;
        self.load_status = status.to_owned();
        self.load_generation
    }

    fn reload_notes(&mut self) {
        let Some(vault) = self.vault.as_ref() else {
            return;
        };
        match vault.notes() {
            Ok(listing) => {
                self.archived_count = listing
                    .notes
                    .iter()
                    .filter(|note| mneme_desktop::notes::is_archived_path(&note.path))
                    .count();
                self.notes = listing.notes;
                self.notes_total = listing.total;
                self.notes_truncated = listing.truncated;
                self.notes_message.clear();
                if self
                    .controller
                    .as_ref()
                    .is_some_and(|controller| controller.state().draft.is_none())
                {
                    self.sync_settings();
                }
            }
            Err(error) => {
                self.notes_message = error.to_string();
            }
        }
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

    /// Populate the property form from the bound entity's first editable control.
    ///
    /// The projection selection is captured here, once, so later commits carry
    /// the revision the form was loaded from instead of rebuilding it at click
    /// time (DesktopAudit-4).
    fn load_property_form(&mut self) {
        let selection = self.capture_selection();
        self.load_property_form_from(selection);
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

    /// Capture the projection selection for the bound entity.
    ///
    /// This opens the workspace, so it is only called while loading a note or
    /// after a commit, never from `view()`.
    fn capture_selection(&self) -> Result<mneme_desktop::model::Selection, String> {
        let controller = self
            .controller
            .as_ref()
            .ok_or_else(|| "no workspace is open".to_owned())?;
        capture_selection_from(controller)
    }

    fn refresh_preview(&mut self) {
        let Some(controller) = self.controller.as_ref() else {
            self.preview.clear();
            self.preview_source.clear();
            self.preview_limited = false;
            return;
        };
        let source = controller.draft_source();
        if source.len() > mneme_desktop::preview::PREVIEW_SOURCE_LIMIT {
            self.preview.clear();
            self.preview_source.clear();
            self.preview_limited = true;
            return;
        }
        if !self.preview_limited && self.preview_source == source {
            // The draft text is unchanged: reuse the parsed blocks instead of
            // re-parsing on every non-edit editor action (DesktopAudit-6).
            return;
        }
        self.preview = mneme_desktop::preview::parse(source);
        self.preview_source.clear();
        self.preview_source.push_str(source);
        self.preview_parses = self.preview_parses.saturating_add(1);
        self.preview_limited = false;
    }

    /// Whether a cached panel still belongs to the current document view.
    fn panel_is_current(&self, metadata: &mneme_desktop::model::ViewMetadata) -> bool {
        let Some(controller) = self.controller.as_ref() else {
            return false;
        };
        controller.panel_is_current(metadata)
    }

    fn resolve_link(&self, target: &str) -> Result<mneme_core::RecordId, String> {
        let normalized = mneme_desktop::notes::normalize_link_target(target);
        if let Some(link) = self.links.as_ref().and_then(|links| {
            links.outgoing.iter().find(|link| {
                mneme_desktop::notes::normalize_link_target(&link.target) == normalized
            })
        }) {
            return match (&link.resolved, &link.problem) {
                (Some(document), _) => Ok(*document),
                (None, Some(mneme_desktop::notes::LinkProblem::Ambiguous)) => Err(format!(
                    "link \"{target}\" is ambiguous between more than one note"
                )),
                _ => Err(format!("link \"{target}\" does not resolve to a note")),
            };
        }
        // The draft may contain links that are not committed yet. Navigation
        // resolves them against the current vault inventory; backlinks remain
        // committed-only. The vault resolves against the whole authorized
        // scope, not just the bounded sidebar listing.
        let Some(vault) = self.vault.as_ref() else {
            return Err(format!("link \"{target}\" does not resolve to a note"));
        };
        match vault.resolve_draft_link(target) {
            Ok(mneme_desktop::notes::LinkResolution::Resolved(document)) => Ok(document),
            Ok(mneme_desktop::notes::LinkResolution::Ambiguous) => Err(format!(
                "link \"{target}\" is ambiguous between more than one note"
            )),
            Ok(mneme_desktop::notes::LinkResolution::Unresolved) => {
                Err(format!("link \"{target}\" does not resolve to a note"))
            }
            Err(error) => Err(error.to_string()),
        }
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
enum Message {
    NoteFilter(String),
    NewNoteTitle(String),
    CreateNote,
    OpenNote(mneme_core::RecordId),
    OpenLink(String),
    TogglePreview,
    SetContextTab(ContextTab),
    ToggleArchived,
    ToggleTheme,
    SearchNotes,
    NextNote(bool),
    RenameTitle(String),
    RenamePath(String),
    RenameNote,
    ArchiveNote,
    RestoreNote,
    DiscardDraft,
    RebaseDraft,
    SaveAsCopy,
    Edit(iced::widget::text_editor::Action),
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
    NoteLoaded {
        result: Delivery<NoteLoadResult>,
        announcement: NoteAnnouncement,
    },
    PanelsLoaded {
        result: Delivery<PanelLoadResult>,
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
            return match character.to_lowercase().as_str() {
                "s" if !modifiers.shift() => Some(Message::Save),
                "r" if modifiers.shift() => Some(Message::Refresh),
                "p" => Some(Message::Focus(FocusTarget::NoteFilter)),
                "n" => Some(Message::Focus(FocusTarget::NewNote)),
                "e" => Some(Message::TogglePreview),
                "1" => Some(Message::Focus(FocusTarget::Editor)),
                "2" => Some(Message::Focus(FocusTarget::PropertyName)),
                "3" => Some(Message::Focus(FocusTarget::PropertyValue)),
                "4" => Some(Message::Focus(FocusTarget::TableFilter)),
                "5" => Some(Message::Focus(FocusTarget::GraphFilter)),
                "6" => Some(Message::Focus(FocusTarget::RecallQuery)),
                _ => None,
            };
        }
    }
    None
}

/// Owned inputs for one note load that runs off the UI thread.
struct NoteLoad {
    generation: u64,
    vault: mneme_desktop::notes::Vault,
    document: mneme_core::RecordId,
    table: mneme_desktop::model::TableQuery,
    checkpoint: Option<mneme_core::RecordId>,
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
    vault: mneme_desktop::notes::Vault,
    document: mneme_core::RecordId,
    entity: Option<mneme_core::RecordId>,
    table: mneme_desktop::model::TableQuery,
    checkpoint: Option<mneme_core::RecordId>,
}

/// One bounded panel read; `None` marks a panel this reload did not read.
struct PanelData {
    scope: PanelScope,
    links: Option<Result<mneme_desktop::notes::NoteLinks, String>>,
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

/// Capture the projection selection for the document's bound entity.
fn capture_selection_from(
    controller: &mneme_desktop::model::WorkspaceController,
) -> Result<mneme_desktop::model::Selection, String> {
    let entity_id = controller.state().entity;
    let projection = controller.projection().map_err(|error| error.to_string())?;
    let entity = projection
        .entities
        .iter()
        .find(|entity| Some(entity.canonical) == entity_id)
        .ok_or_else(|| "document has no bound entity".to_owned())?;
    Ok(mneme_desktop::model::Selection {
        projection: entity.projection.clone(),
        canonical: entity.canonical,
        revision: projection.revision,
        generation: projection.generation,
    })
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
    let panels = read_panels(&PanelLoad {
        generation: input.generation,
        scope: PanelScope::All,
        reader: controller.reader(),
        vault: input.vault,
        document: input.document,
        entity: controller.state().entity,
        table: input.table,
        checkpoint: input.checkpoint,
    });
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
            links: None,
            table: Some(table),
            graph: None,
            checkpoints: None,
        },
        PanelScope::All => PanelData {
            scope: input.scope,
            links: Some(
                input
                    .vault
                    .links_for(input.document)
                    .map_err(|error| error.to_string()),
            ),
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

fn refresh_after_metadata_change(
    editor: &mut iced::widget::text_editor::Content,
    message: &mut String,
    controller: &mut mneme_desktop::model::WorkspaceController,
) -> bool {
    match controller.refresh() {
        Ok(()) => {
            *message = "refreshed after revision/erasure policy change".to_owned();
            replace_editor_text(editor, controller.draft_source());
            true
        }
        Err(error) => {
            *message = error.to_string();
            if controller.state().unavailable.is_some() {
                *editor = iced::widget::text_editor::Content::new();
            }
            false
        }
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
    state.reload_notes();
    state.refresh_preview();
    if matches!(state.load_wait, LoadWait::Note(_)) {
        // A note load in flight already carries the panels of the note it will
        // show; dispatching a second read for the outgoing note would supersede
        // it and leave the old note on screen.
        return iced::Task::none();
    }
    begin_panel_load(state, PanelScope::All)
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
    let generation = state.begin_load(LoadWait::Note(document), LOAD_STATUS_NOTE);
    let Some(input) = note_load_input(state, document, generation) else {
        return iced::Task::none();
    };
    match state.dispatch {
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
    match state.dispatch {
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
    let vault = state.vault.clone()?;
    Some(PanelLoad {
        generation,
        scope,
        reader: controller.reader(),
        vault,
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
    let generation = state.load_generation;
    let Some(input) = panel_load_input(state, PanelScope::Table, generation) else {
        return;
    };
    let result = load_panels(input);
    apply_panel_load(state, result);
}

/// Cancel the newest dispatched read; its result will be dropped.
fn cancel_load(state: &mut State) -> bool {
    if state.load_wait == LoadWait::Idle {
        return false;
    }
    state.load_generation = state.load_generation.saturating_add(1);
    state.load_wait = LoadWait::Idle;
    state.load_status = "cancelled the running load; its result will be discarded".to_owned();
    true
}

/// Cancel an in-flight panel read, so a newer filter cannot be overwritten.
fn cancel_pending_panels(state: &mut State) -> bool {
    if state.load_wait != LoadWait::Panels {
        return false;
    }
    state.load_generation = state.load_generation.saturating_add(1);
    state.load_wait = LoadWait::Idle;
    state.load_status.clear();
    true
}

/// Apply one completed note load, unless a newer load superseded it.
fn apply_note_load(
    state: &mut State,
    result: NoteLoadResult,
    announcement: &NoteAnnouncement,
) -> iced::Task<Message> {
    if result.generation != state.load_generation {
        // The result is dropped. When a newer load is still running its own
        // status stays on screen; otherwise the drop is reported.
        if state.load_wait == LoadWait::Idle {
            state.load_status = format!(
                "load {} was superseded and did not change the view",
                result.generation
            );
        }
        return iced::Task::none();
    }
    state.load_wait = LoadWait::Idle;
    state.load_status.clear();
    let loaded = match result.note {
        Ok(loaded) => loaded,
        Err(error) => {
            // A failed load never clears the note on screen or its draft.
            state.message = error;
            append_announcement_suffix(state, announcement);
            return iced::Task::none();
        }
    };
    let title = loaded.controller.state().title.clone();
    state.editor = iced::widget::text_editor::Content::with_text(loaded.controller.draft_source());
    state.preview_source.clear();
    state.recovery = loaded.controller.state().recovery.clone();
    state.recall_runner = Some(loaded.controller.recall_runner());
    state.controller = Some(loaded.controller);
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
    state.sync_settings();
    state.load_property_form_from(loaded.selection);
    state.settings_message.clear();
    state.refresh_preview();
    apply_panels(state, loaded.panels);
    state.message = announcement
        .message
        .clone()
        .unwrap_or_else(|| format!("opened \"{title}\""));
    append_announcement_suffix(state, announcement);
    if let Some(settings) = announcement.settings.as_deref() {
        state.settings_message = settings.to_owned();
    }
    if announcement.is_focus_requested {
        return focus_source_editor(state);
    }
    iced::Task::none()
}

/// Apply one completed panel reload, unless a newer load superseded it.
fn apply_panel_load(state: &mut State, result: PanelLoadResult) {
    let is_same_document = state
        .controller
        .as_ref()
        .is_some_and(|controller| controller.state().document == result.document);
    if result.generation != state.load_generation || !is_same_document {
        if state.load_wait == LoadWait::Idle {
            state.load_status = format!(
                "panel reload {} was superseded and did not change the view",
                result.generation
            );
        }
        return;
    }
    state.load_wait = LoadWait::Idle;
    state.load_status.clear();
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
    // with content from the superseded generation.
    cancel_load(state);
    state.search = None;
    state.search_message = format!("search results cleared: {reason}");
    state.links = None;
    state.links_message = format!("links cleared: {reason}");
    state.claim_inspector = None;
    state.claim_message = format!("inspector cleared: {reason}");
    state.proposal_message.clear();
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
    state.preview_source.clear();
    state.recall = mneme_desktop::model::RecallSession::new();
    state.recall_message = format!("recall responses cleared: {reason}");
}

/// Apply one bounded panel read.
fn apply_panels(state: &mut State, panels: PanelData) {
    if let Some(links) = panels.links {
        match links {
            Ok(links) => {
                state.links = Some(links);
                state.links_message.clear();
            }
            Err(error) => {
                state.links = None;
                state.links_message = error;
            }
        }
    }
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
        state.claim_inspector = None;
        state.claim_message.clear();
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
    let Some(controller) = state.controller.as_mut() else {
        state.proposal_message = "no workspace is open".to_owned();
        return iced::Task::none();
    };
    let result = if accept {
        controller.accept_proposal(&inspector, &state.proposal_rationale)
    } else {
        controller.reject_proposal(&inspector, &state.proposal_rationale)
    };
    match result {
        Ok(outcome) => {
            state.proposal_message = format!(
                "{} at revision {} generation {}",
                outcome.status, outcome.revision, outcome.generation
            );
            begin_panel_load(state, PanelScope::All)
        }
        Err(error) => {
            state.proposal_message = error.to_string();
            iced::Task::none()
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum NoteSettingsAction {
    Rename,
    Archive,
    Restore,
}

fn apply_note_settings(state: &mut State, action: NoteSettingsAction) -> iced::Task<Message> {
    let Some(vault) = state.vault.clone() else {
        state.settings_message = "no workspace is open".to_owned();
        return iced::Task::none();
    };
    let Some(controller) = state.controller.as_ref() else {
        state.settings_message = "no note is open".to_owned();
        return iced::Task::none();
    };
    let document = controller.state().document;
    if controller.state().draft.is_some() {
        state.settings_message =
            "Save or discard the draft before renaming, archiving, or restoring.".to_owned();
        return iced::Task::none();
    }
    let result = match action {
        NoteSettingsAction::Rename => {
            vault.rename_note(document, &state.rename_title, &state.rename_path)
        }
        NoteSettingsAction::Archive => vault.archive_note(document),
        NoteSettingsAction::Restore => vault.restore_note(document),
    };
    let label = match action {
        NoteSettingsAction::Rename => "renamed",
        NoteSettingsAction::Archive => "archived",
        NoteSettingsAction::Restore => "restored",
    };
    match result {
        Ok(change) => {
            state.reload_notes();
            begin_note_load(
                state,
                document,
                NoteAnnouncement {
                    message: Some(format!(
                        "note {label} · {} · revision {}",
                        change.path, change.revision
                    )),
                    settings: Some(format!("{} · {}", change.title, change.path)),
                    suffix: None,
                    is_focus_requested: true,
                },
            )
        }
        Err(error) => {
            state.settings_message = error.to_string();
            iced::Task::none()
        }
    }
}

fn update(state: &mut State, message: Message) -> iced::Task<Message> {
    match message {
        Message::NoteLoaded {
            result,
            announcement,
        } => match result.take() {
            Some(result) => apply_note_load(state, result, &announcement),
            // A clone of this message was already processed.
            None => iced::Task::none(),
        },
        Message::PanelsLoaded { result } => match result.take() {
            Some(result) => {
                apply_panel_load(state, result);
                iced::Task::none()
            }
            None => iced::Task::none(),
        },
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
        Message::NoteFilter(text) => {
            handle_note_filter(state, text);
            iced::Task::none()
        }
        Message::NewNoteTitle(title) => {
            state.new_note_title = title;
            iced::Task::none()
        }
        Message::CreateNote => handle_create_note(state).unwrap_or_else(iced::Task::none),
        Message::OpenNote(document) => open_note(state, document),
        Message::OpenLink(target) => open_link(state, target),
        Message::TogglePreview => handle_toggle_preview(state).unwrap_or_else(iced::Task::none),
        Message::SetContextTab(tab) => {
            state.context_tab = tab;
            iced::Task::none()
        }
        Message::ToggleArchived => {
            state.show_archived = !state.show_archived;
            iced::Task::none()
        }
        Message::ToggleTheme => {
            state.dark = !state.dark;
            iced::Task::none()
        }
        Message::SearchNotes => handle_search_notes(state).unwrap_or_else(iced::Task::none),
        _ => update_navigation(state, message),
    }
}

/// Graph and table navigation, selection and bounded paging messages.
fn update_navigation(state: &mut State, message: Message) -> iced::Task<Message> {
    match message {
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
        Message::RebaseDraft => handle_draft_action(state, DraftAction::Rebase),
        Message::SaveAsCopy => handle_draft_action(state, DraftAction::SaveAsCopy),
        Message::Edit(action) => {
            handle_edit(state, action);
            iced::Task::none()
        }
        Message::Save => handle_save(state),
        Message::Refresh => handle_refresh(state),
        Message::Revalidate => handle_revalidate(state),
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
        Message::InspectClaim(claim) => {
            handle_inspect_claim(state, claim);
            iced::Task::none()
        }
        Message::InspectEvidence(evidence) => {
            handle_inspect_evidence(state, evidence);
            iced::Task::none()
        }
        Message::InspectCheckpoint(checkpoint) => {
            handle_inspect_checkpoint(state, checkpoint);
            iced::Task::none()
        }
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
    begin_note_load(state, document, open_announcement())
}

fn open_link(state: &mut State, target: String) -> iced::Task<Message> {
    match state.resolve_link(&target) {
        Ok(document) => open_note(state, document),
        Err(message) => {
            state.message = message;
            iced::Task::none()
        }
    }
}

fn handle_keyboard(state: &mut State, event: iced::keyboard::Event) -> Option<iced::Task<Message>> {
    if let Some(shortcut) = shortcut_for(&event) {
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
        ContextTab::Links => {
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
    state.focus_target = Some(target);
    state.focus_status = format!("focus: {}", target.label());
    Some(iced::widget::operation::focus(target.id()))
}

/// Focus the source editor when the active tab renders it.
///
/// The Engine tab replaces the writing pane, so the status names that limit
/// instead of claiming a control that is not on screen (DesktopAudit-7).
fn focus_source_editor(state: &mut State) -> iced::Task<Message> {
    if available_focus_targets(state).contains(&FocusTarget::Editor) {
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
    state.focus_target = Some(target);
    state.focus_status = format!("focus: {}", target.label());
    Some(iced::widget::operation::focus(target.id()))
}

/// Escape cancels a running recall, closes an inspector, or does nothing.
fn handle_escape(state: &mut State) -> Option<iced::Task<Message>> {
    // Escape is the cancellation for a running load: the handler records a new
    // generation, so the read that was in flight discards its result instead of
    // replacing the note or its draft (workspace-interface: cancellation).
    if cancel_load(state) {
        return Some(iced::Task::none());
    }
    if state.recall.is_running() {
        handle_cancel_recall(state);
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
        .filter(|note| state.show_archived || !mneme_desktop::notes::is_archived_path(&note.path))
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
    let result = {
        let Some(controller) = state.controller.as_mut() else {
            state.settings_message = "no workspace is open".to_owned();
            return iced::Task::none();
        };
        match action {
            DraftAction::Discard => controller
                .discard_draft()
                .map(|()| "draft discarded".to_owned()),
            DraftAction::Rebase => controller
                .rebase_draft()
                .map(|()| "draft rebased on the current committed revision".to_owned()),
            DraftAction::SaveAsCopy => controller
                .save_draft_as_copy()
                .map(|document| format!("draft committed as a new note {document}")),
        }
    };
    match result {
        Ok(message) => {
            if action == DraftAction::SaveAsCopy {
                state.reload_notes();
            }
            let document = state
                .controller
                .as_ref()
                .map(|controller| controller.state().document);
            let announcement = NoteAnnouncement {
                message: None,
                // Loading the note clears the settings area, so the outcome is
                // recorded with the load result.
                settings: Some(message),
                suffix: None,
                // A draft action leaves the focus status where the user put it.
                is_focus_requested: false,
            };
            if let Some(document) = document {
                return begin_note_load(state, document, announcement);
            }
            iced::Task::none()
        }
        Err(error) => {
            state.settings_message = error.to_string();
            iced::Task::none()
        }
    }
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

fn handle_note_filter(state: &mut State, text: String) {
    state.note_filter = text;
    state.search = None;
    state.search_message.clear();
}

fn handle_create_note(state: &mut State) -> Option<iced::Task<Message>> {
    let Some(vault) = state.vault.clone() else {
        state.message = "no workspace is open".to_owned();
        return Some(iced::Task::none());
    };
    let title = state.new_note_title.trim().to_owned();
    match vault.create_note(&title) {
        Ok(document) => {
            state.new_note_title.clear();
            state.reload_notes();
            return Some(begin_note_load(
                state,
                document,
                NoteAnnouncement {
                    message: Some(format!("created note \"{title}\"")),
                    settings: None,
                    suffix: None,
                    is_focus_requested: true,
                },
            ));
        }
        Err(error) => state.message = error.to_string(),
    }
    None
}

fn handle_toggle_preview(state: &mut State) -> Option<iced::Task<Message>> {
    state.show_preview = !state.show_preview;
    state.message = if state.show_preview {
        "preview shown".to_owned()
    } else {
        "preview hidden".to_owned()
    };
    Some(focus_source_editor(state))
}

fn handle_search_notes(state: &mut State) -> Option<iced::Task<Message>> {
    let Some(vault) = state.vault.clone() else {
        state.search_message = "no workspace is open".to_owned();
        return Some(iced::Task::none());
    };
    match vault.search_notes(
        &state.note_filter,
        mneme_desktop::notes::SEARCH_RESULT_LIMIT,
    ) {
        Ok(search) => {
            let bounded = if search.exhaustive {
                String::new()
            } else {
                " · bounded, may be incomplete".to_owned()
            };
            state.search_message = format!(
                "{} matches · scanned {} notes · {} skipped{bounded}",
                search.hits.len(),
                search.scanned,
                search.skipped.len()
            );
            state.search = Some(search);
        }
        Err(error) => {
            state.search = None;
            state.search_message = error.to_string();
        }
    }
    None
}

fn handle_edit(state: &mut State, action: iced::widget::text_editor::Action) {
    let is_edit = action.is_edit();
    state.editor.perform(action);
    if !is_edit {
        // Focus, click, drag, scroll, selection and cursor moves change the
        // editor view only; they must never persist a draft (DesktopAudit-9).
        return;
    }
    let text = state.editor.text();
    let outcome = {
        let Some(controller) = state.controller.as_mut() else {
            return;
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
    match outcome {
        Ok(message) => {
            if !message.is_empty() {
                state.message = message;
            }
            state.refresh_preview();
        }
        Err(message) => state.message = message,
    }
}

fn handle_save(state: &mut State) -> iced::Task<Message> {
    let mut is_reload = false;
    let mut failure: Option<(String, bool)> = None;
    if let Some(controller) = state.controller.as_mut() {
        match controller.apply(mneme_desktop::model::UiIntent::SaveDraft) {
            Ok(Some(outcome)) => {
                state.message = format!(
                    "committed revision {} generation {}; publication {}",
                    outcome.revision, outcome.generation, outcome.publication
                );
                replace_editor_text(&mut state.editor, &controller.state().source);
                is_reload = true;
            }
            Ok(None) => state.message = "save returned no outcome".to_owned(),
            Err(error) => {
                let message = save_failure_message(controller.state(), &error);
                let is_unavailable = controller.state().unavailable.is_some();
                failure = Some((message, is_unavailable));
            }
        }
    }
    if let Some((message, is_unavailable)) = failure {
        state.message = message;
        if is_unavailable {
            // The open note became suppressed: its source, and therefore any
            // preview or cached panel derived from it, may not stay on screen.
            state.editor = iced::widget::text_editor::Content::new();
            invalidate_content_caches(state, "the open note became unavailable");
        }
        // A stale-base or validation failure keeps the recoverable draft and
        // the preview of that draft: pre-commit failure must preserve the
        // local edit (workspace-interface: source editor and preview).
    }
    if is_reload {
        return refresh_after_mutation(state);
    }
    iced::Task::none()
}

fn handle_refresh(state: &mut State) -> iced::Task<Message> {
    let mut is_reload = false;
    let mut failure: Option<(String, bool)> = None;
    if let Some(controller) = state.controller.as_mut() {
        match controller.apply(mneme_desktop::model::UiIntent::Refresh) {
            Ok(_) => {
                state.message = "refreshed canonical state".to_owned();
                replace_editor_text(&mut state.editor, controller.draft_source());
                is_reload = true;
            }
            Err(error) => {
                failure = Some((error.to_string(), controller.state().unavailable.is_some()));
            }
        }
    }
    if let Some((message, unavailable)) = failure {
        state.message = message;
        if unavailable {
            state.editor = iced::widget::text_editor::Content::new();
        }
        invalidate_content_caches(state, "refresh failed");
    }
    if is_reload {
        return refresh_after_mutation(state);
    }
    iced::Task::none()
}

fn handle_revalidate(state: &mut State) -> iced::Task<Message> {
    let Some(controller) = state.controller.as_mut() else {
        return iced::Task::none();
    };
    let state_generation = controller.state().generation;
    let state_revision = controller.state().revision;
    let metadata = match controller.view_metadata() {
        Ok(metadata) => metadata,
        Err(error) => {
            state.message = error.to_string();
            return iced::Task::none();
        }
    };
    let is_generation_changed = metadata.generation != state_generation;
    let is_revision_changed = metadata.revision != state_revision;
    if !is_generation_changed && !is_revision_changed {
        return iced::Task::none();
    }
    if is_generation_changed {
        // Erasure may have happened: nothing cached from the old generation
        // may be redisplayed, whether or not the open note still loads
        // (DesktopAudit-1, SnapshotCompleteness-12).
        invalidate_content_caches(state, "erasure generation changed");
    }
    let mut is_reload = false;
    if let Some(controller) = state.controller.as_mut() {
        is_reload =
            refresh_after_metadata_change(&mut state.editor, &mut state.message, controller);
    }
    if is_reload {
        if state.property_dirty {
            // The form holds text the user typed; reloading it would silently
            // replace that input, so keep it and mark the form stale instead
            // (DesktopAudit-2, DesktopAudit-4).
            state.property_stale = true;
            state.settings_message =
                "the document changed while the property form was edited; review it and reopen the note before committing"
                    .to_owned();
        } else {
            state.property_stale = false;
            state.load_property_form();
        }
        return refresh_after_mutation(state);
    }
    invalidate_content_caches(state, "refresh failed");
    iced::Task::none()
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
    let result = {
        let Some(controller) = state.controller.as_mut() else {
            state.message = "no workspace is open".to_owned();
            return Some(iced::Task::none());
        };
        controller.apply(mneme_desktop::model::UiIntent::EditProperty {
            selection,
            name,
            value,
        })
    };
    match result {
        Ok(Some(outcome)) => {
            state.message = format!(
                "{} at revision {} generation {}",
                outcome.status, outcome.revision, outcome.generation
            );
            state.property_dirty = false;
            state.property_stale = false;
            if let Some(selection) = state.property_selection.as_mut() {
                selection.revision = outcome.revision;
                selection.generation = outcome.generation;
            }
            return Some(refresh_after_mutation(state));
        }
        Ok(None) => state.message = "property edit returned no outcome".to_owned(),
        Err(error) => state.message = error.to_string(),
    }
    None
}

fn handle_clear_binding(state: &mut State) -> Option<iced::Task<Message>> {
    let mut is_reload = false;
    let Some(selection) = state.property_selection.clone() else {
        state.message = "document has no bound entity".to_owned();
        return Some(iced::Task::none());
    };
    let Some(controller) = state.controller.as_mut() else {
        state.message = "no workspace is open".to_owned();
        return Some(iced::Task::none());
    };
    match controller.apply(mneme_desktop::model::UiIntent::ChangeBinding {
        selection,
        entity: None,
    }) {
        Ok(Some(outcome)) => {
            state.message = format!("binding cleared at revision {}", outcome.revision);
            is_reload = true;
        }
        Ok(None) => state.message = "binding returned no outcome".to_owned(),
        Err(error) => state.message = error.to_string(),
    }
    if is_reload {
        return Some(refresh_after_mutation(state));
    }
    None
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
    let Some(controller) = state.controller.as_mut() else {
        state.table_message = "no workspace is open".to_owned();
        return Some(iced::Task::none());
    };
    let result = controller.edit_table_cell(&page, row, &column, value);
    match result {
        Ok(outcome) => {
            state.table_message = format!(
                "{} at revision {} generation {}",
                outcome.status, outcome.revision, outcome.generation
            );
            return Some(begin_panel_load(state, PanelScope::All));
        }
        Err(error) => state.table_message = error.to_string(),
    }
    None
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

fn handle_inspect_claim(state: &mut State, claim: mneme_core::RecordId) {
    let result = state
        .controller
        .as_ref()
        .map(|controller| controller.claim_inspector(claim));
    match result {
        Some(Ok(inspector)) => {
            state.claim_inspector = Some(inspector);
            state.claim_message.clear();
            state.proposal_message.clear();
            state.proposal_rationale.clear();
            state.focus_return = Some(FocusTarget::GraphFilter);
        }
        Some(Err(error)) => {
            state.claim_inspector = None;
            state.claim_message = error.to_string();
        }
        None => state.claim_message = "no workspace is open".to_owned(),
    }
}

fn handle_inspect_evidence(state: &mut State, evidence: mneme_core::RecordId) {
    let result = state
        .controller
        .as_ref()
        .map(|controller| controller.evidence_inspector(evidence));
    match result {
        Some(Ok(inspector)) => {
            state.claim_inspector = Some(inspector);
            state.claim_message.clear();
            state.proposal_message.clear();
            state.proposal_rationale.clear();
            state.focus_return = Some(FocusTarget::GraphFilter);
        }
        Some(Err(error)) => {
            state.claim_inspector = None;
            state.claim_message = error.to_string();
        }
        None => state.claim_message = "no workspace is open".to_owned(),
    }
}

fn handle_inspect_checkpoint(state: &mut State, checkpoint: mneme_core::RecordId) {
    let result = state
        .controller
        .as_ref()
        .map(|controller| controller.checkpoint_inspector(checkpoint));
    match result {
        Some(Ok(inspection)) => {
            state.checkpoint = Some(inspection);
            state.checkpoint_message.clear();
        }
        Some(Err(error)) => {
            state.checkpoint = None;
            state.checkpoint_message = error.to_string();
        }
        None => state.checkpoint_message = "no workspace is open".to_owned(),
    }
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

fn view(state: &State) -> iced::Element<'_, Message> {
    mneme_desktop::design::shell_frame(
        views::header_bar(state),
        views::sidebar(state),
        views::main_pane(state),
        views::context_pane(state),
    )
}

/// Every keyboard shortcut the shell listens for.
const SHORTCUT_LEGEND: &str = "Ctrl+P filter · Ctrl+S save · Alt+1/2/3 links/properties/engine · Alt+Up/Down note · Alt+A/R accept/reject · Ctrl+Shift+Enter commit · Esc cancel/return · Ctrl+Tab next field";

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
    let mode = if state.dark {
        mneme_desktop::design::ThemeMode::Dark
    } else {
        mneme_desktop::design::ThemeMode::Light
    };
    let theme = mneme_desktop::design::theme(mode);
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
mod tests {
    #![allow(clippy::expect_used)]

    use super::*;

    #[test]
    fn table_panel_renders_bounded_rows_and_computed_cells() {
        let scope = parse_scope("project:cedar").expect("scope");
        let row_id = mneme_core::RecordId::from_bytes([7; 16]);
        let page = mneme_desktop::model::TablePage {
            metadata: mneme_desktop::model::ViewMetadata {
                revision: mneme_core::WorkspaceRevisionId::from_bytes([1; 16]),
                generation: 2,
                scope,
                schema_version: 1,
                rule_version: "none".to_owned(),
                index_version: "direct-workspace".to_owned(),
            },
            columns: vec![
                mneme_desktop::model::TableColumn {
                    id: "property:owner".to_owned(),
                    label: "owner".to_owned(),
                    kind: mneme_desktop::model::TableColumnKind::AuthoredProperty,
                },
                mneme_desktop::model::TableColumn {
                    id: "computed:bound-documents".to_owned(),
                    label: "Bound documents".to_owned(),
                    kind: mneme_desktop::model::TableColumnKind::BoundDocuments,
                },
            ],
            rows: vec![mneme_desktop::model::TableRow {
                projection: mneme_desktop::model::ProjectionId("component.7".to_owned()),
                canonical: row_id,
                label: "Cedar".to_owned(),
                cells: vec![
                    mneme_desktop::model::TableCell {
                        column: "property:owner".to_owned(),
                        display: "alice".to_owned(),
                        typed: Some(mneme_core::Value::string("alice")),
                        mapping: Some(mneme_desktop::model::TableCellMapping {
                            entity: row_id,
                            property: "owner".to_owned(),
                        }),
                        explanation: None,
                    },
                    mneme_desktop::model::TableCell {
                        column: "computed:bound-documents".to_owned(),
                        display: "1".to_owned(),
                        typed: Some(mneme_core::Value::integer(1)),
                        mapping: None,
                        explanation: Some("computed from document bindings".to_owned()),
                    },
                ],
            }],
            total_matching: 1,
            offset: 0,
            limit: 10,
            ordering: mneme_desktop::model::OrderingCoverage::LoadedPage,
        };
        let state = State {
            table: Some(page),
            table_filter: "alice".to_owned(),
            table_sort: Some(mneme_desktop::model::TableSort {
                column: "property:owner".to_owned(),
                descending: false,
            }),
            table_selection: Some((row_id, "property:owner".to_owned())),
            table_value: "alice".to_owned(),
            table_message: "authored cell selected".to_owned(),
            message: "ready".to_owned(),
            ..State::default()
        };
        let mut surface =
            iced_widgets::headless::HeadlessSurface::new(900, 500, iced::Color::WHITE)
                .expect("headless surface");
        let capture = surface.render::<()>(
            views::table_section(&state).map(|_| ()),
            &iced::Theme::Light,
        );
        assert_eq!(capture.width(), 900);
        assert_eq!(capture.height(), 500);
        assert!(capture.rgba().iter().any(|byte| *byte != 255));
        assert!(!capture.blake3().is_empty());
    }

    #[test]
    fn graph_panel_renders_nodes_edges_and_coverage() {
        let scope = parse_scope("project:cedar").expect("scope");
        let root = mneme_core::RecordId::from_bytes([7; 16]);
        let beta = mneme_core::RecordId::from_bytes([8; 16]);
        let relation = mneme_core::RecordId::from_bytes([9; 16]);
        let metadata = mneme_desktop::model::ViewMetadata {
            revision: mneme_core::WorkspaceRevisionId::from_bytes([1; 16]),
            generation: 2,
            scope: scope.clone(),
            schema_version: 1,
            rule_version: "none".to_owned(),
            index_version: "direct-workspace".to_owned(),
        };
        let graph = mneme_desktop::model::GraphPage {
            metadata,
            nodes: vec![
                mneme_desktop::model::GraphNode {
                    projection: mneme_desktop::model::ProjectionId("component.7".to_owned()),
                    canonical: root,
                    label: "Cedar".to_owned(),
                    depth: 0,
                    properties: Vec::new(),
                    documents: vec![mneme_core::RecordId::from_bytes([0x30; 16])],
                    assertions: Vec::new(),
                    evidence: Vec::new(),
                },
                mneme_desktop::model::GraphNode {
                    projection: mneme_desktop::model::ProjectionId("component.8".to_owned()),
                    canonical: beta,
                    label: "Beta".to_owned(),
                    depth: 1,
                    properties: Vec::new(),
                    documents: Vec::new(),
                    assertions: Vec::new(),
                    evidence: Vec::new(),
                },
            ],
            edges: vec![mneme_desktop::model::GraphEdge {
                projection: mneme_desktop::model::ProjectionId("edge.9".to_owned()),
                canonical: relation,
                from: root,
                to: beta,
                provenance: mneme_desktop::model::GraphEdgeProvenance {
                    relation,
                    revision: mneme_core::RevisionId::from_bytes([9; 16]),
                    recorded: mneme_core::RecordedTime::new(
                        mneme_core::Timestamp::from_nanos(9),
                        9,
                    ),
                    scope,
                    relation_type: "depends-on".to_owned(),
                    properties: mneme_core::Value::symbol_dictionary([(
                        mneme_core::Symbol::from("weight"),
                        mneme_core::Value::integer(1),
                    )]),
                    explanation: "canonical relation provenance".to_owned(),
                },
            }],
            max_nodes: 2,
            max_edges: 4,
            max_depth: 2,
            coverage: mneme_desktop::model::GraphCoverage {
                node_limit_reached: true,
                edge_limit_reached: false,
                depth_limit_reached: false,
                ignored_non_entity_relations: 0,
            },
        };
        let state = State {
            graph: Some(graph),
            graph_selection: Some(GraphSelection::Edge(relation)),
            graph_message: "edge selected".to_owned(),
            message: "ready".to_owned(),
            ..State::default()
        };
        let mut surface =
            iced_widgets::headless::HeadlessSurface::new(900, 600, iced::Color::WHITE)
                .expect("headless surface");
        let capture = surface.render::<()>(
            views::graph_section(&state).map(|_| ()),
            &iced::Theme::Light,
        );
        assert_eq!(capture.width(), 900);
        assert_eq!(capture.height(), 600);
        assert!(capture.rgba().iter().any(|byte| *byte != 255));
        assert!(!capture.blake3().is_empty());
    }

    #[test]
    fn inspector_panel_renders_times_status_and_corroboration() {
        let scope = parse_scope("project:cedar").expect("scope");
        let metadata = mneme_desktop::model::ViewMetadata {
            revision: mneme_core::WorkspaceRevisionId::from_bytes([1; 16]),
            generation: 2,
            scope: scope.clone(),
            schema_version: 1,
            rule_version: "none".to_owned(),
            index_version: "direct-workspace".to_owned(),
        };
        let assertion =
            mneme_memory::AssertionView::parse(mneme_core::fixtures::proposed_assertion())
                .expect("assertion");
        let explanation = mneme_memory::Explanation {
            assertion,
            workspace_revision: metadata.revision,
            decisions: Vec::new(),
            evidence: Vec::new(),
            derivations: Vec::new(),
            corroboration: mneme_memory::Corroboration {
                roots: std::collections::BTreeSet::new(),
                independent_supports: 0,
                shared_ancestry: false,
            },
            truncated: false,
            visited_nodes: 1,
            inaccessible_decisions: 0,
        };
        let state = State {
            claim_inspector: Some(mneme_desktop::model::ClaimInspector::Available {
                metadata,
                explanation: Box::new(explanation),
                evidence: Vec::new(),
                ancestry_roots: Vec::new(),
            }),
            message: "ready".to_owned(),
            ..State::default()
        };
        let mut surface =
            iced_widgets::headless::HeadlessSurface::new(900, 500, iced::Color::WHITE)
                .expect("headless surface");
        let capture = surface.render::<()>(
            views::inspector_section(&state).map(|_| ()),
            &iced::Theme::Light,
        );
        assert_eq!(capture.width(), 900);
        assert_eq!(capture.height(), 500);
        assert!(capture.rgba().iter().any(|byte| *byte != 255));
        assert!(!capture.blake3().is_empty());
    }

    #[test]
    fn checkpoint_panel_renders_uncertain_attempts_without_execution() {
        let scope = parse_scope("project:cedar").expect("scope");
        let checkpoint = mneme_core::RecordId::from_bytes([0x70; 16]);
        let attempt = mneme_core::RecordId::from_bytes([0x71; 16]);
        let metadata = mneme_desktop::model::ViewMetadata {
            revision: mneme_core::WorkspaceRevisionId::from_bytes([1; 16]),
            generation: 2,
            scope: scope.clone(),
            schema_version: 1,
            rule_version: "none".to_owned(),
            index_version: "direct-workspace".to_owned(),
        };
        let inspection = mneme_desktop::model::CheckpointInspection {
            metadata,
            checkpoint,
            goal: "resume external task".to_owned(),
            state: "paused".to_owned(),
            note: Some("read-only".to_owned()),
            checkpoint_revision: mneme_core::WorkspaceRevisionId::from_bytes([1; 16]),
            current_revision: mneme_core::WorkspaceRevisionId::from_bytes([2; 16]),
            revision_changed: true,
            planned: Vec::new(),
            attempts: vec![mneme_desktop::model::CheckpointEpisode {
                record: attempt,
                episode_type: "attempt".to_owned(),
                actor: "ui-test".to_owned(),
                occurred: mneme_core::ValidTime::since(mneme_core::Timestamp::from_nanos(20)),
                recorded: mneme_core::RecordedTime::new(mneme_core::Timestamp::from_nanos(21), 21),
                summary: "attempted external step".to_owned(),
                source: None,
                related: Vec::new(),
                verified: false,
            }],
            observations: Vec::new(),
            outcomes: Vec::new(),
            other: Vec::new(),
            verified_outcomes: Vec::new(),
            unresolved_attempts: vec![attempt],
        };
        let state = State {
            checkpoints: vec![mneme_desktop::model::CheckpointSummary {
                checkpoint,
                goal: "resume external task".to_owned(),
                state: "paused".to_owned(),
            }],
            checkpoint: Some(inspection),
            message: "ready".to_owned(),
            ..State::default()
        };
        let mut surface =
            iced_widgets::headless::HeadlessSurface::new(900, 600, iced::Color::WHITE)
                .expect("headless surface");
        let capture = surface.render::<()>(
            views::checkpoint_section(&state).map(|_| ()),
            &iced::Theme::Light,
        );
        assert_eq!(capture.width(), 900);
        assert_eq!(capture.height(), 600);
        assert!(capture.rgba().iter().any(|byte| *byte != 255));
        assert!(!capture.blake3().is_empty());
    }

    #[test]
    fn recall_panel_renders_timeout_and_coverage_separately() {
        let scope = parse_scope("project:cedar").expect("scope");
        let revision = mneme_core::WorkspaceRevisionId::from_bytes([1; 16]);
        let response = mneme_recall::Response {
            context: mneme_recall::Context {
                schema_version: 1,
                scope,
                requested_revision: revision,
                served_revision: revision,
                current_revision: revision,
                stale: false,
                eligibility_generation: 1,
                temporal: mneme_recall::TemporalMode::Current,
                at: mneme_core::Timestamp::from_nanos(0),
                index_versions: std::collections::BTreeMap::new(),
                fusion_policy: "synthetic".to_owned(),
            },
            status: mneme_recall::Execution::Timeout,
            modes: Vec::new(),
            candidates: Vec::new(),
            exhaustive: false,
            absence_established: false,
            truncated: true,
            // The fixture never runs the engine: nothing was returned, and the
            // one limit it reports as spent is the time budget the timeout
            // ended on.
            budget: mneme_recall::BudgetUse {
                items_used: 0,
                items_allowed: 8,
                text_bytes_used: 0,
                text_bytes_allowed: 4096,
                excerpt_bytes_used: 0,
                excerpt_bytes_allowed: 1024,
                elapsed_ms_used: 500,
                elapsed_ms_allowed: 500,
                work_used: 0,
                work_allowed: 20_000_000,
            },
            omissions: Vec::new(),
            reason: Some("synthetic timeout".to_owned()),
            boundary: mneme_recall::DataBoundary::default(),
        };
        let mut session = mneme_desktop::model::RecallSession::new();
        let (query_id, _) = session.begin("timeout query");
        assert!(session.finish(query_id, "timeout query", Ok(response)));
        let state = State {
            recall: session,
            recall_query: "timeout query".to_owned(),
            message: "ready".to_owned(),
            ..State::default()
        };
        let mut surface =
            iced_widgets::headless::HeadlessSurface::new(900, 500, iced::Color::WHITE)
                .expect("headless surface");
        let capture = surface.render::<()>(
            views::recall_section(&state).map(|_| ()),
            &iced::Theme::Light,
        );
        assert_eq!(capture.width(), 900);
        assert_eq!(capture.height(), 500);
        assert!(capture.rgba().iter().any(|byte| *byte != 255));
        assert!(!capture.blake3().is_empty());
    }

    fn key_event(
        key: iced::keyboard::Key,
        modifiers: iced::keyboard::Modifiers,
    ) -> iced::keyboard::Event {
        iced::keyboard::Event::KeyPressed {
            key: key.clone(),
            modified_key: key,
            physical_key: iced::keyboard::key::Physical::Code(iced::keyboard::key::Code::KeyS),
            location: iced::keyboard::Location::Standard,
            modifiers,
            text: None,
            repeat: false,
        }
    }

    #[test]
    fn keyboard_shortcuts_cover_focus_save_recall_and_return() {
        assert!(matches!(
            shortcut_for(&key_event(
                iced::keyboard::Key::Character("s".into()),
                iced::keyboard::Modifiers::CTRL
            )),
            Some(Message::Save)
        ));
        assert!(matches!(
            shortcut_for(&key_event(
                iced::keyboard::Key::Character("2".into()),
                iced::keyboard::Modifiers::CTRL
            )),
            Some(Message::Focus(FocusTarget::PropertyName))
        ));
        assert!(matches!(
            shortcut_for(&key_event(
                iced::keyboard::Key::Named(iced::keyboard::key::Named::Enter),
                iced::keyboard::Modifiers::CTRL
            )),
            Some(Message::RunRecall)
        ));
        assert!(matches!(
            shortcut_for(&key_event(
                iced::keyboard::Key::Named(iced::keyboard::key::Named::ArrowLeft),
                iced::keyboard::Modifiers::ALT
            )),
            Some(Message::ReturnToResult)
        ));
        assert!(matches!(
            shortcut_for(&key_event(
                iced::keyboard::Key::Character("j".into()),
                iced::keyboard::Modifiers::ALT
            )),
            Some(Message::GraphNextNode)
        ));
        assert!(matches!(
            shortcut_for(&key_event(
                iced::keyboard::Key::Named(iced::keyboard::key::Named::Enter),
                iced::keyboard::Modifiers::ALT
            )),
            Some(Message::InspectSelectedResult)
        ));
        assert!(matches!(
            shortcut_for(&key_event(
                iced::keyboard::Key::Character("a".into()),
                iced::keyboard::Modifiers::ALT
            )),
            Some(Message::AcceptProposal)
        ));
        assert!(
            shortcut_for(&key_event(
                iced::keyboard::Key::Character("x".into()),
                iced::keyboard::Modifiers::NONE
            ))
            .is_none()
        );
    }

    #[test]
    fn return_to_result_clears_evidence_and_sets_focus_target() {
        let scope = parse_scope("project:cedar").expect("scope");
        let metadata = mneme_desktop::model::ViewMetadata {
            revision: mneme_core::WorkspaceRevisionId::from_bytes([1; 16]),
            generation: 1,
            scope,
            schema_version: 1,
            rule_version: "none".to_owned(),
            index_version: "direct-workspace".to_owned(),
        };
        let inspector = |metadata: mneme_desktop::model::ViewMetadata| {
            mneme_desktop::model::ClaimInspector::Unavailable {
                metadata,
                target: mneme_core::RecordId::from_bytes([0x71; 16]),
                reason: "unavailable".to_owned(),
            }
        };
        let closed = "inspector closed; the originating graph selection is still shown";

        // The return target is rendered by the current tab, so focus moves to
        // it and the status names it.
        let mut present = State {
            focus_return: Some(FocusTarget::NoteFilter),
            claim_inspector: Some(inspector(metadata.clone())),
            message: "ready".to_owned(),
            ..State::default()
        };
        let _ = update(&mut present, Message::ReturnToResult);
        assert!(present.claim_inspector.is_none());
        assert_eq!(present.claim_message, closed);
        assert_eq!(present.focus_status, "focus: note filter");

        // The graph filter is not rendered outside the Engine tab, so the
        // status names the retained graph selection instead of a missing input.
        let mut absent = State {
            focus_return: Some(FocusTarget::GraphFilter),
            claim_inspector: Some(inspector(metadata)),
            message: "ready".to_owned(),
            ..State::default()
        };
        let _ = update(&mut absent, Message::ReturnToResult);
        assert!(absent.claim_inspector.is_none());
        assert_eq!(absent.claim_message, closed);
        assert_eq!(absent.focus_status, "focus: graph node selection");
    }

    fn demo_state() -> (tempfile::TempDir, State) {
        let temp = tempfile::tempdir().expect("temp");
        mneme_store::Workspace::create(
            temp.path(),
            mneme_store::WorkspaceConfig::new(
                Box::new(mneme_store::SystemClock),
                Box::new(mneme_store::NoFaults),
            ),
        )
        .expect("workspace");
        let vault = mneme_desktop::notes::Vault::open(
            temp.path(),
            "ui-test",
            parse_scope("project:cedar").expect("scope"),
        );
        vault.create_note("Alpha").expect("alpha");
        vault.create_note("Beta").expect("beta");
        let state = State::new(Config {
            workspace: temp.path().to_path_buf(),
            scope: parse_scope("project:cedar").expect("scope"),
            document: None,
        });
        (temp, state)
    }

    #[test]
    fn shell_creates_and_opens_a_note() {
        let (_temp, mut state) = demo_state();
        assert_eq!(state.notes.len(), 2);
        assert_eq!(
            state.controller.as_ref().expect("controller").state().title,
            "Alpha"
        );
        state.new_note_title = "Reading list".to_owned();
        let _ = update(&mut state, Message::CreateNote);
        assert_eq!(state.notes.len(), 3);
        assert!(state.notes.iter().any(|note| note.title == "Reading list"));
        let controller = state.controller.as_ref().expect("controller");
        assert_eq!(controller.state().title, "Reading list");
        assert!(state.editor.text().contains("= Reading list"));
        assert!(!state.preview_limited);
        assert!(!state.preview.is_empty());
    }

    #[test]
    fn shell_refuses_empty_and_duplicate_titles() {
        let (_temp, mut state) = demo_state();
        let _ = update(&mut state, Message::CreateNote);
        assert_eq!(state.notes.len(), 2);
        assert!(state.message.contains("title is required"));
        state.new_note_title = "Alpha".to_owned();
        let _ = update(&mut state, Message::CreateNote);
        assert_eq!(state.notes.len(), 2);
        assert!(state.message.contains("already exists"));
    }

    #[test]
    fn save_conflict_keeps_the_draft_and_rendered_preview() {
        let (_temp, mut state) = demo_state();
        let alpha = state
            .notes
            .iter()
            .find(|note| note.title == "Alpha")
            .expect("alpha note")
            .document;
        let _ = update(&mut state, Message::OpenNote(alpha));
        let external = state.vault.clone().expect("vault");
        let mut controller = external.open_note(alpha).expect("external controller");
        controller
            .set_draft("= Alpha\n\nexternal revision\n")
            .expect("external draft");
        controller.save_draft().expect("external save");

        state.editor = iced::widget::text_editor::Content::with_text("= Alpha\n\nlocal words\n");
        state
            .controller
            .as_mut()
            .expect("controller")
            .set_draft("= Alpha\n\nlocal words\n")
            .expect("local draft");
        state.refresh_preview();
        let _ = update(&mut state, Message::Save);

        assert!(state.message.contains("conflict"));
        assert!(state.editor.text().contains("local words"));
        assert!(!state.preview.is_empty());
        let canonical = external.open_note(alpha).expect("canonical");
        assert!(canonical.state().source.contains("external revision"));
    }

    #[test]
    fn preview_link_opens_the_resolved_note() {
        let (_temp, mut state) = demo_state();
        let beta = state
            .notes
            .iter()
            .find(|note| note.title == "Beta")
            .expect("beta note")
            .document;
        let alpha = state
            .notes
            .iter()
            .find(|note| note.title == "Alpha")
            .expect("alpha note")
            .document;
        let _ = update(&mut state, Message::OpenNote(beta));
        state.editor = iced::widget::text_editor::Content::with_text("= Beta\n\nSee [[Alpha]].\n");
        state
            .controller
            .as_mut()
            .expect("controller")
            .set_draft("= Beta\n\nSee [[Alpha]].\n")
            .expect("draft");
        state.refresh_preview();
        let _ = update(&mut state, Message::Save);
        assert!(state.links.is_some());
        let _ = update(&mut state, Message::OpenLink("Alpha".to_owned()));
        assert_eq!(
            state
                .controller
                .as_ref()
                .expect("controller")
                .state()
                .document,
            alpha
        );
    }

    #[test]
    fn unsaved_draft_link_still_opens_a_committed_note() {
        let (_temp, mut state) = demo_state();
        let beta = state
            .notes
            .iter()
            .find(|note| note.title == "Beta")
            .expect("beta note")
            .document;
        let alpha = state
            .notes
            .iter()
            .find(|note| note.title == "Alpha")
            .expect("alpha note")
            .document;
        let _ = update(&mut state, Message::OpenNote(beta));
        state.editor =
            iced::widget::text_editor::Content::with_text("= Beta\n\nDraft [[Alpha]].\n");
        state
            .controller
            .as_mut()
            .expect("controller")
            .set_draft("= Beta\n\nDraft [[Alpha]].\n")
            .expect("draft");
        state.refresh_preview();
        assert!(state.links.as_ref().expect("links").outgoing.is_empty());
        let _ = update(&mut state, Message::OpenLink("Alpha".to_owned()));
        assert_eq!(
            state
                .controller
                .as_ref()
                .expect("controller")
                .state()
                .document,
            alpha
        );
    }

    #[test]
    fn notes_shell_renders_sidebar_editor_and_context() {
        let (_temp, state) = demo_state();
        // DesktopAudit-8: render the real shell and require content in every
        // pane, not merely a non-empty surface.
        let render =
            mneme_desktop::design::render_shell(SHELL_RENDER_WIDTH, SHELL_RENDER_HEIGHT, || {
                view(&state)
            })
            .expect("shell render");
        for region in [
            mneme_desktop::design::ShellRegion::Header,
            mneme_desktop::design::ShellRegion::Sidebar,
            mneme_desktop::design::ShellRegion::Main,
            mneme_desktop::design::ShellRegion::Context,
        ] {
            assert!(
                render.dark_ink.get(region) >= mneme_desktop::design::SHELL_MIN_REGION_INK,
                "{} pane rendered no content",
                region.label()
            );
            assert!(
                render.light_ink.get(region) >= mneme_desktop::design::SHELL_MIN_REGION_INK,
                "{} pane rendered no content in the light theme",
                region.label()
            );
        }
        assert_ne!(render.dark_digest, render.light_digest);
    }

    #[test]
    fn notes_shell_renders_in_both_themes() {
        let (_temp, state) = demo_state();
        let dark =
            mneme_desktop::design::render_shell(SHELL_RENDER_WIDTH, SHELL_RENDER_HEIGHT, || {
                view(&state)
            })
            .expect("shell render");
        let mut light_state_theme = state;
        light_state_theme.dark = false;
        let light =
            mneme_desktop::design::render_shell(SHELL_RENDER_WIDTH, SHELL_RENDER_HEIGHT, || {
                view(&light_state_theme)
            })
            .expect("light shell render");
        assert_ne!(dark.dark_digest, light.dark_digest);
        assert_ne!(dark.light_digest, light.light_digest);
        const {
            assert!(
                mneme_desktop::design::SHELL_MIN_REGION_INK > 0,
                "the ink floor must be a real bound"
            );
        }
    }

    #[test]
    fn theme_toggle_preserves_note_draft_and_projection() {
        let (_temp, mut state) = demo_state();
        let alpha = state
            .notes
            .iter()
            .find(|note| note.title == "Alpha")
            .expect("alpha")
            .document;
        let _ = update(&mut state, Message::OpenNote(alpha));
        state
            .controller
            .as_mut()
            .expect("controller")
            .set_draft("= Alpha\n\nunsaved theme draft\n")
            .expect("draft");
        state.editor =
            iced::widget::text_editor::Content::with_text("= Alpha\n\nunsaved theme draft\n");
        state.refresh_preview();
        let before = state
            .controller
            .as_ref()
            .expect("controller")
            .state()
            .clone();
        let _ = update(&mut state, Message::ToggleTheme);
        assert!(!state.dark);
        let after = state.controller.as_ref().expect("controller").state();
        assert_eq!(after.document, before.document);
        assert_eq!(after.revision, before.revision);
        assert_eq!(after.draft, before.draft);
        assert_eq!(state.editor.text(), "= Alpha\n\nunsaved theme draft\n");
        let _ = update(&mut state, Message::ToggleTheme);
        assert!(state.dark);
    }

    #[test]
    fn shell_rename_updates_title_path_and_identity() {
        let (_temp, mut state) = demo_state();
        let alpha = state
            .notes
            .iter()
            .find(|note| note.title == "Alpha")
            .expect("alpha")
            .document;
        let _ = update(&mut state, Message::OpenNote(alpha));
        state.rename_title = "Renamed Alpha".to_owned();
        state.rename_path = "notes/renamed-alpha.adoc".to_owned();
        let _ = update(&mut state, Message::RenameNote);
        let controller = state.controller.as_ref().expect("controller");
        assert_eq!(controller.state().document, alpha);
        assert_eq!(controller.state().title, "Renamed Alpha");
        assert_eq!(controller.state().path, "notes/renamed-alpha.adoc");
        let note = state
            .notes
            .iter()
            .find(|note| note.document == alpha)
            .expect("renamed note");
        assert_eq!(note.path, "notes/renamed-alpha.adoc");
        assert!(state.message.contains("renamed"));
    }

    #[test]
    fn shell_refuses_rename_or_archive_with_a_draft() {
        let (_temp, mut state) = demo_state();
        let alpha = state
            .notes
            .iter()
            .find(|note| note.title == "Alpha")
            .expect("alpha")
            .document;
        let _ = update(&mut state, Message::OpenNote(alpha));
        state
            .controller
            .as_mut()
            .expect("controller")
            .set_draft("= Alpha\n\nunsaved\n")
            .expect("draft");
        state.refresh_preview();
        state.rename_title = "Renamed".to_owned();
        let _ = update(&mut state, Message::RenameNote);
        assert!(state.settings_message.contains("Save or discard"));
        let _ = update(&mut state, Message::ArchiveNote);
        assert!(state.settings_message.contains("Save or discard"));
        let note = state
            .notes
            .iter()
            .find(|note| note.document == alpha)
            .expect("alpha note");
        assert_eq!(note.path, "alpha.adoc");
    }

    #[test]
    fn shell_archive_and_restore_move_the_note_path() {
        let (_temp, mut state) = demo_state();
        let alpha = state
            .notes
            .iter()
            .find(|note| note.title == "Alpha")
            .expect("alpha")
            .document;
        let _ = update(&mut state, Message::OpenNote(alpha));
        let _ = update(&mut state, Message::ArchiveNote);
        assert_eq!(
            state.controller.as_ref().expect("controller").state().path,
            "archive/alpha.adoc"
        );
        assert_eq!(state.archived_count, 1);
        assert!(!state.show_archived);
        let _ = update(&mut state, Message::ToggleArchived);
        assert!(state.show_archived);
        let _ = update(&mut state, Message::RestoreNote);
        assert_eq!(
            state.controller.as_ref().expect("controller").state().path,
            "alpha.adoc"
        );
        assert_eq!(state.archived_count, 0);
    }

    #[test]
    fn shell_content_search_opens_a_hit() {
        let (_temp, mut state) = demo_state();
        let alpha = state
            .notes
            .iter()
            .find(|note| note.title == "Alpha")
            .expect("alpha")
            .document;
        let beta = state
            .notes
            .iter()
            .find(|note| note.title == "Beta")
            .expect("beta")
            .document;
        let _ = update(&mut state, Message::OpenNote(alpha));
        state
            .controller
            .as_mut()
            .expect("controller")
            .set_draft("= Alpha\n\nthe quick brown fox\n")
            .expect("draft");
        state.refresh_preview();
        let _ = update(&mut state, Message::Save);
        let _ = update(&mut state, Message::OpenNote(beta));
        state.note_filter = "quick brown".to_owned();
        let _ = update(&mut state, Message::SearchNotes);
        let hit = {
            let search = state.search.as_ref().expect("search");
            assert_eq!(search.hits.len(), 1);
            assert_eq!(search.hits[0].note.document, alpha);
            assert!(search.hits[0].snippet.is_some());
            search.hits[0].note.document
        };
        let _ = update(&mut state, Message::OpenNote(hit));
        assert_eq!(
            state
                .controller
                .as_ref()
                .expect("controller")
                .state()
                .document,
            alpha
        );
    }

    fn parse(items: &[&str]) -> Result<Startup, String> {
        parse_arguments(items.iter().map(|item| (*item).to_owned()))
    }

    #[test]
    fn arguments_refuse_a_flag_with_a_missing_value() {
        // DesktopAudit-12: `--workspace --help` used to start the GUI and
        // create a workspace named after the flag.
        let error = parse(&["--workspace", "--help"]).expect_err("missing value");
        assert!(error.contains("--workspace requires a value"), "{error}");
        let error = parse(&["--workspace", "--scope=user:default"]).expect_err("missing value");
        assert!(error.contains("requires a value"), "{error}");
        let error = parse(&["--workspace", ""]).expect_err("empty value");
        assert!(error.contains("requires a value"), "{error}");
        let error = parse(&["--workspace="]).expect_err("empty inline value");
        assert!(error.contains("requires a value"), "{error}");
        let error = parse(&["--workspace=--help"]).expect_err("flag as value");
        assert!(error.contains("requires a value"), "{error}");
        let error = parse(&["--render-shell"]).expect_err("missing render root");
        assert!(error.contains("--render-shell requires a value"), "{error}");
        let error = parse(&["--scope", "--document", "x"]).expect_err("missing scope");
        assert!(error.contains("--scope requires a value"), "{error}");
        let error = parse(&["--document"]).expect_err("missing document");
        assert!(error.contains("--document requires a value"), "{error}");
    }

    #[test]
    fn arguments_accept_real_values_in_either_form() {
        let startup = parse(&["--workspace", "/tmp/ws", "--scope=project:cedar"]).expect("run");
        assert!(matches!(startup, Startup::Run(_)), "{startup:?}");
        if let Startup::Run(config) = startup {
            assert_eq!(config.workspace, std::path::PathBuf::from("/tmp/ws"));
            assert_eq!(config.scope.to_string(), "project:cedar");
            assert!(config.document.is_none());
        }
        assert!(matches!(
            parse(&["--workspace=/tmp/ws"]).expect("run"),
            Startup::Run(_)
        ));
        assert!(matches!(parse(&["--help"]).expect("help"), Startup::Help));
        assert!(matches!(
            parse(&["--render-shell=/tmp/ws"]).expect("render"),
            Startup::RenderShell(_)
        ));
        assert!(matches!(parse(&[]).expect("defaults"), Startup::Run(_)));
    }

    #[test]
    fn workspace_default_order_skips_empty_and_relative_values() {
        // DesktopAudit-13 / EvalSuitesAudit-16: the launcher's documented
        // order must ignore empty and relative environment values.
        let home = std::path::PathBuf::from("/home/u");
        let fallback = home.join(".local/share/mneme");
        assert_eq!(
            mneme_desktop::notes::workspace_path_for(
                None,
                Some(std::path::PathBuf::from("")),
                Some(home.clone())
            ),
            fallback
        );
        assert_eq!(
            mneme_desktop::notes::workspace_path_for(
                Some(std::path::PathBuf::from("")),
                Some(std::path::PathBuf::from("/var/data")),
                Some(home.clone())
            ),
            std::path::PathBuf::from("/var/data/mneme")
        );
        assert_eq!(
            mneme_desktop::notes::workspace_path_for(
                None,
                Some(std::path::PathBuf::from("relative/data")),
                Some(home.clone())
            ),
            fallback
        );
        assert_eq!(
            mneme_desktop::notes::workspace_path_for(
                None,
                None,
                Some(std::path::PathBuf::from(""))
            ),
            std::path::PathBuf::from("./mneme")
        );
        assert_eq!(
            mneme_desktop::notes::workspace_path_for(
                Some(std::path::PathBuf::from("/explicit")),
                Some(std::path::PathBuf::from("/var/data")),
                Some(home)
            ),
            std::path::PathBuf::from("/explicit")
        );
    }

    #[test]
    fn keyboard_shortcuts_cover_tabs_notes_commit_and_cancel() {
        assert!(matches!(
            shortcut_for(&key_event(
                iced::keyboard::Key::Character("2".into()),
                iced::keyboard::Modifiers::ALT
            )),
            Some(Message::SetContextTab(ContextTab::Properties))
        ));
        assert!(matches!(
            shortcut_for(&key_event(
                iced::keyboard::Key::Character("3".into()),
                iced::keyboard::Modifiers::ALT
            )),
            Some(Message::SetContextTab(ContextTab::Engine))
        ));
        assert!(matches!(
            shortcut_for(&key_event(
                iced::keyboard::Key::Named(iced::keyboard::key::Named::ArrowDown),
                iced::keyboard::Modifiers::ALT
            )),
            Some(Message::NextNote(true))
        ));
        assert!(matches!(
            shortcut_for(&key_event(
                iced::keyboard::Key::Named(iced::keyboard::key::Named::ArrowUp),
                iced::keyboard::Modifiers::ALT
            )),
            Some(Message::NextNote(false))
        ));
        assert!(matches!(
            shortcut_for(&key_event(
                iced::keyboard::Key::Named(iced::keyboard::key::Named::Enter),
                iced::keyboard::Modifiers::CTRL | iced::keyboard::Modifiers::SHIFT
            )),
            Some(Message::CommitForm)
        ));
        assert!(matches!(
            shortcut_for(&key_event(
                iced::keyboard::Key::Named(iced::keyboard::key::Named::Escape),
                iced::keyboard::Modifiers::NONE
            )),
            Some(Message::Escape)
        ));
    }

    #[test]
    fn escape_without_an_inspector_reports_nothing_to_return_from() {
        let mut state = State::default();
        let _ = update(&mut state, Message::Escape);
        assert_eq!(state.message, "nothing to return from");
        assert!(state.focus_status.is_empty());
        let _ = update(&mut state, Message::ReturnToResult);
        assert_eq!(state.message, "nothing to return from");
    }

    #[test]
    fn focus_targets_only_name_controls_the_current_tab_renders() {
        let (_temp, mut state) = demo_state();
        // The default tab is Links: the Engine inputs are not rendered.
        let _ = update(&mut state, Message::Focus(FocusTarget::TableFilter));
        assert!(state.message.contains("not visible in this tab"));
        assert!(state.focus_status.is_empty());
        state.context_tab = ContextTab::Engine;
        let _ = update(&mut state, Message::Focus(FocusTarget::TableFilter));
        assert_eq!(state.focus_status, "focus: table filter");
        // The graph filter only exists once a graph page is loaded.
        state.graph = None;
        let _ = update(&mut state, Message::Focus(FocusTarget::GraphFilter));
        assert!(state.message.contains("not visible in this tab"));
        let _ = update(&mut state, Message::Focus(FocusTarget::Editor));
        assert!(state.message.contains("not visible in this tab"));
        // Ctrl+Tab names the control it actually focuses.
        state.context_tab = ContextTab::Links;
        let _ = update(&mut state, Message::FocusNext(true));
        assert_eq!(state.focus_status, "focus: source editor");
    }

    #[test]
    fn proposal_shortcuts_need_a_visible_inspector() {
        let (_temp, mut state) = demo_state();
        let _ = update(
            &mut state,
            Message::Keyboard(key_event(
                iced::keyboard::Key::Character("a".into()),
                iced::keyboard::Modifiers::ALT,
            )),
        );
        assert!(state.proposal_message.contains("open a proposal"));
        assert!(!state.proposal_message.contains("decided"));
    }

    #[test]
    fn cursor_moves_do_not_persist_a_draft() {
        // DesktopAudit-9: only editing actions may write a draft.
        let (_temp, mut state) = demo_state();
        let _ = update(
            &mut state,
            Message::Edit(iced::widget::text_editor::Action::Move(
                iced::widget::text_editor::Motion::Right,
            )),
        );
        assert!(
            state
                .controller
                .as_ref()
                .expect("controller")
                .state()
                .draft
                .is_none()
        );
        let _ = update(&mut state, Message::ArchiveNote);
        assert!(!state.settings_message.contains("Save or discard"));
        let _ = update(
            &mut state,
            Message::Edit(iced::widget::text_editor::Action::Select(
                iced::widget::text_editor::Motion::DocumentEnd,
            )),
        );
        assert!(
            state
                .controller
                .as_ref()
                .expect("controller")
                .state()
                .draft
                .is_none()
        );
    }

    #[test]
    fn an_editing_action_persists_a_draft_and_reparses_once() {
        let (_temp, mut state) = demo_state();
        let parses = state.preview_parses;
        let _ = update(
            &mut state,
            Message::Edit(iced::widget::text_editor::Action::Edit(
                iced::widget::text_editor::Edit::Insert('x'),
            )),
        );
        assert!(
            state
                .controller
                .as_ref()
                .expect("controller")
                .state()
                .draft
                .is_some()
        );
        assert_eq!(state.preview_parses, parses + 1);
        // A second non-edit action must not re-parse the preview.
        let _ = update(
            &mut state,
            Message::Edit(iced::widget::text_editor::Action::Move(
                iced::widget::text_editor::Motion::Left,
            )),
        );
        assert_eq!(state.preview_parses, parses + 1);
        // A refresh that finds the same draft text reuses the cached blocks.
        state.refresh_preview();
        assert_eq!(state.preview_parses, parses + 1);
    }

    #[test]
    fn background_refresh_preserves_editor_text_and_cursor() {
        // DesktopAudit-11: an external commit must not reset the editor.
        let (_temp, mut state) = demo_state();
        let _ = update(
            &mut state,
            Message::Edit(iced::widget::text_editor::Action::Move(
                iced::widget::text_editor::Motion::DocumentEnd,
            )),
        );
        let before = state.editor.cursor();
        let text_before = state.editor.text().to_owned();
        state
            .vault
            .clone()
            .expect("vault")
            .create_note("Gamma")
            .expect("external note");
        let _ = update(&mut state, Message::Revalidate);
        assert_eq!(state.editor.cursor(), before);
        assert_eq!(state.editor.text(), text_before);
    }

    #[test]
    fn generation_change_invalidates_cached_content() {
        // DesktopAudit-1 / SnapshotCompleteness-12: a new erasure generation
        // must clear cached snippets and responses.
        let (_temp, mut state) = demo_state();
        let alpha = state
            .notes
            .iter()
            .find(|note| note.title == "Alpha")
            .expect("alpha")
            .document;
        let _ = update(&mut state, Message::OpenNote(alpha));
        state
            .controller
            .as_mut()
            .expect("controller")
            .set_draft("= Alpha\n\nsecret phrase\n")
            .expect("draft");
        let _ = update(&mut state, Message::Save);
        state.note_filter = "secret phrase".to_owned();
        let _ = update(&mut state, Message::SearchNotes);
        assert!(
            state
                .search
                .as_ref()
                .is_some_and(|search| !search.hits.is_empty()),
            "the search control case must find the snippet first"
        );
        let mut workspace = mneme_store::Workspace::open(
            state.vault.as_ref().expect("vault").root(),
            mneme_store::WorkspaceConfig::new(
                Box::new(mneme_store::SystemClock),
                Box::new(mneme_store::NoFaults),
            ),
        )
        .expect("workspace");
        workspace.advance_eligibility_barrier().expect("barrier");
        let _ = update(&mut state, Message::Revalidate);
        assert!(
            state.search.is_none(),
            "search snippets survived an erasure generation change"
        );
        assert!(state.search_message.contains("cleared"));
        assert!(state.recall_message.contains("cleared"));
        let generation = state
            .controller
            .as_ref()
            .expect("controller")
            .state()
            .generation;
        assert!(
            state
                .links
                .as_ref()
                .is_some_and(|links| links.metadata.generation == generation),
            "links must be rebuilt at the current generation"
        );
    }

    #[test]
    fn table_filter_edits_do_not_reread_the_workspace() {
        // DesktopAudit-10: a keystroke in the table filter must not run a
        // whole-workspace query; applying the filter does.
        let (_temp, mut state) = demo_state();
        let alpha = state
            .notes
            .iter()
            .find(|note| note.title == "Alpha")
            .expect("alpha")
            .document;
        let _ = update(&mut state, Message::OpenNote(alpha));
        state.context_tab = ContextTab::Engine;
        reload_table(&mut state);
        assert!(state.table.is_some());
        state.table = None;
        let _ = update(&mut state, Message::TableFilter("al".to_owned()));
        assert!(
            state.table.is_none(),
            "editing the filter reloaded the table"
        );
        assert!(state.table_message.contains("press Enter"));
        let _ = update(&mut state, Message::ApplyTableFilter);
        assert!(state.table.is_some());
    }

    /// Run the note load a background dispatch would run and deliver its message.
    ///
    /// The message is cloned and processed twice: iced may hand a cloned message
    /// to the runtime more than once, and the second delivery must be a no-op
    /// because the first copy took the result out of the shared cell.
    fn deliver_note_load(state: &mut State, document: mneme_core::RecordId, generation: u64) {
        let input = note_load_input(state, document, generation).expect("note load inputs");
        let result = load_note(input);
        let message = Message::NoteLoaded {
            result: Delivery::new(result),
            announcement: open_announcement(),
        };
        let clone = message.clone();
        let _ = update(state, clone);
        let _ = update(state, message);
    }

    #[test]
    fn a_cloned_background_message_delivers_its_value_once() {
        let delivery = Delivery::new("once");
        let copy = delivery.clone();
        assert_eq!(copy.take(), Some("once"));
        assert!(delivery.take().is_none());
        assert_eq!(format!("{delivery:?}"), "Delivery { is_pending: false }");
    }

    fn note_document(state: &State, title: &str) -> mneme_core::RecordId {
        state
            .notes
            .iter()
            .find(|note| note.title == title)
            .expect("note")
            .document
    }

    #[test]
    fn background_note_load_stages_the_screen_until_its_result_arrives() {
        // DesktopAudit-10: a note load runs as a task, so the handler must not
        // touch the screen before the result message arrives.
        let (_temp, mut state) = demo_state();
        state.dispatch = LoadDispatch::Background;
        let beta = note_document(&state, "Beta");
        let title_before = state
            .controller
            .as_ref()
            .expect("controller")
            .state()
            .title
            .clone();
        let editor_before = state.editor.text();
        let _task = update(&mut state, Message::OpenNote(beta));
        assert_eq!(
            state.controller.as_ref().expect("controller").state().title,
            title_before
        );
        assert_eq!(state.editor.text(), editor_before);
        assert!(
            state.load_status.contains("loading"),
            "{}",
            state.load_status
        );
        assert!(
            state.load_status.contains("Esc cancels"),
            "{}",
            state.load_status
        );
        assert_eq!(state.load_wait, LoadWait::Note(beta));
        let generation = state.load_generation;
        deliver_note_load(&mut state, beta, generation);
        assert_eq!(
            state.controller.as_ref().expect("controller").state().title,
            "Beta"
        );
        assert!(state.editor.text().starts_with("= Beta"));
        assert!(
            state.message.contains("opened \"Beta\""),
            "{}",
            state.message
        );
        assert_eq!(state.load_wait, LoadWait::Idle);
    }

    #[test]
    fn stale_background_result_keeps_the_newer_note_and_its_draft() {
        let (_temp, mut state) = demo_state();
        state.dispatch = LoadDispatch::Background;
        let alpha = note_document(&state, "Alpha");
        let beta = note_document(&state, "Beta");
        let draft = "= Alpha\n\nunsaved alpha draft\n";
        state
            .controller
            .as_mut()
            .expect("controller")
            .set_draft(draft)
            .expect("draft");
        // A load for Beta is started, then superseded by one for Alpha.
        let _beta_task = update(&mut state, Message::OpenNote(beta));
        let beta_generation = state.load_generation;
        let _alpha_task = update(&mut state, Message::OpenNote(alpha));
        let alpha_generation = state.load_generation;
        // The older result arrives while the newer load is still running.
        deliver_note_load(&mut state, beta, beta_generation);
        assert_eq!(
            state.controller.as_ref().expect("controller").state().title,
            "Alpha"
        );
        assert_eq!(
            state
                .controller
                .as_ref()
                .expect("controller")
                .draft_source(),
            draft
        );
        // The newer load is still running, so its loading status stays on
        // screen and the dropped result only leaves the note untouched.
        assert_eq!(state.load_wait, LoadWait::Note(alpha));
        deliver_note_load(&mut state, alpha, alpha_generation);
        assert_eq!(
            state.controller.as_ref().expect("controller").state().title,
            "Alpha"
        );
        assert_eq!(
            state
                .controller
                .as_ref()
                .expect("controller")
                .draft_source(),
            draft
        );
        assert_eq!(state.load_wait, LoadWait::Idle);
    }

    #[test]
    fn failed_background_load_reports_the_error_and_keeps_the_draft() {
        let (_temp, mut state) = demo_state();
        state.dispatch = LoadDispatch::Background;
        let draft = "= Alpha\n\nkept draft\n";
        state
            .controller
            .as_mut()
            .expect("controller")
            .set_draft(draft)
            .expect("draft");
        let missing = mneme_core::RecordId::from_bytes([0xEE; 16]);
        let _task = update(&mut state, Message::OpenNote(missing));
        let generation = state.load_generation;
        deliver_note_load(&mut state, missing, generation);
        assert!(state.message.contains("is missing"), "{}", state.message);
        assert_eq!(
            state.controller.as_ref().expect("controller").state().title,
            "Alpha"
        );
        assert_eq!(
            state
                .controller
                .as_ref()
                .expect("controller")
                .draft_source(),
            draft
        );
        assert_eq!(state.load_wait, LoadWait::Idle);
    }

    #[test]
    fn escape_cancels_a_running_background_load() {
        let (_temp, mut state) = demo_state();
        state.dispatch = LoadDispatch::Background;
        let beta = note_document(&state, "Beta");
        let _task = update(&mut state, Message::OpenNote(beta));
        let generation = state.load_generation;
        assert_eq!(state.load_wait, LoadWait::Note(beta));
        let _ = update(&mut state, Message::Escape);
        assert_eq!(state.load_wait, LoadWait::Idle);
        assert!(
            state.load_status.contains("cancelled"),
            "{}",
            state.load_status
        );
        deliver_note_load(&mut state, beta, generation);
        assert_eq!(
            state.controller.as_ref().expect("controller").state().title,
            "Alpha"
        );
        assert!(
            state.load_status.contains("superseded"),
            "{}",
            state.load_status
        );
    }

    #[test]
    fn recall_panel_labels_cover_cut_text_and_candidate_counts() {
        // The panel cuts text at RECALL_TEXT_CHARS, so the fixture is longer.
        const CANDIDATE_CHARS: usize = RECALL_TEXT_CHARS + 10;
        const CANDIDATE_BYTES: u64 = 250;
        let revision = mneme_core::WorkspaceRevisionId::from_bytes([1; 16]);
        let candidate = mneme_recall::Candidate {
            id: "candidate".to_owned(),
            content_kind: mneme_recall::ContentKind::SourceExcerpt,
            text: "x".repeat(CANDIDATE_CHARS),
            text_truncated: false,
            source: None,
            source_revision: None,
            span: None,
            field_path: "body".to_owned(),
            assertion: None,
            episode: None,
            entity: None,
            claim_status: None,
            quote: false,
            evidence: Vec::new(),
            derivations: Vec::new(),
            ancestry_roots: std::collections::BTreeSet::new(),
            independent_support: true,
            support_limited: false,
            origins: std::collections::BTreeSet::new(),
            score: 0.5,
            score_components: std::collections::BTreeMap::new(),
        };
        let response = mneme_recall::Response {
            context: mneme_recall::Context {
                schema_version: 1,
                scope: parse_scope("project:cedar").expect("scope"),
                requested_revision: revision,
                served_revision: revision,
                current_revision: revision,
                stale: false,
                eligibility_generation: 3,
                temporal: mneme_recall::TemporalMode::Current,
                at: mneme_core::Timestamp::from_nanos(0),
                index_versions: std::collections::BTreeMap::new(),
                fusion_policy: "synthetic".to_owned(),
            },
            status: mneme_recall::Execution::Complete,
            modes: Vec::new(),
            candidates: vec![candidate],
            exhaustive: false,
            absence_established: false,
            truncated: false,
            // One candidate of 250 bytes was returned, so the used amounts are
            // the counted ones against the lexical request's limits.
            budget: mneme_recall::BudgetUse {
                items_used: 1,
                items_allowed: 8,
                text_bytes_used: CANDIDATE_BYTES,
                text_bytes_allowed: 4096,
                excerpt_bytes_used: CANDIDATE_BYTES,
                excerpt_bytes_allowed: 1024,
                elapsed_ms_used: 1,
                elapsed_ms_allowed: 500,
                work_used: 1_000,
                work_allowed: 20_000_000,
            },
            omissions: Vec::new(),
            reason: None,
            boundary: mneme_recall::DataBoundary::default(),
        };
        let line = views::recall_candidate_line(&response.candidates[0]);
        assert!(line.contains("text cut by the panel"), "{line}");
        let label = views::recall_candidates_label(&response);
        assert!(label.contains("Showing 1 of 1"), "{label}");
        assert!(label.contains("truncated false"), "{label}");
        let budget = views::recall_budget_label(&response.budget);
        assert!(budget.contains("items 1/8"), "{budget}");
        assert!(budget.contains("text bytes 250/4096"), "{budget}");
        assert!(budget.contains("time 1ms/500ms"), "{budget}");
    }

    /// A workspace whose document is bound to an entity with two properties:
    /// `nested` (a sequence, read-only) and `owner` (a string, editable).
    fn model_state() -> (tempfile::TempDir, State) {
        let temp = tempfile::tempdir().expect("temp");
        let root = temp.path().to_path_buf();
        let scope = parse_scope("project:cedar").expect("scope");
        let mut workspace = entity_workspace(&root, &scope);
        let source = format!(
            "= Cedar Notes\n:entity-id: {}\n\nExact source bytes.\n",
            mneme_core::fixtures::entity_id().to_hex()
        );
        mneme_store::payload::publish_working_file(&root, "docs/notes.adoc", source.as_bytes())
            .expect("working file");
        import_notes_document(&mut workspace, &scope);
        let state = State::new(Config {
            workspace: root,
            scope,
            document: None,
        });
        (temp, state)
    }

    /// A workspace holding one entity fixture with an editable and a typed
    /// property.
    fn entity_workspace(
        root: &std::path::Path,
        scope: &mneme_core::ScopeId,
    ) -> mneme_store::Workspace {
        let mut workspace = mneme_store::Workspace::create(
            root,
            mneme_store::WorkspaceConfig::new(
                Box::new(mneme_store::SystemClock),
                Box::new(mneme_store::NoFaults),
            ),
        )
        .expect("workspace");
        let base = workspace.current_revision().expect("base");
        let mut payload = mneme_core::fixtures::entity().payload;
        payload.insert(
            mneme_core::Symbol::from("properties"),
            mneme_core::Value::symbol_dictionary([
                (
                    mneme_core::Symbol::from("owner"),
                    mneme_core::Value::string("alice"),
                ),
                (
                    mneme_core::Symbol::from("nested"),
                    mneme_core::Value::sequence(vec![mneme_core::Value::integer(1)]),
                ),
            ]),
        );
        workspace
            .commit(mneme_store::CommitCommand {
                base,
                actor: "ui-test".to_owned(),
                scope: scope.clone(),
                idempotency_key: "entity".to_owned(),
                records: vec![mneme_store::RecordDraft {
                    schema_version: 1,
                    kind: mneme_core::RecordKind::Entity,
                    record_id: mneme_core::fixtures::entity_id(),
                    revision_id: mneme_core::RevisionId::from_bytes([0x0b; 16]),
                    predecessor: None,
                    scope: scope.clone(),
                    payload,
                }],
                source_blobs: Vec::new(),
                publications: Vec::new(),
                import_candidates: Vec::new(),
                retention: None,
            })
            .expect("entity");
        workspace
    }

    /// Import `docs/notes.adoc` as the scope's one bound document.
    fn import_notes_document(workspace: &mut mneme_store::Workspace, scope: &mneme_core::ScopeId) {
        let base = workspace.current_revision().expect("base");
        mneme_doc::Documents::new(workspace)
            .import_working_file(mneme_doc::ImportRequest {
                actor: "ui-test".to_owned(),
                scope: scope.clone(),
                base_revision: base,
                idempotency_key: "document".to_owned(),
                document_id: None,
                path: "docs/notes.adoc".to_owned(),
                title: Some("Cedar Notes".to_owned()),
                policy: mneme_doc::DocumentPolicy {
                    allowed_roots: vec![String::new()],
                    max_depth: 8,
                    max_inputs: 64,
                    max_total_source_bytes: 4 * 1024 * 1024,
                    max_expanded_bytes: 8 * 1024 * 1024,
                    max_time_ms: 1_000,
                },
                render_config: mneme_doc::RenderConfig {
                    version: mneme_doc::RENDER_CONFIG_VERSION.to_owned(),
                    include_entity_metadata: true,
                    max_output_bytes: 8 * 1024 * 1024,
                    max_time_ms: 1_000,
                },
            })
            .expect("document");
    }

    fn entity_property(state: &State, name: &str) -> mneme_core::Value {
        let controller = state.controller.as_ref().expect("controller");
        let entity = bound_entity(controller.state()).expect("bound entity");
        entity
            .editable_properties
            .iter()
            .find(|property| property.name == name)
            .expect("property")
            .value
            .clone()
    }

    #[test]
    fn property_form_loads_the_editable_control_without_preserves_quoting() {
        let (_temp, state) = model_state();
        assert_eq!(state.property_name, "owner");
        // DesktopAudit-2: a string control is shown as its text, not `"alice"`.
        assert_eq!(state.property_value, "alice");
        assert!(!state.property_read_only);
        assert!(state.property_selection.is_some());
    }

    #[test]
    fn property_commit_preserves_the_control_type() {
        let (_temp, mut state) = model_state();
        state.property_name = "owner".to_owned();
        state.property_value = "carol".to_owned();
        state.property_dirty = true;
        let _ = update(&mut state, Message::CommitProperty);
        assert!(state.message.contains("committed"), "{}", state.message);
        assert_eq!(
            entity_property(&state, "owner"),
            mneme_core::Value::string("carol")
        );
    }

    #[test]
    fn read_only_typed_property_is_never_coerced_to_a_string() {
        let (_temp, mut state) = model_state();
        // The list marks `nested` = [1] read-only; the form must refuse it.
        assert!(
            bound_entity(state.controller.as_ref().expect("controller").state())
                .expect("entity")
                .editable_properties
                .iter()
                .any(|property| property.name == "nested" && !property.editable)
        );
        state.property_name = "nested".to_owned();
        state.property_value = "[1]".to_owned();
        state.property_dirty = true;
        let _ = update(&mut state, Message::CommitProperty);
        assert_eq!(state.message, "property value type is not editable");
        assert!(matches!(
            entity_property(&state, "nested"),
            mneme_core::Value::Sequence(_)
        ));
    }

    #[test]
    fn stale_property_form_is_refused_after_a_concurrent_commit() {
        let (_temp, mut state) = model_state();
        let document = state
            .controller
            .as_ref()
            .expect("controller")
            .state()
            .document;
        let root = state.vault.as_ref().expect("vault").root().to_path_buf();
        let mut other = mneme_desktop::model::WorkspaceController::open(
            &root,
            "agent",
            parse_scope("project:cedar").expect("scope"),
            document,
        )
        .expect("other controller");
        // The concurrent commit changes the entity property, not the document
        // source: a source rewrite would drop the `:entity-id:` binding and
        // leave nothing to compare against.
        let projection = other.projection().expect("projection");
        let entity = projection
            .entities
            .iter()
            .find(|entity| Some(entity.canonical) == other.state().entity)
            .expect("bound entity");
        let selection = mneme_desktop::model::Selection {
            projection: entity.projection.clone(),
            canonical: entity.canonical,
            revision: projection.revision,
            generation: projection.generation,
        };
        let outcome = other
            .apply(mneme_desktop::model::UiIntent::EditProperty {
                selection,
                name: "owner".to_owned(),
                value: mneme_core::Value::string("agent"),
            })
            .expect("agent property edit");
        assert!(outcome.is_some(), "the agent edit produced no outcome");
        // The user typed into the form before the refresh arrived.
        state.property_dirty = true;
        state.property_value = "ui".to_owned();
        let _ = update(&mut state, Message::Revalidate);
        assert!(state.property_stale);
        let _ = update(&mut state, Message::CommitProperty);
        assert!(state.message.contains("stale"), "{}", state.message);
        assert_eq!(
            entity_property(&state, "owner"),
            mneme_core::Value::string("agent")
        );
        assert_eq!(state.property_value, "ui");
    }

    #[test]
    fn draft_actions_discard_rebase_and_save_as_copy() {
        let (_temp, mut state) = model_state();
        state
            .controller
            .as_mut()
            .expect("controller")
            .set_draft("= Cedar Notes\n\ndraft body\n")
            .expect("draft");
        let _ = update(&mut state, Message::DiscardDraft);
        assert!(
            state
                .controller
                .as_ref()
                .expect("controller")
                .state()
                .draft
                .is_none()
        );
        assert_eq!(
            state.editor.text(),
            state
                .controller
                .as_ref()
                .expect("controller")
                .state()
                .source
        );
        state
            .controller
            .as_mut()
            .expect("controller")
            .set_draft("= Cedar Notes\n\ncopy body\n")
            .expect("draft");
        let _ = update(&mut state, Message::RebaseDraft);
        assert!(
            state.settings_message.contains("rebased"),
            "{}",
            state.settings_message
        );
        state
            .controller
            .as_mut()
            .expect("controller")
            .set_draft("= Cedar Notes\n\ncopy body\n")
            .expect("draft");
        let before = state.notes.len();
        let _ = update(&mut state, Message::SaveAsCopy);
        assert!(
            state.settings_message.contains("new note"),
            "{}",
            state.settings_message
        );
        assert!(state.notes.len() > before);
    }

    #[test]
    fn shell_renders_each_panel_content_the_acceptance_suite_credits() {
        // DesktopAudit-8: each required panel must change the rendered shell;
        // a shell that drops the panel leaves the digest equal.
        fn changes(name: &str, mutate: impl FnOnce(&mut State)) {
            let (_temp, mut state) = demo_state();
            let before = shell_digest(&state).expect("before render");
            mutate(&mut state);
            let after = shell_digest(&state).expect("after render");
            assert_ne!(before, after, "the shell did not render {name}");
        }
        changes("the status message", |state| {
            state.message = "status: saved".to_owned()
        });
        changes("the focus status", |state| {
            state.focus_status = "focus: source editor".to_owned()
        });
        changes("a sidebar note row", |state| {
            state.notes.push(mneme_desktop::notes::NoteSummary {
                document: mneme_core::RecordId::from_bytes([0x44; 16]),
                title: "Gamma".to_owned(),
                path: "gamma.adoc".to_owned(),
                pending_draft: false,
            })
        });
        changes("the draft badge", |state| {
            state
                .controller
                .as_mut()
                .expect("controller")
                .set_draft("= Alpha\n\ndraft words\n")
                .expect("draft");
        });
        changes("the preview blocks", |state| {
            state.preview.push(mneme_desktop::preview::Block::Heading {
                level: 2,
                text: "Rendered heading".to_owned(),
            });
            state.preview_source.clear();
        });
        // A host without an italic, bold or monospaced face must still draw
        // these spans, and must not stop in the text shaper.
        changes("an emphasised preview span", |state| {
            state
                .preview
                .push(mneme_desktop::preview::Block::Paragraph(vec![
                    mneme_desktop::preview::Span::Emphasis("slanted words".to_owned()),
                ]));
            state.preview_source.clear();
        });
        changes("a strong preview span", |state| {
            state
                .preview
                .push(mneme_desktop::preview::Block::Paragraph(vec![
                    mneme_desktop::preview::Span::Strong("heavy words".to_owned()),
                ]));
            state.preview_source.clear();
        });
        changes("a preview code span", |state| {
            state
                .preview
                .push(mneme_desktop::preview::Block::Paragraph(vec![
                    mneme_desktop::preview::Span::Code("inline code".to_owned()),
                ]));
            state.preview_source.clear();
        });
        changes("the search panel", |state| {
            state.search = Some(mneme_desktop::notes::NoteSearch {
                metadata: state
                    .controller
                    .as_ref()
                    .expect("controller")
                    .view_metadata()
                    .expect("metadata"),
                query: "alpha".to_owned(),
                hits: vec![mneme_desktop::notes::NoteSearchHit {
                    note: mneme_desktop::notes::NoteSummary {
                        document: mneme_core::RecordId::from_bytes([0x45; 16]),
                        title: "Alpha".to_owned(),
                        path: "alpha.adoc".to_owned(),
                        pending_draft: false,
                    },
                    kind: mneme_desktop::notes::MatchKind::Source,
                    matches: 1,
                    snippet: Some("a snippet".to_owned()),
                }],
                scanned: 1,
                skipped: Vec::new(),
                truncated: false,
                exhaustive: true,
            });
        });
        changes("the links panel", |state| {
            state.context_tab = ContextTab::Links;
            state.links = Some(mneme_desktop::notes::NoteLinks {
                metadata: state
                    .controller
                    .as_ref()
                    .expect("controller")
                    .view_metadata()
                    .expect("metadata"),
                outgoing: vec![mneme_desktop::notes::NoteLink {
                    label: "Alpha".to_owned(),
                    target: "Alpha".to_owned(),
                    resolved: None,
                    problem: Some(mneme_desktop::notes::LinkProblem::Unresolved),
                }],
                backlinks: Vec::new(),
                outgoing_unavailable: None,
                scanned: 1,
                total_in_scope: 2,
                skipped: Vec::new(),
                truncated: false,
                exhaustive: true,
            });
        });
        changes("the properties tab", |state| {
            state.context_tab = ContextTab::Properties;
            state.settings_message = "note settings are available".to_owned();
        });
    }

    #[test]
    fn shell_views_identify_the_erasure_generation() {
        let (_temp, state) = demo_state();
        let before = shell_digest(&state).expect("before render");
        let mut bumped = state;
        // The note header renders `revision … erasure generation …`, so a
        // changed generation must change the rendered shell (DesktopAudit-15).
        let mut workspace = mneme_store::Workspace::open(
            bumped.vault.as_ref().expect("vault").root(),
            mneme_store::WorkspaceConfig::new(
                Box::new(mneme_store::SystemClock),
                Box::new(mneme_store::NoFaults),
            ),
        )
        .expect("workspace");
        let generation = workspace.advance_eligibility_barrier().expect("barrier");
        let _ = update(&mut bumped, Message::Refresh);
        assert_eq!(
            bumped
                .controller
                .as_ref()
                .expect("controller")
                .state()
                .generation,
            generation
        );
        let after = shell_digest(&bumped).expect("after render");
        assert_ne!(before, after);
    }
}
