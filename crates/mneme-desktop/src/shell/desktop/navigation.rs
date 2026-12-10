//! Navigation in the desktop shell: the quick switcher and the command
//! palette, back and forward, tabs, the folder and tag views of the sidebar,
//! the outline, heading links and deleting a note.
//!
//! The decisions come from `mneme_notes::listing` and `mneme_notes::editing`;
//! this module keeps their values in the window state, applies them and draws
//! them.

use super::*;

pub(super) mod chords;
pub(super) mod marks;
pub(super) mod remembered;

/// Rows the quick switcher and the palette show at most.
const PICKER_ROWS: usize = 12;

/// The id of the switcher and palette query field.
pub(super) const PICKER_INPUT: &str = "mneme.navigation.picker";

/// What the navigation layer is asked to do.
#[derive(Debug, Clone)]
pub(super) enum Action {
    OpenSwitcher,
    OpenPalette,
    OpenToday,
    PreviousDay,
    NextDay,
    NewFromTemplate,
    InsertTemplate,
    UseTemplate {
        document: mneme_core::RecordId,
        intent: TemplateIntent,
    },
    CreateFromTemplate {
        title: String,
    },
    SetDailyFolder(String),
    SetDailyDateFormat(String),
    ClipUrl,
    Query(String),
    /// Move the picker selection down (`true`) or up.
    Move(Direction),
    /// Choose the picker row at this position, or the selected one.
    Choose(Option<usize>),
    ClosePicker,
    Back,
    Forward,
    SelectTab(mneme_core::RecordId),
    CloseTab(mneme_core::RecordId),
    CloseActiveTab,
    SetSidebar(SidebarMode),
    ToggleFolder(String),
    FilterTag(Option<String>),
    JumpToLine(usize),
    ArmDelete,
    ConfirmDelete,
    CancelDelete,
    ShowShortcuts,
    OpenInbox,
    CloseInbox,
    /// Load the inspector for one claim the inbox lists.
    ReviewClaim(mneme_core::RecordId),
    ToggleAttachForm,
    ShowDraftVersions,
    /// Show or hide the full inspector under the inbox's review card.
    ToggleInspectorDetails,
}

/// Property edits, table and board views, and the link graph.
#[derive(Debug, Clone)]
pub(super) enum Structured {
    /// A property value typed into its field, not yet applied.
    PropertyValue(String, String),
    /// Apply the typed value of one property to the note.
    CommitProperty(String),
    /// A property value typed in a table cell, keyed by note and property.
    ViewCellValue(mneme_core::RecordId, String, String),
    /// Apply a table-cell value to its note.
    CommitViewCell(mneme_core::RecordId, String),
    /// Cycle a property through the declared kinds and automatic inference.
    CyclePropertyType(String),
    RemoveProperty(String),
    NewPropertyName(String),
    NewPropertyValue(String),
    AddProperty,
    /// Insert a view block of this layout at the caret.
    InsertView(mneme_notes::listing::query::Layout),
    /// Insert a task view grouped as an agenda.
    InsertAgendaView,
    /// Set one note's property, as a board card moved to another lane.
    MoveCard {
        document: mneme_core::RecordId,
        name: String,
        value: String,
    },
    /// Toggle one task row; the same-note route edits the open draft.
    ToggleTask(mneme_notes::listing::query::TaskRow),
    OpenGraph,
    CloseGraph,
    /// Draw only the notes whose title or path holds these words.
    GraphFilter(String),
    GraphOrphans(bool),
    GraphArchived(bool),
    GraphGroups(mneme_notes::listing::graph::Grouping),
    /// How many links the local graph reaches.
    GraphDepth(u32),
    SetGraphScope(GraphScope),
}

/// Copies a file-sync tool left beside notes, and the workspace's ignore
/// lines.
#[derive(Debug, Clone)]
pub(super) enum Syncing {
    /// Show or hide how one copy differs from its note.
    Compare(String),
    /// Settle the conflict of one copy.
    Settle(
        Box<mneme_desktop::notes::folder::ConflictReview>,
        mneme_desktop::notes::folder::Resolution,
    ),
    /// Keep the workspace out of git and Syncthing.
    IgnoreWorkspace,
    /// Act on one missing working file from the Inbox.
    Missing(
        Box<mneme_desktop::notes::folder::MissingFile>,
        MissingChoice,
    ),
    /// Back out without forgetting anything.
    CancelMissingForget,
    /// Leave the inbox for a note with an unfinished merge.
    OpenUnmerged(mneme_core::RecordId),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum MissingChoice {
    Restore,
    AskForget,
    ConfirmForget,
}

/// Which notes or entities the graph pane shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
// Each scope selects a distinct graph traversal boundary.
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub(super) enum GraphScope {
    /// The notes within two links of the open note.
    Around,
    /// The most linked notes of the vault.
    Whole,
    /// Interactive SQLite-backed entity/relation & cluster explorer.
    Cluster,
}

/// A step through the picker rows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Direction {
    Up,
    Down,
}

/// A heading jump waiting for a note load to finish.
#[allow(unknown_lints, usize_in_public_api)] // bookmarked duplicate heading occurrence
#[derive(Debug, Clone)]
pub(super) enum PendingHeading {
    Link(String),
    Bookmark {
        text: String,
        level: u8,
        occurrence: usize,
    },
}

/// How the sidebar lists the notes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum SidebarMode {
    #[default]
    List,
    Folders,
    Search,
}

/// Which picker is open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum PickerKind {
    Switcher,
    Palette,
    TemplateForNew,
    TemplateForInsert,
    TemplateTitle,
    DailyFolder,
    DailyDateFormat,
}

/// What the template picker should do with the selected note.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum TemplateIntent {
    Create,
    Insert,
}

/// An open quick switcher or command palette.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Picker {
    pub(super) kind: PickerKind,
    pub(super) query: String,
    pub(super) selected: usize,
}

/// The navigation state of one window.
#[derive(Debug, Clone)]
pub(super) struct Navigator {
    pub(super) trail: mneme_notes::listing::history::Trail,
    pub(super) tabs: mneme_notes::listing::history::Tabs,
    pub(super) picker: Option<Picker>,
    /// The link or note under the pointer and its hover card.
    pub(super) glancing: Glancing,
    /// Which notes the graph draws and how it colors them.
    pub(super) graph_lens: mneme_notes::listing::graph::Lens,
    /// How many links the local graph reaches.
    pub(super) graph_depth: u32,
    /// Template awaiting a title in the second step of note creation.
    pub(super) pending_template: Option<mneme_core::RecordId>,
    pub(super) sidebar: SidebarMode,
    pub(super) collapsed: std::collections::BTreeSet<String>,
    pub(super) tag: Option<String>,
    /// Set while a back or forward step loads its note, so the load does not
    /// record a new visit.
    pub(super) is_stepping: bool,
    /// The heading a link or bookmark named, applied after its note loads.
    pub(super) pending_heading: Option<PendingHeading>,
    pub(super) is_delete_armed: bool,
    /// Whether the main pane shows the inbox instead of the note.
    pub(super) is_inbox_open: bool,
    /// Set when another actor changed the vault, so the next note list also
    /// reads the inbox.
    pub(super) is_inbox_stale: bool,
    /// Whether the image attachment form is shown under the note's actions.
    pub(super) is_attach_form_shown: bool,
    /// Whether the draft versions box is shown although it holds nothing yet.
    pub(super) is_draft_versions_shown: bool,
    /// Whether the inbox shows the full inspector under its review card.
    pub(super) is_inspector_expanded: bool,
    /// What the inbox reports once the decision in flight is committed.
    pub(super) decided: Option<String>,
    /// Whether the main pane shows the link graph, and of which notes.
    pub(super) link_graph: Option<GraphScope>,
    /// Changes whenever a new note index is installed.
    pub(super) listing_generation: u64,
    /// The folder rows last laid out and what they were laid out from, so
    /// drawing the tree does not rebuild it on every frame.
    pub(super) tree: std::cell::RefCell<Option<TreeMemo>>,
}

/// Folder rows and the inputs they were built from.
#[derive(Debug, Clone)]
pub(super) struct TreeMemo {
    key: TreeKey,
    rows: std::sync::Arc<Vec<mneme_notes::listing::tree::Row>>,
}

/// Everything the folder rows depend on.
#[derive(Debug, Clone, PartialEq, Eq)]
struct TreeKey {
    generation: u64,
    filter: String,
    sidebar: SidebarMode,
    is_archived_shown: bool,
    tag: Option<String>,
    open: Option<mneme_core::RecordId>,
    collapsed: std::collections::BTreeSet<String>,
}

