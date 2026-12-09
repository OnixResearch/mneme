//! Background workspace reads for the desktop shell.
//!
//! Every read opens a workspace handle, so none of these functions may run on
//! the UI thread while the shell dispatches in `Background` mode: the handlers
//! build a request, [`begin_read`] dispatches it, and [`apply_read`] applies the
//! result the task delivers (DesktopAudit-10).

use super::*;

pub(super) mod asking;

const MAX_HISTORY_CACHED_PAGES: usize = 5;

/// One kind of workspace read the shell dispatches.
///
/// Each kind has its own generation: a newer request of the same kind makes an
/// older result stale, and opening another note or pressing Escape cancels them
/// all.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ReadKind {
    Notes,
    Metadata,
    Claim,
    Evidence,
    Checkpoint,
    Images,
    Inbox,
    Mentions,
    Comments,
    Media,
    History,
    HistoryComparison,
    HistoryRestore,
}

impl ReadKind {
    /// The panel status shown while this kind of read is pending.
    fn pending(self) -> &'static str {
        match self {
            ReadKind::Notes => "indexing the notes …",
            ReadKind::Metadata => "checking the workspace revision …",
            ReadKind::Claim => "loading the claim inspector …",
            ReadKind::Evidence => "loading the evidence inspector …",
            ReadKind::Checkpoint => "loading the checkpoint inspector …",
            ReadKind::Images => "loading pinned images …",
            ReadKind::Inbox => "reading the inbox …",
            ReadKind::Mentions => "finding unlinked mentions …",
            ReadKind::Comments => "loading comments …",
            ReadKind::Media => "loading media …",
            ReadKind::History => "loading note history …",
            ReadKind::HistoryComparison => "comparing the selected version …",
            ReadKind::HistoryRestore => "checking the selected version …",
        }
    }

    /// The error status shown when this kind of read cannot start.
    fn cannot_start(self, reason: &str) -> String {
        match self {
            ReadKind::Notes => format!("note list unavailable: {reason}"),
            ReadKind::Metadata => format!("revision check unavailable: {reason}"),
            ReadKind::Claim | ReadKind::Evidence => {
                format!("inspector unavailable: {reason}")
            }
            ReadKind::Checkpoint => format!("checkpoint list unavailable: {reason}"),
            ReadKind::Images => format!("image preview unavailable: {reason}"),
            ReadKind::Inbox => format!("inbox unavailable: {reason}"),
            ReadKind::Mentions => format!("unlinked mentions unavailable: {reason}"),
            ReadKind::Comments => format!("comments unavailable: {reason}"),
            ReadKind::Media => format!("media unavailable: {reason}"),
            ReadKind::History => format!("note history unavailable: {reason}"),
            ReadKind::HistoryComparison => format!("history comparison unavailable: {reason}"),
            ReadKind::HistoryRestore => format!("history restore unavailable: {reason}"),
        }
    }

    /// Whether this read needs an open note.
    fn needs_document(self) -> bool {
        match self {
            ReadKind::Notes | ReadKind::Inbox => false,
            ReadKind::Metadata
            | ReadKind::Claim
            | ReadKind::Evidence
            | ReadKind::Checkpoint
            | ReadKind::Images
            | ReadKind::Mentions
            | ReadKind::Comments
            | ReadKind::Media => true,
            ReadKind::History | ReadKind::HistoryComparison | ReadKind::HistoryRestore => true,
        }
    }
}

/// The newest generation of every read kind.
#[derive(Debug, Default)]
pub(super) struct ReadGens {
    notes: u64,
    metadata: u64,
    /// Claim and evidence reads fill the same inspector panel, so they share
    /// one generation: the newer of either kind supersedes the older.
    inspector: u64,
    checkpoint: u64,
    images: u64,
    inbox: u64,
    mentions: u64,
    comments: u64,
    media: u64,
    history: u64,
    history_comparison: u64,
    history_restore: u64,
}

impl ReadGens {
    fn slot(&mut self, kind: ReadKind) -> &mut u64 {
        match kind {
            ReadKind::Notes => &mut self.notes,
            ReadKind::Metadata => &mut self.metadata,
            ReadKind::Claim | ReadKind::Evidence => &mut self.inspector,
            ReadKind::Checkpoint => &mut self.checkpoint,
            ReadKind::Images => &mut self.images,
            ReadKind::Inbox => &mut self.inbox,
            ReadKind::Mentions => &mut self.mentions,
            ReadKind::Comments => &mut self.comments,
            ReadKind::Media => &mut self.media,
            ReadKind::History => &mut self.history,
            ReadKind::HistoryComparison => &mut self.history_comparison,
            ReadKind::HistoryRestore => &mut self.history_restore,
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
            ReadKind::Metadata => self.metadata,
            ReadKind::Claim | ReadKind::Evidence => self.inspector,
            ReadKind::Checkpoint => self.checkpoint,
            ReadKind::Images => self.images,
            ReadKind::Inbox => self.inbox,
            ReadKind::Mentions => self.mentions,
            ReadKind::Comments => self.comments,
            ReadKind::Media => self.media,
            ReadKind::History => self.history,
            ReadKind::HistoryComparison => self.history_comparison,
            ReadKind::HistoryRestore => self.history_restore,
        }
    }

    /// Supersede every read that is running.
    fn cancel_all(&mut self) {
        self.notes = self.notes.saturating_add(1);
        self.metadata = self.metadata.saturating_add(1);
        self.inspector = self.inspector.saturating_add(1);
        self.checkpoint = self.checkpoint.saturating_add(1);
        self.images = self.images.saturating_add(1);
        self.mentions = self.mentions.saturating_add(1);
        self.comments = self.comments.saturating_add(1);
        self.media = self.media.saturating_add(1);
        self.history = self.history.saturating_add(1);
        self.history_comparison = self.history_comparison.saturating_add(1);
        self.history_restore = self.history_restore.saturating_add(1);
    }

    /// Supersede a running inbox read. Opening another note does not: the
    /// inbox belongs to the vault, not to the open note.
    fn cancel_inbox(&mut self) {
        self.inbox = self.inbox.saturating_add(1);
    }

