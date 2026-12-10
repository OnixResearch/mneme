//! Three-lane non-blocking execution state for the desktop shell.
//!
//! Workspace work is partitioned into three independent lanes so background
//! jobs and reads never stall interactive editing or navigation:
//!
//! 1. **Interactive Read Lane** (`load_generation`, `load_wait`, `reads`,
//!    `read_command`): preemptible and generation-fenced by monotonic `u64`
//!    request generations. Newer navigation or read requests supersede older
//!    in-flight reads instead of refusing input.
//! 2. **Serialized Commit Lane** (`command`): single-writer workspace commits
//!    with a bounded FIFO queue (`MAX_QUEUED_COMMITS`). Never preempts
//!    mid-commit, preserving revision fencing and draft custody while queuing
//!    follow-up commits deterministically against the latest committed revision.
//! 3. **Long-Running Job Lane** (`job`): cancellable background jobs (web clip,
//!    graph/file import, folder sync, exports) with live progress and `Cancel`
//!    support that run concurrently with reads and commits.

use super::*;

/// Maximum queued mutations waiting behind an active serialized commit.
pub(super) const MAX_QUEUED_COMMITS: usize = 16;

/// Which execution lane owns one dispatched desktop command.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub(super) enum ExecutionLane {
    /// Preemptible, generation-fenced read work (`request_gen: u64`).
    InteractiveRead,
    /// Single-writer bounded FIFO commit work.
    SerializedCommit,
    /// Cancellable background job with live progress.
    LongRunningJob,
}

/// The newest storage read this shell dispatched.
///
/// A result applies only while its generation is still the newest, so starting
/// another read, editing the table filter or pressing Escape supersedes a
/// running one (workspace-interface: cancellation for long operations).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum LoadWait {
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
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub(super) enum PanelScope {
    /// The table page only, after a filter, sort or page change.
    Table,
    /// Every panel and the link list, after a commit or a note load.
    All,
}

/// Status text shown while a note load runs.
pub(super) const LOAD_STATUS_NOTE: &str =
    "loading the note and its panels · Esc cancels; another load supersedes this one";
/// Status text shown while a panel reload runs.
pub(super) const LOAD_STATUS_PANELS: &str =
    "reloading panels · Esc cancels; a newer filter or load supersedes this one";

/// One serialized commit waiting in the bounded FIFO commit queue.
#[derive(Clone)]
pub(super) struct QueuedCommit {
    pub(super) instruction: commands::CommandInstruction,
    /// The document that was open when a document-scoped commit was queued, so
    /// navigating away before drain skips the stale-subject commit safely.
    pub(super) target_document: Option<mneme_core::RecordId>,
}

/// Preemptible interactive read command lane (`ListDrafts`, `PreviewReplace`).
#[derive(Default)]
pub(super) struct ReadCommandLane {
    pub(super) instruction: Option<commands::CommandInstruction>,
    /// Monotonic generation fence; any older completion is dropped cleanly.
    pub(super) request_gen: u64,
    pub(super) status: String,
    pub(super) subject: Option<mneme_core::RecordId>,
}

impl ReadCommandLane {
    pub(super) fn is_running(&self) -> bool {
        self.instruction.is_some()
    }

    /// Supersede any running read command so its stale completion is ignored.
    pub(super) fn cancel(&mut self) -> bool {
        if self.instruction.take().is_none() {
            return false;
        }
        self.request_gen = self.request_gen.saturating_add(1);
        self.status.clear();
        self.subject = None;
        true
    }
}

/// Active cancellable background export tracked on the Long-Running Job Lane.
pub(super) struct ExportJob {
    pub(super) generation: u64,
    pub(super) kind: ExportKind,
    pub(super) control: commands::CommandControl,
    pub(super) is_cancel_requested: bool,
    pub(super) status: String,
}