impl Default for Navigator {
    fn default() -> Self {
        Navigator {
            trail: mneme_notes::listing::history::Trail::empty(),
            tabs: mneme_notes::listing::history::Tabs::empty(),
            picker: None,
            glancing: Glancing::default(),
            graph_lens: mneme_notes::listing::graph::Lens::unfiltered(),
            graph_depth: 2,
            pending_template: None,
            sidebar: SidebarMode::List,
            collapsed: std::collections::BTreeSet::new(),
            tag: None,
            is_stepping: false,
            pending_heading: None,
            is_delete_armed: false,
            is_inbox_open: false,
            is_inbox_stale: false,
            is_attach_form_shown: false,
            is_draft_versions_shown: false,
            is_inspector_expanded: false,
            decided: None,
            link_graph: None,
            listing_generation: 0,
            tree: std::cell::RefCell::new(None),
        }
    }
}

/// What the pointer rests on that a hover card can show.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Glance {
    /// A wiki link in the rendered note, by its target.
    Link(String),
    /// A note in the list of links or backlinks.
    Note(mneme_core::RecordId),
    /// A note in the graph.
    Node(mneme_core::RecordId),
}

/// How long the pointer rests on a link or note before its card opens.
pub(super) const GLANCE_DELAY: std::time::Duration = std::time::Duration::from_millis(450);

/// The link or note under the pointer and its hover card.
#[derive(Debug, Clone, Default)]
pub(super) struct Glancing {
    /// What the pointer rests on, and the first timer tick after it got
    /// there, from which the delay is counted.
    hovered: Option<(Glance, Option<std::time::Instant>)>,
    /// The card for what the pointer rests on, once the delay has passed.
    card: Option<(Glance, mneme_desktop::preview::transclusion::Embedded)>,
}

impl Glancing {
    /// Whether the pointer rests on something whose card is not open yet.
    pub(super) fn is_waiting(&self) -> bool {
        self.hovered.is_some() && self.card.is_none()
    }

    /// The open card, when it is for `glance`.
    pub(super) fn card_for(
        &self,
        glance: &Glance,
    ) -> Option<&mneme_desktop::preview::transclusion::Embedded> {
        self.card
            .as_ref()
            .filter(|(shown, _)| shown == glance)
            .map(|(_, card)| card)
    }

    /// The open card and what it is for.
    pub(super) fn card(
        &self,
    ) -> Option<(&Glance, &mneme_desktop::preview::transclusion::Embedded)> {
        self.card.as_ref().map(|(glance, card)| (glance, card))
    }
}

/// The pointer left `left` and moved onto `entered`.
///
/// Resting on something new restarts the delay and closes any open card;
/// leaving closes it only when it was left from, so a leave reported after
/// the next enter cannot close the new card.
pub(super) fn glance(
    state: &mut State,
    left: Option<Glance>,
    entered: Option<Glance>,
) -> iced::Task<Message> {
    let glancing = &mut state.navigation.glancing;
    let current = glancing.hovered.as_ref().map(|(glance, _)| glance);
    match entered {
        Some(entered) if current == Some(&entered) => {}
        Some(entered) => {
            *glancing = Glancing {
                hovered: Some((entered, None)),
                card: None,
            };
        }
        None if left.is_some() && current == left.as_ref() => *glancing = Glancing::default(),
        None => {}
    }
    iced::Task::none()
}

/// Count the delay from the first tick after the pointer came to rest, and
/// open the card once it has passed [`GLANCE_DELAY`].
///
/// The card is built from the note index, which holds every note's
/// committed text, so resting on links never starts a read.
pub(super) fn glance_tick(state: &mut State, now: std::time::Instant) -> iced::Task<Message> {
    let glancing = &mut state.navigation.glancing;
    let Some((glance, since)) = glancing.hovered.as_mut() else {
        return iced::Task::none();
    };
    let Some(since) = *since else {
        *since = Some(now);
        return iced::Task::none();
    };
    if glancing.card.is_some() || now.saturating_duration_since(since) < GLANCE_DELAY {
        return iced::Task::none();
    }
    let glance = glance.clone();
    let card = match (&glance, state.index.as_deref()) {
        (_, None) => mneme_desktop::preview::transclusion::Embedded::Missing(
            "The notes are still being indexed.".to_owned(),
        ),
        (Glance::Link(target), Some(index)) => {
            mneme_desktop::preview::transclusion::glimpse(index, target)
        }
        (Glance::Note(document) | Glance::Node(document), Some(index)) => {
            mneme_desktop::preview::transclusion::glimpse_note(index, *document)
        }
    };
    state.navigation.glancing.card = Some((glance, card));
    iced::Task::none()
}

/// One command the palette offers: its label and the message it sends.
pub(super) struct Command {
    pub(super) label: &'static str,
    pub(super) message: Message,
}

fn graph_import_commands() -> [Command; 2] {
    [
        Command {
            label: "Import Logseq graph…",
            message: Message::StartImport(mneme_notes::vault::imports::SourceKind::Logseq),
        },
        Command {
            label: "Import Notion export…",
            message: Message::StartImport(mneme_notes::vault::imports::SourceKind::Notion),
        },
    ]
}

/// The commands the palette offers in the window's current state.
pub(super) fn commands(state: &State) -> Vec<Command> {
    let mut commands = Vec::with_capacity(36);
    commands.extend(primary_commands(state));
    if let Some(label) = views::running_work(state) {
        commands.push(Command {
            label,
            message: Message::CancelWork,
        });
    }
    push_onboarding_command(state, &mut commands);
    push_research_commands(state, &mut commands);
    push_capture_commands(&mut commands);
    commands.extend(canvas_commands());
    commands.extend(window_commands(state));
    commands.extend(preference_commands(state));
    push_history_commands(state, &mut commands);
    push_document_commands(state, &mut commands);
    commands.extend(spelling_commands(state));
    commands.extend(bookmark_commands(state));
    commands.extend(views::epistemics::palette(state));
    commands.extend(views::sync::palette(state));
    commands
}

/// Offer first-launch onboarding while the initial choice is still available.
fn push_onboarding_command(state: &State, commands: &mut Vec<Command>) {
    if onboarding::is_offered(state) {
        commands.push(Command {
            label: onboarding::LABEL,
            message: Message::FolderOpen(onboarding::Action::Begin),
        });
    }
}

/// Offer the research workspace's own commands.
fn push_research_commands(state: &State, commands: &mut Vec<Command>) {
    commands.push(Command {
        label: "Research workspace…",
        message: Message::Research(research::Event::Open),
    });
    commands.push(Command {
        label: "Attach passage to research/work…",
        message: Message::Research(research::Event::SelectPassage),
    });
    commands.push(Command {
        label: "Copy citation",
        message: Message::Research(research::Event::Copy),
    });
    commands.extend(research::palette(state));
}

/// Offer the capture commands shared by every workspace.
fn push_capture_commands(commands: &mut Vec<Command>) {
    commands.push(Command {
        label: "Export folder as a site…",
        message: Message::OpenExport(ExportKind::Site),
    });
    commands.push(Command {
        label: "Clip URL…",
        message: Message::Navigation(Action::ClipUrl),
    });
    commands.push(Command {
        label: "Ask…",
        message: Message::AssistantOpen,
    });
    commands.extend(graph_import_commands());
}

/// Offer the window history moves that are currently available.
fn push_history_commands(state: &State, commands: &mut Vec<Command>) {
    if state.navigation.trail.can_go_back() {
        commands.push(Command {
            label: "Go back",
            message: Message::Navigation(Action::Back),
        });
    }
    if state.navigation.trail.can_go_forward() {
        commands.push(Command {
            label: "Go forward",
            message: Message::Navigation(Action::Forward),
        });
    }
}

/// Offer the commands that need an open note.
fn push_document_commands(state: &State, commands: &mut Vec<Command>) {
    if state.controller.is_none() {
        return;
    }
    commands.extend(note_commands(state));
    commands.extend(note_export_commands());
    commands.extend(view_commands());
    commands.extend(outline_commands());
}

