//! Deterministic keyboard focus traversal across interactive desktop controls.

use super::super::*;

/// Maximum visible sidebar note items included in the focus ring and tree.
pub(super) const MAX_SIDEBAR_FOCUS_NOTES: usize = 64;
/// Maximum inbox proposals included in the focus ring and tree.
pub(super) const MAX_INBOX_FOCUS_ITEMS: usize = 32;

/// Direction of keyboard focus traversal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub enum FocusStep {
    Next,
    Previous,
}

/// Public context-tab identifier without exposing internal `ContextTab`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize)]
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub enum ContextTabKey {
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

impl ContextTabKey {
    pub(in crate::shell::desktop) const ALL: [Self; 10] = [
        Self::Links,
        Self::Outline,
        Self::Properties,
        Self::Engine,
        Self::Assistant,
        Self::History,
        Self::Comments,
        Self::Media,
        Self::Direction,
        Self::Explore,
    ];

    pub(in crate::shell::desktop) const fn from_internal(tab: ContextTab) -> Self {
        match tab {
            ContextTab::Links => Self::Links,
            ContextTab::Outline => Self::Outline,
            ContextTab::Properties => Self::Properties,
            ContextTab::Engine => Self::Engine,
            ContextTab::Assistant => Self::Assistant,
            ContextTab::History => Self::History,
            ContextTab::Comments => Self::Comments,
            ContextTab::Media => Self::Media,
            ContextTab::Direction => Self::Direction,
            ContextTab::Explore => Self::Explore,
        }
    }

    pub(in crate::shell::desktop) const fn to_internal(self) -> ContextTab {
        match self {
            Self::Links => ContextTab::Links,
            Self::Outline => ContextTab::Outline,
            Self::Properties => ContextTab::Properties,
            Self::Engine => ContextTab::Engine,
            Self::Assistant => ContextTab::Assistant,
            Self::History => ContextTab::History,
            Self::Comments => ContextTab::Comments,
            Self::Media => ContextTab::Media,
            Self::Direction => ContextTab::Direction,
            Self::Explore => ContextTab::Explore,
        }
    }

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Links => "Links",
            Self::Outline => "Outline",
            Self::Properties => "Properties",
            Self::Engine => "Memory",
            Self::Assistant => "Assistant",
            Self::History => "History",
            Self::Comments => "Comments",
            Self::Media => "Media",
            Self::Direction => "Direction",
            Self::Explore => "Explore",
        }
    }

    #[must_use]
    pub const fn key_slug(self) -> &'static str {
        match self {
            Self::Links => "links",
            Self::Outline => "outline",
            Self::Properties => "properties",
            Self::Engine => "engine",
            Self::Assistant => "assistant",
            Self::History => "history",
            Self::Comments => "comments",
            Self::Media => "media",
            Self::Direction => "direction",
            Self::Explore => "explore",
        }
    }
}

/// Public sidebar view mode identifier.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize)]
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub enum SidebarModeKey {
    List,
    Folders,
    Search,
}

impl SidebarModeKey {
    pub(in crate::shell::desktop) const ALL: [Self; 3] = [Self::List, Self::Folders, Self::Search];

    pub(in crate::shell::desktop) const fn from_internal(mode: navigation::SidebarMode) -> Self {
        match mode {
            navigation::SidebarMode::List => Self::List,
            navigation::SidebarMode::Folders => Self::Folders,
            navigation::SidebarMode::Search => Self::Search,
        }
    }

    pub(in crate::shell::desktop) const fn to_internal(self) -> navigation::SidebarMode {
        match self {
            Self::List => navigation::SidebarMode::List,
            Self::Folders => navigation::SidebarMode::Folders,
            Self::Search => navigation::SidebarMode::Search,
        }
    }

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::List => "List",
            Self::Folders => "Folders",
            Self::Search => "Search",
        }
    }

    #[must_use]
    pub const fn key_slug(self) -> &'static str {
        match self {
            Self::List => "list",
            Self::Folders => "folders",
            Self::Search => "search",
        }
    }
}

/// Public graph scope identifier.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize)]
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub enum GraphScopeKey {
    Cluster,
    Around,
    Whole,
}

impl GraphScopeKey {
    pub(in crate::shell::desktop) const ALL: [Self; 3] = [Self::Cluster, Self::Around, Self::Whole];

    pub(in crate::shell::desktop) const fn from_internal(scope: navigation::GraphScope) -> Self {
        match scope {
            navigation::GraphScope::Cluster => Self::Cluster,
            navigation::GraphScope::Around => Self::Around,
            navigation::GraphScope::Whole => Self::Whole,
        }
    }

    pub(in crate::shell::desktop) const fn to_internal(self) -> navigation::GraphScope {
        match self {
            Self::Cluster => navigation::GraphScope::Cluster,
            Self::Around => navigation::GraphScope::Around,
            Self::Whole => navigation::GraphScope::Whole,
        }
    }

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Cluster => "Clusters & Entities",
            Self::Around => "This note",
            Self::Whole => "Whole vault",
        }
    }

    #[must_use]
    pub const fn key_slug(self) -> &'static str {
        match self {
            Self::Cluster => "cluster",
            Self::Around => "around",
            Self::Whole => "whole",
        }
    }
}

/// Public direction mode identifier.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize)]
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub enum DirectionModeKey {
    Revision,
    Binding,
    Answer,
    Query,
}

impl DirectionModeKey {
    pub(in crate::shell::desktop) const ALL: [Self; 4] =
        [Self::Revision, Self::Binding, Self::Answer, Self::Query];

    pub(in crate::shell::desktop) const fn from_internal(mode: direction::Mode) -> Self {
        match mode {
            direction::Mode::Revision => Self::Revision,
            direction::Mode::Binding => Self::Binding,
            direction::Mode::Answer => Self::Answer,
            direction::Mode::Query => Self::Query,
        }
    }

