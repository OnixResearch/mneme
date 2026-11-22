//! Native handwriting intake, durable jobs and exact original-page navigation.
//! Admission, rendering and inference belong to the shared pages/worker adapters.

use super::*;

mod intake;
mod jobs;
pub(in crate::shell::desktop) mod preview;

pub(in crate::shell::desktop) const TICK: std::time::Duration =
    std::time::Duration::from_millis(500);

type PreparedJob = std::sync::Arc<mneme_consolidation::recognition::Job>;

#[derive(Debug)]
pub(in crate::shell::desktop) struct Found {
    capture: mneme_core::SourcePin,
    job: Option<PreparedJob>,
    status: Result<Option<Summary>, String>,
}

#[derive(Debug, Default)]
pub(in crate::shell::desktop) struct Panel {
    pub(in crate::shell::desktop) settings:
        Option<mneme_desktop::notes::workers::handwriting::Settings>,
    pub(in crate::shell::desktop) renderer: Option<mneme_desktop::model::media::pages::Renderer>,
    pub(in crate::shell::desktop) configuration_error: Option<String>,
    pub(in crate::shell::desktop) renderer_error: Option<String>,
    pub(in crate::shell::desktop) import_path: String,
    pub(in crate::shell::desktop) export_path: String,
    pub(in crate::shell::desktop) message: String,
    pub(in crate::shell::desktop) statuses:
        std::collections::BTreeMap<mneme_core::SourcePin, Result<Option<Summary>, String>>,
    /// Status reads reuse definitions; every actual invocation hashes artifacts afresh.
    jobs: std::collections::BTreeMap<mneme_core::SourcePin, PreparedJob>,
    /// The recognizer profile status reads find jobs with, hashed once per
    /// settings load instead of once per capture whenever a note opens.
    profile: Profiling,
    pub(in crate::shell::desktop) preview: Option<preview::Shown>,
    queue: std::collections::VecDeque<intake::Input>,
    importing: bool,
    running: Option<jobs::Running>,
    lifetime: u64,
    generation: u64,
    import_generation: u64,
    status_generation: u64,
    pub(in crate::shell::desktop) preview_generation: u64,
    export_generation: u64,
}

/// Where the status reads' recognizer profile stands. Hashing it reads every
/// model and runtime artifact, gigabytes for the official pipeline.
#[derive(Debug, Default)]
enum Profiling {
    #[default]
    Unknown,
    Reading,
    Ready(std::sync::Arc<mneme_desktop::notes::workers::handwriting::Profile>),
    Failed(String),
}

/// Every attempted page is visible, including empty and failed pages.
#[derive(Clone, Debug)]
pub(in crate::shell::desktop) struct Summary {
    pub(in crate::shell::desktop) state: mneme_consolidation::recognition::JobState,
    pub(in crate::shell::desktop) published: usize,
    pub(in crate::shell::desktop) total: usize,
    pub(in crate::shell::desktop) pages: Vec<String>,
}

impl Summary {
    fn of(report: &mneme_consolidation::recognition::Report) -> Self {
        Summary {
            state: report.state,
            published: report.published,
            total: report.total,
            pages: report
                .units
                .iter()
                .enumerate()
                .map(|(index, unit)| {
                    let detail = unit.detail.as_deref().unwrap_or("");
                    let reading = if unit.run.is_some() {
                        "recognition result retained"
                    } else {
                        "no recognized text"
                    };
                    format!(
                        "page {} · {:?} · {reading} {detail}",
                        index.saturating_add(1),
                        unit.state
                    )
                })
                .collect(),
        }
    }
}

/// A read belongs to a document, scope and *current* eligibility generation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::shell::desktop) struct Fence {
    document: mneme_core::RecordId,
    scope: mneme_core::ScopeId,
    generation: u64,
}

impl Fence {
    pub(in crate::shell::desktop) fn of(state: &State) -> Option<Self> {
        let document = state.controller.as_ref()?.state();
        document.unavailable.is_none().then(|| Fence {
            document: document.document,
            scope: document.scope.clone(),
            generation: document.generation,
        })
    }

    fn is_current(&self, state: &State) -> bool {
        Self::of(state).as_ref() == Some(self)
    }
}

