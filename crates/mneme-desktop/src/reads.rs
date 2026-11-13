//! Background workspace reads for the desktop shell.
//!
//! Every read opens a workspace handle, so none of these functions may run on
//! the UI thread while the shell dispatches in `Background` mode: the handlers
//! build a request, [`begin_read`] dispatches it, and [`apply_read`] applies the
//! result the task delivers (DesktopAudit-10).

use super::*;

/// One kind of workspace read the shell dispatches.
///
/// Each kind has its own generation: a newer request of the same kind makes an
/// older result stale, and opening another note or pressing Escape cancels them
/// all.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ReadKind {
    Notes,
    Search,
    Metadata,
    Claim,
    Evidence,
    Checkpoint,
    Link,
}

impl ReadKind {
    /// The panel status shown while this kind of read is pending.
    fn pending(self) -> &'static str {
        match self {
            ReadKind::Notes => "loading the note list …",
            ReadKind::Search => "searching …",
            ReadKind::Metadata => "checking the workspace revision …",
            ReadKind::Claim => "loading the claim inspector …",
            ReadKind::Evidence => "loading the evidence inspector …",
            ReadKind::Checkpoint => "loading the checkpoint inspector …",
            ReadKind::Link => "resolving the link …",
        }
    }

    /// The error status shown when this kind of read cannot start.
    fn cannot_start(self, reason: &str) -> String {
        match self {
            ReadKind::Notes => format!("note list unavailable: {reason}"),
            ReadKind::Search => format!("search unavailable: {reason}"),
            ReadKind::Metadata => format!("revision check unavailable: {reason}"),
            ReadKind::Claim | ReadKind::Evidence => {
                format!("inspector unavailable: {reason}")
            }
            ReadKind::Checkpoint => format!("checkpoint list unavailable: {reason}"),
            ReadKind::Link => format!("link resolution unavailable: {reason}"),
        }
    }

    /// Whether this read needs an open note.
    fn needs_document(self) -> bool {
        match self {
            ReadKind::Notes | ReadKind::Search | ReadKind::Link => false,
            ReadKind::Metadata | ReadKind::Claim | ReadKind::Evidence | ReadKind::Checkpoint => {
                true
            }
        }
    }
}

/// The newest generation of every read kind.
#[derive(Debug, Default)]
pub(super) struct ReadGens {
    notes: u64,
    search: u64,
    metadata: u64,
    /// Claim and evidence reads fill the same inspector panel, so they share
    /// one generation: the newer of either kind supersedes the older.
    inspector: u64,
    checkpoint: u64,
    link: u64,
}

impl ReadGens {
    fn slot(&mut self, kind: ReadKind) -> &mut u64 {
        match kind {
            ReadKind::Notes => &mut self.notes,
            ReadKind::Search => &mut self.search,
            ReadKind::Metadata => &mut self.metadata,
            ReadKind::Claim | ReadKind::Evidence => &mut self.inspector,
            ReadKind::Checkpoint => &mut self.checkpoint,
            ReadKind::Link => &mut self.link,
        }
    }

    /// Record a new request of `kind` and return its generation.
    fn next(&mut self, kind: ReadKind) -> u64 {
        let slot = self.slot(kind);
        *slot = slot.saturating_add(1);
        *slot
    }

    /// Whether a result of `kind` is still the newest of its kind.
    fn is_current(&self, kind: ReadKind, generation: u64) -> bool {
        self.generation(kind) == generation
    }

    /// The newest generation of one read kind.
    pub(super) fn generation(&self, kind: ReadKind) -> u64 {
        match kind {
            ReadKind::Notes => self.notes,
            ReadKind::Search => self.search,
            ReadKind::Metadata => self.metadata,
            ReadKind::Claim | ReadKind::Evidence => self.inspector,
            ReadKind::Checkpoint => self.checkpoint,
            ReadKind::Link => self.link,
        }
    }