    pub(in crate::shell::desktop) const fn to_internal(self) -> direction::Mode {
        match self {
            Self::Revision => direction::Mode::Revision,
            Self::Binding => direction::Mode::Binding,
            Self::Answer => direction::Mode::Answer,
            Self::Query => direction::Mode::Query,
        }
    }

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Revision => "Revision",
            Self::Binding => "Binding",
            Self::Answer => "Answer",
            Self::Query => "Query",
        }
    }

    #[must_use]
    pub const fn key_slug(self) -> &'static str {
        match self {
            Self::Revision => "revision",
            Self::Binding => "binding",
            Self::Answer => "answer",
            Self::Query => "query",
        }
    }
}

/// Every keyboard-focusable interactive control in the desktop shell.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub enum FocusControl {
    // Header controls
    HeaderCancelWork,
    HeaderThemeToggle,

    // Sidebar controls
    SidebarInboxToggle,
    SidebarGraphToggle,
    SidebarResearchToggle,
    SidebarEpistemicsToggle,
    SidebarNoteFilter,
    SidebarSearchButton,
    SidebarArchivedToggle,
    SidebarModeTab(SidebarModeKey),
    OpenTab(mneme_core::RecordId),
    BookmarkItem(u32),
    SidebarNoteItem(mneme_core::RecordId),
    SidebarNewNoteTitle,
    SidebarCreateNoteButton,

    // Note / Editor main pane controls
    NoteToggleSource,
    NoteSave,
    NoteRefresh,
    SourceEditor,

    // Inbox main pane controls
    InboxBackToNotes,
    InboxProposalItem(mneme_core::RecordId),
    InboxRationale,
    InboxAcceptProposal,
    InboxRejectProposal,
    InboxToggleInspector,
    InboxConflictItem(String),

    // Research main pane controls
    ResearchClose,
    ResearchReload,
    ResearchFilter,
    ResearchNew,
    ResearchEdit,
    ResearchSave,

    // Graph / Cluster main pane controls
    GraphScopeTab(GraphScopeKey),
    GraphBackToNotes,
    ClusterFilter,
    ClusterCoverageToggle,

    // Epistemics main pane controls
    EpistemicsEarlier,
    EpistemicsLater,
    EpistemicsLive,
    EpistemicsTogglePreview,
    EpistemicsClose,

    // P2P Sync & Pairing main pane controls
    SyncRefresh,
    SyncCheckConflicts,
    SyncClose,
    SyncExportTicket,
    SyncTicketInput,
    SyncLabelInput,
    SyncEnrollPeer,

    // Memory / Engine main pane controls
    EngineTableFilter,
    EngineGraphFilter,
    EngineRecallQuery,
    EngineRunRecall,
    EngineCancelRecall,

    // Context inspector controls
    ContextTabControl(ContextTabKey),
    PropertyName,
    PropertyValue,
    CommitProperty,
    AssistantQuery,
    AssistantAsk,
    AssistantSummarize,
    AssistantDraftSelection,
    AssistantCancel,
    HistoryOlder,
    HistoryNewer,
    HistoryReload,
    MediaPrevPassage,
    MediaNextPassage,
    MediaTogglePlay,
    MediaEditPassage,
    DirectionModeTab(DirectionModeKey),
    DirectionList,
    DirectionNew,
    DirectionInspect,
    DirectionHistory,
    DirectionSave,
    DirectionDiscard,

    // Modal dialogs
    PickerQuery,
    PickerRow(u32),
    PickerCloseButton,
    ExportDestination,
    ExportRunButton,
    ExportCancelButton,
    OnboardingFolderPath,
    OnboardingOpenButton,
    OnboardingCancelButton,
}