fn primary_commands(state: &State) -> [Command; 16] {
    [
        Command {
            label: "New note",
            message: Message::Focus(FocusTarget::NewNote),
        },
        Command {
            label: "Open note…",
            message: Message::Navigation(Action::OpenSwitcher),
        },
        Command {
            label: "New note from template…",
            message: Message::Navigation(Action::NewFromTemplate),
        },
        Command {
            label: "Open today's note",
            message: Message::Navigation(Action::OpenToday),
        },
        Command {
            label: "Previous day",
            message: Message::Navigation(Action::PreviousDay),
        },
        Command {
            label: "Next day",
            message: Message::Navigation(Action::NextDay),
        },
        Command {
            label: "Set daily note folder…",
            message: Message::Navigation(Action::SetDailyFolder(String::new())),
        },
        Command {
            label: "Set daily note date format…",
            message: Message::Navigation(Action::SetDailyDateFormat(String::new())),
        },
        Command {
            label: "Filter notes",
            message: Message::Focus(FocusTarget::NoteFilter),
        },
        sidebar_toggle_command(state),
        Command {
            label: "Toggle light or dark theme",
            message: Message::ToggleTheme,
        },
        Command {
            label: "Show keyboard shortcuts",
            message: Message::Navigation(Action::ShowShortcuts),
        },
        Command {
            label: "Open inbox",
            message: Message::Navigation(Action::OpenInbox),
        },
        Command {
            label: "Open graph",
            message: Message::Structured(Structured::OpenGraph),
        },
        Command {
            label: "Open cluster & entity graph",
            message: Message::Cluster(cluster::Action::Open),
        },
        Command {
            label: "Toggle Dual-Graph Coverage Overlay",
            message: Message::Cluster(cluster::Action::ToggleCoverageOverlay),
        },
    ]
}

fn sidebar_toggle_command(state: &State) -> Command {
    let (label, next_mode) = if state.navigation.sidebar == SidebarMode::List {
        ("Show folders", SidebarMode::Folders)
    } else {
        ("Show list", SidebarMode::List)
    };
    Command {
        label,
        message: Message::Navigation(Action::SetSidebar(next_mode)),
    }
}

fn canvas_commands() -> [Command; 2] {
    [
        Command {
            label: "New canvas…",
            message: Message::Canvas(CanvasAction::New),
        },
        Command {
            label: "Open canvas…",
            message: Message::Canvas(CanvasAction::Open),
        },
    ]
}

fn preference_commands(state: &State) -> Vec<Command> {
    let mut commands = vec![Command {
        label: if state.editing.vim.is_enabled() {
            "Disable Vim keybindings"
        } else {
            "Enable Vim keybindings"
        },
        message: Message::Editor(editing::EditorMessage::ToggleVim),
    }];
    if state.dictionary.is_some() {
        commands.push(Command {
            label: if state.spelling.is_enabled {
                "Turn spellcheck off"
            } else {
                "Turn spellcheck on"
            },
            message: Message::Editor(editing::EditorMessage::ToggleSpellcheck),
        });
    }
    commands
}

fn spelling_commands(state: &State) -> Vec<Command> {
    let Some(target) = editing::spelling_target_at_caret(state) else {
        return Vec::new();
    };
    let Some(dictionary) = state.dictionary.as_ref() else {
        return Vec::new();
    };
    let suggestions = dictionary.suggestions(&target.word, 5);
    let mut commands = Vec::with_capacity(suggestions.len().saturating_add(1));
    for replacement in suggestions {
        commands.push(Command {
            label: "Correct misspelled word",
            message: Message::Editor(editing::EditorMessage::ReplaceSpelling {
                target: target.clone(),
                replacement,
            }),
        });
    }
    commands.push(Command {
        label: "Add misspelled word to dictionary",
        message: Message::Editor(editing::EditorMessage::AddDictionaryWord(target)),
    });
    commands
}

fn command_label(command: &Command) -> String {
    match &command.message {
        Message::Editor(editing::EditorMessage::ReplaceSpelling {
            target,
            replacement,
        }) => format!("Correct {} → {replacement}", target.word),
        Message::Editor(editing::EditorMessage::AddDictionaryWord(target)) => {
            format!("Add {} to dictionary", target.word)
        }
        _ => command.label.to_owned(),
    }
}

fn bookmark_commands(state: &State) -> Vec<Command> {
    let mut commands = Vec::with_capacity(6);
    if let Some(controller) = state.controller.as_ref() {
        let document = controller.state().document;
        let target = mneme_desktop::notes::pins::Target::document(document);
        commands.push(Command {
            label: "Bookmark current note",
            message: Message::AddBookmark(target.clone()),
        });
        if let Some(position) = state.bookmarks.iter().position(|item| item == &target) {
            commands.push(Command {
                label: "Remove bookmark for current note",
                message: Message::RemoveBookmark(position),
            });
        }
        if let Some((heading, occurrence)) = heading_at_caret(state) {
            let target = mneme_desktop::notes::pins::Target::heading(
                document,
                &heading.text,
                heading.level,
                occurrence,
            );
            commands.push(Command {
                label: "Bookmark heading at caret",
                message: Message::AddBookmark(target.clone()),
            });
            if let Some(position) = state.bookmarks.iter().position(|item| item == &target) {
                commands.push(Command {
                    label: "Remove bookmark for heading at caret",
                    message: Message::RemoveBookmark(position),
                });
            }
        }
    }
    if let Some(target) = current_search(state) {
        commands.push(Command {
            label: "Bookmark current search",
            message: Message::AddBookmark(target.clone()),
        });
        if let Some(position) = state.bookmarks.iter().position(|item| item == &target) {
            commands.push(Command {
                label: "Remove bookmark for current search",
                message: Message::RemoveBookmark(position),
            });
        }
    }
    commands
}

/// Heading whose source section currently holds the editor caret.
#[allow(unknown_lints, usize_in_public_api)] // outline occurrence distinguishes repeated headings
pub(super) fn heading_at_caret(
    state: &State,
) -> Option<(&mneme_notes::editing::outline::Heading, usize)> {
    let line = state.editor.cursor().position.line;
    let position = state
        .headings
        .iter()
        .rposition(|heading| heading.line <= line)?;
    let heading = state.headings.get(position)?;
    let occurrence = state.headings[..position]
        .iter()
        .filter(|candidate| candidate.level == heading.level && candidate.text == heading.text)
        .count();
    Some((heading, occurrence))
}

fn current_search(state: &State) -> Option<mneme_desktop::notes::pins::Target> {
    if state.note_filter.trim().is_empty() {
        return None;
    }
    let mode = if state
        .search
        .as_ref()
        .is_some_and(|search| search.query == state.note_filter)
    {
        mneme_desktop::notes::pins::SearchMode::Content
    } else {
        mneme_desktop::notes::pins::SearchMode::Filter
    };
    Some(mneme_desktop::notes::pins::Target::Search {
        query: state.note_filter.clone(),
        mode,
    })
}

/// Zooming, and keeping a folder vault's workspace out of sync tools.
fn window_commands(state: &State) -> Vec<Command> {
    let mut commands = vec![
        Command {
            label: "Zoom in",
            message: Message::Zoom(super::ZoomChange::In),
        },
        Command {
            label: "Zoom out",
            message: Message::Zoom(super::ZoomChange::Out),
        },
        Command {
            label: "Reset zoom",
            message: Message::Zoom(super::ZoomChange::Reset),
        },
    ];
    if state.folder_scan.is_some() {
        commands.push(Command {
            label: "Keep the workspace out of git and Syncthing",
            message: Message::Syncing(Syncing::IgnoreWorkspace),
        });
    }
    commands
}

/// Block links and outliner commands on the open note's caret.
fn outline_commands() -> [Command; 9] {
    let outline = |command: editing::outliner::Command| {
        Message::Editor(editing::EditorMessage::Outline(command))
    };
    [
        Command {
            label: "Copy block link",
            message: outline(editing::outliner::Command::CopyLink),
        },
        Command {
            label: "Indent list item",
            message: outline(editing::outliner::Command::Shift(
                mneme_notes::editing::outline::lists::Shift::Indent,
            )),
        },
        Command {
            label: "Outdent list item",
            message: outline(editing::outliner::Command::Shift(
                mneme_notes::editing::outline::lists::Shift::Outdent,
            )),
        },
        Command {
            label: "Move list item up",
            message: outline(editing::outliner::Command::Shift(
                mneme_notes::editing::outline::lists::Shift::Up,
            )),
        },
        Command {
            label: "Move list item down",
            message: outline(editing::outliner::Command::Shift(
                mneme_notes::editing::outline::lists::Shift::Down,
            )),
        },
        Command {
            label: "Collapse list item",
            message: outline(editing::outliner::Command::Fold(true)),
        },
        Command {
            label: "Expand list item",
            message: outline(editing::outliner::Command::Fold(false)),
        },
        Command {
            label: "Zoom into list item",
            message: outline(editing::outliner::Command::ZoomIn),
        },
        Command {
            label: "Zoom out of list item",
            message: outline(editing::outliner::Command::ZoomOut),
        },
    ]
}