    /// Supersede every read that is running.
    fn cancel_all(&mut self) {
        self.notes = self.notes.saturating_add(1);
        self.search = self.search.saturating_add(1);
        self.metadata = self.metadata.saturating_add(1);
        self.inspector = self.inspector.saturating_add(1);
        self.checkpoint = self.checkpoint.saturating_add(1);
        self.link = self.link.saturating_add(1);
    }
}

/// Owned inputs for one read that runs off the UI thread.
pub(super) struct ReadRequest {
    pub(super) kind: ReadKind,
    pub(super) generation: u64,
    pub(super) vault: mneme_desktop::notes::Vault,
    /// A detached copy of the open note's controller for controller reads.
    pub(super) controller: Option<mneme_desktop::model::WorkspaceController>,
    pub(super) text: String,
    pub(super) target: Option<mneme_core::RecordId>,
}

/// What one read returned, owned so it can cross the task boundary.
pub(super) enum ReadOutcome {
    Notes(Result<mneme_desktop::notes::NoteListing, String>),
    Search(Result<mneme_desktop::notes::NoteSearch, String>),
    Metadata(Result<mneme_desktop::model::ViewMetadata, String>),
    Claim(Result<mneme_desktop::model::ClaimInspector, String>),
    Checkpoint(Result<Box<mneme_desktop::model::CheckpointInspection>, String>),
    Link {
        /// The link target as the user clicked it, for the report.
        target: String,
        resolution: Result<mneme_desktop::notes::LinkResolution, String>,
    },
}

/// One completed read and the generation it belongs to.
pub(super) struct ReadResult {
    pub(super) kind: ReadKind,
    pub(super) generation: u64,
    pub(super) outcome: ReadOutcome,
}

/// Read one inspector through a fresh controller for the open document.
fn inspect<T>(
    request: &ReadRequest,
    read: impl FnOnce(
        &mneme_desktop::model::WorkspaceController,
    ) -> Result<T, mneme_desktop::model::UiError>,
) -> Result<T, String> {
    let controller = request
        .controller
        .as_ref()
        .ok_or_else(|| "no note is open".to_owned())?;
    read(controller).map_err(|error| error.to_string())
}

/// Run one read. This opens workspace handles, so it never runs on the UI thread.
pub(super) fn run_read(request: ReadRequest) -> ReadResult {
    let outcome = match request.kind {
        ReadKind::Notes => {
            ReadOutcome::Notes(request.vault.notes().map_err(|error| error.to_string()))
        }
        ReadKind::Search => ReadOutcome::Search(
            request
                .vault
                .search_notes(&request.text, mneme_desktop::notes::SEARCH_RESULT_LIMIT)
                .map_err(|error| error.to_string()),
        ),
        ReadKind::Metadata => {
            ReadOutcome::Metadata(inspect(&request, |controller| controller.view_metadata()))
        }
        ReadKind::Claim => ReadOutcome::Claim(match request.target {
            Some(claim) => inspect(&request, |controller| controller.claim_inspector(claim)),
            None => Err("no claim is selected".to_owned()),
        }),
        ReadKind::Evidence => ReadOutcome::Claim(match request.target {
            Some(evidence) => inspect(&request, |controller| {
                controller.evidence_inspector(evidence)
            }),
            None => Err("no evidence is selected".to_owned()),
        }),
        ReadKind::Checkpoint => ReadOutcome::Checkpoint(match request.target {
            Some(checkpoint) => inspect(&request, |controller| {
                controller.checkpoint_inspector(checkpoint).map(Box::new)
            }),
            None => Err("no checkpoint is selected".to_owned()),
        }),
        ReadKind::Link => ReadOutcome::Link {
            resolution: request
                .vault
                .resolve_draft_link(&request.text)
                .map_err(|error| error.to_string()),
            target: request.text,
        },
    };
    ReadResult {
        kind: request.kind,
        generation: request.generation,
        outcome,
    }
}