    fn cancel_images(&mut self) {
        self.images = self.images.saturating_add(1);
    }

    fn cancel_history(&mut self) {
        self.history = self.history.saturating_add(1);
        self.cancel_history_comparison();
    }

    fn cancel_history_comparison(&mut self) {
        self.history_comparison = self.history_comparison.saturating_add(1);
        self.history_restore = self.history_restore.saturating_add(1);
    }
}

/// Owned inputs for one read that runs off the UI thread.
pub(super) struct ReadRequest {
    pub(super) kind: ReadKind,
    pub(super) generation: u64,
    pub(super) vault: mneme_desktop::notes::Vault,
    /// A detached copy of the open note's controller for controller reads.
    pub(super) controller: Option<mneme_desktop::model::WorkspaceController>,
    pub(super) target: Option<mneme_core::RecordId>,
    /// Canonical image references for one bounded batch read.
    pub(super) images: Vec<ImageReference>,
    /// Remaining decoded-pixel memory reserved for the batch.
    pub(super) image_pixel_budget: usize,
    pub(super) index: Option<std::sync::Arc<mneme_notes::vault::NoteIndex>>,
    pub(super) history_action: Option<HistoryAction>,
}

#[derive(Clone)]
pub(super) enum HistoryAction {
    Page {
        before_sequence: Option<u64>,
        is_reset: bool,
    },
    Compare {
        sequence: u64,
        current_text: String,
        edit_sequence: u64,
    },
    Restore {
        sequence: u64,
        expected_revision: mneme_core::WorkspaceRevisionId,
        expected_generation: u64,
        edit_sequence: u64,
    },
}

#[derive(Clone)]
pub(super) struct ImageReference {
    pub(super) target: String,
    pub(super) pin: mneme_doc::SourcePin,
}

/// One decoded image result and the document-view identity it was read for.
pub(super) struct ImageReadOutcome {
    pub(super) document: Option<mneme_core::RecordId>,
    pub(super) scope: Option<mneme_core::ScopeId>,
    pub(super) eligibility_generation: Option<u64>,
    pub(super) observed_generation: Option<u64>,
    pub(super) images: Vec<(String, Result<mneme_doc::images::Decoded, String>)>,
}

/// What one read returned, owned so it can cross the task boundary.
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub(super) enum ReadOutcome {
    Notes(Result<mneme_notes::vault::NoteIndex, NotesFailure>),
    Metadata(Result<mneme_desktop::model::views::ViewMetadata, String>),
    Claim(Result<mneme_desktop::model::views::audit::ClaimInspector, String>),
    Checkpoint(Result<Box<mneme_desktop::model::views::audit::CheckpointInspection>, String>),
    Images(ImageReadOutcome),
    Inbox(Result<mneme_desktop::model::review::Inbox, String>),
    HistoryPage {
        outcome: Result<mneme_desktop::notes::revisions::NoteHistoryPage, String>,
        before_sequence: Option<u64>,
        is_reset: bool,
    },
    HistoryComparison {
        outcome: Result<mneme_desktop::notes::revisions::NoteHistoryComparison, String>,
        sequence: u64,
        edit_sequence: u64,
    },
    HistoryRestore {
        outcome: Result<mneme_desktop::notes::revisions::NoteHistorySource, String>,
        action: Option<HistoryAction>,
    },
    Mentions(Result<MentionRead, String>),
    Comments(Result<mneme_desktop::model::comments::Discussion, String>),
    Media(Result<mneme_desktop::model::media::Review, String>),
}

/// One mention report bound to the selected note and index revision.
pub(super) struct MentionRead {
    pub(super) document: mneme_core::RecordId,
    pub(super) revision: mneme_core::WorkspaceRevisionId,
    pub(super) report: mneme_notes::linking::mentions::ScanReport,
}

/// One completed read and the generation it belongs to.
pub(super) struct ReadResult {
    pub(super) kind: ReadKind,
    pub(super) generation: u64,
    pub(super) outcome: ReadOutcome,
}

/// Load and fully decode the current image batch on the background worker.
fn load_images(request: &ReadRequest) -> ImageReadOutcome {
    let Some(controller) = request.controller.as_ref() else {
        return ImageReadOutcome {
            document: None,
            scope: None,
            eligibility_generation: None,
            observed_generation: None,
            images: unavailable_image_batch(request),
        };
    };
    let document = controller.state();
    let expected_generation = document.generation;
    let scope = document.scope.clone();
    let mut outcome = ImageReadOutcome {
        document: Some(document.document),
        scope: Some(scope.clone()),
        eligibility_generation: Some(expected_generation),
        observed_generation: None,
        images: Vec::with_capacity(request.images.len().min(super::MAX_PREVIEW_IMAGES)),
    };
    if document.unavailable.is_some() {
        outcome.images = unavailable_image_batch(request);
        return outcome;
    }
    let mut workspace = match request.vault.open_workspace_handle() {
        Ok(workspace) => workspace,
        Err(_) => {
            outcome.images = unavailable_image_batch(request);
            return outcome;
        }
    };
    outcome.observed_generation = workspace.eligibility_generation().ok();
    if outcome.observed_generation != Some(expected_generation) {
        outcome.images = unavailable_image_batch(request);
        return outcome;
    }
    let mut pixel_bytes = 0usize;
    for image in request.images.iter().take(super::MAX_PREVIEW_IMAGES) {
        if pixel_bytes >= request.image_pixel_budget {
            outcome
                .images
                .push((image.target.clone(), Err("image unavailable".to_owned())));
            continue;
        }
        let result = match mneme_doc::images::load_decoded(&mut workspace, &scope, image.pin, None)
        {
            Ok((loaded, decoded))
                if loaded.generation == expected_generation
                    && loaded.pin == image.pin
                    && loaded.media_type == decoded.media_type
                    && decoded.rgba.len()
                        <= request.image_pixel_budget.saturating_sub(pixel_bytes) =>
            {
                pixel_bytes = pixel_bytes.saturating_add(decoded.rgba.len());
                Ok(decoded)
            }
            Ok(_) | Err(_) => Err("image unavailable".to_owned()),
        };
        outcome.images.push((image.target.clone(), result));
    }
    outcome.observed_generation = workspace.eligibility_generation().ok();
    if outcome.observed_generation != Some(expected_generation) {
        for (_, image) in &mut outcome.images {
            *image = Err("image unavailable".to_owned());
        }
    }
    outcome
}