/// The commands that act on the open note.
fn note_commands(state: &State) -> [Command; 13] {
    [
        Command {
            label: "Save note",
            message: Message::Save,
        },
        Command {
            label: "Find in note",
            message: Message::Editor(editing::EditorMessage::OpenFind),
        },
        Command {
            label: match state.editing.writing {
                editing::Writing::Rendered => "Edit the source",
                editing::Writing::Source => "Show the rendered note",
            },
            message: Message::ToggleSource,
        },
        Command {
            label: "Show outline",
            message: Message::SetContextTab(ContextTab::Outline),
        },
        Command {
            label: "Show version history",
            message: Message::SetContextTab(ContextTab::History),
        },
        Command {
            label: "Close tab",
            message: Message::Navigation(Action::CloseActiveTab),
        },
        if is_open_note_archived(state) {
            Command {
                label: "Restore note",
                message: Message::RestoreNote,
            }
        } else {
            Command {
                label: "Archive note",
                message: Message::ArchiveNote,
            }
        },
        Command {
            label: "Delete note…",
            message: Message::Navigation(Action::ArmDelete),
        },
        Command {
            label: "Attach image…",
            message: Message::Navigation(Action::ToggleAttachForm),
        },
        Command {
            label: "Insert template…",
            message: Message::Navigation(Action::InsertTemplate),
        },
        Command {
            label: "Find draft versions…",
            message: Message::Navigation(Action::ShowDraftVersions),
        },
        Command {
            label: "Summarize note",
            message: Message::AssistantSummarize,
        },
        Command {
            label: "Draft from selection",
            message: Message::AssistantDraftSelection,
        },
    ]
}

/// The commands that export the open note.
fn note_export_commands() -> [Command; 2] {
    [
        Command {
            label: "Export note as HTML…",
            message: Message::OpenExport(ExportKind::NoteHtml),
        },
        Command {
            label: "Export note as PDF…",
            message: Message::OpenExport(ExportKind::NotePdf),
        },
    ]
}

/// The commands that insert a view block into the open note.
fn view_commands() -> [Command; 7] {
    [
        Command {
            label: "Insert table view",
            message: Message::Structured(Structured::InsertView(
                mneme_notes::listing::query::Layout::Table,
            )),
        },
        Command {
            label: "Insert board view",
            message: Message::Structured(Structured::InsertView(
                mneme_notes::listing::query::Layout::Board,
            )),
        },
        Command {
            label: "Insert tasks view",
            message: Message::Structured(Structured::InsertView(
                mneme_notes::listing::query::Layout::Tasks,
            )),
        },
        Command {
            label: "Insert agenda view",
            message: Message::Structured(Structured::InsertAgendaView),
        },
        Command {
            label: "Insert list view",
            message: Message::Structured(Structured::InsertView(
                mneme_notes::listing::query::Layout::List,
            )),
        },
        Command {
            label: "Insert gallery view",
            message: Message::Structured(Structured::InsertView(
                mneme_notes::listing::query::Layout::Gallery,
            )),
        },
        Command {
            label: "Insert calendar view",
            message: Message::Structured(Structured::InsertView(
                mneme_notes::listing::query::Layout::Calendar,
            )),
        },
    ]
}

/// Palette commands for what the window otherwise offers only to a pointer:
/// moving board cards, settling sync conflicts, removing the open note's
/// properties and opening a note drawn in the graph.
pub(super) fn pointer_commands(state: &State) -> Vec<(String, Message)> {
    let mut commands = board_commands(state);
    commands.extend(conflict_commands(state));
    commands.extend(state.note_properties.iter().map(|property| {
        (
            format!("Remove property “{}”", property.name),
            Message::Structured(Structured::RemoveProperty(property.name.clone())),
        )
    }));
    if state.navigation.link_graph.is_some()
        && let Some(graph) = state.link_graph.as_ref()
    {
        commands.extend(graph.nodes.iter().map(|node| {
            (
                format!("Open “{}” from the graph", node.title),
                Message::OpenNote(node.document),
            )
        }));
    }
    commands
}

/// Using each theme file found, or Mneme's own theme.
fn theme_commands(state: &State) -> Vec<(String, Message)> {
    let mut commands = Vec::with_capacity(state.themes_found.len().saturating_add(1));
    commands.extend(state.themes_found.iter().map(|name| {
        (
            format!("Use theme “{name}”"),
            Message::UseTheme(Some(name.clone())),
        )
    }));
    if state.custom_theme.is_some() {
        commands.push(("Use Mneme's own theme".to_owned(), Message::UseTheme(None)));
    }
    commands
}

/// Moving each card of the open note's boards to each other lane.
fn board_commands(state: &State) -> Vec<(String, Message)> {
    state
        .views
        .iter()
        .filter_map(|(definition, shown)| Some((definition, shown.as_ref().ok()?)))
        .flat_map(|(definition, shown)| {
            let group = mneme_notes::listing::query::parse(definition)
                .ok()
                .and_then(|view| view.group)
                .unwrap_or_default();
            shown.lanes.iter().flat_map(move |lane| {
                let group = group.clone();
                lane.rows.iter().flat_map(move |row| {
                    let group = group.clone();
                    shown
                        .lanes
                        .iter()
                        .filter(move |other| other.value != lane.value)
                        .map(move |other| card_move(row, other, &group))
                })
            })
        })
        .collect()
}

/// The command moving `row`'s card to the lane `other` of a board grouped by
/// `group`.
fn card_move(
    row: &mneme_notes::listing::query::Row,
    other: &mneme_notes::listing::query::Lane,
    group: &str,
) -> (String, Message) {
    let place = if other.value.is_empty() {
        format!("no {group}")
    } else {
        other.value.clone()
    };
    (
        format!("Move card “{}” to {place}", row.note.title),
        Message::Structured(Structured::MoveCard {
            document: row.note.document,
            name: group.to_owned(),
            value: other.value.clone(),
        }),
    )
}

/// Comparing and settling each note a sync tool kept two versions of.
fn conflict_commands(state: &State) -> Vec<(String, Message)> {
    let mut commands = Vec::with_capacity(state.conflicts.len().saturating_mul(4));
    for item in &state.conflicts {
        let (note, copy) = (&item.conflict.original, &item.conflict.copy);
        commands.push((
            format!("Show differences for “{note}”"),
            Message::Syncing(Syncing::Compare(copy.clone())),
        ));
        let Some(review) = item
            .review()
            .filter(|_| state.compared_copy.as_ref() == Some(copy))
        else {
            continue;
        };
        for (label, resolution) in [
            (
                "Keep this version of",
                mneme_desktop::notes::folder::Resolution::KeepCurrent,
            ),
            (
                "Use the other version of",
                mneme_desktop::notes::folder::Resolution::UseOther,
            ),
            (
                "Keep both versions of",
                mneme_desktop::notes::folder::Resolution::KeepBoth,
            ),
        ] {
            commands.push((
                format!("{label} “{note}”"),
                Message::Syncing(Syncing::Settle(Box::new(review.clone()), resolution)),
            ));
        }
    }
    commands
}

/// Whether the open note is archived.
fn is_open_note_archived(state: &State) -> bool {
    state
        .controller
        .as_ref()
        .is_some_and(|controller| mneme_notes::linking::is_archived_path(&controller.state().path))
}