impl FocusControl {
    /// Stable semantic key matching the accessibility tree node emitted by `project`.
    #[must_use]
    pub fn semantic_key(&self) -> String {
        match self {
            Self::HeaderCancelWork => "mneme.header.cancel-work".to_owned(),
            Self::HeaderThemeToggle => "mneme.header.theme-toggle".to_owned(),
            Self::SidebarInboxToggle => "mneme.sidebar.inbox".to_owned(),
            Self::SidebarGraphToggle => "mneme.sidebar.graph".to_owned(),
            Self::SidebarResearchToggle => "mneme.sidebar.research".to_owned(),
            Self::SidebarEpistemicsToggle => "mneme.sidebar.epistemics".to_owned(),
            Self::SidebarNoteFilter => FOCUS_NOTE_FILTER.to_owned(),
            Self::SidebarSearchButton => "mneme.sidebar.search-button".to_owned(),
            Self::SidebarArchivedToggle => "mneme.sidebar.archived-toggle".to_owned(),
            Self::SidebarModeTab(mode) => format!("mneme.sidebar.mode.{}", mode.key_slug()),
            Self::OpenTab(id) => format!("mneme.sidebar.tab.{}", id.to_hex()),
            Self::BookmarkItem(index) => format!("mneme.sidebar.bookmark.{index}"),
            Self::SidebarNoteItem(id) => format!("mneme.sidebar.note.{}", id.to_hex()),
            Self::SidebarNewNoteTitle => FOCUS_NEW_NOTE.to_owned(),
            Self::SidebarCreateNoteButton => "mneme.sidebar.create-note".to_owned(),
            Self::NoteToggleSource => "mneme.note.toggle-source".to_owned(),
            Self::NoteSave => "mneme.note.save".to_owned(),
            Self::NoteRefresh => "mneme.note.refresh".to_owned(),
            Self::SourceEditor => FOCUS_EDITOR.to_owned(),
            Self::InboxBackToNotes => "mneme.inbox.back".to_owned(),
            Self::InboxProposalItem(id) => format!("mneme.inbox.proposal.{}", id.to_hex()),
            Self::InboxRationale => "mneme.inbox.rationale".to_owned(),
            Self::InboxAcceptProposal => "mneme.inbox.accept".to_owned(),
            Self::InboxRejectProposal => "mneme.inbox.reject".to_owned(),
            Self::InboxToggleInspector => "mneme.inbox.inspector-toggle".to_owned(),
            Self::InboxConflictItem(path) => format!("mneme.inbox.conflict.{path}"),
            Self::ResearchClose => "mneme.research.close".to_owned(),
            Self::ResearchReload => "mneme.research.reload".to_owned(),
            Self::ResearchFilter => "mneme.research.filter".to_owned(),
            Self::ResearchNew => "mneme.research.new".to_owned(),
            Self::ResearchEdit => "mneme.research.edit".to_owned(),
            Self::ResearchSave => "mneme.research.save".to_owned(),
            Self::GraphScopeTab(scope) => format!("mneme.graph.scope.{}", scope.key_slug()),
            Self::GraphBackToNotes => "mneme.graph.back".to_owned(),
            Self::ClusterFilter => FOCUS_CLUSTER_FILTER.to_owned(),
            Self::ClusterCoverageToggle => "mneme.cluster.coverage-toggle".to_owned(),
            Self::EpistemicsEarlier => "mneme.epistemics.earlier".to_owned(),
            Self::EpistemicsLater => "mneme.epistemics.later".to_owned(),
            Self::EpistemicsLive => "mneme.epistemics.live".to_owned(),
            Self::EpistemicsTogglePreview => "mneme.epistemics.preview".to_owned(),
            Self::EpistemicsClose => "mneme.epistemics.close".to_owned(),
            Self::SyncRefresh => "mneme.sync.refresh".to_owned(),
            Self::SyncCheckConflicts => "mneme.sync.check-conflicts".to_owned(),
            Self::SyncClose => "mneme.sync.close".to_owned(),
            Self::SyncExportTicket => "mneme.sync.export-ticket".to_owned(),
            Self::SyncTicketInput => views::sync::FOCUS_TICKET_INPUT.to_owned(),
            Self::SyncLabelInput => views::sync::FOCUS_LABEL_INPUT.to_owned(),
            Self::SyncEnrollPeer => "mneme.sync.enroll-peer".to_owned(),
            Self::EngineTableFilter => FOCUS_TABLE_FILTER.to_owned(),
            Self::EngineGraphFilter => FOCUS_GRAPH_FILTER.to_owned(),
            Self::EngineRecallQuery => FOCUS_RECALL_QUERY.to_owned(),
            Self::EngineRunRecall => "mneme.engine.run-recall".to_owned(),
            Self::EngineCancelRecall => "mneme.engine.cancel-recall".to_owned(),
            Self::ContextTabControl(tab) => format!("mneme.context.tab.{}", tab.key_slug()),
            Self::PropertyName => FOCUS_PROPERTY_NAME.to_owned(),
            Self::PropertyValue => FOCUS_PROPERTY_VALUE.to_owned(),
            Self::CommitProperty => "mneme.properties.commit".to_owned(),
            Self::AssistantQuery => FOCUS_ASSISTANT_QUERY.to_owned(),
            Self::AssistantAsk => "mneme.assistant.ask".to_owned(),
            Self::AssistantSummarize => "mneme.assistant.summarize".to_owned(),
            Self::AssistantDraftSelection => "mneme.assistant.draft".to_owned(),
            Self::AssistantCancel => "mneme.assistant.cancel".to_owned(),
            Self::HistoryOlder => "mneme.history.older".to_owned(),
            Self::HistoryNewer => "mneme.history.newer".to_owned(),
            Self::HistoryReload => "mneme.history.reload".to_owned(),
            Self::MediaPrevPassage => "mneme.media.previous".to_owned(),
            Self::MediaNextPassage => "mneme.media.next".to_owned(),
            Self::MediaTogglePlay => "mneme.media.play".to_owned(),
            Self::MediaEditPassage => "mneme.media.edit".to_owned(),
            Self::DirectionModeTab(mode) => format!("mneme.direction.mode.{}", mode.key_slug()),
            Self::DirectionList => "mneme.direction.list".to_owned(),
            Self::DirectionNew => "mneme.direction.new".to_owned(),
            Self::DirectionInspect => "mneme.direction.inspect".to_owned(),
            Self::DirectionHistory => "mneme.direction.history".to_owned(),
            Self::DirectionSave => "mneme.direction.save".to_owned(),
            Self::DirectionDiscard => "mneme.direction.discard".to_owned(),
            Self::PickerQuery => navigation::PICKER_INPUT.to_owned(),
            Self::PickerRow(index) => format!("mneme.picker.row.{index}"),
            Self::PickerCloseButton => "mneme.picker.close".to_owned(),
            Self::ExportDestination => EXPORT_DESTINATION.to_owned(),
            Self::ExportRunButton => "mneme.export.run".to_owned(),
            Self::ExportCancelButton => "mneme.export.cancel".to_owned(),
            Self::OnboardingFolderPath => "mneme.first-launch.folder".to_owned(),
            Self::OnboardingOpenButton => "mneme.first-launch.open".to_owned(),
            Self::OnboardingCancelButton => "mneme.first-launch.cancel".to_owned(),
        }
    }