#[derive(Clone, Debug)]
pub(in crate::shell::desktop) enum Event {
    ImportPath(String),
    Import,
    Paste,
    Clipboard {
        lifetime: u64,
        outcome: Delivery<Result<Option<mneme_desktop::notes::intake::transfer::Held>, String>>,
    },
    Imported {
        generation: u64,
        outcome: Delivery<Result<mneme_desktop::model::media::pages::Imported, String>>,
    },
    Recognize {
        capture: mneme_core::SourcePin,
        reprocess: bool,
    },
    Prepared {
        generation: u64,
        outcome: Delivery<Result<PreparedJob, String>>,
    },
    Cancel,
    Tick,
    Progress {
        generation: u64,
        outcome: Result<Option<Summary>, String>,
    },
    Finished {
        generation: u64,
        outcome: Result<Summary, String>,
    },
    Statuses {
        generation: u64,
        fence: Fence,
        statuses: Delivery<Vec<Found>>,
    },
    Profiled {
        lifetime: u64,
        outcome: Delivery<Result<mneme_desktop::notes::workers::handwriting::Profile, String>>,
    },
    View {
        capture: mneme_core::SourcePin,
        page: u32,
    },
    Preview {
        generation: u64,
        fence: Fence,
        capture: mneme_core::SourcePin,
        page: u32,
        outcome: Delivery<Result<preview::Pixels, String>>,
    },
    ExportPath(String),
    Export(mneme_core::SourcePin),
    Exported {
        generation: u64,
        outcome: Result<String, String>,
    },
}

pub(in crate::shell::desktop) fn load(state: &mut State) {
    if let Some(running) = state.pages.running.take() {
        running.control.cancel();
    }
    state.pages.lifetime = state.pages.lifetime.saturating_add(1);
    state.pages.generation = state.pages.generation.saturating_add(1);
    state.pages.import_generation = state.pages.import_generation.saturating_add(1);
    state.pages.export_generation = state.pages.export_generation.saturating_add(1);
    state.pages.importing = false;
    state.pages.queue.clear();
    state.pages.statuses.clear();
    state.pages.jobs.clear();
    state.pages.profile = Profiling::Unknown;
    preview::invalidate(state);
    let directory = state.settings_dir.as_deref();
    match mneme_desktop::notes::workers::handwriting::Settings::load(directory) {
        Ok(settings) => {
            state.pages.settings = settings;
            state.pages.configuration_error = None;
        }
        Err(reason) => {
            state.pages.settings = None;
            state.pages.configuration_error = Some(reason);
        }
    }
    match mneme_desktop::model::media::pages::Renderer::load(directory) {
        Ok(renderer) => {
            state.pages.renderer = renderer;
            state.pages.renderer_error = None;
        }
        Err(reason) => {
            state.pages.renderer = None;
            state.pages.renderer_error = Some(reason);
        }
    }
}

pub(in crate::shell::desktop) fn is_ticking(state: &State) -> bool {
    state.pages.running.is_some()
}

pub(in crate::shell::desktop) fn update(state: &mut State, event: Event) -> iced::Task<Message> {
    match event {
        Event::View { capture, page } => preview::navigate(state, capture, page),
        Event::Preview {
            generation,
            fence,
            capture,
            page,
            outcome,
        } => {
            // A delivery for an older view or a moved vault is dropped unseen.
            if generation == state.pages.preview_generation && fence.is_current(state) {
                preview::loaded(state, capture, page, &outcome);
            }
            iced::Task::none()
        }
        event @ (Event::Recognize { .. }
        | Event::Prepared { .. }
        | Event::Cancel
        | Event::Tick
        | Event::Progress { .. }
        | Event::Finished { .. }
        | Event::Statuses { .. }
        | Event::Profiled { .. }) => jobs::update(state, event),
        event => intake::update(state, event),
    }
}

pub(in crate::shell::desktop) fn refresh(state: &mut State) -> iced::Task<Message> {
    let preview = preview::follow_focus(state);
    let jobs = jobs::refresh(state);
    iced::Task::batch([preview, jobs])
}

pub(in crate::shell::desktop) fn import_file(
    state: &mut State,
    path: std::path::PathBuf,
) -> iced::Task<Message> {
    intake::enqueue(state, intake::Input::File(path))
}

pub(in crate::shell::desktop) fn import_image(
    state: &mut State,
    bytes: Vec<u8>,
) -> iced::Task<Message> {
    intake::enqueue(state, intake::Input::Clipboard(bytes))
}

pub(in crate::shell::desktop) fn running_capture(state: &State) -> Option<mneme_core::SourcePin> {
    state.pages.running.as_ref().map(|running| running.capture)
}
