//! Background workspace commands routed across three typed execution lanes.
//!
//! - **Interactive Read Lane**: preemptible read commands (`ListDrafts`,
//!   `PreviewReplace`) fenced by monotonic `request_gen: u64`.
//! - **Serialized Commit Lane**: single-writer mutations backed by a bounded
//!   FIFO queue (`MAX_QUEUED_COMMITS`) preserving revision fencing and draft
//!   custody.
//! - **Long-Running Job Lane**: cancellable background jobs (`WebClip`,
//!   `ImportGraph`, `ImportFile`, `FolderSync`, exports) that never block
//!   interactive reads or commits.

use super::*;

mod apply;
mod document;
mod export;
mod note;

pub(super) use apply::{apply_command, insert_template};
pub(super) use export::{cancel_export_modal, finish_export, open_export, start_export};

/// One workspace command the shell runs off the UI thread.
#[derive(Clone)]
pub(super) enum CommandInstruction {
    /// Acts on the note the window has open, through its controller.
    Document(DocumentInstruction),
    /// Changes the note list through the vault.
    Note(NoteInstruction),
    /// Imports the files a folder vault's other editors added or changed.
    FolderSync(Box<mneme_desktop::notes::folder::Scan>),
    /// Imports images, in order, for insertion into the open note draft.
    ImageImport {
        images: Vec<ImageSource>,
        scope: mneme_core::ScopeId,
        base: mneme_core::WorkspaceRevisionId,
        key: String,
    },
    /// Fetch one URL the user submitted and commit its readable page as a new note.
    WebClip {
        url: String,
        settings: mneme_desktop::notes::workers::clip::Settings,
    },
}

/// One image an import command reads, with its caption.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct ImageSource {
    pub(super) origin: ImageOrigin,
    pub(super) caption: String,
}

/// Where an imported image's bytes come from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum ImageOrigin {
    /// A local file, read with the import's bounds.
    File(std::path::PathBuf),
    /// Encoded bytes, such as an image pasted from the clipboard.
    Bytes(Vec<u8>),
}

impl CommandInstruction {
    /// Which of the three execution lanes owns this command.
    pub(super) fn lane(&self) -> lanes::ExecutionLane {
        match self {
            CommandInstruction::Document(DocumentInstruction::ListDrafts)
            | CommandInstruction::Note(NoteInstruction::PreviewReplace { .. }) => {
                lanes::ExecutionLane::InteractiveRead
            }
            CommandInstruction::WebClip { .. }
            | CommandInstruction::FolderSync(_)
            | CommandInstruction::Note(
                NoteInstruction::ImportGraph { .. } | NoteInstruction::ImportFile(_),
            ) => lanes::ExecutionLane::LongRunningJob,
            CommandInstruction::Document(_)
            | CommandInstruction::Note(_)
            | CommandInstruction::ImageImport { .. } => lanes::ExecutionLane::SerializedCommit,
        }
    }

    /// The label the shell shows while this command runs.
    pub(super) fn label(&self) -> &'static str {
        match self {
            CommandInstruction::Document(instruction) => instruction.label(),
            CommandInstruction::Note(instruction) => instruction.label(),
            CommandInstruction::FolderSync(_) => "reading the folder",
            CommandInstruction::ImageImport { .. } => "importing the image",
            CommandInstruction::WebClip { .. } => "fetching and clipping the page",
        }
    }

    /// The panel that reports this command's outcome.
    fn panel(&self) -> Panel {
        match self {
            CommandInstruction::Document(instruction) => instruction.panel(),
            CommandInstruction::Note(instruction) => instruction.panel(),
            CommandInstruction::FolderSync(_) => Panel::Header,
            CommandInstruction::ImageImport { .. } => Panel::Image,
            CommandInstruction::WebClip { .. } => Panel::Header,
        }
    }

    /// Whether this command watches a cancellation request before committing.
    fn cancellation(&self) -> Cancellation {
        match self.lane() {
            lanes::ExecutionLane::LongRunningJob => Cancellation::Watched,
            lanes::ExecutionLane::InteractiveRead | lanes::ExecutionLane::SerializedCommit => {
                Cancellation::Unwatched
            }
        }
    }
}

