//! Navigation in the desktop shell: the quick switcher and the command
//! palette, back and forward, tabs, the folder and tag views of the sidebar,
//! the outline, heading links and deleting a note.
//!
//! The decisions come from `mneme_notes::listing` and `mneme_notes::editing`;
//! this module keeps their values in the window state, applies them and draws
//! them.

use super::*;

mod actions;
mod surfaces;
pub(super) use actions::update;
pub(super) use actions::*;
pub(super) use surfaces::*;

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
