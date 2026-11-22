//! One durable page job at a time. Late preparation/progress/results are fenced.

use super::*;

/// Explicit finite request history per pinned recognizer/capture definition.

#[derive(Debug)]
pub(super) struct Running {
    pub(super) capture: mneme_core::SourcePin,
    pub(super) control: mneme_recall::inference::InvocationControl,
    fence: Fence,
    generation: u64,
    job: Option<PreparedJob>,
    polling: bool,
}

pub(super) fn update(state: &mut State, event: Event) -> iced::Task<Message> {
    match event {
        Event::Recognize { capture, reprocess } => begin(state, capture, reprocess),
        Event::Prepared {
            generation,
            outcome,
        } => prepared(state, generation, &outcome),
        Event::Cancel => {
            if let Some(running) = state.pages.running.as_ref() {
                running.control.cancel();
                state.pages.message =
                    "Stopping recognition; published pages stay, unfinished pages can be retried."
                        .to_owned();
            }
            iced::Task::none()
        }
        Event::Tick => progress(state),
        Event::Progress {
            generation,
            outcome,
        } => {
            let is_current = state
                .pages
                .running
                .as_ref()
                .is_some_and(|running| running.fence.is_current(state));
            if let Some(running) = state
                .pages
                .running
                .as_mut()
                .filter(|running| running.generation == generation)
            {
                running.polling = false;
                if is_current {
                    state.pages.statuses.insert(running.capture, outcome);
                }
            }
            iced::Task::none()
        }
        Event::Finished {
            generation,
            outcome,
        } => finished(state, generation, outcome),
        Event::Statuses {
            generation,
            fence,
            statuses,
        } => {
            apply_statuses(state, generation, &fence, statuses);
            iced::Task::none()
        }
        Event::Profiled { lifetime, outcome } => profiled(state, lifetime, &outcome),
        _ => iced::Task::none(),
    }
}

/// A status batch is applied only for the generation it was requested under and
/// while its fence still names the open document.
fn apply_statuses(
    state: &mut State,
    generation: u64,
    fence: &Fence,
    statuses: Delivery<Vec<Found>>,
) {
    if generation != state.pages.status_generation || !fence.is_current(state) {
        return;
    }
    let Some(statuses) = statuses.take() else {
        return;
    };
    for Found {
        capture,
        job,
        status,
    } in statuses
    {
        record_status(state, capture, job, status);
    }
}

/// The capture that holds the live job keeps its live status; every other
/// capture records the durable one it was just read from.
fn record_status(
    state: &mut State,
    capture: mneme_core::SourcePin,
    job: Option<PreparedJob>,
    status: Result<Option<Summary>, String>,
) {
    if running_capture(state) == Some(capture) {
        return;
    }
    if let Some(job) = job {
        state.pages.jobs.insert(capture, job);
    }
    state.pages.statuses.insert(capture, status);
}

fn is_page(state: &State, capture: mneme_core::SourcePin) -> bool {
    state
        .media
        .review
        .as_ref()
        .and_then(|review| review.medium(capture))
        .is_some_and(|medium| {
            matches!(
                medium.kind,
                mneme_notes::linking::media::Medium::Image
                    | mneme_notes::linking::media::Medium::Pages
            ) && matches!(
                medium.original,
                mneme_desktop::model::media::Original::Retained
            )
        })
}

fn begin(
    state: &mut State,
    capture: mneme_core::SourcePin,
    reprocess: bool,
) -> iced::Task<Message> {
    if state.pages.running.is_some() {
        state.pages.message =
            "A handwriting job is already running; cancel it or wait for it.".to_owned();
        return iced::Task::none();
    }
    if !is_page(state, capture) {
        state.pages.message =
            "Open a retained image or PDF in this note before recognizing it.".to_owned();
        return iced::Task::none();
    }
    let (Some(settings), Some(vault)) = (state.pages.settings.clone(), state.vault.clone()) else {
        state.pages.message =
            "Configure handwriting.json to recognize handwriting. The original remains available."
                .to_owned();
        return iced::Task::none();
    };
    let Some(fence) = Fence::of(state) else {
        return iced::Task::none();
    };
    state.pages.generation = state.pages.generation.saturating_add(1);
    let generation = state.pages.generation;
    state.pages.running = Some(Running {
        capture,
        control: mneme_recall::inference::InvocationControl::new(),
        fence,
        generation,
        job: None,
        polling: false,
    });
    state.pages.message = "Preparing the pinned handwriting pipeline…".to_owned();
    iced::Task::perform(
        async move {
            let job = mneme_desktop::notes::workers::handwriting::job(&vault, capture, &settings)?;
            let job = mneme_desktop::model::media::requested_job(
                &vault,
                job,
                if reprocess {
                    mneme_desktop::model::media::Request::Reprocess
                } else {
                    mneme_desktop::model::media::Request::Newest
                },
            )?;
            Ok(std::sync::Arc::new(job))
        },
        move |outcome| {
            Message::Pages(Event::Prepared {
                generation,
                outcome: Delivery::new(outcome),
            })
        },
    )
}