/// Show the pending status for one read kind on the panel it fills.
fn show_pending(state: &mut State, kind: ReadKind) {
    let pending = kind.pending().to_owned();
    match kind {
        ReadKind::Notes => state.notes_message = pending,
        ReadKind::Search => state.search_message = pending,
        // The metadata probe is an automatic poll: it shows no pending text.
        ReadKind::Metadata => {}
        ReadKind::Claim | ReadKind::Evidence => state.claim_message = pending,
        ReadKind::Checkpoint => state.checkpoint_message = pending,
        ReadKind::Link => state.work.load_status = pending,
    }
}

/// Show an error for one read kind on the panel it fills.
fn show_error(state: &mut State, kind: ReadKind, message: String) {
    match kind {
        ReadKind::Notes => state.notes_message = message,
        ReadKind::Search => {
            state.search = None;
            state.search_message = message;
        }
        ReadKind::Metadata => state.message = message,
        ReadKind::Claim | ReadKind::Evidence => {
            state.claim_inspector = None;
            state.claim_message = message;
        }
        ReadKind::Checkpoint => {
            state.checkpoint = None;
            state.checkpoint_message = message;
        }
        ReadKind::Link => {
            state.work.load_status.clear();
            state.message = message;
        }
    }
}

/// Dispatch one read, in the background or inline.
pub(super) fn begin_read(
    state: &mut State,
    kind: ReadKind,
    text: &str,
    target: Option<mneme_core::RecordId>,
) -> iced::Task<Message> {
    let Some(vault) = state.vault.clone() else {
        show_error(state, kind, kind.cannot_start("no workspace is open"));
        return iced::Task::none();
    };
    let controller = if kind.needs_document() {
        state.controller.clone()
    } else {
        None
    };
    if kind.needs_document() && controller.is_none() {
        show_error(state, kind, kind.cannot_start("no note is open"));
        return iced::Task::none();
    }
    let generation = state.work.reads.next(kind);
    show_pending(state, kind);
    let request = ReadRequest {
        kind,
        generation,
        vault,
        controller,
        text: text.to_owned(),
        target,
    };
    match state.work.dispatch {
        LoadDispatch::Inline => {
            let result = run_read(request);
            apply_read(state, result)
        }
        LoadDispatch::Background => {
            iced::Task::perform(async move { run_read(request) }, |result| {
                Message::ReadFinished {
                    result: Delivery::new(result),
                }
            })
        }
    }
}

/// Supersede every running read without touching what the panels show.
///
/// The caller decides what each panel says afterwards; a result that arrives
/// later is dropped.
pub(super) fn supersede_all(state: &mut State) {
    state.work.reads.cancel_all();
}

/// Supersede every running read and clear their pending texts.
pub(super) fn cancel_all(state: &mut State) {
    supersede_all(state);
    state.notes_message.clear();
    state.search_message.clear();
    state.claim_message.clear();
    state.checkpoint_message.clear();
    state.work.load_status.clear();
}

/// Apply one completed read, unless a newer request superseded it.
pub(super) fn apply_read(state: &mut State, result: ReadResult) -> iced::Task<Message> {
    if !state.work.reads.is_current(result.kind, result.generation) {
        // A superseded read never changes the screen.
        return iced::Task::none();
    }
    match result.outcome {
        ReadOutcome::Notes(outcome) => {
            apply_notes(state, outcome);
            iced::Task::none()
        }
        ReadOutcome::Search(outcome) => {
            apply_search(state, outcome);
            iced::Task::none()
        }
        ReadOutcome::Metadata(outcome) => apply_metadata(state, outcome),
        ReadOutcome::Claim(outcome) => {
            apply_claim(state, outcome);
            iced::Task::none()
        }
        ReadOutcome::Checkpoint(outcome) => {
            apply_checkpoint(state, outcome);
            iced::Task::none()
        }
        ReadOutcome::Link { target, resolution } => apply_link(state, &target, resolution),
    }
}