/// Whether a dispatched command has a stop point before it commits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Cancellation {
    /// Its long work watches one request and stops before committing.
    Watched,
    /// It commits as one step, so it runs to its end.
    Unwatched,
}

/// The point a watched command has reached: running, past its one transition
/// to committing, or stopping.
const RUNNING: u8 = 0;
const COMMITTING: u8 = 1;
const CANCELLED: u8 = 2;

/// One command's cancellation request, shared with the work it dispatched.
#[derive(Clone, Default)]
pub(super) struct CommandControl {
    phase: std::sync::Arc<std::sync::atomic::AtomicU8>,
    cancelled: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

impl CommandControl {
    pub(super) fn new() -> Self {
        Self::default()
    }

    /// Ask the command's long work to stop, unless it has already started to
    /// commit. Returns whether the stop can still take effect.
    pub(super) fn cancel(&self) -> bool {
        let order = std::sync::atomic::Ordering::Relaxed;
        if self
            .phase
            .compare_exchange(RUNNING, CANCELLED, order, order)
            .is_err()
        {
            return false;
        }
        self.cancelled.store(true, order);
        true
    }

    /// Cross the command's last stop point, unless a stop won the choice.
    pub(super) fn begin_commit(&self) -> bool {
        self.phase
            .compare_exchange(
                RUNNING,
                COMMITTING,
                std::sync::atomic::Ordering::Relaxed,
                std::sync::atomic::Ordering::Relaxed,
            )
            .is_ok()
    }

    /// Whether a stop was requested.
    pub(super) fn is_cancelled(&self) -> bool {
        self.phase.load(std::sync::atomic::Ordering::Relaxed) == CANCELLED
    }

    /// The same request as the bounded worker invocation's control.
    fn invocation(&self) -> mneme_recall::inference::InvocationControl {
        mneme_recall::inference::InvocationControl::from_shared(std::sync::Arc::clone(
            &self.cancelled,
        ))
    }
}

/// The panel that reports a command's outcome, success or failure.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Panel {
    Header,
    Settings,
    Table,
    Proposal,
    Image,
    Search,
}

/// Report an image outcome beside the attach form while it is open, and in
/// the header otherwise.
pub(super) fn report_image(state: &mut State, message: String) {
    if state.navigation.is_attach_form_shown {
        state.attachments.message = message;
    } else {
        state.message = message;
    }
}

/// Write one outcome message to the panel that reports it.
fn report(state: &mut State, panel: Panel, message: String) {
    match panel {
        Panel::Header => state.message = message,
        Panel::Settings => state.settings_message = message,
        Panel::Table => state.table_message = message,
        Panel::Proposal => state.proposal_message = message,
        Panel::Image => report_image(state, message),
        Panel::Search => state.replacement_message = message,
    }
}

/// One command over the open document's controller.
#[derive(Clone)]
pub(super) enum DocumentInstruction {
    SaveDraft,
    ListDrafts,
    RecoverDraft(mneme_desktop::model::views::persistence::DraftCandidate),
    /// Reload the open document from the committed state.
    Refresh(RefreshCause),
    DiscardDraft,
    RebaseDraft,
    SaveAsCopy,
    /// Refresh the note and rebase its unsaved draft after importing an image.
    RebaseAfterImageImport,
    EditProperty {
        selection: mneme_desktop::model::views::entities::Selection,
        name: String,
        value: mneme_core::Value,
    },
    ChangeBinding {
        selection: mneme_desktop::model::views::entities::Selection,
        entity: Option<mneme_core::RecordId>,
    },
    EditTableCell {
        page: Box<mneme_desktop::model::views::tables::TablePage>,
        row: mneme_core::RecordId,
        column: String,
        value: mneme_core::Value,
    },
    DecideProposal {
        inspector: Box<mneme_desktop::model::views::audit::ClaimInspector>,
        rationale: String,
        decision: ProposalDecision,
    },
}