    /// Accessible label used in focus announcements and status readouts.
    #[must_use]
    pub fn label(&self) -> String {
        match self {
            Self::HeaderCancelWork => "cancel running work".to_owned(),
            Self::HeaderThemeToggle => "toggle color theme".to_owned(),
            Self::SidebarInboxToggle => "inbox".to_owned(),
            Self::SidebarGraphToggle => "graph".to_owned(),
            Self::SidebarResearchToggle => "research".to_owned(),
            Self::SidebarEpistemicsToggle => "time travel".to_owned(),
            Self::SidebarNoteFilter => FocusTarget::NoteFilter.label().to_owned(),
            Self::SidebarSearchButton => "search notes".to_owned(),
            Self::SidebarArchivedToggle => "toggle archived notes".to_owned(),
            Self::SidebarModeTab(mode) => format!("sidebar {} view", mode.label()),
            Self::OpenTab(_) => "open note tab".to_owned(),
            Self::BookmarkItem(index) => format!("bookmark {}", index.saturating_add(1)),
            Self::SidebarNoteItem(_) => "note item".to_owned(),
            Self::SidebarNewNoteTitle => FocusTarget::NewNote.label().to_owned(),
            Self::SidebarCreateNoteButton => "create note".to_owned(),
            Self::NoteToggleSource => "toggle source and rendered view".to_owned(),
            Self::NoteSave => "save note".to_owned(),
            Self::NoteRefresh => "refresh note".to_owned(),
            Self::SourceEditor => FocusTarget::Editor.label().to_owned(),
            Self::InboxBackToNotes => "back to notes".to_owned(),
            Self::InboxProposalItem(_) => "inbox proposal".to_owned(),
            Self::InboxRationale => "proposal decision rationale".to_owned(),
            Self::InboxAcceptProposal => "accept proposal".to_owned(),
            Self::InboxRejectProposal => "reject proposal".to_owned(),
            Self::InboxToggleInspector => "toggle proposal inspector details".to_owned(),
            Self::InboxConflictItem(path) => format!("sync conflict {path}"),
            Self::ResearchClose => "close research".to_owned(),
            Self::ResearchReload => "reload research".to_owned(),
            Self::ResearchFilter => "filter research results".to_owned(),
            Self::ResearchNew => "new research entry".to_owned(),
            Self::ResearchEdit => "edit research entry".to_owned(),
            Self::ResearchSave => "save research entry".to_owned(),
            Self::GraphScopeTab(scope) => format!("graph scope {}", scope.label()),
            Self::GraphBackToNotes => "back to notes".to_owned(),
            Self::ClusterFilter => FocusTarget::ClusterFilter.label().to_owned(),
            Self::ClusterCoverageToggle => "toggle dual-graph coverage overlay".to_owned(),
            Self::EpistemicsEarlier => "earlier timeline stop".to_owned(),
            Self::EpistemicsLater => "later timeline stop".to_owned(),
            Self::EpistemicsLive => "live timeline".to_owned(),
            Self::EpistemicsTogglePreview => "toggle blast radius preview".to_owned(),
            Self::EpistemicsClose => "close epistemics".to_owned(),
            Self::SyncRefresh => "refresh P2P sync status".to_owned(),
            Self::SyncCheckConflicts => "check three-way merge conflicts".to_owned(),
            Self::SyncClose => "close P2P sync panel".to_owned(),
            Self::SyncExportTicket => "export pairing ticket".to_owned(),
            Self::SyncTicketInput => "pairing ticket input".to_owned(),
            Self::SyncLabelInput => "peer label".to_owned(),
            Self::SyncEnrollPeer => "enroll peer from ticket".to_owned(),
            Self::EngineTableFilter => FocusTarget::TableFilter.label().to_owned(),
            Self::EngineGraphFilter => FocusTarget::GraphFilter.label().to_owned(),
            Self::EngineRecallQuery => FocusTarget::RecallQuery.label().to_owned(),
            Self::EngineRunRecall => "run recall".to_owned(),
            Self::EngineCancelRecall => "cancel recall".to_owned(),
            Self::ContextTabControl(tab) => format!("{} context tab", tab.label()),
            Self::PropertyName => FocusTarget::PropertyName.label().to_owned(),
            Self::PropertyValue => FocusTarget::PropertyValue.label().to_owned(),
            Self::CommitProperty => "commit property".to_owned(),
            Self::AssistantQuery => FocusTarget::AssistantQuery.label().to_owned(),
            Self::AssistantAsk => "ask assistant".to_owned(),
            Self::AssistantSummarize => "summarize note".to_owned(),
            Self::AssistantDraftSelection => "draft selection".to_owned(),
            Self::AssistantCancel => "cancel assistant".to_owned(),
            Self::HistoryOlder => "older history page".to_owned(),
            Self::HistoryNewer => "newer history page".to_owned(),
            Self::HistoryReload => "reload history".to_owned(),
            Self::MediaPrevPassage => "previous recognized passage".to_owned(),
            Self::MediaNextPassage => "next recognized passage".to_owned(),
            Self::MediaTogglePlay => "play or stop passage".to_owned(),
            Self::MediaEditPassage => "correct passage".to_owned(),
            Self::DirectionModeTab(mode) => format!("direction {} mode", mode.label()),
            Self::DirectionList => "list directions".to_owned(),
            Self::DirectionNew => "new direction".to_owned(),
            Self::DirectionInspect => "inspect direction handoff".to_owned(),
            Self::DirectionHistory => "direction history".to_owned(),
            Self::DirectionSave => "save direction".to_owned(),
            Self::DirectionDiscard => "discard direction draft".to_owned(),
            Self::PickerQuery => "picker query".to_owned(),
            Self::PickerRow(index) => format!("picker option {}", index.saturating_add(1)),
            Self::PickerCloseButton => "close picker".to_owned(),
            Self::ExportDestination => "export destination".to_owned(),
            Self::ExportRunButton => "run export".to_owned(),
            Self::ExportCancelButton => "cancel export".to_owned(),
            Self::OnboardingFolderPath => "existing folder path".to_owned(),
            Self::OnboardingOpenButton => "open existing folder".to_owned(),
            Self::OnboardingCancelButton => "cancel opening folder".to_owned(),
        }
    }

    /// Whether this control accepts free-form text input (so `Space` must not activate it).
    #[must_use]
    pub const fn is_text_input(&self) -> bool {
        matches!(
            self,
            Self::SidebarNoteFilter
                | Self::SidebarNewNoteTitle
                | Self::SourceEditor
                | Self::InboxRationale
                | Self::ResearchFilter
                | Self::ClusterFilter
                | Self::EngineTableFilter
                | Self::EngineGraphFilter
                | Self::EngineRecallQuery
                | Self::PropertyName
                | Self::PropertyValue
                | Self::AssistantQuery
                | Self::PickerQuery
                | Self::ExportDestination
                | Self::OnboardingFolderPath
                | Self::SyncTicketInput
                | Self::SyncLabelInput
        )
    }

    /// Underlying Iced text widget focus target, if this control maps directly to one.
    pub(in crate::shell::desktop) const fn as_focus_target(&self) -> Option<FocusTarget> {
        match self {
            Self::SidebarNoteFilter => Some(FocusTarget::NoteFilter),
            Self::SidebarNewNoteTitle => Some(FocusTarget::NewNote),
            Self::SourceEditor => Some(FocusTarget::Editor),
            Self::PropertyName => Some(FocusTarget::PropertyName),
            Self::PropertyValue => Some(FocusTarget::PropertyValue),
            Self::EngineTableFilter => Some(FocusTarget::TableFilter),
            Self::EngineGraphFilter => Some(FocusTarget::GraphFilter),
            Self::ClusterFilter => Some(FocusTarget::ClusterFilter),
            Self::EngineRecallQuery => Some(FocusTarget::RecallQuery),
            Self::AssistantQuery => Some(FocusTarget::AssistantQuery),
            // All other FocusControl variants are non-text controls without a FocusTarget.
            _ => None,
        }
    }