/// Apply one note-list read.
pub(super) fn apply_notes(
    state: &mut State,
    outcome: Result<mneme_desktop::notes::NoteListing, String>,
) {
    match outcome {
        Ok(listing) => {
            state.archived_count = listing
                .notes
                .iter()
                .filter(|note| mneme_desktop::notes::is_archived_path(&note.path))
                .count();
            state.notes = listing.notes;
            state.notes_total = listing.total;
            state.notes_truncated = listing.truncated;
            state.notes_message.clear();
            if state
                .controller
                .as_ref()
                .is_some_and(|controller| controller.state().draft.is_none())
            {
                state.sync_settings();
            }
        }
        Err(error) => state.notes_message = error,
    }
}

/// Apply one search read.
fn apply_search(state: &mut State, outcome: Result<mneme_desktop::notes::NoteSearch, String>) {
    match outcome {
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
            state.search_message = error;
        }
    }
}

/// Apply one revision-metadata read: a changed revision refreshes in a task.
fn apply_metadata(
    state: &mut State,
    outcome: Result<mneme_desktop::model::ViewMetadata, String>,
) -> iced::Task<Message> {
    let metadata = match outcome {
        Ok(metadata) => metadata,
        Err(error) => {
            state.message = error;
            return iced::Task::none();
        }
    };
    if state.work.command.instruction.is_some() {
        // The automatic poll must not report a command that is already running;
        // the command's own result refreshes the shell.
        return iced::Task::none();
    }
    let Some(controller) = state.controller.as_ref() else {
        return iced::Task::none();
    };
    let is_generation_changed = metadata.generation != controller.state().generation;
    let is_revision_changed = metadata.revision != controller.state().revision;
    if !is_generation_changed && !is_revision_changed {
        return iced::Task::none();
    }
    if is_generation_changed {
        // Erasure may have happened: nothing cached from the old generation may
        // be redisplayed, whether or not the open note still loads
        // (DesktopAudit-1, SnapshotCompleteness-12).
        invalidate_content_caches(state, "erasure generation changed");
    }
    commands::begin_command(
        state,
        commands::CommandInstruction::Document(commands::DocumentInstruction::Refresh(
            commands::RefreshCause::Changed,
        )),
    )
}

/// Apply one claim or evidence inspector read.
fn apply_claim(state: &mut State, outcome: Result<mneme_desktop::model::ClaimInspector, String>) {
    match outcome {
        Ok(inspector) => {
            state.claim_inspector = Some(inspector);
            state.claim_message.clear();
            state.proposal_message.clear();
            state.proposal_rationale.clear();
            state.focus_return = Some(FocusTarget::GraphFilter);
        }
        Err(error) => {
            state.claim_inspector = None;
            state.claim_message = error;
        }
    }
}

/// Apply one checkpoint inspector read.
fn apply_checkpoint(
    state: &mut State,
    outcome: Result<Box<mneme_desktop::model::CheckpointInspection>, String>,
) {
    match outcome {
        Ok(inspection) => {
            state.checkpoint = Some(*inspection);
            state.checkpoint_message.clear();
        }
        Err(error) => {
            state.checkpoint = None;
            state.checkpoint_message = error;
        }
    }
}

/// Apply one link resolution. A resolved link opens its note.
fn apply_link(
    state: &mut State,
    target: &str,
    resolution: Result<mneme_desktop::notes::LinkResolution, String>,
) -> iced::Task<Message> {
    state.work.load_status.clear();
    match resolution {
        Ok(mneme_desktop::notes::LinkResolution::Resolved(document)) => open_note(state, document),
        Ok(mneme_desktop::notes::LinkResolution::Ambiguous) => {
            state.message = format!("link \"{target}\" is ambiguous between more than one note");
            iced::Task::none()
        }
        Ok(mneme_desktop::notes::LinkResolution::Unresolved) => {
            state.message = format!("link \"{target}\" does not resolve to a note");
            iced::Task::none()
        }
        Err(error) => {
            state.message = error;
            iced::Task::none()
        }
    }
}
