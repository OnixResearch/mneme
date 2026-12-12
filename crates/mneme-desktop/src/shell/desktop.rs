//! Mneme native workspace shell.
//!
//! The application owns drafts and presentation. Canonical source and entity
//! state remain in the Mneme workspace coordinator.
#![forbid(unsafe_code)]

pub mod accessibility;
mod cluster;
mod commands;
mod direction;
mod editing;
mod explore;
mod handlers;
mod lanes;
mod launch;
mod loading;
mod navigation;
mod onboarding;
mod plugins;
mod reads;
mod research;
mod runtime;
mod state;
mod table;
mod views;

use handlers::*;
use lanes::*;
use launch::*;
use loading::*;
use runtime::*;
use state::*;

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
const FOCUS_CLUSTER_FILTER: &str = "mneme.focus.cluster-filter";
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
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
enum FocusTarget {
    NoteFilter,
    NewNote,
    Editor,
    PropertyName,
    PropertyValue,
    TableFilter,
    GraphFilter,
    ClusterFilter,
    RecallQuery,
    AssistantQuery,
}

impl FocusTarget {
    /// The widget id and the screen-reader label of the one control this
    /// target names.
    ///
    /// One match keeps a new target from gaining an id but no label (or the
    /// reverse): every variant is named once, where both halves are decided.
    fn spec(self) -> (&'static str, &'static str) {
        match self {
            FocusTarget::NoteFilter => (FOCUS_NOTE_FILTER, "note filter"),
            FocusTarget::NewNote => (FOCUS_NEW_NOTE, "new note title"),
            FocusTarget::Editor => (FOCUS_EDITOR, "source editor"),
            FocusTarget::PropertyName => (FOCUS_PROPERTY_NAME, "property name"),
            FocusTarget::PropertyValue => (FOCUS_PROPERTY_VALUE, "property value"),
            FocusTarget::TableFilter => (FOCUS_TABLE_FILTER, "table filter"),
            FocusTarget::GraphFilter => (FOCUS_GRAPH_FILTER, "graph filter"),
            FocusTarget::ClusterFilter => (FOCUS_CLUSTER_FILTER, "cluster filter"),
            FocusTarget::RecallQuery => (FOCUS_RECALL_QUERY, "recall query"),
            FocusTarget::AssistantQuery => (FOCUS_ASSISTANT_QUERY, "assistant question"),
        }
    }

    fn id(self) -> &'static str {
        self.spec().0
    }

    fn label(self) -> &'static str {
        self.spec().1
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
enum ContextTab {
    #[default]
    Links,
    Outline,
    Properties,
    Engine,
    Assistant,
    History,
    Comments,
    Media,
    Direction,
    Explore,
}

/// How the shell dispatches workspace reads.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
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

impl LoadDispatch {
    /// Run one read where this mode says: inline in the caller's frame, or as
    /// an iced task whose completion reports back as a message.
    ///
    /// Both arms receive the same state and owned argument, so the mode
    /// changes only where the work runs, never what the operation does.
    fn dispatch_with<T, A>(
        self,
        state: &mut State,
        argument: A,
        inline: impl FnOnce(&mut State, A) -> T,
        background: impl FnOnce(&mut State, A) -> T,
    ) -> T {
        match self {
            LoadDispatch::Inline => inline(state, argument),
            LoadDispatch::Background => background(state, argument),
        }
    }
}

enum PreviewImage {
    Loading,
    Ready {
        handle: iced::widget::image::Handle,
        rgba_bytes: usize,
    },
    Unavailable,
}