    /// Convert a text-input [`FocusTarget`] into its corresponding [`FocusControl`].
    pub(in crate::shell::desktop) const fn from_focus_target(target: FocusTarget) -> Self {
        match target {
            FocusTarget::NoteFilter => Self::SidebarNoteFilter,
            FocusTarget::NewNote => Self::SidebarNewNoteTitle,
            FocusTarget::Editor => Self::SourceEditor,
            FocusTarget::PropertyName => Self::PropertyName,
            FocusTarget::PropertyValue => Self::PropertyValue,
            FocusTarget::TableFilter => Self::EngineTableFilter,
            FocusTarget::GraphFilter => Self::EngineGraphFilter,
            FocusTarget::ClusterFilter => Self::ClusterFilter,
            FocusTarget::RecallQuery => Self::EngineRecallQuery,
            FocusTarget::AssistantQuery => Self::AssistantQuery,
        }
    }
}

/// Deterministic ordered list of currently visible focusable interactive controls.
///
/// When a modal dialog (onboarding, export, command palette, or switcher) is open,
/// the focus order traps strictly inside that dialog.
pub(in crate::shell::desktop) fn focus_order(state: &State) -> Vec<FocusControl> {
    if let onboarding::Session::Initial {
        dialog: Some(dialog),
        ..
    } = &state.folder_open
    {
        return match dialog {
            onboarding::Dialog::Entry { .. } => vec![
                FocusControl::OnboardingFolderPath,
                FocusControl::OnboardingOpenButton,
                FocusControl::OnboardingCancelButton,
            ],
            onboarding::Dialog::Opening { .. } => Vec::new(),
        };
    }
    if state.export_form.is_some() {
        return vec![
            FocusControl::ExportDestination,
            FocusControl::ExportRunButton,
            FocusControl::ExportCancelButton,
        ];
    }
    if let Some(picker) = state.navigation.picker.as_ref() {
        return picker_focus_order(state, picker);
    }

    let mut order = Vec::new();
    append_header_controls(state, &mut order);
    append_sidebar_controls(state, &mut order);
    append_main_controls(state, &mut order);
    append_context_controls(state, &mut order);
    order
}

fn picker_focus_order(state: &State, picker: &navigation::Picker) -> Vec<FocusControl> {
    let rows = navigation::picker_rows(state, picker);
    let mut order = Vec::with_capacity(rows.len().saturating_add(2));
    order.push(FocusControl::PickerQuery);
    for index in 0..rows.len() {
        if let Ok(row_index) = u32::try_from(index) {
            order.push(FocusControl::PickerRow(row_index));
        }
    }
    order.push(FocusControl::PickerCloseButton);
    order
}

fn append_header_controls(state: &State, order: &mut Vec<FocusControl>) {
    if views::running_work(state).is_some() {
        order.push(FocusControl::HeaderCancelWork);
    }
    order.push(FocusControl::HeaderThemeToggle);
}

fn append_sidebar_controls(state: &State, order: &mut Vec<FocusControl>) {
    order.push(FocusControl::SidebarInboxToggle);
    order.push(FocusControl::SidebarGraphToggle);
    order.push(FocusControl::SidebarResearchToggle);
    order.push(FocusControl::SidebarEpistemicsToggle);
    order.push(FocusControl::SidebarNoteFilter);
    order.push(FocusControl::SidebarSearchButton);
    order.push(FocusControl::SidebarArchivedToggle);
    for mode in SidebarModeKey::ALL {
        order.push(FocusControl::SidebarModeTab(mode));
    }
    for tab in state.navigation.tabs.open() {
        order.push(FocusControl::OpenTab(*tab));
    }
    for index in 0..state.bookmarks.len() {
        if let Ok(position) = u32::try_from(index) {
            order.push(FocusControl::BookmarkItem(position));
        }
    }
    if state.navigation.sidebar == navigation::SidebarMode::List {
        let open = state
            .controller
            .as_ref()
            .map(|controller| controller.state().document);
        for position in navigation::visible_positions(state, open)
            .into_iter()
            .take(MAX_SIDEBAR_FOCUS_NOTES)
        {
            if let Some(note) = state.notes.get(position) {
                order.push(FocusControl::SidebarNoteItem(note.document));
            }
        }
    }
    order.push(FocusControl::SidebarNewNoteTitle);
    order.push(FocusControl::SidebarCreateNoteButton);
}

fn append_main_controls(state: &State, order: &mut Vec<FocusControl>) {
    if state.research.is_open {
        let summary = state.research.summary();
        order.push(FocusControl::ResearchClose);
        order.push(FocusControl::ResearchReload);
        order.push(FocusControl::ResearchFilter);
        order.push(FocusControl::ResearchNew);
        order.push(FocusControl::ResearchEdit);
        if summary.is_editing {
            order.push(FocusControl::ResearchSave);
        }
        return;
    }
    if let Some(scope) = state.navigation.link_graph {
        for choice in GraphScopeKey::ALL {
            order.push(FocusControl::GraphScopeTab(choice));
        }
        order.push(FocusControl::GraphBackToNotes);
        if scope == navigation::GraphScope::Cluster {
            order.push(FocusControl::ClusterFilter);
            order.push(FocusControl::ClusterCoverageToggle);
        }
        return;
    }
    if state.navigation.is_inbox_open {
        append_inbox_controls(state, order);
        return;
    }
    if state.epistemics.is_open() {
        order.push(FocusControl::EpistemicsEarlier);
        order.push(FocusControl::EpistemicsLater);
        order.push(FocusControl::EpistemicsLive);
        order.push(FocusControl::EpistemicsTogglePreview);
        order.push(FocusControl::EpistemicsClose);
        return;
    }
    if state.sync_panel.is_open() {
        order.push(FocusControl::SyncRefresh);
        order.push(FocusControl::SyncCheckConflicts);
        order.push(FocusControl::SyncClose);
        if views::sync::status_summary(state).is_some() {
            order.push(FocusControl::SyncExportTicket);
            order.push(FocusControl::SyncTicketInput);
            order.push(FocusControl::SyncLabelInput);
            order.push(FocusControl::SyncEnrollPeer);
        }
        return;
    }
    if state.context_tab == ContextTab::Engine {
        order.push(FocusControl::EngineTableFilter);
        if state.graph.is_some() {
            order.push(FocusControl::EngineGraphFilter);
        }
        order.push(FocusControl::EngineRecallQuery);
        order.push(FocusControl::EngineRunRecall);
        if state.recall.is_running() {
            order.push(FocusControl::EngineCancelRecall);
        }
        return;
    }
    let has_editable_note = state
        .controller
        .as_ref()
        .is_some_and(|controller| controller.state().unavailable.is_none());
    if has_editable_note {
        order.push(FocusControl::NoteToggleSource);
        order.push(FocusControl::NoteSave);
        order.push(FocusControl::NoteRefresh);
        order.push(FocusControl::SourceEditor);
    }
}