impl DocumentInstruction {
    fn label(&self) -> &'static str {
        match self {
            DocumentInstruction::ListDrafts => "finding recoverable drafts",
            DocumentInstruction::RecoverDraft(_) => "recovering the selected draft",
            DocumentInstruction::SaveDraft => "saving the draft",
            DocumentInstruction::Refresh(_) => "refreshing",
            DocumentInstruction::DiscardDraft => "discarding the draft",
            DocumentInstruction::RebaseDraft => "rebasing the draft",
            DocumentInstruction::SaveAsCopy => "saving the draft as a copy",
            DocumentInstruction::RebaseAfterImageImport => "rebasing the image draft",
            DocumentInstruction::EditProperty { .. } => "committing the property",
            DocumentInstruction::ChangeBinding { .. } => "changing the binding",
            DocumentInstruction::EditTableCell { .. } => "committing the table cell",
            DocumentInstruction::DecideProposal { .. } => "deciding the proposal",
        }
    }

    fn panel(&self) -> Panel {
        match self {
            DocumentInstruction::ListDrafts | DocumentInstruction::RecoverDraft(_) => Panel::Header,
            DocumentInstruction::SaveDraft
            | DocumentInstruction::Refresh(_)
            | DocumentInstruction::EditProperty { .. }
            | DocumentInstruction::ChangeBinding { .. } => Panel::Header,
            DocumentInstruction::RebaseAfterImageImport => Panel::Image,
            DocumentInstruction::DiscardDraft
            | DocumentInstruction::RebaseDraft
            | DocumentInstruction::SaveAsCopy => Panel::Settings,
            DocumentInstruction::EditTableCell { .. } => Panel::Table,
            DocumentInstruction::DecideProposal { .. } => Panel::Proposal,
        }
    }
}

/// Which way a proposal decision goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ProposalDecision {
    Accept,
    Reject,
}

/// One command that changes the note list through the vault.
#[derive(Clone)]
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub(super) enum NoteInstruction {
    Create {
        title: String,
        format: mneme_notes::Format,
    },
    CreateFromTemplate(TemplateNote),
    OpenDaily(DailyNote),
    Rename {
        title: String,
        path: String,
    },
    Archive,
    Restore,
    Delete,
    SetProperty {
        document: mneme_core::RecordId,
        name: String,
        value: String,
    },
    LinkMention {
        target: mneme_core::RecordId,
        occurrence: mneme_notes::linking::mentions::Occurrence,
    },
    ToggleTask {
        document: mneme_core::RecordId,
        task: mneme_notes::editing::tasks::Item,
    },
    ImportFile(std::path::PathBuf),
    ImportGraph {
        kind: mneme_notes::vault::imports::SourceKind,
        directory: std::path::PathBuf,
    },
    Settle {
        review: Box<mneme_desktop::notes::folder::ConflictReview>,
        resolution: mneme_desktop::notes::folder::Resolution,
    },
    IgnoreWorkspace,
    RestoreMissing(Box<mneme_desktop::notes::folder::MissingFile>),
    ForgetMissing(Box<mneme_desktop::notes::folder::MissingFile>),
    PreviewReplace {
        query: String,
        find: String,
        replacement: String,
    },
    CommitReplace(std::sync::Arc<mneme_desktop::notes::replace::ReplacementPreview>),
    Review(ReviewInstruction),
}

/// What the reader decided to commit after reviewing it.
#[derive(Clone, Debug)]
pub(super) enum ReviewInstruction {
    AcceptPluginEdit(Box<mneme_desktop::notes::workers::plugins::Proposed>),
    ImportCreated {
        title: String,
        created: Vec<mneme_notes::vault::plugins::Created>,
    },
    Comment {
        document: mneme_core::RecordId,
        text: String,
        reply_to: Option<mneme_core::RecordId>,
    },
    ResolveComment(mneme_core::RecordId),
    DecideComment {
        comment: mneme_core::RecordId,
        decision: mneme_notes::linking::comments::Decision,
    },
    CorrectRecognition(mneme_desktop::model::media::SegmentEdit),
    ChooseRecognition {
        capture: mneme_core::SourcePin,
        alternative: mneme_core::SourcePin,
        selected: Vec<mneme_core::SourcePin>,
    },
}