impl ExportJob {
    pub(super) fn label(&self) -> &'static str {
        match self.kind {
            ExportKind::NoteHtml => "exporting note as HTML",
            ExportKind::NotePdf => "exporting note as PDF",
            ExportKind::Site => "exporting vault site",
        }
    }
}

/// Cancellable background job lane (web clip, graph/file import, folder sync, exports).
#[derive(Default)]
pub(super) struct JobLane {
    pub(super) instruction: Option<commands::CommandInstruction>,
    pub(super) generation: u64,
    pub(super) status: String,
    pub(super) edit_mark: u64,
    pub(super) control: Option<commands::CommandControl>,
    pub(super) is_cancel_requested: bool,
    pub(super) export: Option<ExportJob>,
    pub(super) export_generation: u64,
}

impl JobLane {
    pub(super) fn is_command_running(&self) -> bool {
        self.instruction.is_some()
    }

    pub(super) fn is_export_running(&self) -> bool {
        self.export.is_some()
    }

    pub(super) fn is_busy(&self) -> bool {
        self.is_command_running() || self.is_export_running()
    }
}

/// Storage work the shell dispatched across all three typed execution lanes.
///
/// Nothing here is note content: it records how work is dispatched, which
/// generation of each lane is current, queued serialized commits, and active
/// cancellable background jobs.
#[derive(Default)]
pub(super) struct Work {
    /// How this shell dispatches workspace reads and commands.
    pub(super) dispatch: LoadDispatch,
    /// The newest interactive load generation (`request_gen`); older results drop.
    pub(super) load_generation: u64,
    /// The read that is currently allowed to change the screen.
    pub(super) load_wait: LoadWait,
    /// Progress of the newest storage read, shown beside the outcome message.
    pub(super) load_status: String,
    /// The newest generation of every background read kind.
    pub(super) reads: reads::ReadGens,
    /// Preemptible read-only command lane (`ListDrafts`, `PreviewReplace`).
    pub(super) read_command: ReadCommandLane,
    /// Serialized Commit Lane (active single writer + bounded FIFO queue).
    pub(super) command: commands::InFlight,
    /// Long-Running Job Lane (cancellable clip, import, folder sync, export).
    pub(super) job: JobLane,
}

impl Work {
    /// Whether a single-writer commit is currently active on the Commit Lane.
    pub(super) fn has_active_commit(&self) -> bool {
        self.command.instruction.is_some()
    }

    /// Number of mutations waiting in the bounded FIFO Commit Lane queue.
    pub(super) fn queued_commits(&self) -> usize {
        self.command.queue.len()
    }

    /// Whether any cancellable background job or export is running.
    pub(super) fn has_active_job(&self) -> bool {
        self.job.is_busy()
    }

    /// Whether any interactive read load or read command is running.
    pub(super) fn has_active_read(&self) -> bool {
        self.load_wait != LoadWait::Idle || self.read_command.is_running()
    }

    /// Whether any workspace lane currently has work in flight.
    pub(super) fn has_any_work(&self) -> bool {
        self.has_active_commit() || self.has_active_job() || self.has_active_read()
    }

    /// Live progress fragments from every active lane for the status bar.
    pub(super) fn status_fragments(&self) -> Vec<String> {
        let mut fragments = Vec::new();
        if !self.command.status.is_empty() {
            let queued = self.queued_commits();
            if queued > 0 {
                fragments.push(format!("{} ({queued} queued)", self.command.status));
            } else {
                fragments.push(self.command.status.clone());
            }
        }
        if !self.job.status.is_empty() {
            fragments.push(self.job.status.clone());
        }
        if let Some(export) = self.job.export.as_ref()
            && !export.status.is_empty()
        {
            fragments.push(export.status.clone());
        }
        if !self.read_command.status.is_empty() {
            fragments.push(self.read_command.status.clone());
        }
        if !self.load_status.is_empty() {
            fragments.push(self.load_status.clone());
        }
        fragments
    }
}