fn unavailable_image_batch(
    request: &ReadRequest,
) -> Vec<(String, Result<mneme_doc::images::Decoded, String>)> {
    request
        .images
        .iter()
        .take(super::MAX_PREVIEW_IMAGES)
        .map(|image| (image.target.clone(), Err("image unavailable".to_owned())))
        .collect()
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
    let kind = request.kind;
    let generation = request.generation;
    let outcome = match kind {
        ReadKind::Notes => ReadOutcome::Notes(request.vault.index().map_err(NotesFailure::from)),
        ReadKind::Mentions => ReadOutcome::Mentions(match (&request.index, request.target) {
            (Some(index), Some(document)) => index
                .unlinked_occurrences(document)
                .map(|report| MentionRead {
                    document,
                    revision: index.key().revision,
                    report,
                })
                .ok_or_else(|| "the selected note is not in the current index".to_owned()),
            _ => Err("the note index is unavailable".to_owned()),
        }),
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
        ReadKind::Images => ReadOutcome::Images(load_images(&request)),
        ReadKind::Inbox => {
            ReadOutcome::Inbox(request.vault.inbox().map_err(|error| error.to_string()))
        }
        ReadKind::Comments => ReadOutcome::Comments(match request.target {
            Some(document) => request
                .vault
                .comments(document)
                .map_err(|error| error.to_string()),
            None => Err("no note is open".to_owned()),
        }),
        ReadKind::Media => ReadOutcome::Media(match request.target {
            Some(document) => request
                .vault
                .media_review(document)
                .map_err(|error| error.to_string()),
            None => Err("no note is open".to_owned()),
        }),
        ReadKind::History => history_page_read(&request),
        ReadKind::HistoryComparison => history_comparison_read(&request),
        ReadKind::HistoryRestore => history_restore_read(&request),
    };
    ReadResult {
        kind,
        generation,
        outcome,
    }
}

fn history_page_read(request: &ReadRequest) -> ReadOutcome {
    match request.history_action.as_ref() {
        Some(HistoryAction::Page {
            before_sequence,
            is_reset,
        }) => ReadOutcome::HistoryPage {
            outcome: match request.target {
                Some(document) => request
                    .vault
                    .history_page(document, *before_sequence)
                    .map_err(|error| error.to_string()),
                None => Err("no note is open".to_owned()),
            },
            before_sequence: *before_sequence,
            is_reset: *is_reset,
        },
        Some(HistoryAction::Compare { .. } | HistoryAction::Restore { .. }) | None => {
            ReadOutcome::HistoryPage {
                outcome: Err("invalid note history request".to_owned()),
                before_sequence: None,
                is_reset: false,
            }
        }
    }
}

fn history_comparison_read(request: &ReadRequest) -> ReadOutcome {
    match request.history_action.as_ref() {
        Some(HistoryAction::Compare {
            sequence,
            current_text,
            edit_sequence,
        }) => ReadOutcome::HistoryComparison {
            outcome: match request.target {
                Some(document) => request
                    .vault
                    .compare_history(document, *sequence, current_text)
                    .map_err(|error| error.to_string()),
                None => Err("no note is open".to_owned()),
            },
            sequence: *sequence,
            edit_sequence: *edit_sequence,
        },
        Some(HistoryAction::Page { .. } | HistoryAction::Restore { .. }) | None => {
            ReadOutcome::HistoryComparison {
                outcome: Err("invalid note history comparison request".to_owned()),
                sequence: 0,
                edit_sequence: 0,
            }
        }
    }
}

fn history_restore_read(request: &ReadRequest) -> ReadOutcome {
    let action = request.history_action.as_ref();
    match action {
        Some(action @ HistoryAction::Restore { sequence, .. }) => ReadOutcome::HistoryRestore {
            outcome: match request.target {
                Some(document) => request
                    .vault
                    .read_history_revision(document, *sequence)
                    .map_err(|error| error.to_string()),
                None => Err("no note is open".to_owned()),
            },
            action: Some((*action).clone()),
        },
        Some(HistoryAction::Page { .. } | HistoryAction::Compare { .. }) | None => {
            ReadOutcome::HistoryRestore {
                outcome: Err("invalid history restore request".to_owned()),
                action: action.cloned(),
            }
        }
    }
}

/// Show the pending status for one read kind on the panel it fills.
fn show_pending(state: &mut State, kind: ReadKind) {
    let pending = kind.pending().to_owned();
    match kind {
        ReadKind::Notes => state.notes_message = pending,
        // The metadata probe is an automatic poll: it shows no pending text.
        ReadKind::Metadata => {}
        ReadKind::Claim | ReadKind::Evidence => state.claim_message = pending,
        ReadKind::Checkpoint => state.checkpoint_message = pending,
        // The inbox keeps showing its last read while the next one runs.
        ReadKind::Images | ReadKind::Inbox => {}
        ReadKind::Mentions => state.links_message = pending,
        ReadKind::Comments => state.comments_message = pending,
        ReadKind::Media => state.media.message = pending,
        ReadKind::History => state.history_message = pending,
        ReadKind::HistoryComparison => state.history_comparison_message = pending,
        ReadKind::HistoryRestore => state.history_comparison_message = pending,
    }
}