pub fn run() -> iced::Result {
    match launch::parse_args() {
        Ok(Startup::Run(config, choice)) => run_application(config, choice),
        Ok(Startup::RenderShell(config)) => {
            print_headless_report(&config);
            Ok(())
        }
        Ok(Startup::AuditAccessibility(config)) => {
            print_accessibility_audit(&config);
            Ok(())
        }
        Ok(Startup::Help) => {
            print!("{USAGE}");
            Ok(())
        }
        Ok(Startup::Version) => {
            println!("mneme-desktop {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        Err(error) => {
            eprintln!("mneme-desktop: {error}\n\n{USAGE}");
            std::process::exit(2);
        }
    }
}

fn print_headless_report(config: &Config) {
    match render_headless_report(config) {
        Ok(report) => println!("{report}"),
        Err(error) => {
            eprintln!("mneme-desktop: shell render failed: {error}");
            std::process::exit(1);
        }
    }
}

fn print_accessibility_audit(config: &Config) {
    match accessibility::audit_headless_report(config) {
        Ok(report) => println!("{report}"),
        Err(error) => {
            eprintln!("mneme-desktop: accessibility audit failed:\n{error}");
            std::process::exit(1);
        }
    }
}

fn run_application(mut config: Config, workspace_choice: WorkspaceChoice) -> iced::Result {
    config.settings = mneme_desktop::notes::prefs::Store::directory();
    iced::application(
        move || State::start(config.clone(), workspace_choice),
        update,
        view,
    )
    .title("Mneme")
    .theme(navigation::remembered::window_theme)
    .window(launch::window_settings())
    // The generic sans-serif family may resolve to no registered face; the
    // embedded face then keeps every label readable.
    .default_font(mneme_desktop::design::typeface::support().body())
    .scale_factor(|state: &State| state.zoom.factor())
    .subscription(subscription)
    .run()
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

/// The desktop's meaning for clicks in rendered previews.
impl mneme_desktop::preview::view::Messages for Message {
    fn open_link(target: String) -> Self {
        Message::OpenLink(target)
    }

    fn footnote(source: Option<String>) -> Option<Self> {
        Some(Message::FootnoteJump { source })
    }

    fn toggle_task(line: usize) -> Option<Self> {
        Some(Message::Editor(editing::EditorMessage::ToggleTask(line)))
    }

    fn glance() -> Option<mneme_desktop::preview::view::Glance<Self>> {
        Some(|left, entered| Message::Glance {
            left: left.map(navigation::Glance::Link),
            entered: entered.map(navigation::Glance::Link),
        })
    }
}

#[derive(Debug, Clone)]
enum Message {
    FolderOpen(onboarding::Action),
    /// Work dispatched before the provisional default vault may have changed.
    InitialVaultReply(Box<Message>),
    Research(research::Event),
    Direction(direction::Action),
    Epistemics(views::epistemics::Action),
    P2pSync(views::sync::Action),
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
    /// Stop the dispatched job, export, transcription, query, read, or report active commit.
    CancelWork,
    ExportFinished {
        generation: u64,
        result: Result<String, String>,
    },
    CreateNote,
    OpenNote(mneme_core::RecordId),
    OpenLink(String),
    FootnoteJump {
        source: Option<String>,
    },
    /// The pointer left one link or note and moved onto another.
    Glance {
        left: Option<navigation::Glance>,
        entered: Option<navigation::Glance>,
    },
    /// The hover card's delay timer.
    GlanceTick(std::time::Instant),
    /// Debounce timer for background inline `[mneme-query]` preview evaluation.
    DatalogQueryTick(std::time::Instant),
    /// Completed background evaluation of inline `[mneme-query]` preview blocks.
    DatalogQueriesLoaded {
        note_id: mneme_core::RecordId,
        serial: u64,
        result: Delivery<std::collections::BTreeMap<String, mneme_doc::datalog::QueryOutcome>>,
    },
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
    MoreSearchPassages(mneme_core::RecordId),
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
    RecoverDraft(mneme_desktop::model::views::persistence::DraftCandidate),
    RebaseDraft,
    SaveAsCopy,
    Edit(iced::widget::text_editor::Action),
    Editor(editing::EditorMessage),
    Canvas(CanvasAction),
    /// Write, reply to, resolve and decide on comments.
    Comment(editing::comments::Action),
    /// A Media tab message.
    Media(editing::media::Event),
    Voice(editing::voice::Event),
    Pages(editing::pages::Event),
    Ink(editing::ink::Event),
    Dictation(editing::dictating::Event),
    /// Grant, run and review plugins.
    Plugin(plugins::Action),
    Navigation(navigation::Action),
    Structured(navigation::Structured),
    Syncing(navigation::Syncing),
    Cluster(cluster::Action),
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
    Accessibility(accessibility::Action),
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
        result: Delivery<launch::BootResult>,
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
    Explore(views::explore::dto::ExploreEvent),
    ExploreLoaded {
        generation: u64,
        payload: Delivery<explore::ExplorePayload>,
    },
    ToggleVaultSwitcher,
    SwitchVault {
        root: std::path::PathBuf,
        scope: mneme_core::ScopeId,
        document: Option<mneme_core::RecordId>,
    },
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

fn view(state: &State) -> iced::Element<'_, Message> {
    if let Some(dialog) = onboarding::view(state) {
        return dialog;
    }
    with_key_routing(state, dialog_stack(state, responsive_layout(state)))
}

fn responsive_layout(state: &State) -> iced::Element<'_, Message> {
    // The pane arrangement follows the width the compositor actually gives the
    // window, not the width it asked for.
    iced::widget::responsive(move |size| {
        let layout = mneme_desktop::design::ShellLayout::for_width(size.width);
        mneme_desktop::design::shell_frame(
            layout,
            views::header_bar(state, layout),
            views::sidebar(state, layout),
            views::main_pane(state, layout),
            views::context_pane(state, layout),
        )
    })
    .into()
}

fn dialog_stack<'a>(
    state: &'a State,
    shell: iced::Element<'a, Message>,
) -> iced::Element<'a, Message> {
    let base: iced::Element<'a, Message> =
        match (navigation::picker_view(state), views::export_dialog(state)) {
            (Some(picker), Some(export)) => iced::widget::stack![shell, picker, export].into(),
            (Some(picker), None) => iced::widget::stack![shell, picker].into(),
            (None, Some(export)) => iced::widget::stack![shell, export].into(),
            (None, None) => shell,
        };
    match explore::vault_switcher_overlay(state) {
        Some(switcher) => iced::widget::stack![base, switcher].into(),
        None => base,
    }
}