impl ReviewInstruction {
    fn label(&self) -> &'static str {
        match self {
            ReviewInstruction::AcceptPluginEdit(_) => "accepting the plugin edit",
            ReviewInstruction::ImportCreated { .. } => "creating the imported notes",
            ReviewInstruction::Comment { .. } => "saving the comment",
            ReviewInstruction::ResolveComment(_) => "resolving the comment",
            ReviewInstruction::DecideComment { .. } => "deciding on the comment",
            ReviewInstruction::CorrectRecognition(_) => "saving the correction",
            ReviewInstruction::ChooseRecognition { .. } => "choosing the recognized text",
        }
    }
}

impl NoteInstruction {
    fn label(&self) -> &'static str {
        match self {
            NoteInstruction::Create { .. } => "creating the note",
            NoteInstruction::CreateFromTemplate(_) => "creating a note from a template",
            NoteInstruction::OpenDaily(_) => "opening today's note",
            NoteInstruction::Rename { .. } => "renaming the note",
            NoteInstruction::Archive => "archiving the note",
            NoteInstruction::Restore => "restoring the note",
            NoteInstruction::Delete => "deleting the note",
            NoteInstruction::SetProperty { .. } => "moving the card",
            NoteInstruction::LinkMention { .. } => "linking the mention",
            NoteInstruction::ToggleTask { .. } => "ticking a task",
            NoteInstruction::ImportFile(_) => "importing the note file",
            NoteInstruction::ImportGraph { .. } => "importing the graph",
            NoteInstruction::Settle { .. } => "settling the conflict",
            NoteInstruction::IgnoreWorkspace => "writing the ignore files",
            NoteInstruction::RestoreMissing(_) => "restoring the missing file",
            NoteInstruction::ForgetMissing(_) => "forgetting the missing note",
            NoteInstruction::PreviewReplace { .. } => "preparing replacement review",
            NoteInstruction::CommitReplace(_) => "replacing notes",
            NoteInstruction::Review(review) => review.label(),
        }
    }

    fn panel(&self) -> Panel {
        match self {
            NoteInstruction::Create { .. }
            | NoteInstruction::CreateFromTemplate(_)
            | NoteInstruction::OpenDaily(_)
            | NoteInstruction::Delete
            | NoteInstruction::SetProperty { .. }
            | NoteInstruction::LinkMention { .. }
            | NoteInstruction::ToggleTask { .. }
            | NoteInstruction::ImportFile(_)
            | NoteInstruction::ImportGraph { .. }
            | NoteInstruction::Settle { .. }
            | NoteInstruction::IgnoreWorkspace
            | NoteInstruction::RestoreMissing(_)
            | NoteInstruction::ForgetMissing(_)
            | NoteInstruction::Review(_) => Panel::Header,
            NoteInstruction::PreviewReplace { .. } | NoteInstruction::CommitReplace(_) => {
                Panel::Search
            }
            NoteInstruction::Rename { .. }
            | NoteInstruction::Archive
            | NoteInstruction::Restore => Panel::Settings,
        }
    }
}

/// Active Serialized Commit Lane state and its bounded FIFO queue.
#[derive(Default)]
pub(super) struct InFlight {
    /// The commit currently executing. At most one writer runs at a time.
    pub(super) instruction: Option<CommandInstruction>,
    /// The newest commit generation; an older result is discarded.
    pub(super) generation: u64,
    /// Progress of the running commit, shown beside the outcome message.
    pub(super) status: String,
    /// The editor edit count when the running commit started.
    pub(super) edit_mark: u64,
    /// The running command's cancellation request, when it has a stop point.
    pub(super) control: Option<CommandControl>,
    /// Whether the running command was asked to stop and has not answered.
    pub(super) is_cancel_requested: bool,
    /// Bounded FIFO queue of follow-up commits waiting on the active writer.
    pub(super) queue: std::collections::VecDeque<lanes::QueuedCommit>,
}