fn append_inbox_controls(state: &State, order: &mut Vec<FocusControl>) {
    order.push(FocusControl::InboxBackToNotes);
    for conflict in state.conflicts.iter().take(MAX_INBOX_FOCUS_ITEMS) {
        order.push(FocusControl::InboxConflictItem(
            conflict.conflict.copy.clone(),
        ));
    }
    if let Some(inbox) = state.inbox.as_ref() {
        for proposal in inbox.proposals.items.iter().take(MAX_INBOX_FOCUS_ITEMS) {
            order.push(FocusControl::InboxProposalItem(proposal.claim));
        }
    }
    if let Some(mneme_desktop::model::views::audit::ClaimInspector::Available {
        explanation, ..
    }) = state.claim_inspector.as_ref()
    {
        if explanation.assertion.lifecycle == mneme_core::Lifecycle::Proposed {
            order.push(FocusControl::InboxRationale);
            order.push(FocusControl::InboxAcceptProposal);
            order.push(FocusControl::InboxRejectProposal);
        }
        order.push(FocusControl::InboxToggleInspector);
    }
}

fn append_context_controls(state: &State, order: &mut Vec<FocusControl>) {
    for tab in ContextTabKey::ALL {
        order.push(FocusControl::ContextTabControl(tab));
    }
    let has_note = state
        .controller
        .as_ref()
        .is_some_and(|controller| controller.state().unavailable.is_none());
    match state.context_tab {
        ContextTab::Properties if has_note => {
            order.push(FocusControl::PropertyName);
            if !state.property_read_only {
                order.push(FocusControl::PropertyValue);
                order.push(FocusControl::CommitProperty);
            }
        }
        ContextTab::Assistant => {
            order.push(FocusControl::AssistantQuery);
            order.push(FocusControl::AssistantAsk);
            order.push(FocusControl::AssistantSummarize);
            order.push(FocusControl::AssistantDraftSelection);
            if state.assistant.is_running() {
                order.push(FocusControl::AssistantCancel);
            }
        }
        ContextTab::History => {
            order.push(FocusControl::HistoryOlder);
            order.push(FocusControl::HistoryNewer);
            order.push(FocusControl::HistoryReload);
        }
        ContextTab::Media => {
            order.push(FocusControl::MediaPrevPassage);
            order.push(FocusControl::MediaNextPassage);
            order.push(FocusControl::MediaTogglePlay);
            order.push(FocusControl::MediaEditPassage);
        }
        ContextTab::Direction => {
            for mode in DirectionModeKey::ALL {
                order.push(FocusControl::DirectionModeTab(mode));
            }
            order.push(FocusControl::DirectionList);
            order.push(FocusControl::DirectionNew);
            order.push(FocusControl::DirectionInspect);
            order.push(FocusControl::DirectionHistory);
            order.push(FocusControl::DirectionSave);
            order.push(FocusControl::DirectionDiscard);
        }
        ContextTab::Links
        | ContextTab::Outline
        | ContextTab::Properties
        | ContextTab::Engine
        | ContextTab::Comments
        | ContextTab::Explore => {}
    }
}

/// Resolve the currently focused interactive control, validating it against the
/// active focus ring (so a closed panel never leaves a stale focused node).
pub(in crate::shell::desktop) fn active_focus(state: &State) -> Option<FocusControl> {
    let order = focus_order(state);
    if let Some(control) = state.accessibility.focused_control.as_ref()
        && order.contains(control)
    {
        return Some(control.clone());
    }
    if let onboarding::Session::Initial {
        dialog: Some(dialog),
        ..
    } = &state.folder_open
    {
        return match dialog {
            onboarding::Dialog::Entry { .. } => Some(FocusControl::OnboardingFolderPath),
            onboarding::Dialog::Opening { .. } => None,
        };
    }
    if state.export_form.is_some() {
        return Some(FocusControl::ExportDestination);
    }
    if state.navigation.picker.is_some() {
        return Some(FocusControl::PickerQuery);
    }
    state
        .focus_target
        .map(FocusControl::from_focus_target)
        .filter(|control| order.contains(control))
}

/// Step keyboard focus forward (`Tab`) or backward (`Shift+Tab`) through [`focus_order`].
pub(in crate::shell::desktop) fn step_focus(
    state: &mut State,
    step: FocusStep,
) -> iced::Task<Message> {
    let order = focus_order(state);
    if order.is_empty() {
        state.accessibility.focused_control = None;
        state.message = "no focusable control is visible".to_owned();
        state
            .accessibility
            .announce_polite("no focusable control is visible");
        return iced::Task::none();
    }
    let current = active_focus(state)
        .and_then(|control| order.iter().position(|candidate| candidate == &control));
    let next_index = match (current, step) {
        (Some(index), FocusStep::Next) => index
            .saturating_add(1)
            .checked_rem(order.len())
            .unwrap_or(0),
        (Some(index), FocusStep::Previous) => {
            if index == 0 {
                order.len().saturating_sub(1)
            } else {
                index.saturating_sub(1)
            }
        }
        (None, FocusStep::Next) => 0,
        (None, FocusStep::Previous) => order.len().saturating_sub(1),
    };
    let Some(target) = order.get(next_index).cloned() else {
        return iced::Task::none();
    };
    apply_focus(state, target)
}