fn prepared(
    state: &mut State,
    generation: u64,
    outcome: &Delivery<Result<PreparedJob, String>>,
) -> iced::Task<Message> {
    if state
        .pages
        .running
        .as_ref()
        .is_none_or(|running| running.generation != generation)
    {
        return iced::Task::none();
    }
    if state
        .pages
        .running
        .as_ref()
        .is_none_or(|running| !running.fence.is_current(state))
    {
        if let Some(running) = state.pages.running.take() {
            running.control.cancel();
        }
        return iced::Task::none();
    }
    let Some(outcome) = outcome.take() else {
        return iced::Task::none();
    };
    let job = match outcome {
        Ok(job) => job,
        Err(error) => return finished(state, generation, Err(error)),
    };
    state.pages.jobs.insert(job.media, job.clone());
    let (Some(running), Some(vault)) = (state.pages.running.as_mut(), state.vault.clone()) else {
        return iced::Task::none();
    };
    running.job = Some(job.clone());
    let control = running.control.clone();
    state.pages.message =
        "Recognizing handwriting; corrections stay selected over machine output.".to_owned();
    iced::Task::perform(
        async move {
            vault
                .run_job(&job, &control)
                .map(|report| Summary::of(&report))
                .map_err(|error| error.to_string())
        },
        move |outcome| {
            Message::Pages(Event::Finished {
                generation,
                outcome,
            })
        },
    )
}

fn progress(state: &mut State) -> iced::Task<Message> {
    let (Some(running), Some(vault)) = (state.pages.running.as_mut(), state.vault.clone()) else {
        return iced::Task::none();
    };
    if running.polling {
        return iced::Task::none();
    }
    let Some(job) = running.job.clone() else {
        return iced::Task::none();
    };
    running.polling = true;
    let generation = running.generation;
    iced::Task::perform(
        async move {
            vault
                .job_status(&job)
                .map(|report| report.as_ref().map(Summary::of))
                .map_err(|error| error.to_string())
        },
        move |outcome| {
            Message::Pages(Event::Progress {
                generation,
                outcome,
            })
        },
    )
}

fn finished(
    state: &mut State,
    generation: u64,
    outcome: Result<Summary, String>,
) -> iced::Task<Message> {
    if state
        .pages
        .running
        .as_ref()
        .is_none_or(|running| running.generation != generation)
    {
        return iced::Task::none();
    }
    let Some(running) = state.pages.running.take() else {
        return iced::Task::none();
    };
    if !running.fence.is_current(state) {
        // Refresh the authorized index, never install another note's result
        // or a pre-barrier diagnostic into the current Media panel.
        return reads::begin_read(state, reads::ReadKind::Notes, None);
    }
    let identity = running
        .job
        .as_ref()
        .map_or("unprepared", |job| job.job_id.as_str());
    state.pages.message = match &outcome {
        Ok(summary) => format!(
            "Handwriting job {identity} {:?}: {} of {} pages published. Inspect per-page status and originals; publication does not prove full region coverage.",
            summary.state, summary.published, summary.total
        ),
        Err(error) => format!("Recognition unavailable: {error}. The original is retained."),
    };
    state
        .pages
        .statuses
        .insert(running.capture, outcome.map(Some));
    iced::Task::batch([
        reads::begin_media(state),
        reads::begin_read(state, reads::ReadKind::Notes, None),
    ])
}

pub(super) fn refresh(state: &mut State) -> iced::Task<Message> {
    let (Some(settings), Some(vault), Some(fence), Some(review)) = (
        state.pages.settings.clone(),
        state.vault.clone(),
        Fence::of(state),
        state.media.review.as_ref(),
    ) else {
        return iced::Task::none();
    };
    let captures = job_captures(state, review);
    if captures.is_empty() {
        return iced::Task::none();
    }
    // Captures that keep their prepared job need no profile; any other waits
    // for the one read of it.
    let is_profile_needed = captures.iter().any(|(_, kept)| kept.is_none());
    let profile = match &state.pages.profile {
        Profiling::Ready(profile) => Ok(profile.clone()),
        Profiling::Failed(error) => Err(error.clone()),
        Profiling::Reading | Profiling::Unknown if !is_profile_needed => {
            Err("the recognizer profile has not been read".to_owned())
        }
        Profiling::Reading => return iced::Task::none(),
        Profiling::Unknown => return read_profile(state, settings),
    };
    state.pages.status_generation = state.pages.status_generation.saturating_add(1);
    let generation = state.pages.status_generation;
    iced::Task::perform(
        async move {
            let statuses = captures
                .into_iter()
                .map(|(capture, kept)| read_status(&vault, &settings, &profile, (capture, kept)))
                .collect();
            (fence, statuses)
        },
        move |(fence, statuses)| {
            Message::Pages(Event::Statuses {
                generation,
                fence,
                statuses: Delivery::new(statuses),
            })
        },
    )
}