/// Owned inputs for one command that runs off the UI thread.
pub(super) struct CommandRequest {
    pub(super) lane: lanes::ExecutionLane,
    pub(super) generation: u64,
    pub(super) document: Option<mneme_core::RecordId>,
    /// A detached copy of the open note's controller, for a document command.
    pub(super) controller: Option<mneme_desktop::model::WorkspaceController>,
    pub(super) vault: mneme_desktop::notes::Vault,
    pub(super) instruction: CommandInstruction,
    /// The request that stops this command before its next commit.
    pub(super) control: CommandControl,
}

/// What a successful command leaves the shell to adopt.
pub(super) enum CommandOutcome {
    Document(Box<DocumentCommand>),
    Opened {
        document: mneme_core::RecordId,
        announcement: NoteAnnouncement,
    },
    ImagesImported {
        imported: Vec<mneme_doc::images::Imported>,
        failure: Option<String>,
    },
    FolderSynced(Box<mneme_desktop::notes::folder::Report>),
    FileRestored(Box<mneme_desktop::notes::folder::MissingFile>),
    Deleted(mneme_core::RecordId, String),
    PropertySet(String),
    NoteUpdated(String),
    TaskToggled(String),
    FolderChanged {
        settled: Option<String>,
        message: String,
    },
    DraftInventory(mneme_desktop::model::views::persistence::DraftInventory),
    ReplacementPreview(Box<mneme_desktop::notes::replace::ReplacementPreview>),
    Replaced {
        documents: usize,
        revision: mneme_core::WorkspaceRevisionId,
    },
}

/// The controller and report a completed document command returns.
pub(super) struct DocumentCommand {
    pub(super) controller: mneme_desktop::model::WorkspaceController,
    pub(super) selection: Result<mneme_desktop::model::views::entities::Selection, String>,
    pub(super) message: String,
    pub(super) effect: CommitEffect,
}

/// What a successful command changed in the shell's form state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum CommitEffect {
    Keep,
    Draft,
    Reload,
    Property,
}

/// A failed command: the message to report, whether the note vanished, and the
/// controller the command mutated.
pub(super) struct CommandFailure {
    pub(super) message: String,
    pub(super) is_unavailable: bool,
    pub(super) is_cancelled: bool,
    pub(super) controller: Option<Box<mneme_desktop::model::WorkspaceController>>,
}

/// One completed command and the lane + generation it belongs to.
pub(super) struct CommandResult {
    pub(super) lane: lanes::ExecutionLane,
    pub(super) generation: u64,
    pub(super) subject: Option<mneme_core::RecordId>,
    pub(super) label: &'static str,
    pub(super) outcome: Result<CommandOutcome, CommandFailure>,
}

/// Why the open document is reloaded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum RefreshCause {
    Requested,
    Changed,
}

impl RefreshCause {
    fn report(self) -> &'static str {
        match self {
            RefreshCause::Requested => "reloaded the note",
            RefreshCause::Changed => "updated to the vault's latest revision",
        }
    }
}

#[derive(Clone)]
pub(super) struct TemplateNote {
    pub(super) title: String,
    pub(super) format: mneme_notes::Format,
    pub(super) source: String,
    pub(super) unknown_variables: Vec<String>,
    pub(super) is_utc_fallback: bool,
}

#[derive(Clone)]
pub(super) struct DailyNote {
    pub(super) title: String,
    pub(super) path: String,
    pub(super) source: String,
    pub(super) unknown_variables: Vec<String>,
    pub(super) is_utc_fallback: bool,
}

fn failure(message: String, is_unavailable: bool) -> CommandFailure {
    CommandFailure {
        message,
        is_unavailable,
        is_cancelled: false,
        controller: None,
    }
}

fn cancelled(reason: &str) -> CommandFailure {
    CommandFailure {
        message: reason.to_owned(),
        is_unavailable: false,
        is_cancelled: true,
        controller: None,
    }
}

fn no_note() -> CommandFailure {
    failure("no note is open".to_owned(), false)
}