/// Focus one specific interactive control when it is present in the active focus ring.
pub(in crate::shell::desktop) fn apply_focus(
    state: &mut State,
    control: FocusControl,
) -> iced::Task<Message> {
    let order = focus_order(state);
    if !order.contains(&control) {
        let notice = format!("the {} control is not visible", control.label());
        state.message.clone_from(&notice);
        state.accessibility.announce_polite(notice);
        return iced::Task::none();
    }
    state.accessibility.focused_control = Some(control.clone());
    let status = format!("focus: {}", control.label());
    state.focus_status.clone_from(&status);
    state.accessibility.announce_polite(status);
    if let Some(target) = control.as_focus_target() {
        if target == FocusTarget::Editor {
            open_rendered_part(state);
            state.editing.is_editor_focused = true;
        } else {
            state.editing.is_editor_focused = false;
        }
        state.focus_target = Some(target);
        return iced::widget::operation::focus(target.id());
    }
    state.focus_target = None;
    state.editing.is_editor_focused = false;
    match control {
        FocusControl::PickerQuery => iced::widget::operation::focus(navigation::PICKER_INPUT),
        FocusControl::ExportDestination => iced::widget::operation::focus(EXPORT_DESTINATION),
        FocusControl::OnboardingFolderPath => {
            iced::widget::operation::focus("mneme.first-launch.folder")
        }
        FocusControl::SyncTicketInput => {
            iced::widget::operation::focus(views::sync::FOCUS_TICKET_INPUT)
        }
        FocusControl::SyncLabelInput => {
            iced::widget::operation::focus(views::sync::FOCUS_LABEL_INPUT)
        }
        _ => iced::Task::none(),
    }
}

/// Activate the currently focused interactive control (`Enter` or `Space`).
pub(in crate::shell::desktop) fn activate_focused(state: &mut State) -> iced::Task<Message> {
    let Some(control) = active_focus(state) else {
        return iced::Task::none();
    };
    let Some(message) = activation_message(state, &control) else {
        return iced::Task::none();
    };
    update(state, message)
}

fn activation_message(state: &State, control: &FocusControl) -> Option<Message> {
    match control {
        FocusControl::HeaderCancelWork => Some(Message::CancelWork),
        FocusControl::HeaderThemeToggle => Some(Message::ToggleTheme),
        FocusControl::SidebarInboxToggle => {
            Some(Message::Navigation(if state.navigation.is_inbox_open {
                navigation::Action::CloseInbox
            } else {
                navigation::Action::OpenInbox
            }))
        }
        FocusControl::SidebarGraphToggle => Some(Message::Structured(
            if state.navigation.link_graph.is_some() {
                navigation::Structured::CloseGraph
            } else {
                navigation::Structured::OpenGraph
            },
        )),
        FocusControl::SidebarResearchToggle => Some(Message::Research(if state.research.is_open {
            research::Event::Close
        } else {
            research::Event::Open
        })),
        FocusControl::SidebarEpistemicsToggle => {
            Some(Message::Epistemics(if state.epistemics.is_open() {
                views::epistemics::Action::Close
            } else {
                views::epistemics::Action::Open
            }))
        }
        FocusControl::SidebarSearchButton => Some(Message::SearchNotes),
        FocusControl::SidebarArchivedToggle => Some(Message::ToggleArchived),
        FocusControl::SidebarModeTab(mode) => Some(Message::Navigation(
            navigation::Action::SetSidebar(mode.to_internal()),
        )),
        FocusControl::OpenTab(id) => Some(Message::Navigation(navigation::Action::SelectTab(*id))),
        FocusControl::BookmarkItem(index) => {
            usize::try_from(*index).ok().map(Message::OpenBookmark)
        }
        FocusControl::SidebarNoteItem(id) => Some(Message::OpenNote(*id)),
        FocusControl::SidebarCreateNoteButton => Some(Message::CreateNote),
        FocusControl::NoteToggleSource => Some(Message::ToggleSource),
        FocusControl::NoteSave => Some(Message::Save),
        FocusControl::NoteRefresh => Some(Message::Refresh),
        FocusControl::InboxBackToNotes => Some(Message::Navigation(navigation::Action::CloseInbox)),
        FocusControl::InboxProposalItem(id) => {
            Some(Message::Navigation(navigation::Action::ReviewClaim(*id)))
        }
        FocusControl::InboxAcceptProposal => Some(Message::AcceptProposal),
        FocusControl::InboxRejectProposal => Some(Message::RejectProposal),
        FocusControl::InboxToggleInspector => Some(Message::Navigation(
            navigation::Action::ToggleInspectorDetails,
        )),
        FocusControl::InboxConflictItem(path) => {
            Some(Message::Syncing(navigation::Syncing::Compare(path.clone())))
        }
        FocusControl::ResearchClose => Some(Message::Research(research::Event::Close)),
        FocusControl::ResearchReload => Some(Message::Research(research::Event::Reload)),
        FocusControl::ResearchNew => Some(Message::Research(research::Event::New)),
        FocusControl::ResearchEdit => Some(Message::Research(research::Event::Edit)),
        FocusControl::ResearchSave => Some(Message::Research(research::Event::Save)),
        FocusControl::GraphScopeTab(scope) => Some(Message::Structured(
            navigation::Structured::SetGraphScope(scope.to_internal()),
        )),
        FocusControl::GraphBackToNotes => {
            Some(Message::Structured(navigation::Structured::CloseGraph))
        }
        FocusControl::ClusterCoverageToggle => {
            Some(Message::Cluster(cluster::Action::ToggleCoverageOverlay))
        }
        FocusControl::EpistemicsEarlier => {
            Some(Message::Epistemics(views::epistemics::Action::Earlier))
        }
        FocusControl::EpistemicsLater => {
            Some(Message::Epistemics(views::epistemics::Action::Later))
        }
        FocusControl::EpistemicsLive => Some(Message::Epistemics(views::epistemics::Action::Live)),
        FocusControl::EpistemicsTogglePreview => Some(Message::Epistemics(
            views::epistemics::Action::TogglePreview,
        )),
        FocusControl::EpistemicsClose => {
            Some(Message::Epistemics(views::epistemics::Action::Close))
        }
        FocusControl::SyncRefresh => Some(Message::P2pSync(views::sync::Action::Refresh)),
        FocusControl::SyncCheckConflicts => {
            Some(Message::P2pSync(views::sync::Action::CheckConflicts))
        }
        FocusControl::SyncClose => Some(Message::P2pSync(views::sync::Action::Close)),
        FocusControl::SyncExportTicket => Some(Message::P2pSync(views::sync::Action::ExportTicket)),
        FocusControl::SyncEnrollPeer => Some(Message::P2pSync(views::sync::Action::EnrollTicket)),
        FocusControl::EngineRunRecall => Some(Message::RunRecall),
        FocusControl::EngineCancelRecall => Some(Message::CancelRecall),
        FocusControl::ContextTabControl(tab) => Some(Message::SetContextTab(tab.to_internal())),
        FocusControl::CommitProperty => Some(Message::CommitProperty),
        FocusControl::AssistantAsk => Some(Message::AssistantAsk),
        FocusControl::AssistantSummarize => Some(Message::AssistantSummarize),
        FocusControl::AssistantDraftSelection => Some(Message::AssistantDraftSelection),
        FocusControl::AssistantCancel => Some(Message::AssistantCancel),
        FocusControl::HistoryOlder => Some(Message::HistoryOlder),
        FocusControl::HistoryNewer => Some(Message::HistoryNewer),
        FocusControl::HistoryReload => Some(Message::HistoryReload),
        FocusControl::MediaPrevPassage => Some(Message::Media(editing::media::Event::Step(false))),
        FocusControl::MediaNextPassage => Some(Message::Media(editing::media::Event::Step(true))),
        FocusControl::MediaTogglePlay => Some(Message::Media(editing::media::Event::Toggle)),
        FocusControl::MediaEditPassage => Some(Message::Media(editing::media::Event::EditFocused)),
        FocusControl::DirectionModeTab(mode) => Some(Message::Direction(direction::Action::Mode(
            mode.to_internal(),
        ))),
        FocusControl::DirectionList => Some(Message::Direction(direction::Action::List)),
        FocusControl::DirectionNew => Some(Message::Direction(direction::Action::New)),
        FocusControl::DirectionInspect => Some(Message::Direction(direction::Action::Inspect)),
        FocusControl::DirectionHistory => Some(Message::Direction(direction::Action::History)),
        FocusControl::DirectionSave => Some(Message::Direction(direction::Action::Save)),
        FocusControl::DirectionDiscard => Some(Message::Direction(direction::Action::Discard)),
        FocusControl::PickerRow(index) => usize::try_from(*index)
            .ok()
            .map(|row| Message::Navigation(navigation::Action::Choose(Some(row)))),
        FocusControl::PickerCloseButton => {
            Some(Message::Navigation(navigation::Action::ClosePicker))
        }
        FocusControl::ExportRunButton => Some(Message::RunExport),
        FocusControl::ExportCancelButton => Some(Message::CancelExport),
        FocusControl::OnboardingOpenButton => Some(Message::FolderOpen(onboarding::Action::Submit)),
        FocusControl::OnboardingCancelButton => {
            Some(Message::FolderOpen(onboarding::Action::Cancel))
        }
        FocusControl::SidebarNoteFilter
        | FocusControl::SidebarNewNoteTitle
        | FocusControl::SourceEditor
        | FocusControl::InboxRationale
        | FocusControl::ResearchFilter
        | FocusControl::ClusterFilter
        | FocusControl::EngineTableFilter
        | FocusControl::EngineGraphFilter
        | FocusControl::EngineRecallQuery
        | FocusControl::PropertyName
        | FocusControl::PropertyValue
        | FocusControl::AssistantQuery
        | FocusControl::PickerQuery
        | FocusControl::ExportDestination
        | FocusControl::OnboardingFolderPath
        | FocusControl::SyncTicketInput
        | FocusControl::SyncLabelInput => None,
    }
}