/// Show an error for one read kind on the panel it fills.
fn show_error(state: &mut State, kind: ReadKind, message: String) {
    match kind {
        ReadKind::Notes => state.notes_message = message,
        ReadKind::Metadata => state.message = message,
        ReadKind::Claim | ReadKind::Evidence => {
            state.claim_inspector = None;
            state.claim_message = message;
        }
        ReadKind::Checkpoint => {
            state.checkpoint = None;
            state.checkpoint_message = message;
        }
        ReadKind::Images => state.attachments.message = message,
        ReadKind::Inbox => state.inbox_message = message,
        ReadKind::Mentions => state.links_message = message,
        ReadKind::Comments => {
            state.comments = None;
            state.comments_message = message;
        }
        ReadKind::Media => {
            state.media.review = None;
            state.media.message = message;
        }
        ReadKind::History => state.history_message = message,
        ReadKind::HistoryComparison => {
            state.history_comparison = None;
            state.history_comparison_message = message;
        }
        ReadKind::HistoryRestore => state.history_comparison_message = message,
    }
}

/// Dispatch one read, in the background or inline.
pub(super) fn begin_read(
    state: &mut State,
    kind: ReadKind,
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
        target,
        images: Vec::new(),
        image_pixel_budget: 0,
        index: state.index.clone(),
        history_action: None,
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

pub(super) fn begin_history_page(
    state: &mut State,
    before_sequence: Option<u64>,
    is_reset: bool,
) -> iced::Task<Message> {
    begin_history_read(
        state,
        HistoryAction::Page {
            before_sequence,
            is_reset,
        },
    )
}

pub(super) fn begin_history_comparison(
    state: &mut State,
    sequence: u64,
    current_text: String,
    edit_sequence: u64,
) -> iced::Task<Message> {
    begin_history_read(
        state,
        HistoryAction::Compare {
            sequence,
            current_text,
            edit_sequence,
        },
    )
}

pub(super) fn begin_history_restore(
    state: &mut State,
    sequence: u64,
    expected_revision: mneme_core::WorkspaceRevisionId,
    expected_generation: u64,
    edit_sequence: u64,
) -> iced::Task<Message> {
    begin_history_read(
        state,
        HistoryAction::Restore {
            sequence,
            expected_revision,
            expected_generation,
            edit_sequence,
        },
    )
}

fn begin_history_read(state: &mut State, action: HistoryAction) -> iced::Task<Message> {
    let kind = match &action {
        HistoryAction::Page { .. } => ReadKind::History,
        HistoryAction::Compare { .. } => ReadKind::HistoryComparison,
        HistoryAction::Restore { .. } => ReadKind::HistoryRestore,
    };
    let Some(vault) = state.vault.clone() else {
        show_error(state, kind, kind.cannot_start("no workspace is open"));
        return iced::Task::none();
    };
    let Some(controller) = state.controller.clone() else {
        show_error(state, kind, kind.cannot_start("no note is open"));
        return iced::Task::none();
    };
    let target = Some(controller.state().document);
    let generation = state.work.reads.next(kind);
    show_pending(state, kind);
    let request = ReadRequest {
        kind,
        generation,
        vault,
        controller: Some(controller),
        target,
        images: Vec::new(),
        image_pixel_budget: 0,
        index: state.index.clone(),
        history_action: Some(action),
    };
    dispatch_read(state, request)
}

/// Drop the inbox read and contents that belong to the previous view.
pub(super) fn supersede_inbox(state: &mut State, reason: &str) {
    state.work.reads.cancel_inbox();
    state.inbox = None;
    state.inbox_message = format!("inbox cleared: {reason}");
}

pub(super) fn supersede_all(state: &mut State) {
    state.work.reads.cancel_all();
    state.attachments.pending.clear();
}

/// Supersede every running read and clear their pending texts.
pub(super) fn cancel_all(state: &mut State) {
    supersede_all(state);
    for image in state.attachments.cache.values_mut() {
        if matches!(image, super::PreviewImage::Loading) {
            *image = super::PreviewImage::Unavailable;
        }
    }
    state.notes_message.clear();
    state.search_message.clear();
    state.claim_message.clear();
    state.checkpoint_message.clear();
    state.links_message.clear();
    state.history_message.clear();
    state.history_comparison_message.clear();
    state.work.load_status.clear();
}

pub(super) fn clear_history(state: &mut State) {
    state.work.reads.cancel_history();
    state.history_pages.clear();
    state.history_page_index = 0;
    state.history_selected_sequence = None;
    state.history_comparison = None;
    state.history_message.clear();
    state.history_comparison_message.clear();
}

pub(super) fn clear_history_comparison(state: &mut State) {
    state.work.reads.cancel_history_comparison();
    state.history_comparison = None;
    state.history_comparison_message =
        "the note changed; select the version again to compare current text".to_owned();
}

/// Derive links only from the open note's revision, erasure generation and scope.
pub(super) fn refresh_links(state: &mut State) {
    match read_links(state) {
        Ok(links) => {
            state.links = links;
            state.links_message.clear();
        }
        Err(message) => {
            state.links = None;
            state.links_message = message.to_owned();
        }
    }
}

fn read_links(
    state: &State,
) -> Result<Option<mneme_desktop::notes::query::NoteLinks>, &'static str> {
    let Some(controller) = state.controller.as_ref() else {
        return Ok(None);
    };
    let document = controller.state();
    let index = state
        .index
        .as_deref()
        .ok_or("links load with the note index …")?;
    if !links_key_matches(document, index.key()) {
        return Err("updating links for this revision …");
    }
    let report = index
        .links(document.document)
        .ok_or("this note is not in the authorized note index")?;
    Ok(Some(link_report(state, index, document.document, report)))
}

fn links_key_matches(
    document: &mneme_desktop::model::views::runtime::DocumentState,
    key: &mneme_notes::ports::CatalogKey,
) -> bool {
    key.revision == document.revision
        && key.generation == document.generation
        && key.scope == document.scope
}

fn link_report(
    state: &State,
    index: &mneme_notes::vault::NoteIndex,
    document: mneme_core::RecordId,
    report: mneme_notes::vault::LinkReport,
) -> mneme_desktop::notes::query::NoteLinks {
    let mentions = matching_mentions(state, index.key(), document);
    let mut links = mneme_desktop::notes::query::NoteLinks::from_report(index, document, report);
    if let Some(mentions) = mentions {
        links.mentions = mentions;
    }
    links
}