/// Hash the recognizer profile once, on its own thread; its arrival refreshes
/// the statuses that were waiting for it. The hash reads the whole recognizer
/// installation (gigabytes), and the original page's display is returned in
/// the same batch, so it must not wait for it.
fn read_profile(
    state: &mut State,
    settings: mneme_desktop::notes::workers::handwriting::Settings,
) -> iced::Task<Message> {
    state.pages.profile = Profiling::Reading;
    let lifetime = state.pages.lifetime;
    let hashed = off_thread("mneme-recognizer-profile", move || settings.profile());
    iced::Task::perform(
        async move { hashed.await.and_then(std::convert::identity) },
        move |outcome| {
            Message::Pages(Event::Profiled {
                lifetime,
                outcome: Delivery::new(outcome),
            })
        },
    )
}

/// Run blocking `work` on its own named thread. Tasks returned together are
/// polled as one stream, so work that blocked while polled would hold back
/// every task returned beside it.
fn off_thread<T: Send + 'static>(
    name: &'static str,
    work: impl FnOnce() -> T + Send + 'static,
) -> impl Future<Output = Result<T, String>> + Send + 'static {
    let (sender, receiver) = iced::futures::channel::oneshot::channel();
    let started = std::thread::Builder::new()
        .name(name.to_owned())
        .spawn(move || {
            // Nothing waits once the vault that asked was closed.
            if sender.send(work()).is_err() {
                eprintln!("{name} finished after nothing waited for it");
            }
        });
    async move {
        let worker = started.map_err(|error| format!("{name} could not start: {error}"))?;
        // Await delivery before joining so the batched UI tasks never wait on the hash.
        let result = receiver.await;
        worker.join().map_err(|_| format!("{name} panicked"))?;
        result.map_err(|_| format!("{name} stopped before it finished"))
    }
}

/// Keep the profile for this settings load, then read the statuses it gates.
fn profiled(
    state: &mut State,
    lifetime: u64,
    outcome: &Delivery<Result<mneme_desktop::notes::workers::handwriting::Profile, String>>,
) -> iced::Task<Message> {
    if lifetime != state.pages.lifetime {
        return iced::Task::none();
    }
    let Some(outcome) = outcome.take() else {
        return iced::Task::none();
    };
    state.pages.profile = match outcome {
        Ok(profile) => Profiling::Ready(std::sync::Arc::new(profile)),
        Err(error) => Profiling::Failed(error),
    };
    refresh(state)
}

/// Every retained image/page capture with the job already prepared for it, so a
/// retry keeps its exact operation instead of being prepared again.
fn job_captures(
    state: &State,
    review: &crate::model::media::Review,
) -> Vec<(mneme_core::SourcePin, Option<PreparedJob>)> {
    review
        .media
        .iter()
        .filter(|medium| {
            matches!(
                medium.kind,
                mneme_notes::linking::media::Medium::Image
                    | mneme_notes::linking::media::Medium::Pages
            )
        })
        .filter(|medium| {
            matches!(
                medium.original,
                mneme_desktop::model::media::Original::Retained
            )
        })
        .map(|medium| (medium.pin, state.pages.jobs.get(&medium.pin).cloned()))
        .collect()
}