/// Focus routing snapshot captured by [`KeyLayer`] so `Tab`, `Shift+Tab`,
/// `Enter`, and `Space` traverse and activate interactive controls cleanly
/// without stealing typing keys from text fields or the source editor.
#[derive(Clone, Copy, Debug)]
pub(in crate::shell::desktop) struct FocusKeyRouting {
    pub(in crate::shell::desktop) is_editor_focused: bool,
    pub(in crate::shell::desktop) is_non_text_control_focused: bool,
}

impl FocusKeyRouting {
    pub(in crate::shell::desktop) fn from_state(state: &State) -> Self {
        let active = active_focus(state);
        let is_editor_focused =
            state.editing.is_editor_focused || active == Some(FocusControl::SourceEditor);
        let is_non_text_control_focused =
            !is_editor_focused && active.is_some_and(|control| !control.is_text_input());
        Self {
            is_editor_focused,
            is_non_text_control_focused,
        }
    }
}

/// Claim `Tab`, `Shift+Tab`, `Enter`, or `Space` for interactive focus traversal.
pub(in crate::shell::desktop) fn claim_focus_key(
    event: &iced::keyboard::Event,
    routing: FocusKeyRouting,
) -> Option<mneme_desktop::keys::Claim<Message>> {
    let iced::keyboard::Event::KeyPressed {
        key,
        modifiers,
        repeat,
        ..
    } = event
    else {
        return None;
    };
    if modifiers.control() || modifiers.alt() {
        return None;
    }
    match key.as_ref() {
        iced::keyboard::Key::Named(iced::keyboard::key::Named::Tab)
            if !routing.is_editor_focused =>
        {
            let step = if modifiers.shift() {
                FocusStep::Previous
            } else {
                FocusStep::Next
            };
            Some(mneme_desktop::keys::Claim::Take(Message::Accessibility(
                super::Action::StepFocus(step),
            )))
        }
        iced::keyboard::Key::Named(
            iced::keyboard::key::Named::Enter | iced::keyboard::key::Named::Space,
        ) if !*repeat
            && !modifiers.shift()
            && !routing.is_editor_focused
            && routing.is_non_text_control_focused =>
        {
            Some(mneme_desktop::keys::Claim::Take(Message::Accessibility(
                super::Action::ActivateFocused,
            )))
        }
        iced::keyboard::Key::Named(_)
        | iced::keyboard::Key::Character(_)
        | iced::keyboard::Key::Unidentified => None,
    }
}