fn matching_mentions(
    state: &State,
    key: &mneme_notes::ports::CatalogKey,
    document: mneme_core::RecordId,
) -> Option<mneme_notes::linking::mentions::ScanReport> {
    state
        .links
        .as_ref()
        .filter(|links| {
            links.metadata.revision == key.revision
                && links.metadata.generation == key.generation
                && links.metadata.scope == key.scope
                && links.mentions.target == document
        })
        .map(|links| links.mentions.clone())
}

/// Apply one completed read, unless a newer request superseded it.
pub(super) fn apply_read(state: &mut State, result: ReadResult) -> iced::Task<Message> {
    if !state.work.reads.is_current(result.kind, result.generation) {
        // A superseded read never changes the screen.
        return iced::Task::none();
    }
    apply_current_outcome(state, result)
}

fn apply_current_outcome(state: &mut State, result: ReadResult) -> iced::Task<Message> {
    match result.outcome {
        ReadOutcome::Notes(outcome) => apply_notes(state, outcome),
        ReadOutcome::Inbox(outcome) => {
            match outcome {
                Ok(inbox) => {
                    state.inbox = Some(inbox);
                    state.inbox_message.clear();
                }
                Err(error) => state.inbox_message = error,
            }
            iced::Task::none()
        }
        ReadOutcome::Comments(outcome) => {
            apply_comments(state, outcome);
            iced::Task::none()
        }
        ReadOutcome::Media(outcome) => {
            editing::media::apply_review(state, outcome);
            iced::Task::batch([
                editing::voice::refresh(state),
                editing::pages::refresh(state),
            ])
        }
        ReadOutcome::Mentions(outcome) => {
            apply_mentions(state, outcome);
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
        ReadOutcome::Images(outcome) => {
            apply_images(state, result.generation, outcome);
            iced::Task::none()
        }
        ReadOutcome::HistoryPage {
            outcome,
            before_sequence,
            is_reset,
        } => apply_history_page(state, outcome, before_sequence, is_reset),
        ReadOutcome::HistoryComparison {
            outcome,
            sequence,
            edit_sequence,
        } => {
            apply_history_comparison(
                state,
                outcome,
                ComparisonPin {
                    sequence,
                    edit_sequence,
                },
            );
            iced::Task::none()
        }
        ReadOutcome::HistoryRestore { outcome, action } => {
            apply_history_restore(state, outcome, action)
        }
    }
}

fn apply_history_page(
    state: &mut State,
    outcome: Result<mneme_desktop::notes::revisions::NoteHistoryPage, String>,
    before_sequence: Option<u64>,
    is_reset: bool,
) -> iced::Task<Message> {
    let page = match outcome {
        Ok(page) => page,
        Err(error) => {
            clear_history(state);
            state.history_message = error;
            return iced::Task::none();
        }
    };
    if !history_page_is_current(state, &page)
        || (page.has_more && page.next_before_sequence.is_none())
    {
        clear_history(state);
        state.history_message = "the note changed while history loaded; reload history".to_owned();
        return iced::Task::none();
    }
    if is_reset {
        clear_history(state);
    } else if !history_page_cursor_matches(state, before_sequence) {
        clear_history(state);
        state.history_message = "history paging changed; reload history".to_owned();
        return iced::Task::none();
    }
    let count = page.entries.len();
    let has_more = page.has_more;
    discard_oldest_history_page(state);
    state.history_pages.push(page);
    state.history_page_index = state.history_pages.len().saturating_sub(1);
    state.history_message = if count == 0 && has_more {
        "no retained source versions on this page; older pages may contain versions".to_owned()
    } else if count == 0 {
        "no retained committed versions are available".to_owned()
    } else {
        String::new()
    };
    iced::Task::none()
}

fn history_page_is_current(
    state: &State,
    page: &mneme_desktop::notes::revisions::NoteHistoryPage,
) -> bool {
    state.controller.as_ref().is_some_and(|controller| {
        controller.state().revision == page.revision
            && controller.state().generation == page.generation
    })
}

fn history_page_cursor_matches(state: &State, before_sequence: Option<u64>) -> bool {
    state.history_pages.last().is_some_and(|previous| {
        previous.has_more && previous.next_before_sequence == before_sequence
    })
}

fn discard_oldest_history_page(state: &mut State) {
    if state.history_pages.len() != MAX_HISTORY_CACHED_PAGES {
        return;
    }
    let removed = state.history_pages.remove(0);
    if state.history_selected_sequence.is_some_and(|sequence| {
        removed
            .entries
            .iter()
            .any(|entry| entry.sequence == sequence)
    }) {
        state.history_selected_sequence = None;
        state.history_comparison = None;
        state.history_comparison_message.clear();
    }
}

struct ComparisonPin {
    sequence: u64,
    edit_sequence: u64,
}

fn apply_history_comparison(
    state: &mut State,
    outcome: Result<mneme_desktop::notes::revisions::NoteHistoryComparison, String>,
    ComparisonPin {
        sequence,
        edit_sequence,
    }: ComparisonPin,
) {
    if state.edit_sequence != edit_sequence || state.history_selected_sequence != Some(sequence) {
        state.history_comparison = None;
        state.history_comparison_message =
            "the note changed while the comparison loaded; select the version again".to_owned();
        return;
    }
    let comparison = match outcome {
        Ok(comparison) => comparison,
        Err(error) => {
            clear_history(state);
            state.history_comparison_message = error;
            return;
        }
    };
    admit_history_comparison(state, comparison, sequence);
}

fn admit_history_comparison(
    state: &mut State,
    comparison: mneme_desktop::notes::revisions::NoteHistoryComparison,
    sequence: u64,
) {
    let is_current = state.controller.as_ref().is_some_and(|controller| {
        controller.state().revision == comparison.revision
            && controller.state().generation == comparison.generation
    });
    if !is_current || comparison.sequence != sequence {
        clear_history(state);
        state.history_message =
            "the note changed while the comparison loaded; reload history".to_owned();
        return;
    }
    state.history_comparison = Some(comparison);
    state.history_comparison_message.clear();
}

fn apply_history_restore(
    state: &mut State,
    outcome: Result<mneme_desktop::notes::revisions::NoteHistorySource, String>,
    action: Option<HistoryAction>,
) -> iced::Task<Message> {
    let Some(HistoryAction::Restore {
        sequence,
        expected_revision,
        expected_generation,
        edit_sequence,
    }) = action
    else {
        state.history_comparison_message = "invalid history restore request".to_owned();
        return iced::Task::none();
    };
    match history_restore_check(
        state,
        sequence,
        expected_revision,
        expected_generation,
        edit_sequence,
    ) {
        HistoryRestoreCheck::Ready => {}
        HistoryRestoreCheck::Refused(message) => {
            state.history_comparison_message = message.to_owned();
            return iced::Task::none();
        }
        HistoryRestoreCheck::Stale => {
            clear_history(state);
            state.history_message =
                "history changed; reload it before restoring a version".to_owned();
            return iced::Task::none();
        }
    }
    let source = match outcome {
        Ok(source) => source,
        Err(error) => {
            clear_history(state);
            state.history_comparison_message = error;
            return iced::Task::none();
        }
    };
    if source.sequence != sequence
        || source.revision != expected_revision
        || source.generation != expected_generation
    {
        clear_history(state);
        state.history_message = "history changed; reload it before restoring a version".to_owned();
        return iced::Task::none();
    }
    begin_history_restore_save(state, &source.source)
}

enum HistoryRestoreCheck {
    Ready,
    Refused(&'static str),
    Stale,
}

fn history_restore_check(
    state: &State,
    sequence: u64,
    expected_revision: mneme_core::WorkspaceRevisionId,
    expected_generation: u64,
    edit_sequence: u64,
) -> HistoryRestoreCheck {
    if state.work.command.instruction.is_some() {
        return HistoryRestoreCheck::Refused(
            "wait for the current workspace command to finish before restoring a version",
        );
    }
    if state.edit_sequence != edit_sequence {
        return HistoryRestoreCheck::Refused(
            "the note changed while restore was checked; select the version again",
        );
    }
    let Some(controller) = state.controller.as_ref() else {
        return HistoryRestoreCheck::Refused("no note is open");
    };
    let current_text = state.editor.text();
    if controller.state().draft.is_some() || controller.draft_source() != current_text.as_str() {
        return HistoryRestoreCheck::Refused(
            "save or discard the unsaved note changes before restoring a version",
        );
    }
    let Some(comparison) = state.history_comparison.as_ref() else {
        return HistoryRestoreCheck::Refused("select a retained version before restoring");
    };
    if comparison.sequence != sequence
        || comparison.revision != expected_revision
        || comparison.generation != expected_generation
        || state.history_selected_sequence != Some(sequence)
        || controller.state().revision != expected_revision
        || controller.state().generation != expected_generation
    {
        return HistoryRestoreCheck::Stale;
    }
    HistoryRestoreCheck::Ready
}

fn begin_history_restore_save(state: &mut State, source: &str) -> iced::Task<Message> {
    clear_history(state);
    let persisted = super::editing::replace_source(
        state,
        source,
        mneme_notes::editing::Caret { line: 0, column: 0 },
    );
    let has_draft = state
        .controller
        .as_ref()
        .is_some_and(|controller| controller.state().draft.is_some());
    if !has_draft {
        state.history_comparison_message =
            "the selected version already matches the current text; no new revision was created"
                .to_owned();
        return persisted;
    }
    state.history_comparison_message =
        "restoring the selected version as a new revision …".to_owned();
    let save = super::commands::begin_command(
        state,
        super::commands::CommandInstruction::Document(
            super::commands::DocumentInstruction::SaveDraft,
        ),
    );
    iced::Task::batch([persisted, save])
}

/// Begin one bounded batch load for current valid pinned image blocks.
pub(super) fn begin_images(state: &mut State) -> iced::Task<Message> {
    if state
        .controller
        .as_ref()
        .is_none_or(|controller| controller.state().unavailable.is_some())
    {
        cancel_images(state);
        state.attachments.cache.clear();
        return iced::Task::none();
    }
    let (references, pending) = prepare_image_references(state);
    if pending.is_empty() {
        if !state.attachments.pending.is_empty() {
            cancel_images(state);
        }
        return iced::Task::none();
    }
    if state.attachments.pending == pending {
        return iced::Task::none();
    }
    let cached_bytes = state
        .attachments
        .cache
        .values()
        .fold(0usize, |total, image| match image {
            super::PreviewImage::Ready { rgba_bytes, .. } => total.saturating_add(*rgba_bytes),
            super::PreviewImage::Loading | super::PreviewImage::Unavailable => total,
        });
    let pixel_budget = super::MAX_PREVIEW_IMAGE_BYTES.saturating_sub(cached_bytes);
    if pixel_budget == 0 {
        mark_images_unavailable(state, &pending);
        return iced::Task::none();
    }
    let Some(vault) = state.vault.clone() else {
        mark_images_unavailable(state, &pending);
        return iced::Task::none();
    };
    let images = pending
        .iter()
        .filter_map(|target| {
            references.get(target).copied().map(|pin| ImageReference {
                target: target.clone(),
                pin,
            })
        })
        .collect();
    let generation = state.work.reads.next(ReadKind::Images);
    state.attachments.pending = pending;
    let request = ReadRequest {
        kind: ReadKind::Images,
        generation,
        vault,
        controller: state.controller.clone(),
        target: None,
        images,
        image_pixel_budget: pixel_budget,
        index: state.index.clone(),
        history_action: None,
    };
    dispatch_read(state, request)
}

/// Show every pending image as unavailable and stop reading images.
fn mark_images_unavailable(state: &mut State, pending: &[String]) {
    for target in pending {
        state
            .attachments
            .cache
            .insert(target.clone(), super::PreviewImage::Unavailable);
    }
    cancel_images(state);
}

fn dispatch_read(state: &mut State, request: ReadRequest) -> iced::Task<Message> {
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

fn prepare_image_references(
    state: &mut State,
) -> (
    std::collections::BTreeMap<String, mneme_doc::SourcePin>,
    Vec<String>,
) {
    let mut references = std::collections::BTreeMap::new();
    for block in &state.preview {
        if let mneme_desktop::preview::Block::Image { pin: Some(pin), .. } = block {
            references
                .entry(mneme_doc::images::target(*pin))
                .or_insert(*pin);
        }
    }
    for shown in state.views.values().filter_map(|shown| shown.as_ref().ok()) {
        for row in &shown.rows {
            if let Some(target) = row.cover.as_deref()
                && let Ok(pin) = mneme_doc::images::parse_target(target)
                && mneme_doc::images::target(pin) == target
            {
                references.entry(target.to_owned()).or_insert(pin);
            }
        }
    }
    references = references
        .into_iter()
        .take(super::MAX_PREVIEW_IMAGES)
        .collect();
    state
        .attachments
        .cache
        .retain(|target, _| references.contains_key(target));
    for target in references.keys() {
        state
            .attachments
            .cache
            .entry(target.clone())
            .or_insert(super::PreviewImage::Loading);
    }
    let pending: Vec<String> = references
        .keys()
        .filter(|target| {
            matches!(
                state.attachments.cache.get(*target),
                Some(super::PreviewImage::Loading)
            )
        })
        .cloned()
        .collect();
    (references, pending)
}

/// Invalidate the newest image load; stale deliveries can no longer apply.
pub(super) fn cancel_images(state: &mut State) {
    state.work.reads.cancel_images();
    state.attachments.pending.clear();
    for image in state.attachments.cache.values_mut() {
        if matches!(image, super::PreviewImage::Loading) {
            *image = super::PreviewImage::Unavailable;
        }
    }
}

/// Apply image pixels only to the exact current document, scope and eligibility
/// generation that authorized the read.
fn apply_images(state: &mut State, generation: u64, outcome: ImageReadOutcome) {
    let Some(document) = state
        .controller
        .as_ref()
        .map(|controller| controller.state())
    else {
        return;
    };
    if outcome.document != Some(document.document)
        || outcome.scope.as_ref() != Some(&document.scope)
        || outcome.eligibility_generation != Some(document.generation)
        || state.work.reads.generation(ReadKind::Images) != generation
    {
        if state.work.reads.generation(ReadKind::Images) == generation {
            for image in state.attachments.cache.values_mut() {
                if matches!(image, super::PreviewImage::Loading) {
                    *image = super::PreviewImage::Unavailable;
                }
            }
            state.attachments.pending.clear();
        }
        return;
    }
    if outcome
        .observed_generation
        .is_some_and(|observed| observed != document.generation)
    {
        super::invalidate_content_caches(state, "image read crossed an eligibility change");
        return;
    }
    for (target, image) in outcome.images {
        let Some(status) = state.attachments.cache.get_mut(&target) else {
            continue;
        };
        if !matches!(status, super::PreviewImage::Loading) {
            continue;
        }
        *status = match image {
            Ok(decoded) => {
                let rgba_bytes = decoded.rgba.len();
                super::PreviewImage::Ready {
                    handle: iced::widget::image::Handle::from_rgba(
                        decoded.width,
                        decoded.height,
                        decoded.rgba,
                    ),
                    rgba_bytes,
                }
            }
            Err(_) => super::PreviewImage::Unavailable,
        };
    }
    state.attachments.pending.clear();
}

/// Install one note index: the listing, the open note's links and every
/// later search and link resolution come from it.
pub(super) fn apply_notes(
    state: &mut State,
    outcome: Result<mneme_notes::vault::NoteIndex, NotesFailure>,
) -> iced::Task<Message> {
    let is_inbox_due = outcome.is_ok()
        && ((state.inbox.is_none() && state.inbox_message.is_empty())
            || state.navigation.is_inbox_open
            || state.navigation.is_inbox_stale);
    install_notes(state, outcome);
    let mentions = begin_mentions(state);
    navigation::refresh_link_graph(state);
    if !is_inbox_due {
        return mentions;
    }
    // A new note list reads the inbox once at startup, after a change made
    // outside this window, and on every change while the inbox is shown.
    state.navigation.is_inbox_stale = false;
    iced::Task::batch([mentions, begin_read(state, ReadKind::Inbox, None)])
}

/// Scan mentions against the installed index away from the UI thread.
pub(super) fn begin_mentions(state: &mut State) -> iced::Task<Message> {
    let Some(document) = state
        .controller
        .as_ref()
        .map(|controller| controller.state().document)
    else {
        return iced::Task::none();
    };
    let has_current_links = state.index.as_ref().is_some_and(|index| {
        state.links.as_ref().is_some_and(|links| {
            links.metadata.revision == index.key().revision
                && links.metadata.generation == index.key().generation
                && links.metadata.scope == index.key().scope
                && links.mentions.target == document
        })
    });
    if !has_current_links {
        return iced::Task::none();
    }
    begin_read(state, ReadKind::Mentions, Some(document))
}

/// Read the open note's comments, for the Comments tab.
pub(super) fn begin_comments(state: &mut State) -> iced::Task<Message> {
    let Some(document) = state
        .controller
        .as_ref()
        .map(|controller| controller.state().document)
    else {
        return iced::Task::none();
    };
    begin_read(state, ReadKind::Comments, Some(document))
}

/// Read the open note's media and their recognized text, for the Media tab.
pub(super) fn begin_media(state: &mut State) -> iced::Task<Message> {
    let Some(document) = state
        .controller
        .as_ref()
        .map(|controller| controller.state().document)
    else {
        return iced::Task::none();
    };
    begin_read(state, ReadKind::Media, Some(document))
}

/// A saved embed supersedes the old review immediately, including pending
/// reads. Only the visible tab needs another query now.
pub(super) fn refresh_changed_media(state: &mut State) -> iced::Task<Message> {
    state.media.review = None;
    if state.context_tab == ContextTab::Media && state.controller.is_some() {
        return begin_media(state);
    }
    state.work.reads.next(ReadKind::Media);
    iced::Task::none()
}

/// Install a note's comments when they belong to the note still open.
fn apply_comments(
    state: &mut State,
    outcome: Result<mneme_desktop::model::comments::Discussion, String>,
) {
    match outcome {
        Ok(comments) => {
            let is_current_note = state
                .controller
                .as_ref()
                .is_some_and(|controller| controller.state().document == comments.document);
            if is_current_note {
                state.comments_message = if comments.threads.is_empty() {
                    "No comments on this note yet.".to_owned()
                } else {
                    String::new()
                };
                state.comments = Some(comments);
            }
        }
        Err(error) => {
            state.comments = None;
            state.comments_message = format!("comments unavailable: {error}");
        }
    }
}

/// Install a mention scan only when its note and index revision are current.
fn apply_mentions(state: &mut State, outcome: Result<MentionRead, String>) {
    match outcome {
        Ok(result) => {
            let is_current_note = state
                .controller
                .as_ref()
                .is_some_and(|controller| controller.state().document == result.document);
            let is_current_index = state.index.as_ref().is_some_and(|index| {
                index.key().revision == result.revision && result.report.target == result.document
            });
            let is_current_links = state.links.as_ref().is_some_and(|links| {
                links.metadata.revision == result.revision
                    && links.mentions.target == result.document
            });
            if is_current_note && is_current_index && is_current_links {
                if let Some(links) = state.links.as_mut() {
                    links.mentions = result.report;
                }
                state.links_message.clear();
            }
        }
        Err(error) => state.links_message = format!("unlinked mentions unavailable: {error}"),
    }
}

/// Why a note index read failed, kept typed from the read to the screen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum NotesFailure {
    /// The engine refuses to serve the vault's content, cannot vouch for
    /// it, or a full read refuses the committed state
    /// ([`mneme_desktop::notes::catalog::withholds_index`]): no index read before may
    /// stay installed or feed a later read.
    Withheld(String),
    /// The read failed without saying anything about what was served: the
    /// installed index still describes the last read state.
    Failed(String),
}

impl From<mneme_desktop::model::UiError> for NotesFailure {
    fn from(error: mneme_desktop::model::UiError) -> Self {
        if mneme_desktop::notes::catalog::withholds_index(&error) {
            NotesFailure::Withheld(error.to_string())
        } else {
            NotesFailure::Failed(error.to_string())
        }
    }
}

/// Install one note index result.
///
/// A withheld read removes the installed index and everything derived from
/// it: the listing, the open note's links, search results, previews and the
/// other panels that rendered its content, and every read still running that
/// was handed the old index, so no later request can clone it again.
fn install_notes(state: &mut State, outcome: Result<mneme_notes::vault::NoteIndex, NotesFailure>) {
    match outcome {
        Ok(index) => {
            let listing = mneme_desktop::notes::query::NoteListing::of(&index);
            state.archived_count = listing
                .notes
                .iter()
                .filter(|note| mneme_notes::linking::is_archived_path(&note.path))
                .count();
            state.notes = listing.notes;
            state.notes_total = listing.total;
            state.notes_truncated = listing.truncated;
            state.notes_message.clear();
            state.unmerged = index.unmerged().into_iter().cloned().collect();
            state.index = Some(std::sync::Arc::new(index));
            state.navigation.listing_generation =
                state.navigation.listing_generation.wrapping_add(1);
            state.refresh_embeds();
            refresh_links(state);
            if state
                .controller
                .as_ref()
                .is_some_and(|controller| controller.state().draft.is_none())
            {
                state.sync_settings();
            }
        }
        Err(NotesFailure::Failed(error)) => state.notes_message = error,
        Err(NotesFailure::Withheld(error)) => {
            super::invalidate_content_caches(state, "the workspace withheld the note index");
            state.notes.clear();
            state.notes_total = 0;
            state.notes_truncated = false;
            state.archived_count = 0;
            state.navigation.listing_generation =
                state.navigation.listing_generation.wrapping_add(1);
            state.refresh_embeds();
            state.notes_message = error;
        }
    }
}

/// Apply one search over the note index.
pub(super) fn apply_search(
    state: &mut State,
    outcome: Result<mneme_desktop::notes::query::NoteSearch, String>,
) {
    match outcome {
        Ok(search) => {
            let bounded = if search.exhaustive {
                "complete".to_owned()
            } else if search.index_truncated {
                format!(
                    "index bound reached: at most {} of {} notes were indexed",
                    mneme_notes::vault::INDEX_NOTE_LIMIT,
                    search.total
                )
            } else if !search.skipped.is_empty() {
                format!("incomplete: {} source(s) skipped", search.skipped.len())
            } else {
                "result bound reached; more matches may exist".to_owned()
            };
            state.search_message = format!(
                "{} matching notes shown · scanned {} of {} · {} skipped · {bounded}",
                search.hits.len(),
                search.scanned,
                search.total,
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
    outcome: Result<mneme_desktop::model::views::ViewMetadata, String>,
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
    // The time-travel view is checked against its own generation, with or
    // without an open note.
    views::epistemics::observe_generation(state, metadata.generation);
    views::sync::observe_generation(state, metadata.generation);
    let Some(controller) = state.controller.as_ref() else {
        return iced::Task::none();
    };
    let is_generation_changed = metadata.generation != controller.state().generation;
    let is_revision_changed = metadata.revision != controller.state().revision;
    if !is_generation_changed && !is_revision_changed {
        return iced::Task::none();
    }
    clear_history(state);
    if is_generation_changed {
        // Erasure may have happened: nothing cached from the old generation may
        // be redisplayed, whether or not the open note still loads
        // (DesktopAudit-1, SnapshotCompleteness-12).
        invalidate_content_caches(state, "erasure generation changed");
    }
    // Another actor committed: the next note list reads the inbox again.
    state.navigation.is_inbox_stale = true;
    commands::begin_command(
        state,
        commands::CommandInstruction::Document(commands::DocumentInstruction::Refresh(
            commands::RefreshCause::Changed,
        )),
    )
}

/// Apply one claim or evidence inspector read.
fn apply_claim(
    state: &mut State,
    outcome: Result<mneme_desktop::model::views::audit::ClaimInspector, String>,
) {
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
    outcome: Result<Box<mneme_desktop::model::views::audit::CheckpointInspection>, String>,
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