fn open_document(
    document: Option<mneme_core::RecordId>,
) -> Result<mneme_core::RecordId, CommandFailure> {
    document.ok_or_else(no_note)
}

/// Run one command off the UI thread.
pub(super) fn run_command(mut request: CommandRequest) -> CommandResult {
    let lane = request.lane;
    let label = request.instruction.label();
    let subject = request.document;
    let generation = request.generation;
    let control = request.control;
    let instruction = request.instruction;
    let outcome = match instruction {
        CommandInstruction::Document(instruction) => match request.controller.take() {
            Some(controller) => document::run_document_command(controller, instruction),
            None => Err(no_note()),
        },
        CommandInstruction::Note(instruction) => {
            note::run_note_command(&request.vault, subject, instruction, &control)
        }
        CommandInstruction::FolderSync(scan) => {
            note::run_folder_sync(&request.vault, &scan, &control)
        }
        CommandInstruction::ImageImport {
            images,
            scope,
            base,
            key,
        } => note::import_images_command(&request.vault, images, scope, base, key),
        CommandInstruction::WebClip { url, settings } => {
            note::web_clip_command(&request.vault, &url, &settings, &control)
        }
    };
    CommandResult {
        lane,
        generation,
        subject,
        label,
        outcome,
    }
}

fn has_unsaved_graph_import(state: &State, instruction: &CommandInstruction) -> bool {
    matches!(
        instruction,
        CommandInstruction::Note(NoteInstruction::ImportGraph { .. })
    ) && state
        .controller
        .as_ref()
        .is_some_and(|controller| controller.state().draft.is_some())
}

fn needs_document(instruction: &CommandInstruction) -> bool {
    matches!(
        instruction,
        CommandInstruction::Document(_) | CommandInstruction::ImageImport { .. }
    )
}

/// Dispatch one command onto its typed execution lane, in the background or inline.
pub(super) fn begin_command(
    state: &mut State,
    instruction: CommandInstruction,
) -> iced::Task<Message> {
    let lane = instruction.lane();
    if lane == lanes::ExecutionLane::SerializedCommit {
        if state.research.busy {
            state.message =
                "a research workspace command is running; nothing else was dispatched".to_owned();
            return iced::Task::none();
        }
        if super::direction::is_busy(state) {
            state.message =
                "wait for the project-direction operation before another workspace command"
                    .to_owned();
            return iced::Task::none();
        }
    }
    let Some(vault) = state.vault.clone() else {
        state.message = "no workspace is open".to_owned();
        return iced::Task::none();
    };
    if has_unsaved_graph_import(state, &instruction) {
        state.message = "save or discard the open note's draft before importing".to_owned();
        return iced::Task::none();
    }
    let document = if matches!(
        instruction,
        CommandInstruction::WebClip { .. } | CommandInstruction::FolderSync(_)
    ) {
        None
    } else {
        state
            .controller
            .as_ref()
            .map(|controller| controller.state().document)
    };
    if needs_document(&instruction) && document.is_none() {
        let message = "no note is open".to_owned();
        if matches!(instruction, CommandInstruction::ImageImport { .. }) {
            report_image(state, message);
        } else {
            state.message = message;
        }
        return iced::Task::none();
    }
    match lane {
        lanes::ExecutionLane::InteractiveRead => {
            dispatch_read_command(state, instruction, vault, document)
        }
        lanes::ExecutionLane::LongRunningJob => {
            dispatch_job_command(state, instruction, vault, document)
        }
        lanes::ExecutionLane::SerializedCommit => {
            dispatch_commit_command(state, instruction, vault, document)
        }
    }
}

fn dispatch_read_command(
    state: &mut State,
    instruction: CommandInstruction,
    vault: crate::notes::Vault,
    document: Option<mneme_core::RecordId>,
) -> iced::Task<Message> {
    let controller = matches!(instruction, CommandInstruction::Document(_))
        .then(|| state.controller.clone())
        .flatten();
    let label = instruction.label();
    state.work.read_command.request_gen = state.work.read_command.request_gen.saturating_add(1);
    let generation = state.work.read_command.request_gen;
    state.work.read_command.instruction = Some(instruction.clone());
    state.work.read_command.status = format!("{label} …");
    state.work.read_command.subject = document;
    let request = CommandRequest {
        lane: lanes::ExecutionLane::InteractiveRead,
        generation,
        document,
        controller,
        vault,
        instruction,
        control: CommandControl::new(),
    };
    execute_request(state, request)
}