/// The picker rows for the open picker: note titles or command labels, with
/// the message each row sends.
pub(super) fn picker_rows(state: &State, picker: &Picker) -> Vec<(String, String, Message)> {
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
fn palette_rows(state: &State, query: &str) -> Vec<(String, String, Message)> {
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

fn template_rows(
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

fn daily_setting_row(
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
pub(super) fn update(state: &mut State, message: Action) -> iced::Task<Message> {
    match message {
        Action::OpenSwitcher => open_picker(state, PickerKind::Switcher),
        Action::OpenPalette => {
            super::navigation::remembered::scan_themes(state);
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
            super::navigation::remembered::remember_window(state);
            task
        }
        Action::ToggleFolder(path) => toggle_folder(state, path),
        Action::FilterTag(tag) => change(state, |navigator| navigator.tag = tag),
        Action::JumpToLine(line) => jump_to_line(state, line),
        Action::ArmDelete => arm_delete(state),
        Action::CancelDelete => change(state, |navigator| navigator.is_delete_armed = false),
        Action::ShowShortcuts => {
            state.message = super::navigation::chords::shortcut_legend(state);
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
            super::update(state, Message::FindDrafts)
        }
        Action::ToggleInspectorDetails => change(state, |navigator| {
            navigator.is_inspector_expanded = !navigator.is_inspector_expanded;
        }),
    }
}

/// Filter the open picker by `query`, selecting its first row.
fn set_query(state: &mut State, query: String) -> iced::Task<Message> {
    change(state, |navigator| {
        if let Some(picker) = navigator.picker.as_mut() {
            picker.query = query;
            picker.selected = 0;
        }
    })
}

/// Close the picker and forget a template waiting for a title.
fn close_picker(state: &mut State) -> iced::Task<Message> {
    state.navigation.pending_template = None;
    change(state, |navigator| navigator.picker = None)
}

/// Collapse an expanded folder of the sidebar tree, or expand a collapsed one.
fn toggle_folder(state: &mut State, path: String) -> iced::Task<Message> {
    change(state, |navigator| {
        if !navigator.collapsed.remove(&path) {
            navigator.collapsed.insert(path);
        }
    })
}

/// Ask to confirm deleting the open note, when one is open.
fn arm_delete(state: &mut State) -> iced::Task<Message> {
    let has_note = state.controller.is_some();
    change(state, |navigator| {
        navigator.is_delete_armed = has_note;
        navigator.picker = None;
    })
}

fn begin_template_insertion(state: &mut State) -> iced::Task<Message> {
    if state.controller.is_some() {
        open_picker(state, PickerKind::TemplateForInsert)
    } else {
        state.message = "open a note to insert a template".to_owned();
        iced::Task::none()
    }
}

fn use_template(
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

fn create_from_template(state: &mut State, title: String) -> iced::Task<Message> {
    let Some(note) = prepare_templated_note(state, &title) else {
        return iced::Task::none();
    };
    commands::begin_command(
        state,
        commands::CommandInstruction::Note(commands::NoteInstruction::CreateFromTemplate(note)),
    )
}

fn take_template_title(state: &mut State, title: &str) -> Option<(mneme_core::RecordId, String)> {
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

fn prepare_templated_note(state: &mut State, title: &str) -> Option<commands::TemplateNote> {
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

fn selected_template(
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

fn open_today(state: &mut State) -> iced::Task<Message> {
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

fn prepare_daily_note(state: &mut State) -> Option<commands::DailyNote> {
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

fn daily_source(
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

fn move_daily(state: &mut State, is_next: bool) -> iced::Task<Message> {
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
            super::open_daily_note(state, document, &path, is_utc_fallback)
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

fn open_clip_form(state: &mut State) -> iced::Task<Message> {
    let Some(directory) = state.settings_dir.as_deref() else {
        state.message = "web clipping is not configured; create web-clipper.json in Mneme's configuration directory".to_owned();
        return iced::Task::none();
    };
    match mneme_desktop::notes::workers::clip::Settings::read(directory) {
        Ok(Some(_)) => {
            state.is_clip_form_open = true;
            state.clip_url.clear();
            state.clip_message.clear();
            iced::widget::operation::focus(super::FOCUS_CLIP_URL)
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

fn local_time(state: &mut State) -> Option<(mneme_notes::vault::calendar::DateTime, bool)> {
    let Some(local) = mneme_desktop::notes::daily::now() else {
        state.message = "the system clock is outside the supported calendar range".to_owned();
        return None;
    };
    let is_utc_fallback = should_report_utc_fallback(state, local.is_utc_fallback);
    Some((local.date_time, is_utc_fallback))
}

pub(super) fn should_report_utc_fallback(state: &mut State, is_fallback: bool) -> bool {
    if !is_fallback || state.is_utc_fallback_reported {
        return false;
    }
    state.is_utc_fallback_reported = true;
    true
}

fn insert_template(state: &mut State, document: mneme_core::RecordId) -> iced::Task<Message> {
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

fn edit_daily_folder(state: &mut State, folder: String) -> iced::Task<Message> {
    if folder.is_empty() {
        open_picker(state, PickerKind::DailyFolder)
    } else {
        set_daily_folder(state, folder)
    }
}

fn edit_daily_date_format(state: &mut State, format: String) -> iced::Task<Message> {
    if format.is_empty() {
        open_picker(state, PickerKind::DailyDateFormat)
    } else {
        set_daily_date_format(state, format)
    }
}

fn set_daily_folder(state: &mut State, folder: String) -> iced::Task<Message> {
    let mut settings = state.daily_settings.clone();
    settings.folder = folder.trim().trim_end_matches('/').to_owned();
    save_daily_settings(state, settings)
}

fn set_daily_date_format(state: &mut State, format: String) -> iced::Task<Message> {
    let mut settings = state.daily_settings.clone();
    settings.date_format = format.trim().to_owned();
    save_daily_settings(state, settings)
}

fn save_daily_settings(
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
pub(super) fn structured(state: &mut State, action: Structured) -> iced::Task<Message> {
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

fn edit_cell(
    state: &mut State,
    document: mneme_core::RecordId,
    name: String,
    value: String,
) -> iced::Task<Message> {
    state.view_cell_edits.insert((document, name), value);
    iced::Task::none()
}

fn commit_cell(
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
const GRAPH_SECTION: &str = "graph";

/// A vault's graph settings as they are kept.
#[derive(serde::Serialize, serde::Deserialize)]
struct GraphPrefs {
    query: String,
    should_show_orphans: bool,
    should_show_archived: bool,
    /// `plain`, `tag` or `folder`.
    grouping: String,
    depth: u32,
}

/// Change the graph's lens or depth, draw it again and keep the settings.
fn adjust_graph(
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
pub(super) fn recall_graph(state: &mut State) {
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
fn write_property(state: &mut State, name: &str, value: Option<&str>) -> iced::Task<Message> {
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

fn commit_view_cell(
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

fn validate_property_value(state: &State, name: &str, value: &str) -> Result<(), String> {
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

fn source_property_value(state: &State, name: &str, value: &str) -> String {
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

fn cycle_property_type(state: &mut State, name: &str) -> iced::Task<Message> {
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

pub(super) fn parse_property_kind(value: &str) -> Option<mneme_notes::vault::properties::Kind> {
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

pub(super) fn kind_label(kind: mneme_notes::vault::properties::Kind) -> &'static str {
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
fn view_template(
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
fn insert_view(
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
pub(super) fn insert_view_block(state: &mut State, template: &str) -> iced::Task<Message> {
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
fn toggle_task(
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
        return super::update(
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
fn move_card(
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

/// Apply one conflict or ignore-file action.
pub(super) fn syncing(state: &mut State, action: Syncing) -> iced::Task<Message> {
    match action {
        Syncing::Compare(copy) => {
            state.compared_copy = if state.compared_copy.as_ref() == Some(&copy) {
                None
            } else {
                Some(copy)
            };
            iced::Task::none()
        }
        Syncing::Settle(review, resolution) => {
            if !state
                .conflicts
                .iter()
                .any(|item| item.review() == Some(&review))
                || state.compared_copy.as_deref() != Some(review.copy())
            {
                state.message =
                    "that comparison is no longer shown; review the current versions".to_owned();
                return iced::Task::none();
            }
            commands::begin_command(
                state,
                commands::CommandInstruction::Note(commands::NoteInstruction::Settle {
                    review,
                    resolution,
                }),
            )
        }
        Syncing::IgnoreWorkspace => commands::begin_command(
            state,
            commands::CommandInstruction::Note(commands::NoteInstruction::IgnoreWorkspace),
        ),
        Syncing::Missing(file, choice) => choose_missing_file(state, file, choice),
        Syncing::CancelMissingForget => {
            state.missing_confirmation = None;
            iced::Task::none()
        }
        Syncing::OpenUnmerged(document) => {
            state.navigation.is_inbox_open = false;
            super::update(state, Message::OpenNote(document))
        }
    }
}

fn choose_missing_file(
    state: &mut State,
    file: Box<mneme_desktop::notes::folder::MissingFile>,
    choice: MissingChoice,
) -> iced::Task<Message> {
    if !state.navigation.is_inbox_open || !state.missing_files.contains(&file) {
        state.message =
            "that file is no longer listed as missing; check the Inbox again".to_owned();
        return iced::Task::none();
    }
    let instruction = match choice {
        MissingChoice::Restore => commands::NoteInstruction::RestoreMissing(file),
        MissingChoice::AskForget => {
            state.missing_confirmation = Some(file);
            return iced::Task::none();
        }
        MissingChoice::ConfirmForget => {
            if state.missing_confirmation.as_ref() != Some(&file) {
                return iced::Task::none();
            }
            if state.controller.as_ref().is_some_and(|controller| {
                controller.state().document == file.document() && controller.state().draft.is_some()
            }) {
                state.message = "save or discard this note's draft before forgetting it".to_owned();
                return iced::Task::none();
            }
            commands::NoteInstruction::ForgetMissing(file)
        }
    };
    state.missing_confirmation = None;
    commands::begin_command(state, commands::CommandInstruction::Note(instruction))
}

/// Show the link graph or cluster explorer of `scope`, or close it.
fn show_graph(state: &mut State, scope: Option<GraphScope>) -> iced::Task<Message> {
    if scope == Some(GraphScope::Cluster) {
        return cluster::update(state, cluster::Action::Open);
    }
    state.navigation.link_graph = scope;
    if scope.is_some() {
        state.navigation.is_inbox_open = false;
        state.navigation.picker = None;
    }
    refresh_link_graph(state);
    iced::Task::none()
}

/// Lay out the link graph the main pane shows, from the current index.
pub(super) fn refresh_link_graph(state: &mut State) {
    let Some(scope) = state.navigation.link_graph else {
        state.link_graph = None;
        return;
    };
    let open = state
        .controller
        .as_ref()
        .map(|controller| controller.state().document);
    state.link_graph = layout_link_graph(state, scope, open);
}

fn layout_link_graph(
    state: &State,
    scope: GraphScope,
    open: Option<mneme_core::RecordId>,
) -> Option<mneme_notes::listing::graph::Drawing> {
    let (lens, depth) = (&state.navigation.graph_lens, state.navigation.graph_depth);
    match scope {
        GraphScope::Cluster => None,
        GraphScope::Around => state.index.as_ref().map(|index| match open {
            Some(open) => mneme_notes::listing::graph::around(index, open, depth, lens),
            None => mneme_notes::listing::graph::whole(index, lens),
        }),
        GraphScope::Whole => state
            .index
            .as_ref()
            .map(|index| mneme_notes::listing::graph::whole(index, lens)),
    }
}

/// Apply one change to the navigation state.
fn change(state: &mut State, edit: impl FnOnce(&mut Navigator)) -> iced::Task<Message> {
    edit(&mut state.navigation);
    iced::Task::none()
}

/// Remember what the inbox reports when the decision about the inspected
/// claim is committed.
pub(super) fn before_decision(state: &mut State, is_accepted: bool) {
    let claim = state
        .claim_inspector
        .as_ref()
        .and_then(|inspector| decided_claim(state, inspector));
    let verb = if is_accepted { "Accepted" } else { "Rejected" };
    state.navigation.decided = claim.map(|claim| format!("{verb}: {claim}"));
}

/// The label a committed decision reports for the inspected claim.
fn decided_claim(
    state: &State,
    inspector: &mneme_desktop::model::views::audit::ClaimInspector,
) -> Option<String> {
    let mneme_desktop::model::views::audit::ClaimInspector::Available { explanation, .. } =
        inspector
    else {
        return None;
    };
    let assertion = &explanation.assertion;
    Some(claim_label(assertion, state.inbox.as_ref()))
}

/// The inbox's label for the assertion, or its predicate and value.
fn claim_label(
    assertion: &mneme_memory::AssertionView,
    inbox: Option<&mneme_desktop::model::review::Inbox>,
) -> String {
    let listed = inbox.and_then(|inbox| {
        inbox
            .proposals
            .items
            .iter()
            .find(|proposal| proposal.claim == assertion.record.record_id)
    });
    listed.map_or_else(
        || assertion_label(assertion),
        mneme_notes::listing::inbox::claim_text,
    )
}

/// The fallback label when the inbox does not list the claim.
fn assertion_label(assertion: &mneme_memory::AssertionView) -> String {
    format!(
        "{}: {}",
        assertion.predicate,
        mneme_core::text::render(&assertion.value)
    )
}

/// Close the inbox's review card once its decision is committed, and say
/// what was decided.
pub(super) fn after_decision(state: &mut State) {
    let Some(decided) = state.navigation.decided.take() else {
        return;
    };
    if !state.navigation.is_inbox_open {
        return;
    }
    state.claim_inspector = None;
    state.proposal_message.clear();
    state.claim_message = decided;
}

/// Show the inbox and read it again.
pub(super) fn open_inbox(state: &mut State) -> iced::Task<Message> {
    state.sync_panel.close();
    state.navigation.is_inbox_open = true;
    state.missing_confirmation = None;
    state.navigation.picker = None;
    reads::begin_read(state, reads::ReadKind::Inbox, None)
}

/// Delete the open note once the user confirmed it.
fn delete_open_note(state: &mut State) -> iced::Task<Message> {
    state.navigation.is_delete_armed = false;
    // An unsaved draft of the note would otherwise outlive it.
    if let Some(controller) = state.controller.as_mut()
        && let Err(error) = controller.discard_draft()
    {
        state.message = format!("the note was not deleted: {error}");
        return iced::Task::none();
    }
    commands::begin_command(
        state,
        commands::CommandInstruction::Note(commands::NoteInstruction::Delete),
    )
}

/// Move the picker selection one row, staying on the rows shown.
fn select(state: &mut State, direction: Direction) -> iced::Task<Message> {
    let count = state
        .navigation
        .picker
        .clone()
        .map_or(0, |picker| picker_rows(state, &picker).len());
    if let Some(picker) = state.navigation.picker.as_mut() {
        picker.selected = match direction {
            Direction::Down => picker
                .selected
                .saturating_add(1)
                .min(count.saturating_sub(1)),
            Direction::Up => picker.selected.saturating_sub(1),
        };
    }
    iced::Task::none()
}

fn open_picker(state: &mut State, kind: PickerKind) -> iced::Task<Message> {
    if kind != PickerKind::TemplateTitle {
        state.navigation.pending_template = None;
    }
    state.navigation.picker = Some(Picker {
        kind,
        query: String::new(),
        selected: 0,
    });
    iced::widget::operation::focus(PICKER_INPUT)
}

/// Send the chosen row's message and close the picker.
fn choose(state: &mut State, position: Option<usize>) -> iced::Task<Message> {
    let Some(picker) = state.navigation.picker.take() else {
        return iced::Task::none();
    };
    let rows = picker_rows(state, &picker);
    let Some((_, _, message)) = rows.into_iter().nth(position.unwrap_or(picker.selected)) else {
        state.message = "nothing matches".to_owned();
        return iced::Task::none();
    };
    super::update(state, message)
}

/// Step back or forward through the trail.
fn step(state: &mut State, direction: Direction) -> iced::Task<Message> {
    let trail = std::mem::replace(
        &mut state.navigation.trail,
        mneme_notes::listing::history::Trail::empty(),
    );
    let stepped = match direction {
        Direction::Up => trail.back(),
        Direction::Down => trail.forward(),
    };
    match stepped {
        Ok((trail, document)) => {
            state.navigation.trail = trail;
            state.navigation.is_stepping = true;
            open_note(state, document)
        }
        Err(trail) => {
            state.navigation.trail = trail;
            state.message = match direction {
                Direction::Up => "no earlier note to go back to".to_owned(),
                Direction::Down => "no later note to go forward to".to_owned(),
            };
            iced::Task::none()
        }
    }
}

fn close_tab(state: &mut State, document: mneme_core::RecordId) -> iced::Task<Message> {
    let is_active = state.navigation.tabs.active() == Some(document);
    let tabs = std::mem::replace(
        &mut state.navigation.tabs,
        mneme_notes::listing::history::Tabs::empty(),
    );
    let (tabs, next) = tabs.close(document);
    state.navigation.tabs = tabs;
    if let Some(next) = next {
        return open_note(state, next);
    }
    if is_active {
        super::close_note(state);
    }
    iced::Task::none()
}

/// Record a loaded note in the trail and the tabs, and move to the heading a
/// link named.
pub(super) fn after_note_opened(state: &mut State, document: mneme_core::RecordId) {
    if state.navigation.is_stepping {
        state.navigation.is_stepping = false;
    } else {
        let trail = std::mem::replace(
            &mut state.navigation.trail,
            mneme_notes::listing::history::Trail::empty(),
        );
        state.navigation.trail = trail.visit(document);
    }
    let tabs = std::mem::replace(
        &mut state.navigation.tabs,
        mneme_notes::listing::history::Tabs::empty(),
    );
    state.navigation.tabs = tabs.show(document);
    state.navigation.is_delete_armed = false;
    state.editing.zoom = None;
    state.property_edits.clear();
    state.view_cell_edits.clear();
    if state.navigation.link_graph == Some(GraphScope::Around) {
        refresh_link_graph(state);
    }
    match state.navigation.pending_heading.take() {
        Some(PendingHeading::Link(heading)) => {
            // The load already chose its own focus; only the caret moves.
            let _ = jump_to_heading(state, &heading);
        }
        Some(PendingHeading::Bookmark {
            text,
            level,
            occurrence,
        }) => {
            let _ = jump_to_bookmarked_heading(state, &text, level, occurrence);
        }
        None => {}
    }
}

/// Put the caret on the heading `heading` of the open note.
pub(super) fn jump_to_heading(state: &mut State, heading: &str) -> iced::Task<Message> {
    let source = state.editor.text();
    // A `^id` names a block: the caret goes to its first line, outside any zoom.
    if let Some(id) = heading.strip_prefix('^') {
        let marker = mneme_notes::linking::blocks::markers(&source, open_note_format(state))
            .find(id)
            .map(|marker| marker.lines.start);
        return match marker {
            Some(line) => {
                state.editing.zoom = None;
                jump_to_line(state, line)
            }
            None => {
                state.append_message(&format!("no block ^{id} in this note"));
                iced::Task::none()
            }
        };
    }
    match mneme_notes::editing::outline::find(&source, open_note_format(state), heading) {
        Some(found) => jump_to_line(state, found.line),
        None => {
            state.append_message(&format!("no heading \"{heading}\" in this note"));
            iced::Task::none()
        }
    }
}

#[allow(unknown_lints, usize_in_public_api)] // outline occurrence distinguishes repeated headings
pub(super) fn jump_to_bookmarked_heading(
    state: &mut State,
    text: &str,
    level: u8,
    occurrence: usize,
) -> iced::Task<Message> {
    let line = state
        .headings
        .iter()
        .filter(|heading| heading.level == level && heading.text == text)
        .nth(occurrence)
        .map(|heading| heading.line);
    match line {
        Some(line) => jump_to_line(state, line),
        None => {
            state.append_message(&format!("no heading \"{text}\" in this note"));
            iced::Task::none()
        }
    }
}

/// Forget a deleted note everywhere the window remembers it, and the note to
/// show instead.
pub(super) fn after_note_deleted(
    state: &mut State,
    document: mneme_core::RecordId,
) -> Option<mneme_core::RecordId> {
    let trail = std::mem::replace(
        &mut state.navigation.trail,
        mneme_notes::listing::history::Trail::empty(),
    );
    state.navigation.trail = trail.without(document);
    let tabs = std::mem::replace(
        &mut state.navigation.tabs,
        mneme_notes::listing::history::Tabs::empty(),
    );
    let (tabs, next) = tabs.close(document);
    state.navigation.tabs = tabs;
    next.or_else(|| {
        state
            .notes
            .iter()
            .find(|note| {
                note.document != document && !mneme_notes::vault::templates::is_path(&note.path)
            })
            .map(|note| note.document)
    })
}

/// Put the editor caret at the start of `line` and focus the editor.
fn jump_to_line(state: &mut State, line: usize) -> iced::Task<Message> {
    let line = line.min(state.editor.line_count().saturating_sub(1));
    state.editor.move_to(iced::widget::text_editor::Cursor {
        position: iced::widget::text_editor::Position { line, column: 0 },
        selection: None,
    });
    focus_source_editor(state)
}

/// The positions in `state.notes` the sidebar lists: the filter, the
/// archive toggle and the selected tag applied.
pub(super) fn visible_positions(state: &State, open: Option<mneme_core::RecordId>) -> Vec<usize> {
    let archived = if state.show_archived {
        mneme_notes::listing::Archived::Shown
    } else {
        mneme_notes::listing::Archived::Hidden
    };
    let mut rows =
        mneme_notes::listing::visible_rows(&state.notes, &state.note_filter, archived, open);
    if state.navigation.sidebar == SidebarMode::List {
        rows.retain(|position| {
            state
                .notes
                .get(*position)
                .is_some_and(|note| !mneme_notes::vault::templates::is_path(&note.path))
        });
    }
    let (Some(tag), Some(index)) = (state.navigation.tag.as_deref(), state.index.as_ref()) else {
        return rows;
    };
    let tagged: std::collections::BTreeSet<mneme_core::RecordId> =
        index.tagged(tag).iter().map(|note| note.document).collect();
    rows.into_iter()
        .filter(|position| {
            state
                .notes
                .get(*position)
                .is_some_and(|note| tagged.contains(&note.document))
        })
        .collect()
}

/// The folder rows of the listed notes, rebuilt only when what they show
/// changed.
pub(super) fn folder_rows(state: &State) -> std::sync::Arc<Vec<mneme_notes::listing::tree::Row>> {
    let open = state
        .controller
        .as_ref()
        .map(|controller| controller.state().document);
    let key = TreeKey {
        generation: state.navigation.listing_generation,
        filter: state.note_filter.clone(),
        sidebar: state.navigation.sidebar,
        is_archived_shown: state.show_archived,
        tag: state.navigation.tag.clone(),
        open,
        collapsed: state.navigation.collapsed.clone(),
    };
    if let Some(memo) = state.navigation.tree.borrow().as_ref()
        && memo.key == key
    {
        return std::sync::Arc::clone(&memo.rows);
    }
    let positions = visible_positions(state, open);
    let rows = std::sync::Arc::new(mneme_notes::listing::tree::rows(
        positions
            .iter()
            .filter_map(|position| state.notes.get(*position)),
        &state.navigation.collapsed,
    ));
    state.navigation.tree.replace(Some(TreeMemo {
        key,
        rows: std::sync::Arc::clone(&rows),
    }));
    rows
}

/// The List, Folders, and Results switch of the sidebar. "Results" shows the
/// last content search; the Search button beside the filter runs one.
pub(super) fn sidebar_modes(state: &State) -> iced::Element<'static, Message> {
    let button = |label: &'static str, mode: SidebarMode| {
        iced::widget::button(iced::widget::text(label).size(mneme_desktop::design::TEXT_SM))
            .padding([5, 9])
            .style(mneme_desktop::design::selectable(
                if state.navigation.sidebar == mode {
                    mneme_desktop::design::Selected::Yes
                } else {
                    mneme_desktop::design::Selected::No
                },
            ))
            .on_press(Message::Navigation(Action::SetSidebar(mode)))
    };
    iced::widget::row![
        button("List", SidebarMode::List),
        button("Folders", SidebarMode::Folders),
        button("Results", SidebarMode::Search)
    ]
    .spacing(2)
    .into()
}

/// Tags shown as chips under the filter at most.
const TAG_CHIPS: usize = 16;

/// The most used tags; choosing one lists only its notes.
pub(super) fn tag_chips(state: &State) -> iced::Element<'static, Message> {
    let tags = state
        .index
        .as_ref()
        .map(|index| index.tags())
        .unwrap_or_default();
    if tags.is_empty() {
        return iced::widget::space().height(0).into();
    }
    let mut chips = iced::widget::row![].spacing(mneme_desktop::design::SPACE_XS);
    for (tag, count) in tags.into_iter().take(TAG_CHIPS) {
        let is_active = state.navigation.tag.as_deref() == Some(tag.as_str());
        let label = format!("#{tag} {count}");
        chips = chips.push(
            iced::widget::button(iced::widget::text(label).size(mneme_desktop::design::TEXT_XS))
                .padding([2, 6])
                .style(mneme_desktop::design::selectable(if is_active {
                    mneme_desktop::design::Selected::Yes
                } else {
                    mneme_desktop::design::Selected::No
                }))
                .on_press(Message::Navigation(Action::FilterTag(
                    (!is_active).then_some(tag),
                ))),
        );
    }
    chips
        .wrap()
        .vertical_spacing(mneme_desktop::design::SPACE_XS)
        .into()
}

/// Tab titles are cut to this many characters.
const TAB_TITLE_CHARS: usize = 24;

/// Back and forward, then one tab per open note.
pub(super) fn tab_strip(state: &State) -> iced::Element<'static, Message> {
    let trail = &state.navigation.trail;
    let step = |label: &'static str, is_enabled: bool, message: Action| {
        iced::widget::button(iced::widget::text(label).size(mneme_desktop::design::TEXT_SM))
            .padding([4, 8])
            .style(mneme_desktop::design::ghost_button)
            .on_press_maybe(is_enabled.then_some(Message::Navigation(message)))
    };
    let mut strip = iced::widget::row![
        step("←", trail.can_go_back(), Action::Back),
        step("→", trail.can_go_forward(), Action::Forward),
    ]
    .spacing(2)
    .align_y(iced::Alignment::Center);
    let active = state.navigation.tabs.active();
    for document in state.navigation.tabs.open().iter().copied() {
        let title = state
            .notes
            .iter()
            .find(|note| note.document == document)
            .map_or_else(|| "note".to_owned(), |note| note.title.clone());
        let title: String = if title.chars().count() > TAB_TITLE_CHARS {
            title.chars().take(TAB_TITLE_CHARS).chain(['…']).collect()
        } else {
            title
        };
        let is_active = active == Some(document);
        strip = strip.push(
            iced::widget::row![
                iced::widget::button(
                    iced::widget::text(title)
                        .size(mneme_desktop::design::TEXT_SM)
                        .wrapping(iced::widget::text::Wrapping::None),
                )
                .padding([4, 8])
                .style(mneme_desktop::design::selectable(if is_active {
                    mneme_desktop::design::Selected::Yes
                } else {
                    mneme_desktop::design::Selected::No
                }))
                .on_press(Message::Navigation(Action::SelectTab(document))),
                iced::widget::button(iced::widget::text("×").size(mneme_desktop::design::TEXT_SM))
                    .padding([4, 6])
                    .style(mneme_desktop::design::ghost_button)
                    .on_press(Message::Navigation(Action::CloseTab(document))),
            ]
            .align_y(iced::Alignment::Center),
        );
    }
    // Tabs stay on one line and scroll sideways when they overflow.
    iced::widget::scrollable(strip)
        .direction(iced::widget::scrollable::Direction::Horizontal(
            iced::widget::scrollable::Scrollbar::new()
                .width(3)
                .scroller_width(3),
        ))
        .style(mneme_desktop::design::scrollable_style)
        .width(iced::Length::Fill)
        .into()
}

/// The open note's headings; choosing one moves the caret to it.
pub(super) fn outline_section(state: &State) -> iced::Element<'_, Message> {
    let mut outline = iced::widget::column![
        iced::widget::text("Outline")
            .size(mneme_desktop::design::TEXT_MD)
            .font(mneme_desktop::design::typeface::support().bold()),
    ]
    .spacing(2);
    if state.headings.is_empty() {
        let reason = if state.preview_limited {
            "This note is too large to outline."
        } else {
            "This note has no headings."
        };
        return outline
            .push(
                iced::widget::text(reason)
                    .size(mneme_desktop::design::TEXT_SM)
                    .style(mneme_desktop::design::faint_text),
            )
            .into();
    }
    for heading in &state.headings {
        let indent = f32::from(heading.level.saturating_sub(1)).mul_add(12.0, 0.0);
        outline = outline.push(
            iced::widget::container(
                iced::widget::button(
                    iced::widget::text(heading.text.as_str())
                        .size(mneme_desktop::design::TEXT_BODY),
                )
                .width(iced::Length::Fill)
                .padding([3, 6])
                .style(mneme_desktop::design::ghost_button)
                .on_press(Message::Navigation(Action::JumpToLine(heading.line))),
            )
            .padding(iced::Padding {
                left: indent,
                ..iced::Padding::ZERO
            })
            .width(iced::Length::Fill),
        );
    }
    outline.into()
}

/// The delete button, while no deletion waits for confirmation.
pub(super) fn delete_button(state: &State) -> Option<iced::Element<'static, Message>> {
    (!state.navigation.is_delete_armed).then(|| {
        iced::widget::button("Delete…")
            .padding([6, 12])
            .style(mneme_desktop::design::secondary_button)
            .on_press(Message::Navigation(Action::ArmDelete))
            .into()
    })
}

/// The confirmation a deletion asks for, on its own row under the actions.
pub(super) fn delete_confirmation(state: &State) -> Option<iced::Element<'static, Message>> {
    if !state.navigation.is_delete_armed {
        return None;
    }
    let confirmation = iced::widget::row![
        iced::widget::text("Forget this note, its file and what was derived from it?")
            .size(mneme_desktop::design::TEXT_SM)
            .style(mneme_desktop::design::danger_text),
        iced::widget::button("Delete forever")
            .padding([6, 12])
            .style(mneme_desktop::design::danger_button)
            .on_press(Message::Navigation(Action::ConfirmDelete)),
        iced::widget::button("Cancel")
            .padding([6, 12])
            .style(mneme_desktop::design::secondary_button)
            .on_press(Message::Navigation(Action::CancelDelete)),
    ]
    .spacing(mneme_desktop::design::SPACE_SM)
    .align_y(iced::Alignment::Center);
    Some(confirmation.into())
}

/// The key presses an open picker takes: arrows move its selection.
pub(super) fn picker_key(event: &iced::keyboard::Event) -> Option<Message> {
    let iced::keyboard::Event::KeyPressed { key, .. } = event else {
        return None;
    };
    let key = key.as_ref();
    if key == iced::keyboard::Key::Named(iced::keyboard::key::Named::ArrowDown) {
        return Some(Message::Navigation(Action::Move(Direction::Down)));
    }
    if key == iced::keyboard::Key::Named(iced::keyboard::key::Named::ArrowUp) {
        return Some(Message::Navigation(Action::Move(Direction::Up)));
    }
    None
}

/// The open picker drawn over the shell, if any.
pub(super) fn picker_view(state: &State) -> Option<iced::Element<'_, Message>> {
    let picker = state.navigation.picker.as_ref()?;
    let placeholder = picker_placeholder(picker.kind);
    let list = picker_list(state, picker);
    let card = iced::widget::container(
        iced::widget::column![
            iced::widget::text_input(placeholder, &picker.query)
                .id(PICKER_INPUT)
                .on_input(|query| Message::Navigation(Action::Query(query)))
                .on_submit(Message::Navigation(Action::Choose(None)))
                .style(mneme_desktop::design::text_input_style),
            list,
            iced::widget::text("Enter opens · ↑/↓ select · Esc closes")
                .size(mneme_desktop::design::TEXT_XS)
                .style(mneme_desktop::design::faint_text),
        ]
        .spacing(mneme_desktop::design::SPACE_SM)
        .padding(mneme_desktop::design::SPACE_MD),
    )
    .width(iced::Length::Fixed(560.0))
    .style(mneme_desktop::design::raised_surface);
    // A press outside the card closes the picker.
    let backdrop = iced::widget::mouse_area(
        iced::widget::container(iced::widget::space())
            .width(iced::Length::Fill)
            .height(iced::Length::Fill),
    )
    .on_press(Message::Navigation(Action::ClosePicker));
    let placed = iced::widget::container(iced::widget::opaque(card))
        .center_x(iced::Length::Fill)
        .padding(iced::Padding {
            top: 80.0,
            ..iced::Padding::ZERO
        });
    Some(iced::widget::stack![backdrop, placed].into())
}

pub(super) fn picker_placeholder(kind: PickerKind) -> &'static str {
    match kind {
        PickerKind::Switcher => "Open a note by title or path",
        PickerKind::Palette => "Run a command",
        PickerKind::TemplateForNew => "Choose a template",
        PickerKind::TemplateForInsert => "Choose a template to insert",
        PickerKind::TemplateTitle => "Title for the new note",
        PickerKind::DailyFolder => "Vault-relative daily folder (default: journal)",
        PickerKind::DailyDateFormat => "Date path format (default: YYYY-MM-DD)",
    }
}

fn picker_list<'a>(state: &'a State, picker: &'a Picker) -> iced::Element<'a, Message> {
    let mut list = iced::widget::column![].spacing(2).width(iced::Length::Fill);
    let rows = picker_rows(state, picker);
    if rows.is_empty() {
        list = list.push(
            iced::widget::text("Nothing matches.")
                .size(mneme_desktop::design::TEXT_SM)
                .style(mneme_desktop::design::faint_text),
        );
    }
    for (position, (label, detail, _)) in rows.into_iter().enumerate() {
        let mut row =
            iced::widget::column![iced::widget::text(label).size(mneme_desktop::design::TEXT_BODY)];
        if !detail.is_empty() {
            row = row.push(
                iced::widget::text(detail)
                    .size(mneme_desktop::design::TEXT_XS)
                    .style(mneme_desktop::design::faint_text),
            );
        }
        list = list.push(
            iced::widget::button(row)
                .width(iced::Length::Fill)
                .padding([5, 10])
                .style(mneme_desktop::design::selectable(
                    if position == picker.selected {
                        mneme_desktop::design::Selected::Yes
                    } else {
                        mneme_desktop::design::Selected::No
                    },
                ))
                .on_press(Message::Navigation(Action::Choose(Some(position)))),
        );
    }
    list.into()
}