fn with_key_routing<'a>(
    state: &State,
    content: iced::Element<'a, Message>,
) -> iced::Element<'a, Message> {
    let is_picker_open = state.navigation.picker.is_some();
    let keymap = state.keymap.clone();
    let vim_routing = VimKeyRouting::from_state(state);
    let focus_routing = accessibility::FocusKeyRouting::from_state(state);
    mneme_desktop::keys::KeyLayer::new(content, move |event| {
        if is_picker_open && let Some(message) = navigation::picker_key(event) {
            return Some(mneme_desktop::keys::Claim::Take(message));
        }
        if let Some(claim) = accessibility::claim_focus_key(event, focus_routing) {
            return Some(claim);
        }
        navigation::chords::claim_key(event, &keymap, vim_routing)
    })
    .into()
}

#[derive(Clone, Copy)]
struct VimKeyRouting {
    is_insert: bool,
    is_normal: bool,
}

impl VimKeyRouting {
    fn from_state(state: &State) -> Self {
        let is_active = state.editing.vim.is_enabled() && state.editing.is_editor_focused;
        let is_insert = state.editing.vim.mode() == mneme_notes::editing::VimMode::Insert;
        Self {
            is_insert: is_active && is_insert && state.navigation.picker.is_none(),
            is_normal: is_active && !is_insert,
        }
    }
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
fn render_headless_report(config: &Config) -> Result<String, String> {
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
fn window_digest(state: &State) -> Result<String, String> {
    let theme = navigation::remembered::window_theme(state);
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