fn dispatch_job_command(
    state: &mut State,
    instruction: CommandInstruction,
    vault: crate::notes::Vault,
    document: Option<mneme_core::RecordId>,
) -> iced::Task<Message> {
    if let Some(running) = state.work.job.instruction.as_ref() {
        state.message = if state.work.job.is_cancel_requested {
            format!(
                "{} is stopping; another background job can start after it answers",
                running.label()
            )
        } else {
            format!(
                "a background job is already running ({}); cancel it or wait for it to finish",
                running.label()
            )
        };
        return iced::Task::none();
    }
    let label = instruction.label();
    let cancellation = instruction.cancellation();
    state.work.job.instruction = Some(instruction.clone());
    state.work.job.generation = state.work.job.generation.saturating_add(1);
    state.work.job.control = match cancellation {
        Cancellation::Watched => Some(CommandControl::new()),
        Cancellation::Unwatched => None,
    };
    state.work.job.is_cancel_requested = false;
    state.work.job.edit_mark = state.edit_sequence;
    state.work.job.status = if matches!(instruction, CommandInstruction::FolderSync(_)) {
        String::new()
    } else {
        format!("{label} …")
    };
    let generation = state.work.job.generation;
    let control = state.work.job.control.clone().unwrap_or_default();
    let request = CommandRequest {
        lane: lanes::ExecutionLane::LongRunningJob,
        generation,
        document,
        controller: None,
        vault,
        instruction,
        control,
    };
    execute_request(state, request)
}

fn dispatch_commit_command(
    state: &mut State,
    instruction: CommandInstruction,
    vault: crate::notes::Vault,
    document: Option<mneme_core::RecordId>,
) -> iced::Task<Message> {
    if let Some(running) = state.work.command.instruction.as_ref() {
        let running_label = running.label();
        if state.work.command.queue.len() >= lanes::MAX_QUEUED_COMMITS {
            state.message = format!(
                "commit queue is full ({} waiting behind {running_label}); wait for a commit to finish",
                state.work.command.queue.len()
            );
            return iced::Task::none();
        }
        let target_document = needs_document(&instruction).then_some(document).flatten();
        let label = instruction.label();
        state.work.command.queue.push_back(lanes::QueuedCommit {
            instruction,
            target_document,
        });
        let waiting = state.work.command.queue.len();
        state.message = format!("queued {label} behind {running_label} ({waiting} waiting)");
        return iced::Task::none();
    }
    let controller = matches!(instruction, CommandInstruction::Document(_))
        .then(|| state.controller.clone())
        .flatten();
    let request = start_commit_command(state, instruction, vault, document, controller);
    execute_request(state, request)
}

/// Pop and dispatch the next FIFO commit once the Commit Lane is idle.
pub(super) fn drain_commit_queue(state: &mut State) -> iced::Task<Message> {
    if state.work.command.instruction.is_some() {
        return iced::Task::none();
    }
    while let Some(queued) = state.work.command.queue.pop_front() {
        let Some(vault) = state.vault.clone() else {
            state.work.command.queue.clear();
            return iced::Task::none();
        };
        let current_document = state
            .controller
            .as_ref()
            .map(|controller| controller.state().document);
        if let Some(expected) = queued.target_document
            && current_document != Some(expected)
        {
            state.message = format!(
                "skipped queued {} because its note is no longer open",
                queued.instruction.label()
            );
            continue;
        }
        if needs_document(&queued.instruction) && current_document.is_none() {
            state.message = format!(
                "skipped queued {} because no note is open",
                queued.instruction.label()
            );
            continue;
        }
        if has_unsaved_graph_import(state, &queued.instruction) {
            state.message = "save or discard the open note's draft before importing".to_owned();
            continue;
        }
        let controller = matches!(queued.instruction, CommandInstruction::Document(_))
            .then(|| state.controller.clone())
            .flatten();
        let request = start_commit_command(
            state,
            queued.instruction,
            vault,
            current_document,
            controller,
        );
        return execute_request(state, request);
    }
    iced::Task::none()
}

