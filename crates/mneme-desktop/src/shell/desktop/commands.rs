//! Background workspace commands for the desktop shell.
//!
//! A command commits, or changes the workspace, so it never runs on the UI
//! thread while the shell dispatches in `Background` mode. At most one command
//! is in flight: a commit is atomic, so a second command is refused instead of
//! queued (DesktopAudit-10). A command whose long work watches one cancellation
//! request can be stopped before it commits; the slot is released only when the
//! stopped command answers, and a command without a safe stop point runs to its
//! end (workspace-interface: cancellation for long operations).

use super::*;

/// Open the export form for the current note or the whole scope.
pub(super) fn open_export(state: &mut State, kind: ExportKind) -> iced::Task<Message> {
    if state.vault.is_none() {
        state.message = "the vault is not ready to export".to_owned();
        return iced::Task::none();
    }
    if kind != ExportKind::Site && state.controller.is_none() {
        state.message = "open a note before exporting it".to_owned();
        return iced::Task::none();
    }
    state.export_form = Some(ExportForm {
        kind,
        destination: String::new(),
        selection: String::new(),
        message: "Exports read the committed note source in this vault scope.".to_owned(),
        is_running: false,
    });
    iced::widget::operation::focus(super::EXPORT_DESTINATION)
}

/// Run the export after the destination form is submitted.
pub(super) fn start_export(state: &mut State) -> iced::Task<Message> {
    let Some(form) = state.export_form.as_mut() else {
        return iced::Task::none();
    };
    if form.is_running {
        return iced::Task::none();
    }
    if form.destination.trim().is_empty() {
        form.message = "enter a destination directory".to_owned();
        return iced::Task::none();
    }
    let kind = form.kind;
    let destination = std::path::PathBuf::from(form.destination.trim());
    let selection = form.selection.clone();
    let document = match kind {
        ExportKind::NoteHtml | ExportKind::NotePdf => state
            .controller
            .as_ref()
            .map(|controller| controller.state().document),
        ExportKind::Site => None,
    };
    let Some(vault) = state.vault.clone() else {
        form.message = "the vault is no longer available".to_owned();
        return iced::Task::none();
    };
    form.is_running = true;
    form.message = "Reading committed notes and writing the export…".to_owned();
    iced::Task::perform(
        async move { write_export(&vault, kind, document, &selection, &destination) },
        Message::ExportFinished,
    )
}

/// Close the form after success, or keep it open with the refusal reason.
pub(super) fn finish_export(state: &mut State, result: Result<String, String>) {
    match result {
        Ok(message) => {
            state.export_form = None;
            state.message = message;
        }
        Err(error) => {
            if let Some(form) = state.export_form.as_mut() {
                form.is_running = false;
                form.message = error;
            }
        }
    }
}

fn write_export(
    vault: &mneme_desktop::notes::Vault,
    kind: ExportKind,
    document: Option<mneme_core::RecordId>,
    selection_text: &str,
    destination: &std::path::Path,
) -> Result<String, String> {
    let index = vault.index().map_err(|error| error.to_string())?;
    match kind {
        ExportKind::NotePdf => write_pdf(&index, document, destination),
        ExportKind::NoteHtml => {
            let document = document.ok_or_else(|| "no note is open".to_owned())?;
            let documents = mneme_desktop::preview::export::select(
                &index,
                &mneme_desktop::preview::export::Selection::Note(document),
            )?;
            write_html(&index, vault, &documents, destination)
        }
        ExportKind::Site => {
            let selection = site_selection(selection_text);
            let documents = mneme_desktop::preview::export::select(&index, &selection)?;
            if documents.is_empty() {
                return Err("no committed notes match that folder or tag".to_owned());
            }
            write_html(&index, vault, &documents, destination)
        }
    }
}

fn site_selection(value: &str) -> mneme_desktop::preview::export::Selection {
    let value = value.trim();
    if value.starts_with('#') {
        mneme_desktop::preview::export::Selection::Tag(value.to_owned())
    } else {
        mneme_desktop::preview::export::Selection::Folder(value.to_owned())
    }
}

fn write_html(
    index: &mneme_notes::vault::NoteIndex,
    vault: &mneme_desktop::notes::Vault,
    documents: &[mneme_core::RecordId],
    destination: &std::path::Path,
) -> Result<String, String> {
    let (images, unavailable) = load_export_images(index, vault, documents)?;
    let files = mneme_desktop::preview::export::site(index, documents, &images)?;
    write_site_files(destination, &files)?;
    let unavailable = if unavailable == 0 {
        String::new()
    } else {
        format!("; {unavailable} retained image(s) were unavailable and omitted")
    };
    Ok(format!(
        "Exported {} notes as offline HTML to {}{unavailable}",
        documents.len(),
        destination.display()
    ))
}

fn load_export_images(
    index: &mneme_notes::vault::NoteIndex,
    vault: &mneme_desktop::notes::Vault,
    documents: &[mneme_core::RecordId],
) -> Result<(Vec<mneme_desktop::preview::export::ImageAsset>, usize), String> {
    let pins = mneme_desktop::preview::export::image_pins(index, documents)?;
    if pins.is_empty() {
        return Ok((Vec::new(), 0));
    }
    let mut workspace = vault
        .open_workspace_handle()
        .map_err(|error| error.to_string())?;
    let mut images = Vec::with_capacity(pins.len());
    let mut unavailable = 0usize;
    for pin in pins {
        match mneme_doc::images::load(
            &mut workspace,
            &index.key().scope,
            pin,
            Some(index.key().revision),
        ) {
            Ok(image) => images.push(mneme_desktop::preview::export::ImageAsset {
                pin,
                media_type: image.media_type,
                bytes: image.bytes,
            }),
            Err(_) => unavailable = unavailable.saturating_add(1),
        }
    }
    Ok((images, unavailable))
}

fn write_pdf(
    index: &mneme_notes::vault::NoteIndex,
    document: Option<mneme_core::RecordId>,
    destination: &std::path::Path,
) -> Result<String, String> {
    let document = document.ok_or_else(|| "no note is open".to_owned())?;
    let output = mneme_desktop::preview::export::pdf(index, document)?;
    prepare_export_directory(destination)?;
    let path = destination.join(format!("note-{}.pdf", document.to_hex()));
    write_new_file(&path, &output.bytes)?;
    let replacement_count = output
        .replacements
        .iter()
        .map(|(_, count)| *count)
        .fold(0usize, usize::saturating_add);
    let mut notices = Vec::with_capacity(3);
    if replacement_count > 0 {
        let characters = output
            .replacements
            .iter()
            .map(|(character, count)| format!("U+{:04X} ({count})", u32::from(*character)))
            .collect::<Vec<_>>()
            .join(", ");
        notices.push(format!(
            "{replacement_count} character(s) outside WinAnsi replaced with ?: {characters}"
        ));
    }
    if output.omitted_images > 0 {
        notices.push(format!(
            "{} image(s) omitted because the PDF writer does not embed raster images",
            output.omitted_images
        ));
    }
    if output.omitted_audio > 0 {
        notices.push(format!(
            "{} audio memo(s) omitted because a PDF does not carry audio",
            output.omitted_audio
        ));
    }
    if output.omitted_pages > 0 {
        notices.push(format!(
            "{} retained page original(s) named, not embedded",
            output.omitted_pages
        ));
    }
    if output.omitted_ink > 0 {
        notices.push(format!(
            "{} editable ink original(s) named, not flattened or exported",
            output.omitted_ink
        ));
    }
    if output.omitted_views > 0 {
        notices.push(format!(
            "{} dynamic vault view(s) not expanded",
            output.omitted_views
        ));
    }
    let notice = if notices.is_empty() {
        String::new()
    } else {
        format!(" · {}", notices.join("; "))
    };
    Ok(format!("Exported PDF to {}{notice}", path.display()))
}

fn prepare_export_directory(directory: &std::path::Path) -> Result<(), String> {
    match std::fs::symlink_metadata(directory) {
        Ok(metadata) if metadata.file_type().is_dir() => {
            let mut entries = std::fs::read_dir(directory).map_err(|error| error.to_string())?;
            if entries.next().is_some() {
                return Err("choose an empty destination directory".to_owned());
            }
        }
        Ok(_) => {
            return Err("destination must be a directory, not a file or symbolic link".to_owned());
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            std::fs::create_dir_all(directory).map_err(|error| error.to_string())?;
        }
        Err(error) => return Err(error.to_string()),
    }
    Ok(())
}

fn write_site_files(
    destination: &std::path::Path,
    files: &[mneme_desktop::preview::export::SiteFile],
) -> Result<(), String> {
    prepare_export_directory(destination)?;
    for file in files {
        let relative = std::path::Path::new(&file.path);
        if relative.is_absolute()
            || relative.components().any(|part| {
                matches!(
                    part,
                    std::path::Component::ParentDir | std::path::Component::RootDir
                )
            })
        {
            return Err("an export artifact has an unsafe relative path".to_owned());
        }
        write_new_file(&destination.join(relative), &file.bytes)?;
    }
    Ok(())
}