/// One capture's durable job and status; a preparation failure is reported as
/// that capture's status rather than failing the whole batch.
fn read_status(
    vault: &crate::notes::Vault,
    settings: &mneme_desktop::notes::workers::handwriting::Settings,
    profile: &Result<std::sync::Arc<mneme_desktop::notes::workers::handwriting::Profile>, String>,
    (capture, kept): (mneme_core::SourcePin, Option<PreparedJob>),
) -> Found {
    let job = match kept {
        Some(job) => Ok(job),
        None => profile
            .clone()
            .and_then(|profile| {
                mneme_desktop::notes::workers::handwriting::job_for_profile(
                    vault, capture, settings, &profile,
                )
            })
            .and_then(|job| {
                mneme_desktop::model::media::requested_job(
                    vault,
                    job,
                    mneme_desktop::model::media::Request::Newest,
                )
            })
            .map(std::sync::Arc::new),
    };
    match job {
        Ok(job) => {
            let status = vault
                .job_status(&job)
                .map_err(|error| error.to_string())
                .map(|report| report.as_ref().map(Summary::of));
            Found {
                capture,
                job: Some(job),
                status,
            }
        }
        Err(error) => Found {
            capture,
            job: None,
            status: Err(error),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn running_state() -> (tempfile::TempDir, State, u64) {
        let temp = tempfile::tempdir().expect("private fixture");
        mneme_store::Workspace::create(
            temp.path(),
            mneme_store::WorkspaceConfig::new(
                Box::new(mneme_store::SystemClock),
                Box::new(mneme_store::NoFaults),
            ),
        )
        .expect("workspace");
        let scope = parse_scope("project:handwriting").expect("scope");
        let vault =
            mneme_desktop::notes::Vault::open(temp.path(), "page-state-test", scope.clone());
        let document = vault
            .create_note("Job owner", mneme_notes::Format::Markdown)
            .expect("note");
        let mut state = State::new(Config {
            workspace: temp.path().to_path_buf(),
            scope,
            document: Some(document),
            is_folder: false,
            settings: None,
        });
        let fence = Fence::of(&state).expect("available job owner");
        let generation = state.pages.generation.saturating_add(1);
        state.pages.running = Some(Running {
            capture: mneme_core::SourcePin::new(
                mneme_core::RecordId::from_bytes([0x41; 16]),
                mneme_core::RevisionId::from_bytes([0x42; 16]),
            ),
            control: mneme_recall::inference::InvocationControl::new(),
            fence,
            generation,
            job: None,
            polling: true,
        });
        (temp, state, generation)
    }

    #[test]
    fn another_notes_job_progress_and_completion_never_enter_the_current_panel() {
        let (_temp, mut state, generation) = running_state();
        let vault = state.vault.clone().expect("vault");
        let document = vault
            .create_note("Other note", mneme_notes::Format::Markdown)
            .expect("other note");
        crate::shell::desktop::adopt_controller(
            &mut state,
            vault.open_note(document).expect("other controller"),
        );
        state.pages.message = "Current note notice".to_owned();
        let _ = update(
            &mut state,
            Event::Progress {
                generation,
                outcome: Err("old private diagnostic".to_owned()),
            },
        );
        assert!(
            state.pages.statuses.is_empty(),
            "late progress repopulated the invalidated panel"
        );
        let _ = update(
            &mut state,
            Event::Finished {
                generation,
                outcome: Err("old private diagnostic".to_owned()),
            },
        );
        assert!(
            state.pages.statuses.is_empty(),
            "late completion repopulated another note's panel"
        );
        assert_eq!(state.pages.message, "Current note notice");
        assert!(
            state.pages.running.is_none(),
            "the completed runner was not released"
        );
    }

    #[test]
    fn preparation_after_its_note_closes_does_not_dispatch_or_report_an_old_error() {
        let (_temp, mut state, generation) = running_state();
        state.controller = None;
        state.pages.message = "No note open".to_owned();
        let _ = update(
            &mut state,
            Event::Prepared {
                generation,
                outcome: Delivery::new(Err("old private configuration".to_owned())),
            },
        );
        assert!(
            state.pages.running.is_none(),
            "preparation outlived its note"
        );
        assert!(state.pages.jobs.is_empty());
        assert_eq!(state.pages.message, "No note open");
    }

    /// Wakes the test thread that polls.
    struct Unpark(std::thread::Thread);

    impl std::task::Wake for Unpark {
        fn wake(self: std::sync::Arc<Self>) {
            self.0.unpark();
        }
    }

    /// Work hashed off the poll leaves the tasks batched with it free: the
    /// original page's display must not wait for a recognizer profile.
    #[test]
    fn polling_never_waits_for_the_blocking_work() {
        let (release, gate) = std::sync::mpsc::sync_channel::<()>(1);
        let mut waiting = std::pin::pin!(off_thread("mneme-test-blocking", move || {
            gate.recv_timeout(std::time::Duration::from_secs(5)).is_ok()
        }));
        let waker = std::task::Waker::from(std::sync::Arc::new(Unpark(std::thread::current())));
        let mut context = std::task::Context::from_waker(&waker);
        // Work run inside the poll would block here until its timeout and
        // report that it was never released.
        assert!(waiting.as_mut().poll(&mut context).is_pending());
        release.send(()).expect("the work waits for its release");
        let outcome = loop {
            match waiting.as_mut().poll(&mut context) {
                std::task::Poll::Ready(outcome) => break outcome,
                std::task::Poll::Pending => std::thread::park(),
            }
        };
        assert_eq!(outcome, Ok(true));
    }
}