fn start_commit_command(
    state: &mut State,
    instruction: CommandInstruction,
    vault: crate::notes::Vault,
    document: Option<mneme_core::RecordId>,
    controller: Option<crate::model::WorkspaceController>,
) -> CommandRequest {
    let label = instruction.label();
    state.work.command.instruction = Some(instruction.clone());
    state.work.command.generation = state.work.command.generation.saturating_add(1);
    state.work.command.control = None;
    state.work.command.is_cancel_requested = false;
    state.work.command.edit_mark = state.edit_sequence;
    state.work.command.status = format!("{label} …");
    CommandRequest {
        lane: lanes::ExecutionLane::SerializedCommit,
        generation: state.work.command.generation,
        document,
        controller,
        vault,
        instruction,
        control: CommandControl::default(),
    }
}

fn execute_request(state: &mut State, request: CommandRequest) -> iced::Task<Message> {
    match state.work.dispatch {
        LoadDispatch::Inline => {
            let result = run_command(request);
            apply_command(state, result)
        }
        LoadDispatch::Background => begin_command_background(request),
    }
}

fn begin_command_background(request: CommandRequest) -> iced::Task<Message> {
    iced::Task::perform(async move { run_command(request) }, |result| {
        Message::CommandFinished {
            result: Delivery::new(result),
        }
    })
}

/// Cancel the highest-priority cancellable work that is running: a background
/// job, export, voice transcription, Datalog preview query, interactive read,
/// or explain why an active single-writer commit cannot stop mid-write.
pub(super) fn cancel_work(state: &mut State) -> iced::Task<Message> {
    if let Some(running) = state.work.job.instruction.as_ref() {
        let label = running.label();
        return cancel_running_job(state, label);
    }
    if state.work.job.is_export_running() {
        return export::cancel_running_export(state);
    }
    if super::editing::voice::is_transcribing(state) {
        return super::editing::voice::update(state, super::editing::voice::Event::Cancel);
    }
    if super::cancel_datalog_query(state) {
        return iced::Task::none();
    }
    if state.work.read_command.cancel() {
        state.message = "cancelled the running read; its result will be discarded".to_owned();
        return iced::Task::none();
    }
    if super::cancel_load(state) {
        return iced::Task::none();
    }
    if let Some(running) = state.work.command.instruction.as_ref() {
        let label = running.label();
        return cancel_running_commit(state, label);
    }
    state.message = "nothing is running to cancel".to_owned();
    iced::Task::none()
}

/// Ask a cancellable job on the Long-Running Job Lane to stop before commit.
fn cancel_running_job(state: &mut State, label: &'static str) -> iced::Task<Message> {
    if state.work.job.is_cancel_requested {
        state.message = format!(
            "{label} is already stopping; another background job can start after it answers"
        );
        return iced::Task::none();
    }
    let Some(control) = state.work.job.control.as_ref() else {
        state.message = format!(
            "cannot cancel {label}: it has no stop point before its writes, so it must finish before another job starts"
        );
        return iced::Task::none();
    };
    if !control.cancel() {
        state.message = format!(
            "cannot cancel {label}: it has started its one commit, so it must finish before another command starts"
        );
        return iced::Task::none();
    }
    state.work.job.is_cancel_requested = true;
    state.work.job.status = format!("stopping {label} …");
    state.message = format!("asked {label} to stop; it keeps the job lane until it answers");
    iced::Task::none()
}

/// Report why an active single-writer commit cannot be preempted mid-write.
fn cancel_running_commit(state: &mut State, label: &'static str) -> iced::Task<Message> {
    state.message = format!(
        "cannot cancel {label}: it has no stop point before its writes, so it must finish before another command starts"
    );
    iced::Task::none()
}