fn write_new_file(path: &std::path::Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    }
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|error| format!("cannot create {}: {error}", path.display()))?;
    std::io::Write::write_all(&mut file, bytes)
        .map_err(|error| format!("cannot write {}: {error}", path.display()))
}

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

    /// Whether this command watches a cancellation request.
    ///
    /// Only the page fetch has a stop point before its first commit: the host
    /// kills and reaps the configured fetcher, so the page is never imported.
    /// Every other instruction commits as one atomic workspace step, imports a
    /// graph or syncs a folder in committed batches, or imports images in
    /// order, so it runs to its end and the shell reports that it cannot stop.
    fn cancellation(&self) -> Cancellation {
        match self {
            CommandInstruction::WebClip { .. } => Cancellation::Watched,
            CommandInstruction::Document(_)
            | CommandInstruction::Note(_)
            | CommandInstruction::FolderSync(_)
            | CommandInstruction::ImageImport { .. } => Cancellation::Unwatched,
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
///
/// The shell keeps the requester and the running command keeps a copy, so a
/// request reaches a worker already in flight. The phase makes the request and
/// the transition to committing one atomic choice: whichever wins, the shell
/// and the command agree on whether the stop can still take effect. Resetting
/// is never needed: each command's control belongs to that dispatch alone.
#[derive(Clone, Default)]
pub(super) struct CommandControl {
    phase: std::sync::Arc<std::sync::atomic::AtomicU8>,
    cancelled: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

impl CommandControl {
    fn new() -> Self {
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

    /// The same request as the bounded worker invocation's control; the worker
    /// has no use for the phase, only for whether it must stop.
    fn invocation(&self) -> mneme_recall::inference::InvocationControl {
        mneme_recall::inference::InvocationControl::from_shared(std::sync::Arc::clone(
            &self.cancelled,
        ))
    }
}

/// The panel that reports a command's outcome, success or failure.
///
/// An outcome is shown beside the control that started the command, so a
/// failed table edit is read in the table panel and not in the header.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Panel {
    /// The header message.
    Header,
    /// The note settings and draft controls.
    Settings,
    /// The table panel.
    Table,
    /// The proposal controls of the claim inspector.
    Proposal,
    /// The image attachment controls beside the note editor.
    Image,
    /// The vault-wide search and replacement review.
    Search,
}

/// Report an image outcome beside the attach form while it is open, and in
/// the header otherwise, so a dropped or pasted image does not open the form.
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
    /// The label the shell shows while this command runs.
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

    /// The panel that reports this command's outcome.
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
pub(super) enum NoteInstruction {
    Create {
        title: String,
        format: mneme_notes::Format,
    },
    CreateFromTemplate {
        title: String,
        format: mneme_notes::Format,
        source: String,
        unknown_variables: Vec<String>,
        is_utc_fallback: bool,
    },
    OpenDaily {
        title: String,
        path: String,
        source: String,
        unknown_variables: Vec<String>,
        is_utc_fallback: bool,
    },
    Rename {
        title: String,
        path: String,
    },
    Archive,
    Restore,
    /// Forget the open note for good.
    Delete,
    /// Set one property of another note, as a board card moved to a lane.
    SetProperty {
        document: mneme_core::RecordId,
        name: String,
        value: String,
    },
    /// Turn one listed unlinked occurrence into a committed wiki link.
    LinkMention {
        target: mneme_core::RecordId,
        occurrence: mneme_notes::linking::mentions::Occurrence,
    },
    /// Toggle one unchanged checklist item in another note.
    ToggleTask {
        document: mneme_core::RecordId,
        task: mneme_notes::editing::tasks::Item,
    },
    /// Bring a note file from outside the vault in as a new note.
    ImportFile(std::path::PathBuf),
    /// Convert a Logseq or Notion folder and commit its report note.
    ImportGraph {
        kind: mneme_notes::vault::imports::SourceKind,
        directory: std::path::PathBuf,
    },
    /// Keep one version of a note, or both, after a file-sync conflict.
    Settle {
        review: Box<mneme_desktop::notes::folder::ConflictReview>,
        resolution: mneme_desktop::notes::folder::Resolution,
    },
    /// Add the workspace to the folder's ignore files.
    IgnoreWorkspace,
    /// Put back the exact committed file without changing the note record.
    RestoreMissing(Box<mneme_desktop::notes::folder::MissingFile>),
    /// Forget a specific missing note after explicit confirmation.
    ForgetMissing(Box<mneme_desktop::notes::folder::MissingFile>),
    /// Build a reviewable literal replacement over matching notes.
    PreviewReplace {
        query: String,
        find: String,
        replacement: String,
    },
    /// Commit a reviewed replacement as one batch revision.
    CommitReplace(std::sync::Arc<mneme_desktop::notes::replace::ReplacementPreview>),
    /// A change the reader decided on: a plugin's edit or import, or a comment.
    Review(ReviewInstruction),
}

/// What the reader decided to commit after reviewing it.
#[derive(Clone, Debug)]
pub(super) enum ReviewInstruction {
    /// Commit an edit a plugin proposed, which the reader accepted.
    AcceptPluginEdit(Box<mneme_desktop::notes::workers::plugins::Proposed>),
    /// Create the notes a plugin import converted, which the reader confirmed.
    ImportCreated {
        title: String,
        created: Vec<mneme_notes::vault::plugins::Created>,
    },
    /// Comment on a note, or reply to one of its open comments.
    Comment {
        document: mneme_core::RecordId,
        text: String,
        reply_to: Option<mneme_core::RecordId>,
    },
    /// Resolve an open comment.
    ResolveComment(mneme_core::RecordId),
    /// Accept or dismiss a comment that waits in the Inbox.
    DecideComment {
        comment: mneme_core::RecordId,
        decision: mneme_notes::linking::comments::Decision,
    },
    /// Correct one segment of a recognized text the Media tab showed.
    CorrectRecognition(mneme_desktop::model::media::SegmentEdit),
    /// Choose an alternative recognized text over the selected one.
    ChooseRecognition {
        capture: mneme_core::SourcePin,
        alternative: mneme_core::SourcePin,
        /// The selection the reader saw.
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
    /// The label the shell shows while this command runs.
    fn label(&self) -> &'static str {
        match self {
            NoteInstruction::Create { .. } => "creating the note",
            NoteInstruction::CreateFromTemplate { .. } => "creating a note from a template",
            NoteInstruction::OpenDaily { .. } => "opening today's note",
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

    /// The panel that reports a failure of this command.
    ///
    /// A success is announced with the note it opens.
    fn panel(&self) -> Panel {
        match self {
            NoteInstruction::Create { .. }
            | NoteInstruction::CreateFromTemplate { .. }
            | NoteInstruction::OpenDaily { .. }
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

/// The command in flight and what applying its result needs.
#[derive(Default)]
pub(super) struct InFlight {
    /// The command that is running. At most one runs at a time.
    pub(super) instruction: Option<CommandInstruction>,
    /// The newest command generation; an older result is discarded.
    pub(super) generation: u64,
    /// Progress of the running command, shown beside the outcome message.
    pub(super) status: String,
    /// The editor edit count when the running command started.
    pub(super) edit_mark: u64,
    /// The running command's cancellation request, when it has a stop point.
    pub(super) control: Option<CommandControl>,
    /// Whether the running command was asked to stop and has not answered.
    pub(super) is_cancel_requested: bool,
}

/// Owned inputs for one command that runs off the UI thread.
pub(super) struct CommandRequest {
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
    /// The open document changed: the shell adopts this controller.
    Document(Box<DocumentCommand>),
    /// The note list changed: the shell loads this document.
    Opened {
        document: mneme_core::RecordId,
        announcement: NoteAnnouncement,
    },
    /// The images committed, in order, up to the first that failed; the note
    /// remains a local unsaved draft.
    ImagesImported {
        imported: Vec<mneme_doc::images::Imported>,
        failure: Option<String>,
    },
    /// A folder vault was compared with its files and brought up to date.
    FolderSynced(Box<mneme_desktop::notes::folder::Report>),
    /// This missing file was written from the retained revision.
    FileRestored(Box<mneme_desktop::notes::folder::MissingFile>),
    /// The note was logically withdrawn; report whether its cleanup settled.
    Deleted(mneme_core::RecordId, String),
    /// Another note's property changed; the message says how.
    PropertySet(String),
    /// One mention in another note was replaced by a committed wiki link.
    NoteUpdated(String),
    /// A task in another note was toggled and the note list needs a reload.
    TaskToggled(String),
    /// The folder's files changed: a conflict was settled, when `settled`
    /// names its copy, or ignore files were written.
    FolderChanged {
        settled: Option<String>,
        message: String,
    },
    DraftInventory(mneme_desktop::model::views::persistence::DraftInventory),
    /// A reviewable set of proposed search replacements.
    ReplacementPreview(Box<mneme_desktop::notes::replace::ReplacementPreview>),
    /// The one revision that committed the reviewed replacement.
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
    /// The property form is left as it is.
    Keep,
    /// A draft reconciliation: the form shows the reconciled document.
    Draft,
    /// The document was reloaded: a dirty form is kept and marked stale.
    Reload,
    /// A property commit: the form is no longer dirty or stale.
    Property,
}

/// A failed command: the message to report, whether the note vanished, and the
/// controller the command mutated (so the shell can adopt its new state).
pub(super) struct CommandFailure {
    pub(super) message: String,
    pub(super) is_unavailable: bool,
    /// The command stopped on its own cancellation request before committing.
    pub(super) is_cancelled: bool,
    pub(super) controller: Option<Box<mneme_desktop::model::WorkspaceController>>,
}

/// One completed command and the generation it belongs to.
pub(super) struct CommandResult {
    pub(super) generation: u64,
    /// The open document the command was dispatched for, when it had one.
    pub(super) subject: Option<mneme_core::RecordId>,
    pub(super) label: &'static str,
    pub(super) outcome: Result<CommandOutcome, CommandFailure>,
}

/// Build the failure a command report carries before it touched a controller.
fn failure(message: String, is_unavailable: bool) -> CommandFailure {
    CommandFailure {
        message,
        is_unavailable,
        is_cancelled: false,
        controller: None,
    }
}

/// The failure a command reports when its own control stopped it before the
/// first commit.
fn cancelled(reason: &str) -> CommandFailure {
    CommandFailure {
        message: reason.to_owned(),
        is_unavailable: false,
        is_cancelled: true,
        controller: None,
    }
}

/// The failure a command reports when it needs an open note and has none.
fn no_note() -> CommandFailure {
    failure("no note is open".to_owned(), false)
}

/// The open document a note command acts on.
fn open_document(
    document: Option<mneme_core::RecordId>,
) -> Result<mneme_core::RecordId, CommandFailure> {
    document.ok_or_else(no_note)
}

/// Report a failed save with its reconciliation hint and the controller state
/// the failure left behind.
fn save_failure(
    controller: mneme_desktop::model::WorkspaceController,
    error: &mneme_desktop::model::UiError,
) -> CommandFailure {
    CommandFailure {
        message: save_failure_message(controller.state(), error),
        is_unavailable: controller.state().unavailable.is_some(),
        is_cancelled: false,
        controller: Some(Box::new(controller)),
    }
}

/// Report a failed document command and the controller state it left behind.
fn command_failure(
    controller: mneme_desktop::model::WorkspaceController,
    error: &mneme_desktop::model::UiError,
) -> CommandFailure {
    CommandFailure {
        message: error.to_string(),
        is_unavailable: controller.state().unavailable.is_some(),
        is_cancelled: false,
        controller: Some(Box::new(controller)),
    }
}

/// Describe a changed controller as the outcome of a commit.
fn changed(
    controller: mneme_desktop::model::WorkspaceController,
    message: String,
    effect: CommitEffect,
) -> CommandOutcome {
    let selection = capture_selection_from(&controller);
    CommandOutcome::Document(Box::new(DocumentCommand {
        controller,
        selection,
        message,
        effect,
    }))
}

/// Describe one applied commit outcome.
fn commit_outcome(
    controller: mneme_desktop::model::WorkspaceController,
    outcome: mneme_desktop::model::views::runtime::UiOutcome,
    effect: CommitEffect,
) -> CommandOutcome {
    changed(
        controller,
        format!(
            "{} at revision {} generation {}",
            outcome.status, outcome.revision, outcome.generation
        ),
        effect,
    )
}

/// Commit the recoverable draft.
fn save_command(
    mut controller: mneme_desktop::model::WorkspaceController,
) -> Result<CommandOutcome, CommandFailure> {
    match controller.apply(mneme_desktop::model::views::runtime::UiIntent::SaveDraft) {
        Ok(Some(outcome)) => Ok(changed(
            controller,
            format!(
                "committed revision {} generation {}; publication {}",
                outcome.revision, outcome.generation, outcome.publication
            ),
            CommitEffect::Keep,
        )),
        Ok(None) => Err(failure("save returned no outcome".to_owned(), false)),
        Err(error) => Err(save_failure(controller, &error)),
    }
}

/// Why the open document is reloaded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum RefreshCause {
    /// The user asked for it.
    Requested,
    /// Revalidation found a newer revision or erasure generation.
    Changed,
}

impl RefreshCause {
    /// The outcome message a completed refresh reports.
    fn report(self) -> &'static str {
        match self {
            RefreshCause::Requested => "reloaded the note",
            RefreshCause::Changed => "updated to the vault's latest revision",
        }
    }
}

/// Reload the open document from the committed state.
fn refresh_command(
    mut controller: mneme_desktop::model::WorkspaceController,
    cause: RefreshCause,
) -> Result<CommandOutcome, CommandFailure> {
    match controller.apply(mneme_desktop::model::views::runtime::UiIntent::Refresh) {
        Ok(_) => Ok(changed(
            controller,
            cause.report().to_owned(),
            CommitEffect::Reload,
        )),
        Err(error) => Err(command_failure(controller, &error)),
    }
}

/// Drop the recoverable draft.
fn discard_command(
    mut controller: mneme_desktop::model::WorkspaceController,
) -> Result<CommandOutcome, CommandFailure> {
    match controller.apply(mneme_desktop::model::views::runtime::UiIntent::DiscardDraft) {
        Ok(_) => Ok(changed(
            controller,
            "draft discarded".to_owned(),
            CommitEffect::Draft,
        )),
        Err(error) => Err(command_failure(controller, &error)),
    }
}

/// Move the draft's base onto the current committed revision.
fn rebase_command(
    mut controller: mneme_desktop::model::WorkspaceController,
) -> Result<CommandOutcome, CommandFailure> {
    match controller.apply(mneme_desktop::model::views::runtime::UiIntent::RebaseDraft) {
        Ok(_) => Ok(changed(
            controller,
            "draft rebased on the current committed revision".to_owned(),
            CommitEffect::Draft,
        )),
        Err(error) => Err(command_failure(controller, &error)),
    }
}

/// Refresh the document revision and safely rebase after an image import.
fn rebase_after_image_import(
    mut controller: mneme_desktop::model::WorkspaceController,
) -> Result<CommandOutcome, CommandFailure> {
    if let Err(error) = controller.refresh() {
        return Err(image_draft_failure(
            command_failure(controller, &error),
            "refreshed",
        ));
    }
    match controller.apply(mneme_desktop::model::views::runtime::UiIntent::RebaseDraft) {
        Ok(_) => Ok(changed(
            controller,
            "image inserted · draft rebased to the current revision · note not saved".to_owned(),
            CommitEffect::Draft,
        )),
        Err(error) => Err(image_draft_failure(
            command_failure(controller, &error),
            "rebased",
        )),
    }
}

/// Report an image-import failure, keeping the imported draft.
fn image_draft_failure(mut failure: CommandFailure, action: &str) -> CommandFailure {
    failure.message = format!(
        "the image is in the unsaved draft, but the draft could not be {action}: {}",
        failure.message
    );
    failure
}

/// Commit the draft as a new note.
fn copy_command(
    mut controller: mneme_desktop::model::WorkspaceController,
) -> Result<CommandOutcome, CommandFailure> {
    match controller.save_draft_as_copy() {
        Ok(document) => Ok(changed(
            controller,
            format!("draft committed as a new note {document}"),
            CommitEffect::Draft,
        )),
        Err(error) => Err(command_failure(controller, &error)),
    }
}

/// Commit one property through its typed control.
fn property_command(
    mut controller: mneme_desktop::model::WorkspaceController,
    selection: mneme_desktop::model::views::entities::Selection,
    name: String,
    value: mneme_core::Value,
) -> Result<CommandOutcome, CommandFailure> {
    let intent = mneme_desktop::model::views::runtime::UiIntent::EditProperty {
        selection,
        name,
        value,
    };
    match controller.apply(intent) {
        Ok(Some(outcome)) => Ok(commit_outcome(controller, outcome, CommitEffect::Property)),
        Ok(None) => Err(failure(
            "property edit returned no outcome".to_owned(),
            false,
        )),
        Err(error) => Err(command_failure(controller, &error)),
    }
}

/// Change or clear the document's bound entity.
fn binding_command(
    mut controller: mneme_desktop::model::WorkspaceController,
    selection: mneme_desktop::model::views::entities::Selection,
    entity: Option<mneme_core::RecordId>,
) -> Result<CommandOutcome, CommandFailure> {
    let intent =
        mneme_desktop::model::views::runtime::UiIntent::ChangeBinding { selection, entity };
    match controller.apply(intent) {
        Ok(Some(outcome)) => Ok(changed(
            controller,
            format!("binding cleared at revision {}", outcome.revision),
            CommitEffect::Keep,
        )),
        Ok(None) => Err(failure("binding returned no outcome".to_owned(), false)),
        Err(error) => Err(command_failure(controller, &error)),
    }
}

/// Commit one authored table cell.
fn cell_command(
    mut controller: mneme_desktop::model::WorkspaceController,
    page: Box<mneme_desktop::model::views::tables::TablePage>,
    row: mneme_core::RecordId,
    column: String,
    value: mneme_core::Value,
) -> Result<CommandOutcome, CommandFailure> {
    match controller.edit_table_cell(&page, row, &column, value) {
        Ok(outcome) => Ok(commit_outcome(controller, outcome, CommitEffect::Keep)),
        Err(error) => Err(command_failure(controller, &error)),
    }
}

/// Decide one proposal through its inspector.
fn proposal_command(
    mut controller: mneme_desktop::model::WorkspaceController,
    inspector: Box<mneme_desktop::model::views::audit::ClaimInspector>,
    rationale: String,
    decision: ProposalDecision,
) -> Result<CommandOutcome, CommandFailure> {
    let result = match decision {
        ProposalDecision::Accept => controller.accept_proposal(&inspector, &rationale),
        ProposalDecision::Reject => controller.reject_proposal(&inspector, &rationale),
    };
    match result {
        Ok(outcome) => Ok(commit_outcome(controller, outcome, CommitEffect::Keep)),
        Err(error) => Err(command_failure(controller, &error)),
    }
}

/// Run one command over the open document's controller.
fn run_document_command(
    mut controller: mneme_desktop::model::WorkspaceController,
    instruction: DocumentInstruction,
) -> Result<CommandOutcome, CommandFailure> {
    match instruction {
        DocumentInstruction::ListDrafts => match controller.available_drafts() {
            Ok(inventory) => Ok(CommandOutcome::DraftInventory(inventory)),
            Err(error) => Err(command_failure(controller, &error)),
        },
        DocumentInstruction::RecoverDraft(candidate) => {
            match controller.recover_draft(&candidate) {
                Ok(()) => Ok(changed(
                    controller,
                    format!(
                        "recovered draft from session {} version {}",
                        candidate.session_id.as_deref().unwrap_or("legacy"),
                        candidate.version
                    ),
                    CommitEffect::Draft,
                )),
                Err(error) => Err(command_failure(controller, &error)),
            }
        }
        DocumentInstruction::SaveDraft => save_command(controller),
        DocumentInstruction::Refresh(cause) => refresh_command(controller, cause),
        DocumentInstruction::DiscardDraft => discard_command(controller),
        DocumentInstruction::RebaseDraft => rebase_command(controller),
        DocumentInstruction::SaveAsCopy => copy_command(controller),
        DocumentInstruction::RebaseAfterImageImport => rebase_after_image_import(controller),
        DocumentInstruction::EditProperty {
            selection,
            name,
            value,
        } => property_command(controller, selection, name, value),
        DocumentInstruction::ChangeBinding { selection, entity } => {
            binding_command(controller, selection, entity)
        }
        DocumentInstruction::EditTableCell {
            page,
            row,
            column,
            value,
        } => cell_command(controller, page, row, column, value),
        DocumentInstruction::DecideProposal {
            inspector,
            rationale,
            decision,
        } => proposal_command(controller, inspector, rationale, decision),
    }
}

/// Forget the open note for good.
fn delete_note_command(
    vault: &mneme_desktop::notes::Vault,
    document: Option<mneme_core::RecordId>,
) -> Result<CommandOutcome, CommandFailure> {
    let document = open_document(document)?;
    vault
        .delete_note(document)
        .map(|outcome| deletion_outcome(document, outcome))
        .map_err(|error| failure(error.to_string(), false))
}

fn deletion_outcome(
    document: mneme_core::RecordId,
    outcome: mneme_retention::Outcome,
) -> CommandOutcome {
    let message = if outcome.physical_cleanup_complete {
        "note deleted: its content and file were forgotten".to_owned()
    } else {
        format!(
            "note forgotten; managed cleanup is incomplete. Retention operation: {}",
            outcome.operation_id
        )
    };
    CommandOutcome::Deleted(document, message)
}

/// Set another note's property, as a board card move does, and say how.
fn set_property_command(
    vault: &mneme_desktop::notes::Vault,
    document: mneme_core::RecordId,
    name: &str,
    value: &str,
) -> Result<CommandOutcome, CommandFailure> {
    vault
        .set_property(document, name, value)
        .map(|title| {
            CommandOutcome::PropertySet(if value.is_empty() {
                format!("cleared {name} of \"{title}\"")
            } else {
                format!("moved \"{title}\" to {name} {value}")
            })
        })
        .map_err(|error| failure(error.to_string(), false))
}

/// Import a note file from outside the vault as a new note and announce it.
fn import_file_command(
    vault: &mneme_desktop::notes::Vault,
    path: &std::path::Path,
) -> Result<CommandOutcome, CommandFailure> {
    vault
        .import_note(path)
        .map(|document| CommandOutcome::Opened {
            document,
            announcement: NoteAnnouncement {
                message: Some(format!("imported {} as a new note", path.display())),
                settings: None,
                suffix: None,
                is_focus_requested: true,
            },
        })
        .map_err(|error| failure(error.to_string(), false))
}

fn web_clip_command(
    vault: &mneme_desktop::notes::Vault,
    url: &str,
    settings: &mneme_desktop::notes::workers::clip::Settings,
    control: &CommandControl,
) -> Result<CommandOutcome, CommandFailure> {
    let clipped = clip_page(url, settings, control)?;
    // The command's last stop point: a stop that wins this transition discards
    // the page, and one that arrives later is refused as uncancellable while
    // this one commit finishes.
    if !control.begin_commit() {
        return Err(cancelled(
            "the page was read but stopped before it was committed",
        ));
    }
    let document = commit_clip(vault, &clipped)?;
    Ok(clip_outcome(&clipped, document))
}

/// Read and convert the page, honouring stops up to the commit point.
fn clip_page(
    url: &str,
    settings: &mneme_desktop::notes::workers::clip::Settings,
    control: &CommandControl,
) -> Result<mneme_desktop::notes::workers::clip::ImportedSource, CommandFailure> {
    let page =
        mneme_desktop::notes::workers::clip::fetch_with(settings, url, &control.invocation())
            .map_err(|error| stop_or_failure(control, error))?;
    let captured = mneme_desktop::notes::workers::clip::captured_now()
        .map_err(|error| stop_or_failure(control, error))?;
    mneme_desktop::notes::workers::clip::import_html(&page.html, &page.final_url, &captured)
        .map_err(|error| stop_or_failure(control, error))
}

/// Commit the clipped page as a note, after its stop point.
fn commit_clip(
    vault: &mneme_desktop::notes::Vault,
    clipped: &mneme_desktop::notes::workers::clip::ImportedSource,
) -> Result<mneme_core::RecordId, CommandFailure> {
    vault
        .create_note_from_source(mneme_desktop::notes::creation::AuthoredNote {
            title: &clipped.title,
            format: mneme_notes::Format::Markdown,
            source: &clipped.source,
        })
        .map_err(|error| failure(error.to_string(), false))
}

/// Announce the committed clip with its retained source.
fn clip_outcome(
    clipped: &mneme_desktop::notes::workers::clip::ImportedSource,
    document: mneme_core::RecordId,
) -> CommandOutcome {
    CommandOutcome::Opened {
        document,
        announcement: NoteAnnouncement {
            message: Some(format!("clipped \"{}\"", clipped.title)),
            settings: None,
            suffix: Some(format!("source {}", clipped.final_url)),
            is_focus_requested: true,
        },
    }
}

/// Report work stopped by its own request as a cancellation, and any other
/// reason as a failure.
fn stop_or_failure(control: &CommandControl, error: String) -> CommandFailure {
    if control.is_cancelled() {
        cancelled("the page was stopped before it was imported")
    } else {
        failure(error, false)
    }
}

/// Create one note and announce it.
fn create_command(
    vault: &mneme_desktop::notes::Vault,
    title: &str,
    format: mneme_notes::Format,
) -> Result<CommandOutcome, CommandFailure> {
    match vault.create_note(title, format) {
        Ok(document) => Ok(CommandOutcome::Opened {
            document,
            announcement: NoteAnnouncement {
                message: Some(format!("created note \"{title}\"")),
                settings: None,
                suffix: None,
                is_focus_requested: true,
            },
        }),
        Err(error) => Err(failure(error.to_string(), false)),
    }
}

struct TemplateNote {
    title: String,
    format: mneme_notes::Format,
    source: String,
    unknown_variables: Vec<String>,
    is_utc_fallback: bool,
}

fn create_from_template_command(
    vault: &mneme_desktop::notes::Vault,
    note: TemplateNote,
) -> Result<CommandOutcome, CommandFailure> {
    vault
        .create_note_from_source(mneme_desktop::notes::creation::AuthoredNote {
            title: &note.title,
            format: note.format,
            source: &note.source,
        })
        .map(|document| CommandOutcome::Opened {
            document,
            announcement: NoteAnnouncement {
                message: Some(format!("created note from template \"{}\"", note.title)),
                settings: None,
                suffix: template_status(&note.unknown_variables, note.is_utc_fallback),
                is_focus_requested: true,
            },
        })
        .map_err(|error| failure(error.to_string(), false))
}

struct DailyNote {
    title: String,
    path: String,
    source: String,
    unknown_variables: Vec<String>,
    is_utc_fallback: bool,
}

fn daily_command(
    vault: &mneme_desktop::notes::Vault,
    note: DailyNote,
) -> Result<CommandOutcome, CommandFailure> {
    let (document, is_created) = vault
        .open_or_create_daily(crate::notes::creation::SourceAtPath {
            title: &note.title,
            path: &note.path,
            text: &note.source,
        })
        .map_err(|error| failure(error.to_string(), false))?;
    Ok(daily_outcome(&note, document, is_created))
}

/// Announce today's note with the template details that created it.
fn daily_outcome(
    note: &DailyNote,
    document: mneme_core::RecordId,
    is_created: bool,
) -> CommandOutcome {
    let message = daily_message(note, is_created);
    let unknown = if is_created {
        note.unknown_variables.as_slice()
    } else {
        &[]
    };
    CommandOutcome::Opened {
        document,
        announcement: NoteAnnouncement {
            message: Some(message),
            settings: None,
            suffix: template_status(unknown, note.is_utc_fallback),
            is_focus_requested: true,
        },
    }
}

/// Say whether today's note was created or merely opened.
fn daily_message(note: &DailyNote, is_created: bool) -> String {
    if is_created {
        format!("created today's note · {}", note.path)
    } else {
        format!("opened today's note · {}", note.path)
    }
}

fn template_status(unknown_variables: &[String], is_utc_fallback: bool) -> Option<String> {
    let mut details = Vec::with_capacity(2);
    if !unknown_variables.is_empty() {
        details.push(format!(
            "unknown template variables left as written: {}",
            unknown_variables.join(", ")
        ));
    }
    if is_utc_fallback {
        details.push("local time zone unavailable; using UTC".to_owned());
    }
    (!details.is_empty()).then(|| details.join(" · "))
}

/// Announce one renamed, archived or restored note.
fn move_command(
    document: mneme_core::RecordId,
    label: &'static str,
    result: Result<mneme_desktop::notes::creation::NoteChange, mneme_desktop::model::UiError>,
) -> Result<CommandOutcome, CommandFailure> {
    match result {
        Ok(change) => Ok(CommandOutcome::Opened {
            document,
            announcement: NoteAnnouncement {
                message: Some(match change.relinked {
                    0 => format!(
                        "note {label} · {} · revision {}",
                        change.path, change.revision
                    ),
                    1 => format!(
                        "note {label} · {} · revision {} · links updated in 1 note",
                        change.path, change.revision
                    ),
                    count => format!(
                        "note {label} · {} · revision {} · links updated in {count} notes",
                        change.path, change.revision
                    ),
                }),
                settings: Some(format!("{} · {}", change.title, change.path)),
                suffix: None,
                is_focus_requested: true,
            },
        }),
        Err(error) => Err(failure(error.to_string(), false)),
    }
}

/// Toggle one task through the note-list command path.
fn toggle_task_command(
    vault: &mneme_desktop::notes::Vault,
    document: mneme_core::RecordId,
    task: mneme_notes::editing::tasks::Item,
) -> Result<CommandOutcome, CommandFailure> {
    let action = if task.is_done {
        "reopened"
    } else {
        "completed"
    };
    vault
        .toggle_task(document, &task)
        .map(|title| CommandOutcome::TaskToggled(format!("{action} a task in \"{title}\"")))
        .map_err(|error| failure(error.to_string(), false))
}

/// Run one note-list command through the vault.
fn import_graph_command(
    vault: &mneme_desktop::notes::Vault,
    kind: mneme_notes::vault::imports::SourceKind,
    directory: &std::path::Path,
) -> Result<CommandOutcome, CommandFailure> {
    vault
        .ingest_graph(kind, directory)
        .map(|document| CommandOutcome::Opened {
            document,
            announcement: NoteAnnouncement {
                message: Some(format!(
                    "{} import finished; the report note lists converted, preserved and omitted items",
                    kind.label()
                )),
                settings: None,
                suffix: None,
                is_focus_requested: true,
            },
        })
        .map_err(|error| failure(error.to_string(), false))
}

fn preview_replace_command(
    vault: &mneme_desktop::notes::Vault,
    request: mneme_desktop::notes::replace::PreviewRequest<'_>,
) -> Result<CommandOutcome, CommandFailure> {
    vault
        .preview_replace(request)
        .map(|preview| CommandOutcome::ReplacementPreview(Box::new(preview)))
        .map_err(|error| failure(error.to_string(), false))
}

fn commit_replace_command(
    vault: &mneme_desktop::notes::Vault,
    preview: std::sync::Arc<mneme_desktop::notes::replace::ReplacementPreview>,
) -> Result<CommandOutcome, CommandFailure> {
    let documents = preview.sources.len();
    vault
        .commit_replace(&preview)
        .map(|revision| CommandOutcome::Replaced {
            documents,
            revision,
        })
        .map_err(|error| failure(error.to_string(), false))
}

fn run_note_command(
    vault: &mneme_desktop::notes::Vault,
    document: Option<mneme_core::RecordId>,
    instruction: NoteInstruction,
) -> Result<CommandOutcome, CommandFailure> {
    match instruction {
        NoteInstruction::Create { title, format } => create_command(vault, &title, format),
        NoteInstruction::CreateFromTemplate {
            title,
            format,
            source,
            unknown_variables,
            is_utc_fallback,
        } => create_from_template_command(
            vault,
            TemplateNote {
                title,
                format,
                source,
                unknown_variables,
                is_utc_fallback,
            },
        ),
        NoteInstruction::OpenDaily {
            title,
            path,
            source,
            unknown_variables,
            is_utc_fallback,
        } => daily_command(
            vault,
            DailyNote {
                title,
                path,
                source,
                unknown_variables,
                is_utc_fallback,
            },
        ),
        NoteInstruction::Rename { title, path } => rename_note_command(
            vault,
            document,
            mneme_desktop::notes::creation::RenameRequest {
                title: &title,
                path: &path,
            },
        ),
        NoteInstruction::Archive => archive_note_command(vault, document),
        NoteInstruction::Restore => restore_note_command(vault, document),
        NoteInstruction::Delete => delete_note_command(vault, document),
        NoteInstruction::SetProperty {
            document,
            name,
            value,
        } => set_property_command(vault, document, &name, &value),
        NoteInstruction::LinkMention { target, occurrence } => vault
            .link_mention(target, &occurrence)
            .map(CommandOutcome::NoteUpdated)
            .map_err(|error| failure(error.to_string(), false)),
        NoteInstruction::ToggleTask { document, task } => {
            toggle_task_command(vault, document, task)
        }
        NoteInstruction::ImportFile(path) => import_file_command(vault, &path),
        NoteInstruction::ImportGraph { kind, directory } => {
            import_graph_command(vault, kind, &directory)
        }
        NoteInstruction::Settle { review, resolution } => {
            settle_command(vault, &review, resolution)
        }
        NoteInstruction::IgnoreWorkspace => ignore_workspace_command(vault),
        NoteInstruction::RestoreMissing(file) => restore_missing_command(vault, file),
        NoteInstruction::ForgetMissing(file) => forget_missing_command(vault, &file),
        NoteInstruction::PreviewReplace {
            query,
            find,
            replacement,
        } => preview_replace_command(
            vault,
            mneme_desktop::notes::replace::PreviewRequest {
                query: &query,
                find: &find,
                replacement: &replacement,
            },
        ),
        NoteInstruction::CommitReplace(preview) => commit_replace_command(vault, preview),
        NoteInstruction::Review(review) => review_command(vault, review),
    }
}

fn restore_missing_command(
    vault: &mneme_desktop::notes::Vault,
    file: Box<mneme_desktop::notes::folder::MissingFile>,
) -> Result<CommandOutcome, CommandFailure> {
    vault
        .restore_missing_file(&file)
        .map(|()| CommandOutcome::FileRestored(file))
        .map_err(|error| failure(error.to_string(), false))
}

fn forget_missing_command(
    vault: &mneme_desktop::notes::Vault,
    file: &mneme_desktop::notes::folder::MissingFile,
) -> Result<CommandOutcome, CommandFailure> {
    vault
        .forget_missing_file(file)
        .map(|outcome| deletion_outcome(file.document(), outcome))
        .map_err(|error| failure(error.to_string(), false))
}

/// Commit what the reader decided on.
fn review_command(
    vault: &mneme_desktop::notes::Vault,
    review: ReviewInstruction,
) -> Result<CommandOutcome, CommandFailure> {
    let committed = match review {
        ReviewInstruction::AcceptPluginEdit(proposed) => {
            return accept_plugin_edit(vault, &proposed);
        }
        ReviewInstruction::ImportCreated { title, created } => {
            return imported(vault, &title, &created);
        }
        ReviewInstruction::Comment {
            document,
            text,
            reply_to,
        } => vault.add_comment(document, &text, reply_to),
        ReviewInstruction::ResolveComment(comment) => vault.resolve_comment(comment),
        ReviewInstruction::DecideComment { comment, decision } => {
            vault.decide_comment(comment, decision)
        }
        ReviewInstruction::CorrectRecognition(edit) => vault.correct_recognized_segment(&edit),
        ReviewInstruction::ChooseRecognition {
            capture,
            alternative,
            selected,
        } => vault.choose_recognized_text(capture, alternative, &selected),
    };
    committed
        .map(CommandOutcome::NoteUpdated)
        .map_err(|error| failure(error.to_string(), false))
}

/// Commit an edit a plugin proposed, which the reader accepted.
fn accept_plugin_edit(
    vault: &mneme_desktop::notes::Vault,
    proposed: &mneme_desktop::notes::workers::plugins::Proposed,
) -> Result<CommandOutcome, CommandFailure> {
    vault
        .accept_proposed(proposed)
        .map(CommandOutcome::NoteUpdated)
        .map_err(|error| failure(error.to_string(), false))
}

/// Create the confirmed notes of a plugin import and say what happened.
fn imported(
    vault: &mneme_desktop::notes::Vault,
    title: &str,
    created: &[mneme_notes::vault::plugins::Created],
) -> Result<CommandOutcome, CommandFailure> {
    let (committed, failed) = vault.commit_created(created);
    let failures: Vec<String> = failed
        .iter()
        .map(|(path, reason)| format!("{path}: {reason}"))
        .collect();
    Ok(CommandOutcome::NoteUpdated(if failures.is_empty() {
        format!(
            "{title} imported {}",
            plugins::counted(committed.len(), "note", "notes")
        )
    } else {
        format!(
            "{title} imported {}; {} failed: {}",
            plugins::counted(committed.len(), "note", "notes"),
            failures.len(),
            failures.join("; ")
        )
    }))
}

fn rename_note_command(
    vault: &mneme_desktop::notes::Vault,
    document: Option<mneme_core::RecordId>,
    request: mneme_desktop::notes::creation::RenameRequest<'_>,
) -> Result<CommandOutcome, CommandFailure> {
    let document = open_document(document)?;
    move_command(document, "renamed", vault.rename_note(document, request))
}

fn archive_note_command(
    vault: &mneme_desktop::notes::Vault,
    document: Option<mneme_core::RecordId>,
) -> Result<CommandOutcome, CommandFailure> {
    let document = open_document(document)?;
    move_command(document, "archived", vault.archive_note(document))
}

fn restore_note_command(
    vault: &mneme_desktop::notes::Vault,
    document: Option<mneme_core::RecordId>,
) -> Result<CommandOutcome, CommandFailure> {
    let document = open_document(document)?;
    move_command(document, "restored", vault.restore_note(document))
}

fn settle_command(
    vault: &mneme_desktop::notes::Vault,
    review: &mneme_desktop::notes::folder::ConflictReview,
    resolution: mneme_desktop::notes::folder::Resolution,
) -> Result<CommandOutcome, CommandFailure> {
    vault
        .settle_conflict(review, resolution)
        .map(|message| CommandOutcome::FolderChanged {
            settled: Some(review.copy().to_owned()),
            message,
        })
        .map_err(|error| failure(error.to_string(), false))
}

fn ignore_workspace_command(
    vault: &mneme_desktop::notes::Vault,
) -> Result<CommandOutcome, CommandFailure> {
    vault
        .ignore_workspace()
        .map(|written| CommandOutcome::FolderChanged {
            settled: None,
            message: if written.is_empty() {
                "the workspace has rules in .gitignore and .stignore".to_owned()
            } else {
                format!(
                    "added the workspace ignore rule to {}",
                    written.join(" and ")
                )
            },
        })
        .map_err(|error| failure(error.to_string(), false))
}

/// Import images in order, each committed on the revision the previous one
/// left, stopping at the first that fails.
fn import_images_command(
    vault: &mneme_desktop::notes::Vault,
    images: Vec<ImageSource>,
    scope: mneme_core::ScopeId,
    base: mneme_core::WorkspaceRevisionId,
    key: String,
) -> Result<CommandOutcome, CommandFailure> {
    let mut workspace = vault
        .open_workspace_handle()
        .map_err(|error| failure(error.to_string(), false))?;
    let mut imported = Vec::with_capacity(images.len());
    let mut revision = base;
    for (index, image) in images.into_iter().enumerate() {
        let bytes = match image.origin {
            ImageOrigin::File(path) => mneme_doc::images::read_file(&path)
                .map_err(|error| format!("{}: {error}", path.display())),
            ImageOrigin::Bytes(bytes) => Ok(bytes),
        };
        let result = bytes.and_then(|bytes| {
            mneme_doc::images::import(
                &mut workspace,
                mneme_doc::images::ImportRequest {
                    actor: DESKTOP_ACTOR.to_owned(),
                    scope: scope.clone(),
                    base: revision,
                    key: format!("{key}-{index}"),
                },
                &bytes,
            )
            .map_err(|error| error.to_string())
        });
        match result {
            Ok(image) => {
                revision = image.workspace_revision;
                imported.push(image);
            }
            Err(reason) => {
                if imported.is_empty() {
                    return Err(failure(reason, false));
                }
                return Ok(CommandOutcome::ImagesImported {
                    imported,
                    failure: Some(reason),
                });
            }
        }
    }
    Ok(CommandOutcome::ImagesImported {
        imported,
        failure: None,
    })
}

/// Run one command. This opens workspace handles and commits, so it never runs
/// on the UI thread.
pub(super) fn run_command(mut request: CommandRequest) -> CommandResult {
    let label = request.instruction.label();
    let subject = request.document;
    let generation = request.generation;
    let control = request.control;
    let instruction = request.instruction;
    let outcome = match instruction {
        CommandInstruction::Document(instruction) => match request.controller.take() {
            Some(controller) => run_document_command(controller, instruction),
            None => Err(no_note()),
        },
        CommandInstruction::Note(instruction) => {
            run_note_command(&request.vault, subject, instruction)
        }
        CommandInstruction::FolderSync(scan) => request
            .vault
            .sync_folder(&scan)
            .map(|report| CommandOutcome::FolderSynced(Box::new(report)))
            .map_err(|error| failure(error.to_string(), false)),
        CommandInstruction::ImageImport {
            images,
            scope,
            base,
            key,
        } => import_images_command(&request.vault, images, scope, base, key),
        CommandInstruction::WebClip { url, settings } => {
            web_clip_command(&request.vault, &url, &settings, &control)
        }
    };
    CommandResult {
        generation,
        subject,
        label,
        outcome,
    }
}

/// Dispatch one command, in the background or inline.
fn has_unsaved_graph_import(state: &State, instruction: &CommandInstruction) -> bool {
    matches!(
        instruction,
        CommandInstruction::Note(NoteInstruction::ImportGraph { .. })
    ) && state
        .controller
        .as_ref()
        .is_some_and(|controller| controller.state().draft.is_some())
}

pub(super) fn begin_command(
    state: &mut State,
    instruction: CommandInstruction,
) -> iced::Task<Message> {
    if state.research.busy {
        state.message =
            "a research workspace command is running; nothing else was dispatched".to_owned();
        return iced::Task::none();
    }
    if super::direction::is_busy(state) {
        state.message =
            "wait for the project-direction operation before another workspace command".to_owned();
        return iced::Task::none();
    }
    if let Some(running) = state.work.command.instruction.as_ref() {
        state.message = if state.work.command.is_cancel_requested {
            format!(
                "{} is stopping; another command can start after it answers",
                running.label()
            )
        } else {
            format!(
                "a command is already running ({}); it must finish before another starts",
                running.label()
            )
        };
        return iced::Task::none();
    }
    let Some(vault) = state.vault.clone() else {
        state.message = "no workspace is open".to_owned();
        return iced::Task::none();
    };
    let document = if matches!(instruction, CommandInstruction::WebClip { .. }) {
        None
    } else {
        state
            .controller
            .as_ref()
            .map(|controller| controller.state().document)
    };
    if has_unsaved_graph_import(state, &instruction) {
        state.message = "save or discard the open note's draft before importing".to_owned();
        return iced::Task::none();
    }
    let is_document = matches!(instruction, CommandInstruction::Document(_));
    let needs_document =
        is_document || matches!(instruction, CommandInstruction::ImageImport { .. });
    let controller = if is_document {
        state.controller.clone()
    } else {
        None
    };
    if needs_document && document.is_none() {
        let message = "no note is open".to_owned();
        if matches!(instruction, CommandInstruction::ImageImport { .. }) {
            report_image(state, message);
        } else {
            state.message = message;
        }
        return iced::Task::none();
    }
    let request = start_command(state, instruction, vault, document, controller);
    match state.work.dispatch {
        LoadDispatch::Inline => {
            let result = run_command(request);
            apply_command(state, result)
        }
        LoadDispatch::Background => begin_command_background(request),
    }
}

/// Record the instruction as the running command and build its request.
fn start_command(
    state: &mut State,
    instruction: CommandInstruction,
    vault: crate::notes::Vault,
    document: Option<mneme_core::RecordId>,
    controller: Option<crate::model::WorkspaceController>,
) -> CommandRequest {
    let label = instruction.label();
    let cancellation = instruction.cancellation();
    state.work.command.instruction = Some(instruction.clone());
    state.work.command.generation = state.work.command.generation.saturating_add(1);
    state.work.command.control = match cancellation {
        Cancellation::Watched => Some(CommandControl::new()),
        Cancellation::Unwatched => None,
    };
    state.work.command.is_cancel_requested = false;
    let generation = state.work.command.generation;
    let control = state.work.command.control.clone().unwrap_or_default();
    state.work.command.edit_mark = state.edit_sequence;
    // The periodic folder sync runs quietly; its result is reported only when
    // it imported or found something.
    state.work.command.status = if matches!(instruction, CommandInstruction::FolderSync(_)) {
        String::new()
    } else {
        format!("{label} …")
    };
    CommandRequest {
        generation,
        document,
        controller,
        vault,
        instruction,
        control,
    }
}

fn begin_command_background(request: CommandRequest) -> iced::Task<Message> {
    iced::Task::perform(async move { run_command(request) }, |result| {
        Message::CommandFinished {
            result: Delivery::new(result),
        }
    })
}

/// Cancel the work that is running: a command with a stop point, a
/// transcription, or the newest note load.
///
/// A command's slot stays locked until the stopped command answers, so a late
/// result from abandoned work can never overlap the next command. A command
/// past its stop point, or without one, is named and left to finish.
pub(super) fn cancel_work(state: &mut State) -> iced::Task<Message> {
    if let Some(running) = state.work.command.instruction.as_ref() {
        let label = running.label();
        return cancel_running_command(state, label);
    }
    if super::editing::voice::is_transcribing(state) {
        return super::editing::voice::update(state, super::editing::voice::Event::Cancel);
    }
    if super::cancel_load(state) {
        return iced::Task::none();
    }
    state.message = "nothing is running to cancel".to_owned();
    iced::Task::none()
}

/// Ask the running command to stop, or say why it must finish first.
fn cancel_running_command(state: &mut State, label: &'static str) -> iced::Task<Message> {
    if state.work.command.is_cancel_requested {
        state.message =
            format!("{label} is already stopping; another command can start after it answers");
        return iced::Task::none();
    }
    let Some(control) = state.work.command.control.as_ref() else {
        state.message = format!(
            "cannot cancel {label}: it has no stop point before its writes, so it must finish before another command starts"
        );
        return iced::Task::none();
    };
    if !control.cancel() {
        // The stop lost the atomic choice with the command's transition to
        // committing: that one commit is under way and is never aborted.
        state.message = format!(
            "cannot cancel {label}: it has started its one commit, so it must finish before another command starts"
        );
        return iced::Task::none();
    }
    state.work.command.is_cancel_requested = true;
    state.work.command.status = format!("stopping {label} …");
    state.message = format!("asked {label} to stop; it keeps the workspace until it answers");
    iced::Task::none()
}

/// Whether another note was opened since the command was dispatched.
fn has_moved_note(state: &State, subject: Option<mneme_core::RecordId>) -> bool {
    let Some(subject) = subject else {
        return false;
    };
    !state
        .controller
        .as_ref()
        .is_some_and(|controller| controller.state().document == subject)
}

/// Report when a command result belongs to a note the window has left.
fn should_report_moved_note(
    state: &mut State,
    is_moved: bool,
    label: &str,
    subject: Option<mneme_core::RecordId>,
    failure: Option<&str>,
) -> bool {
    if !is_moved {
        return false;
    }
    report_other_note(state, label, subject, failure);
    true
}

/// Keep text typed while a command ran as a draft over the new revision.
///
/// The decision is the edit counter, not a text comparison: text typed and
/// typed back to the same bytes is still the user's edit (DesktopAudit-11).
fn keep_typed_edit(state: &mut State, edit_mark: u64) {
    if state.edit_sequence == edit_mark {
        let Some(controller) = state.controller.as_ref() else {
            return;
        };
        let draft = controller.draft_source().to_owned();
        replace_editor_text(&mut state.editor, &draft);
        return;
    }
    // Persisting the edited note's own draft is the one storage write the UI
    // thread keeps: it is bounded by that note, not by workspace size.
    let text = state.editor.text();
    let outcome = state
        .controller
        .as_mut()
        .map(|controller| controller.set_draft(text.as_str()));
    match outcome {
        Some(Ok(())) => {}
        Some(Err(error)) => {
            state.message = format!("the text typed during the command was not kept: {error}");
        }
        None => {}
    }
}

/// Apply the form changes a completed document command leaves in the shell.
fn apply_effect(
    state: &mut State,
    effect: CommitEffect,
    selection: &Result<mneme_desktop::model::views::entities::Selection, String>,
) {
    match effect {
        CommitEffect::Keep => {}
        CommitEffect::Property => {
            state.property_dirty = false;
            state.property_stale = false;
            if let Ok(selection) = selection {
                state.property_selection = Some(selection.clone());
            }
        }
        CommitEffect::Draft => state.load_property_form_from(selection.clone()),
        CommitEffect::Reload => apply_reloaded_form(state, selection.clone()),
    }
}

/// Report a command result that belongs to a note the window left.
fn report_other_note(
    state: &mut State,
    label: &str,
    subject: Option<mneme_core::RecordId>,
    failure: Option<&str>,
) {
    let subject = subject
        .map(|document| document.to_hex())
        .unwrap_or_else(|| "another note".to_owned());
    state.message = match failure {
        Some(error) => format!(
            "{label} failed for {subject}, which is no longer open: {error}; the open note was not changed"
        ),
        None => format!(
            "{label} finished for {subject}, which is no longer open; the open note was not changed"
        ),
    };
}

/// The form and report a reloaded document leaves in the shell.
fn apply_reloaded_form(
    state: &mut State,
    selection: Result<mneme_desktop::model::views::entities::Selection, String>,
) {
    if state.property_dirty {
        // The form holds text the user typed; reloading it would silently
        // replace that input, so keep it and mark the form stale instead
        // (DesktopAudit-2, DesktopAudit-4).
        state.property_stale = true;
        state.settings_message =
            "the document changed while the property form was edited; review it and reopen the note before committing"
                .to_owned();
        return;
    }
    state.property_stale = false;
    state.load_property_form_from(selection);
}

/// Apply the controller a successful document command returned and report its
/// outcome in `panel`.
fn apply_document_command(
    state: &mut State,
    command: DocumentCommand,
    panel: Panel,
) -> iced::Task<Message> {
    let DocumentCommand {
        controller,
        selection,
        message,
        effect,
    } = command;
    let edit_mark = state.work.command.edit_mark;
    adopt_controller(state, controller);
    apply_effect(state, effect, &selection);
    report(state, panel, message);
    if panel == Panel::Proposal {
        navigation::after_decision(state);
    }
    keep_typed_edit(state, edit_mark);
    refresh_after_mutation(state)
}

/// Clear the new-note field when it still holds the title that was created.
///
/// Text typed into the field while the command ran is the next title and
/// stays.
fn clear_created_title(state: &mut State, finished: Option<&CommandInstruction>) {
    let Some(CommandInstruction::Note(NoteInstruction::Create { title, .. })) = finished else {
        return;
    };
    if state.new_note_title.trim() == title.as_str() {
        state.new_note_title.clear();
    }
}

/// The line imported images go after: the caret's line, or the note's last
/// line when the rendered view has no part open.
fn image_line(state: &State) -> usize {
    let is_reading =
        state.editing.writing == editing::Writing::Rendered && state.editing.active_part.is_none();
    if is_reading {
        state.editor.line_count().saturating_sub(1)
    } else {
        state.editor.cursor().position.line
    }
}

pub(super) fn insert_template(
    state: &mut State,
    body: &str,
    unknown_variables: &[String],
    is_utc_fallback: bool,
) -> iced::Task<Message> {
    if state.controller.is_none() {
        state.message = "open a note to insert a template".to_owned();
        return iced::Task::none();
    }
    if body.is_empty() {
        state.message = "the template has no body to insert".to_owned();
        return iced::Task::none();
    }
    let current = state.editor.text();
    let format = open_note_format(state);
    let (source, caret) = match state.editing.writing {
        editing::Writing::Rendered => {
            let (source, line) = mneme_notes::editing::outline::insert_part(
                &current,
                format,
                image_line(state),
                body,
            );
            (source, mneme_notes::editing::Caret { line, column: 0 })
        }
        editing::Writing::Source => {
            let cursor = state.editor.cursor().position;
            let offset = source_offset(&current, cursor);
            let mut source = String::with_capacity(current.len().saturating_add(body.len()));
            source.push_str(current.get(..offset).unwrap_or_default());
            source.push_str(body);
            source.push_str(current.get(offset..).unwrap_or_default());
            let caret = caret_after(&source, offset.saturating_add(body.len()));
            (source, caret)
        }
    };
    if state.editing.writing == editing::Writing::Rendered {
        editing::leave_part(state);
    }
    let persisted = editing::replace_source(state, &source, caret);
    state.append_message("template inserted");
    if !unknown_variables.is_empty() {
        state.append_message(&format!(
            "unknown template variables left as written: {}",
            unknown_variables.join(", ")
        ));
    }
    if is_utc_fallback {
        state.append_message("local time zone unavailable; using UTC");
    }
    persisted
}

fn source_offset(source: &str, position: iced::widget::text_editor::Position) -> usize {
    let line_start = source
        .split_inclusive('\n')
        .take(position.line)
        .fold(0_usize, |offset, line| offset.saturating_add(line.len()))
        .min(source.len());
    let line = source
        .get(line_start..)
        .unwrap_or_default()
        .split('\n')
        .next()
        .unwrap_or_default();
    let column = line
        .char_indices()
        .nth(position.column)
        .map_or(line.len(), |(offset, _)| offset);
    line_start.saturating_add(column).min(source.len())
}

fn caret_after(source: &str, offset: usize) -> mneme_notes::editing::Caret {
    let prefix = source.get(..offset.min(source.len())).unwrap_or_default();
    let line = prefix.bytes().filter(|byte| *byte == b'\n').count();
    let column = prefix
        .rsplit('\n')
        .next()
        .map_or(0, |line| line.chars().count());
    mneme_notes::editing::Caret { line, column }
}

/// The image macro line of each committed image in `format`, with its caption.
fn image_lines(
    format: mneme_notes::Format,
    imported: &[mneme_doc::images::Imported],
    images: &[ImageSource],
) -> Result<Vec<String>, String> {
    imported
        .iter()
        .zip(images)
        .map(|(image, source)| {
            let caption = mneme_doc::images::encode_caption(&source.caption).map_err(|error| {
                format!(
                    "image imported at revision {}; note not saved and no macro inserted: {error}",
                    image.workspace_revision
                )
            })?;
            let target = mneme_doc::images::target(image.pin);
            Ok(match format {
                mneme_notes::Format::AsciiDoc => format!("image::{target}[{caption}]"),
                mneme_notes::Format::Markdown => format!("![{caption}]({target})"),
            })
        })
        .collect()
}

/// Add committed images to the open note as one undoable edit of the current
/// editor text, rather than the stale command snapshot, so typing during the
/// import is kept: a part of their own after the part that holds the caret.
/// The note stays an unsaved draft rebased on the images' revision.
fn apply_image_import(
    state: &mut State,
    imported: &[mneme_doc::images::Imported],
    failure: Option<String>,
    finished: Option<&CommandInstruction>,
) -> iced::Task<Message> {
    let Some(CommandInstruction::ImageImport { images, .. }) = finished else {
        report_image(state, "image imported; the note remains unsaved".to_owned());
        return iced::Task::none();
    };
    let format = open_note_format(state);
    let lines = match image_lines(format, imported, images) {
        Ok(lines) => lines,
        Err(message) => {
            report_image(state, message);
            return iced::Task::none();
        }
    };
    let Some(last) = imported.last() else {
        report_image(state, "no image was imported".to_owned());
        return iced::Task::none();
    };
    if state.controller.is_none() {
        report_image(
            state,
            "image imported, but no note is open; the note was not changed".to_owned(),
        );
        return iced::Task::none();
    }
    let current = state.editor.text();
    let (source, line) = mneme_notes::editing::outline::insert_part(
        &current,
        format,
        image_line(state),
        &lines.join("\n\n"),
    );
    editing::leave_part(state);
    let persisted = editing::replace_source(
        state,
        &source,
        mneme_notes::editing::Caret { line, column: 0 },
    );
    let attached = match imported.len() {
        1 => "image".to_owned(),
        count => format!("{count} images"),
    };
    report_image(
        state,
        match failure {
            None => format!(
                "{attached} imported at revision {}; added to the unsaved note draft",
                last.workspace_revision
            ),
            Some(reason) => format!(
                "{attached} imported at revision {} and added to the unsaved note draft; the next one failed: {reason}",
                last.workspace_revision
            ),
        },
    );
    let rebase = begin_command(
        state,
        CommandInstruction::Document(DocumentInstruction::RebaseAfterImageImport),
    );
    iced::Task::batch([persisted, rebase])
}

/// Apply the state a failed document command left behind.
///
/// `finished` is the command that failed. A failed refresh means the current
/// state could not be established, so nothing derived from the earlier state
/// may stay on screen; the note itself stays unless it became unavailable.
///
/// Returns whether the panels must be read again: the command failed, but its
/// controller reached another erasure generation and the cleared panes can be
/// rebuilt from it.
fn apply_failure_state(
    state: &mut State,
    failure: &mut CommandFailure,
    finished: Option<&CommandInstruction>,
) -> bool {
    let is_generation_changed = match failure.controller.take() {
        Some(controller) => adopt_controller(state, *controller),
        None => false,
    };
    let is_refresh = matches!(
        finished,
        Some(CommandInstruction::Document(DocumentInstruction::Refresh(
            _
        )))
    );
    if failure.is_unavailable {
        // The open note became suppressed: its source, and every panel derived
        // from it, may not stay on screen.
        state.editor = iced::widget::text_editor::Content::new();
    } else {
        // The failure kept the recoverable draft; the user's own typing since
        // the command started still wins over it.
        let edit_mark = state.work.command.edit_mark;
        keep_typed_edit(state, edit_mark);
    }
    if is_refresh {
        invalidate_content_caches(state, "refresh failed");
        return false;
    }
    if failure.is_unavailable {
        invalidate_content_caches(state, "the open note became unavailable");
        return false;
    }
    is_generation_changed
}

/// Keep a folder sync's walk, show what it found, and reload the note list
/// when it imported notes.
fn apply_folder_sync(
    state: &mut State,
    report: mneme_desktop::notes::folder::Report,
) -> iced::Task<Message> {
    let has_imported = report.added > 0 || report.changed > 0;
    if let Some(summary) = apply_folder_report(state, Ok(report)) {
        state.folder_status = summary;
    }
    if has_imported {
        return reads::begin_read(state, reads::ReadKind::Notes, None);
    }
    iced::Task::none()
}

/// Apply one completed command, unless a newer command superseded it.
pub(super) fn apply_command(state: &mut State, result: CommandResult) -> iced::Task<Message> {
    // Check the generation before taking anything: a result from a command the
    // shell already replaced must not take or clear the newer command's slot.
    if result.generation != state.work.command.generation {
        state.message = format!(
            "{} finished after a newer command; its result was discarded",
            result.label
        );
        return super::start_queued_images(state);
    }
    let finished = state.work.command.instruction.take();
    state.work.command.status.clear();
    state.work.command.control = None;
    state.work.command.is_cancel_requested = false;
    if let Err(failure) = &result.outcome
        && failure.is_cancelled
    {
        let panel = finished
            .as_ref()
            .map_or(Panel::Header, CommandInstruction::panel);
        report(
            state,
            panel,
            format!("cancelled {}: {}", result.label, failure.message),
        );
        return super::start_queued_images(state);
    }
    let applied = apply_command_result(state, result, finished);
    // Images dropped or pasted while this command ran wait until no command
    // runs, which may be after the command this result started.
    iced::Task::batch([applied, super::start_queued_images(state)])
}

/// Report a change to the folder's files. A settled conflict leaves the
/// list, the note list is read again, and the folder is synced at the next
/// revalidation.
fn apply_folder_change(
    state: &mut State,
    settled: Option<String>,
    message: String,
) -> iced::Task<Message> {
    state.message = message;
    let Some(copy) = settled else {
        return iced::Task::none();
    };
    state.conflicts.retain(|item| item.conflict.copy != copy);
    if state.compared_copy.as_ref() == Some(&copy) {
        state.compared_copy = None;
    }
    state.folder_ticks = super::FOLDER_SYNC_TICKS.saturating_sub(1);
    reads::begin_read(state, reads::ReadKind::Notes, None)
}

/// Report another note's change and reload the list, so views show it.
fn apply_other_note_change(state: &mut State, message: String) -> iced::Task<Message> {
    state.message = message;
    reads::begin_read(state, reads::ReadKind::Notes, None)
}

/// Reload the catalog and the open document after another note was committed.
fn apply_note_updated(state: &mut State, message: String) -> iced::Task<Message> {
    state.message = message;
    let notes = reads::begin_read(state, reads::ReadKind::Notes, None);
    let refresh = if state.controller.is_some() {
        begin_command(
            state,
            CommandInstruction::Document(DocumentInstruction::Refresh(RefreshCause::Changed)),
        )
    } else {
        iced::Task::none()
    };
    iced::Task::batch([notes, refresh])
}

/// Show a refreshed draft inventory.
fn apply_draft_inventory(
    state: &mut State,
    inventory: mneme_desktop::model::views::persistence::DraftInventory,
) -> iced::Task<Message> {
    state.draft_inventory = Some(inventory);
    state.draft_inventory_message =
        "draft inventory updated; choose a candidate to recover it".to_owned();
    iced::Task::none()
}

fn apply_draft_inventory_result(
    state: &mut State,
    has_moved_note: bool,
    label: &str,
    subject: Option<mneme_core::RecordId>,
    inventory: mneme_desktop::model::views::persistence::DraftInventory,
) -> iced::Task<Message> {
    if has_moved_note {
        report_other_note(state, label, subject, None);
        return iced::Task::none();
    }
    apply_draft_inventory(state, inventory)
}

/// Leave a deleted note: drop it from the history and the tabs, reload the
/// list and open another note when the deleted one was open.
fn apply_note_deletion(
    state: &mut State,
    document: mneme_core::RecordId,
    message: String,
) -> iced::Task<Message> {
    clear_missing_file(state, document);
    let next = navigation::after_note_deleted(state, document);
    let is_open = state
        .controller
        .as_ref()
        .is_some_and(|controller| controller.state().document == document);
    invalidate_content_caches(state, "a note was forgotten");
    state.notes.retain(|note| note.document != document);
    if !is_open {
        state.message = message;
        return reads::begin_read(state, reads::ReadKind::Notes, None);
    }
    // The forgotten controller must not trigger a refresh that supersedes
    // the successor's load while it is in flight.
    state.controller = None;
    state.recall_runner = None;
    editing::load_source(state, "");
    state.refresh_preview();
    match next {
        Some(next) => {
            // A note load cancels the reads in flight, so the list reload
            // starts after it.
            let load = begin_note_load(
                state,
                next,
                NoteAnnouncement {
                    message: None,
                    settings: None,
                    suffix: Some(message),
                    is_focus_requested: false,
                },
            );
            let notes = reads::begin_read(state, reads::ReadKind::Notes, None);
            iced::Task::batch([load, notes])
        }
        None => {
            state.message = message;
            reads::begin_read(state, reads::ReadKind::Notes, None)
        }
    }
}

fn apply_replacement_preview(
    state: &mut State,
    preview: Box<mneme_desktop::notes::replace::ReplacementPreview>,
) -> iced::Task<Message> {
    state.replacement_message = format!(
        "{} line changes across {} notes · review before committing",
        preview.changes.len(),
        preview.sources.len()
    );
    state.replacement_preview = Some(std::sync::Arc::new(*preview));
    iced::Task::none()
}

fn apply_replacement_commit(
    state: &mut State,
    documents: usize,
    revision: mneme_core::WorkspaceRevisionId,
) -> iced::Task<Message> {
    state.replacement_preview = None;
    state.replacement_message =
        format!("replaced text in {documents} notes · one revision {revision}");
    state.search = None;
    state.search_message =
        "search results cleared after replacement; search again to refresh".to_owned();
    refresh_after_mutation(state)
}

/// Whether a command is the vault-wide replacement, whose outcome belongs to
/// the search pane rather than to the note open when it started.
fn is_replacement_command(instruction: Option<&CommandInstruction>) -> bool {
    matches!(
        instruction,
        Some(CommandInstruction::Note(
            NoteInstruction::PreviewReplace { .. } | NoteInstruction::CommitReplace(_)
        ))
    )
}

/// Apply a failed command to the note that still belongs to the window.
fn apply_command_failure(
    state: &mut State,
    mut error: CommandFailure,
    finished: Option<&CommandInstruction>,
    label: &str,
    subject: Option<mneme_core::RecordId>,
) -> iced::Task<Message> {
    if matches!(
        finished,
        Some(CommandInstruction::Note(
            NoteInstruction::Settle { .. }
                | NoteInstruction::RestoreMissing(_)
                | NoteInstruction::ForgetMissing(_)
        ))
    ) {
        state.message = error.message;
        state.folder_scan = Some(mneme_desktop::notes::folder::Scan::empty());
        state.folder_ticks = super::FOLDER_SYNC_TICKS;
        return super::begin_folder_sync(state).unwrap_or_else(iced::Task::none);
    }
    let has_moved_note = has_moved_note(state, subject) && !is_replacement_command(finished);
    if should_report_moved_note(
        state,
        has_moved_note,
        label,
        subject,
        Some(error.message.as_str()),
    ) {
        return iced::Task::none();
    }
    let is_reload = apply_failure_state(state, &mut error, finished);
    let panel = finished.map_or(Panel::Header, CommandInstruction::panel);
    report(state, panel, error.message);
    if is_reload {
        return refresh_after_mutation(state);
    }
    iced::Task::none()
}

fn apply_command_result(
    state: &mut State,
    result: CommandResult,
    finished: Option<CommandInstruction>,
) -> iced::Task<Message> {
    let has_moved_note = has_moved_note(state, result.subject);
    let label = result.label;
    let subject = result.subject;
    let panel = finished
        .as_ref()
        .map_or(Panel::Header, CommandInstruction::panel);
    match result.outcome {
        Ok(CommandOutcome::Document(command)) => {
            if should_report_moved_note(state, has_moved_note, label, subject, None) {
                return iced::Task::none();
            }
            if matches!(
                finished.as_ref(),
                Some(CommandInstruction::Document(
                    DocumentInstruction::RecoverDraft(_)
                ))
            ) && state.edit_sequence != state.work.command.edit_mark
            {
                state.draft_inventory_message = "recovery finished after newer editor input; the typed text was kept and no candidate was adopted".to_owned();
                return iced::Task::none();
            }
            apply_document_command(state, *command, panel)
        }
        Ok(CommandOutcome::Opened {
            document,
            announcement,
        }) => {
            if should_report_moved_note(state, has_moved_note, label, subject, None) {
                return iced::Task::none();
            }
            clear_created_title(state, finished.as_ref());
            let load = begin_note_load(state, document, announcement);
            let notes = reads::begin_read(state, reads::ReadKind::Notes, None);
            iced::Task::batch([load, notes])
        }
        Ok(CommandOutcome::ImagesImported { imported, failure }) => {
            if should_report_moved_note(state, has_moved_note, label, subject, None) {
                return iced::Task::none();
            }
            apply_image_import(state, &imported, failure, finished.as_ref())
        }
        Ok(CommandOutcome::FolderSynced(report)) => apply_folder_sync(state, *report),
        Ok(CommandOutcome::FileRestored(file)) => apply_file_restoration(state, &file),
        Ok(CommandOutcome::Deleted(doc, message)) => apply_note_deletion(state, doc, message),
        Ok(CommandOutcome::PropertySet(message)) | Ok(CommandOutcome::TaskToggled(message)) => {
            apply_other_note_change(state, message)
        }
        Ok(CommandOutcome::NoteUpdated(message)) => {
            editing::media::committed(state, finished.as_ref());
            apply_note_updated(state, message)
        }
        Ok(CommandOutcome::FolderChanged { settled, message }) => {
            apply_folder_change(state, settled, message)
        }
        Ok(CommandOutcome::DraftInventory(inventory)) => {
            apply_draft_inventory_result(state, has_moved_note, label, subject, inventory)
        }
        Ok(CommandOutcome::ReplacementPreview(preview)) => {
            apply_replacement_preview(state, preview)
        }
        Ok(CommandOutcome::Replaced {
            documents,
            revision,
        }) => apply_replacement_commit(state, documents, revision),
        Err(error) => {
            let media = editing::media::not_committed(state, finished.as_ref(), &error.message);
            let failure = apply_command_failure(state, error, finished.as_ref(), label, subject);
            iced::Task::batch([media, failure])
        }
    }
}

fn apply_file_restoration(
    state: &mut State,
    file: &mneme_desktop::notes::folder::MissingFile,
) -> iced::Task<Message> {
    clear_missing_file(state, file.document());
    state.message = format!("restored {} from the committed note", file.path());
    iced::Task::none()
}

fn clear_missing_file(state: &mut State, document: mneme_core::RecordId) {
    let before = state.missing_files.len();
    state
        .missing_files
        .retain(|file| file.document() != document);
    if state.missing_files.len() != before {
        state.folder_status = match state.missing_files.len() {
            0 => "notes: no missing files".to_owned(),
            count => format!("notes: {count} missing from the folder"),
        };
    }
}
