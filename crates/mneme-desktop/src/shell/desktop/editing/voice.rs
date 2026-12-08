//! Voice notes: recording or importing audio as a note, recovering a
//! recording the program stopped during, and transcribing a note's audio
//! with the configured recognizer.
//!
//! A transcription is prepared in the background (the recognizer's
//! identities read afresh, the original planned into units that end in
//! pauses) and then run as a background job; its progress is read from the
//! job's saved state while it runs, and a cancelled, partial or failed job
//! continues where it stopped. Plans are kept per original, so reading
//! where transcriptions stand decodes each original once.

use super::*;

/// Most bytes an imported audio file may hold, read before admission.
/// How often progress is read and the recording's length is shown.
pub(in crate::shell::desktop) const VOICE_TICK: std::time::Duration =
    std::time::Duration::from_millis(500);
/// The most recordings one vault keeps waiting for recovery.
const MAX_INTERRUPTED: usize = 64;

/// Recognizer identities read in the background, to keep.
type Identities = Option<Box<mneme_consolidation::recognition::Recognizer>>;
/// Each original's job report, as the tab shows it.
type Statuses = Result<Vec<Found>, String>;
/// A transcription job, prepared in the background.
type PreparedJob = Result<Box<mneme_consolidation::recognition::Job>, String>;

/// Where one original's transcription stands, and its plan when it was
/// made for this read.
#[derive(Clone, Debug)]
pub(in crate::shell::desktop) struct Found {
    capture: mneme_core::SourcePin,
    status: Result<Option<Summary>, String>,
    plan: Option<Vec<u64>>,
}

/// What the voice-note controls hold between messages.
#[derive(Debug, Default)]
pub(in crate::shell::desktop) struct Panel {
    pub(in crate::shell::desktop) recognizer: Recognizer,
    /// Where each audio original's transcription stands.
    pub(in crate::shell::desktop) transcriptions:
        std::collections::BTreeMap<mneme_core::SourcePin, Transcription>,
    /// Persisted local speaker diarization per audio original.
    pub(in crate::shell::desktop) diarizations:
        std::collections::BTreeMap<mneme_core::SourcePin, DiarizationView>,
    /// Active proposed meeting-memory records backed by each audio original.
    pub(in crate::shell::desktop) proposals: std::collections::BTreeMap<
        mneme_core::SourcePin,
        Vec<mneme_desktop::notes::workers::recognizer::diarization::CommittedMeetingProposal>,
    >,
    /// In-scope workspace entities available for speaker binding.
    pub(in crate::shell::desktop) entity_candidates:
        Vec<mneme_desktop::notes::workers::recognizer::diarization::SpeakerEntityCandidate>,
    /// Per `(capture, speaker_id)` entity-binding text input buffer.
    pub(in crate::shell::desktop) bind_inputs:
        std::collections::BTreeMap<(mneme_core::SourcePin, String), String>,
    /// Active in-place text edit of one diarized speaker turn.
    pub(in crate::shell::desktop) turn_edit: Option<TurnEdit>,
    running: Option<Running>,
    pub(in crate::shell::desktop) recording: Option<mneme_desktop::model::audio::Recording>,
    pub(in crate::shell::desktop) import_path: String,
    /// Recordings of this vault left behind when the program stopped.
    pub(in crate::shell::desktop) interrupted: Vec<std::path::PathBuf>,
    /// The recording asked to be discarded, until it is confirmed.
    pub(in crate::shell::desktop) pending_discard: Option<std::path::PathBuf>,
    /// The recording being finished and committed, stopped or recovered,
    /// until its import settles; it is never offered for recovery meanwhile.
    pub(in crate::shell::desktop) finishing: Option<std::path::PathBuf>,
    /// Each original's unit ends under the configured recognizer.
    plans: std::collections::BTreeMap<mneme_core::SourcePin, Vec<u64>>,
    pub(in crate::shell::desktop) message: String,
}

/// Speaker diarization state for one audio original.
#[derive(Clone, Debug, PartialEq)]
pub(in crate::shell::desktop) enum DiarizationView {
    Running,
    Ready(Box<mneme_desktop::notes::workers::recognizer::diarization::PersistedDiarization>),
    Unavailable(String),
}

/// An unsaved in-place correction to one diarized speaker turn.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::shell::desktop) struct TurnEdit {
    pub(in crate::shell::desktop) capture: mneme_core::SourcePin,
    pub(in crate::shell::desktop) turn_index: u32,
    pub(in crate::shell::desktop) buffer: String,
}

/// Loaded diarization and meeting proposals for one capture.
#[derive(Clone, Debug)]
pub(in crate::shell::desktop) struct DiarizationSnapshot {
    capture: mneme_core::SourcePin,
    diarization: Result<
        Option<mneme_desktop::notes::workers::recognizer::diarization::PersistedDiarization>,
        String,
    >,
    proposals:
        Vec<mneme_desktop::notes::workers::recognizer::diarization::CommittedMeetingProposal>,
}

/// Whether finishing a diarization edit should also reload the Media tab.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::shell::desktop) enum DiarizationRefresh {
    Keep,
    ReloadMedia,
}

/// The configured recognizer.
#[derive(Debug, Default)]
pub(in crate::shell::desktop) enum Recognizer {
    #[default]
    NotConfigured,
    Configured {
        settings: Box<mneme_desktop::notes::workers::recognizer::Settings>,
        /// Its identities, once read.
        identities: Identities,
    },
    /// It is configured but cannot run, and why.
    Unusable(String),
}

/// Where one original's transcription stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::shell::desktop) enum Transcription {
    NotQueued,
    Running { published: usize, total: usize },
    Settled(Summary),
    Unavailable(String),
}

/// A job's report, as the tab shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::shell::desktop) struct Summary {
    pub(in crate::shell::desktop) state: mneme_consolidation::recognition::JobState,
    pub(in crate::shell::desktop) published: usize,
    pub(in crate::shell::desktop) total: usize,
    /// Units whose answer held text: a unit with no speech publishes none.
    pub(in crate::shell::desktop) runs: usize,
    /// Why the first unit that did not publish ended as it did.
    pub(in crate::shell::desktop) detail: Option<String>,
    pub(in crate::shell::desktop) elapsed_ms: u64,
}

impl Summary {
    fn of(report: &mneme_consolidation::recognition::Report) -> Self {
        Summary {
            state: report.state,
            published: report.published,
            total: report.total,
            runs: report
                .units
                .iter()
                .filter(|unit| unit.run.is_some())
                .count(),
            detail: report.units.iter().find_map(|unit| {
                (unit.state != mneme_consolidation::recognition::UnitState::Published)
                    .then(|| unit.detail.clone())
                    .flatten()
            }),
            elapsed_ms: report.charged.elapsed_ms,
        }
    }
}

/// The transcription running now; its job once it is prepared.
#[derive(Debug)]
struct Running {
    capture: mneme_core::SourcePin,
    control: mneme_recall::inference::InvocationControl,
    job: Option<Box<mneme_consolidation::recognition::Job>>,
}

/// A voice-note message.
#[derive(Clone, Debug)]
pub(in crate::shell::desktop) enum Event {
    /// Statuses of the open note's audio were read, with the recognizer's
    /// identities when they were read.
    Statuses {
        identities: Identities,
        outcome: Statuses,
    },
    Transcribe(mneme_core::SourcePin),
    /// A transcription's job was prepared, or could not be.
    Prepared {
        capture: mneme_core::SourcePin,
        outcome: PreparedJob,
    },
    Cancel,
    Tick,
    Progress {
        capture: mneme_core::SourcePin,
        outcome: Result<Option<Summary>, String>,
    },
    Transcribed {
        capture: mneme_core::SourcePin,
        identities: Identities,
        outcome: Result<Summary, String>,
    },
    StartRecording,
    StopRecording,
    ImportPathChanged(String),
    Import,
    Recover(std::path::PathBuf),
    Discard(std::path::PathBuf),
    ConfirmDiscard(std::path::PathBuf),
    KeepRecording,
    /// A recording or file became a note, with what the reader should know;
    /// `finished` names the recording file the import finished, if any.
    Imported {
        outcome: Result<(mneme_core::RecordId, String), String>,
        finished: Option<std::path::PathBuf>,
    },
    /// Persisted diarizations, proposals, and entity candidates for the open note's audio.
    DiarizationsLoaded {
        items: Vec<DiarizationSnapshot>,
        entities:
            Vec<mneme_desktop::notes::workers::recognizer::diarization::SpeakerEntityCandidate>,
    },
    /// Run opt-in local deterministic speaker diarization on one audio capture.
    RunDiarization(mneme_core::SourcePin),
    /// A diarization or speaker-edit commit finished.
    Diarized {
        capture: mneme_core::SourcePin,
        outcome: Result<
            Box<mneme_desktop::notes::workers::recognizer::diarization::PersistedDiarization>,
            String,
        >,
        refresh: DiarizationRefresh,
    },
    /// Edit the speaker-binding query text box.
    BindInputChanged {
        capture: mneme_core::SourcePin,
        speaker_id: String,
        value: String,
    },
    /// Resolve the typed entity name/alias and bind `speaker_id` to it.
    BindSpeaker {
        capture: mneme_core::SourcePin,
        speaker_id: String,
    },
    /// Bind `speaker_id` directly to a chosen workspace `Entity` record.
    BindSpeakerEntity {
        capture: mneme_core::SourcePin,
        speaker_id: String,
        entity_id: mneme_core::RecordId,
    },
    /// Clear a speaker cluster's `Entity` binding.
    UnbindSpeaker {
        capture: mneme_core::SourcePin,
        speaker_id: String,
    },
    /// Reassign one turn in-place to another speaker cluster.
    ReassignTurnSpeaker {
        capture: mneme_core::SourcePin,
        turn_index: u32,
        speaker_id: String,
    },
    /// Begin editing one diarized turn's text in-place.
    StartEditTurn {
        capture: mneme_core::SourcePin,
        turn_index: u32,
        text: String,
    },
    TurnEditChanged(String),
    SaveTurnEdit,
    CancelTurnEdit,
    /// Jump audio playback directly to one speaker turn's `(start_tick, end_tick)` interval.
    PlayTurn {
        capture: mneme_core::SourcePin,
        start_tick: u64,
        end_tick: u64,
        time_base: mneme_core::TimeBase,
        channel: u32,
    },
    /// Extract structured meeting-memory proposals (action items, decisions, claims) into Inbox.
    ExtractProposals(mneme_core::SourcePin),
    ProposalsExtracted {
        capture: mneme_core::SourcePin,
        outcome: Result<
            mneme_desktop::notes::workers::recognizer::diarization::ExtractedMeetingProposals,
            String,
        >,
    },
}

/// Read the recognizer configuration and the recordings left behind.
pub(in crate::shell::desktop) fn load(state: &mut State) {
    let directory = state.settings_dir.clone();
    state.voice.recognizer =
        match mneme_desktop::notes::workers::recognizer::Settings::load(directory.as_deref()) {
            Ok(Some(settings)) => Recognizer::Configured {
                settings: Box::new(settings),
                identities: None,
            },
            Ok(None) => Recognizer::NotConfigured,
            Err(error) => Recognizer::Unusable(error),
        };
    state.voice.plans.clear();
    scan_interrupted(state);
}

/// List the recordings of this vault waiting for recovery.
fn scan_interrupted(state: &mut State) {
    let directory = state
        .vault
        .as_ref()
        .and_then(|vault| mneme_desktop::model::audio::recordings_directory(vault.root()));
    // The recording being made and the one being finished are not left
    // behind; offering either would delete or commit it half-written.
    let busy = [
        state
            .voice
            .recording
            .as_ref()
            .map(|recording| recording.path().to_path_buf()),
        state.voice.finishing.clone(),
    ];
    state.voice.interrupted = directory
        .and_then(|directory| std::fs::read_dir(directory).ok())
        .map(|entries| {
            entries
                .flatten()
                .map(|entry| entry.path())
                .filter(|path| path.extension().is_some_and(|extension| extension == "wav"))
                .filter(|path| !busy.iter().flatten().any(|busy| busy == path))
                .take(MAX_INTERRUPTED)
                .collect()
        })
        .unwrap_or_default();
}

/// Whether a timer should run: a transcription or a recording is under way.
pub(in crate::shell::desktop) const fn is_ticking(state: &State) -> bool {
    state.voice.running.is_some() || state.voice.recording.is_some()
}

/// Whether a transcription is running and can be stopped.
pub(in crate::shell::desktop) fn is_transcribing(state: &State) -> bool {
    state.voice.running.is_some()
}

pub(in crate::shell::desktop) fn update(state: &mut State, event: Event) -> iced::Task<Message> {
    if matches!(event, Event::StartRecording) && super::dictating::is_active(state) {
        state.voice.message = "stop live dictation before starting a voice note".to_owned();
        return iced::Task::none();
    }
    match event {
        Event::Statuses {
            identities,
            outcome,
        } => {
            apply_statuses(state, identities, outcome);
            iced::Task::none()
        }
        Event::Transcribe(capture) => transcribe(state, capture),
        Event::Prepared { capture, outcome } => prepared(state, capture, outcome),
        Event::Cancel => {
            if let Some(running) = state.voice.running.as_ref() {
                running.control.cancel();
                state.voice.message =
                    "stopping: the part being transcribed is dropped and can be continued"
                        .to_owned();
            }
            iced::Task::none()
        }
        Event::Tick => progress(state),
        Event::Progress { capture, outcome } => {
            apply_progress(state, capture, outcome);
            iced::Task::none()
        }
        Event::Transcribed {
            capture,
            identities,
            outcome,
        } => transcribed(state, capture, identities, outcome),
        event @ (Event::StartRecording
        | Event::StopRecording
        | Event::ImportPathChanged(_)
        | Event::Import
        | Event::Recover(_)
        | Event::Discard(_)
        | Event::ConfirmDiscard(_)
        | Event::KeepRecording
        | Event::Imported { .. }) => intake(state, event),
        event @ (Event::DiarizationsLoaded { .. }
        | Event::RunDiarization(_)
        | Event::Diarized { .. }
        | Event::BindInputChanged { .. }
        | Event::BindSpeaker { .. }
        | Event::BindSpeakerEntity { .. }
        | Event::UnbindSpeaker { .. }
        | Event::ReassignTurnSpeaker { .. }
        | Event::StartEditTurn { .. }
        | Event::TurnEditChanged(_)
        | Event::SaveTurnEdit
        | Event::CancelTurnEdit
        | Event::PlayTurn { .. }
        | Event::ExtractProposals(_)
        | Event::ProposalsExtracted { .. }) => diarization_update(state, event),
    }
}

/// The open note's audio originals and their time bases.
fn open_audio(state: &State) -> Vec<(mneme_core::SourcePin, mneme_core::TimeBase)> {
    state
        .media
        .review
        .as_ref()
        .map(|review| {
            review
                .media
                .iter()
                .filter_map(|medium| match medium.extent {
                    Some(mneme_core::MediaExtent::Audio { time_base, .. }) => {
                        Some((medium.pin, time_base))
                    }
                    Some(
                        mneme_core::MediaExtent::Pages { .. }
                        | mneme_core::MediaExtent::InkPages { .. },
                    )
                    | None => None,
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Read where the open note's audio transcriptions and diarizations stand.
pub(in crate::shell::desktop) fn refresh(state: &mut State) -> iced::Task<Message> {
    let audio_pins: Vec<mneme_core::SourcePin> = open_audio(state)
        .into_iter()
        .map(|(capture, _)| capture)
        .collect();
    let Some(vault) = state.vault.clone().filter(|_| !audio_pins.is_empty()) else {
        return iced::Task::none();
    };
    let diarization_task = {
        let vault = vault.clone();
        let captures = audio_pins.clone();
        iced::Task::perform(
            async move { load_diarizations(&vault, captures) },
            |(items, entities)| Message::Voice(Event::DiarizationsLoaded { items, entities }),
        )
    };
    let Recognizer::Configured {
        settings,
        identities,
    } = &state.voice.recognizer
    else {
        return diarization_task;
    };
    let audio: Vec<(mneme_core::SourcePin, Option<Vec<u64>>)> = audio_pins
        .into_iter()
        .map(|capture| (capture, state.voice.plans.get(&capture).cloned()))
        .collect();
    let (settings, identities) = (settings.clone(), identities.clone());
    let status_task = iced::Task::perform(
        async move { statuses(&vault, &settings, identities, audio) },
        |(identities, outcome)| {
            Message::Voice(Event::Statuses {
                identities,
                outcome,
            })
        },
    );
    iced::Task::batch([diarization_task, status_task])
}

/// The recognizer's identities: kept ones, or read now.
fn read_identities(
    settings: &mneme_desktop::notes::workers::recognizer::Settings,
    kept: Identities,
) -> Result<mneme_consolidation::recognition::Recognizer, String> {
    match kept {
        Some(kept) => Ok(*kept),
        None => settings.recognizer(),
    }
}

/// An original's plan: kept, or made now from the original.
fn plan_for(
    vault: &mneme_desktop::notes::Vault,
    settings: &mneme_desktop::notes::workers::recognizer::Settings,
    (capture, kept): (mneme_core::SourcePin, Option<Vec<u64>>),
) -> Result<
    (
        mneme_desktop::notes::workers::recognizer::TranscriptionPlan,
        bool,
    ),
    String,
> {
    match kept {
        Some(ends) => Ok((
            mneme_desktop::notes::workers::recognizer::TranscriptionPlan { capture, ends },
            false,
        )),
        None => vault
            .transcription_plan(settings, capture)
            .map(|plan| (plan, true))
            .map_err(|error| error.to_string()),
    }
}

/// Where each original's transcription stands; one original's failure is
/// its own.
fn statuses(
    vault: &mneme_desktop::notes::Vault,
    settings: &mneme_desktop::notes::workers::recognizer::Settings,
    kept: Identities,
    audio: Vec<(mneme_core::SourcePin, Option<Vec<u64>>)>,
) -> (Identities, Statuses) {
    let recognizer = match read_identities(settings, kept) {
        Ok(recognizer) => recognizer,
        Err(error) => return (None, Err(error)),
    };
    let found = audio
        .into_iter()
        .map(|(capture, kept_plan)| {
            let planned = plan_for(vault, settings, (capture, kept_plan));
            let status = planned
                .as_ref()
                .map_err(Clone::clone)
                .and_then(|(plan, _)| {
                    let job = mneme_desktop::notes::workers::recognizer::job(
                        recognizer.clone(),
                        plan,
                        vault.scope(),
                    );
                    let report = vault.job_status(&job).map_err(|error| error.to_string())?;
                    Ok(report.as_ref().map(Summary::of))
                });
            let plan = planned
                .ok()
                .and_then(|(plan, is_new)| is_new.then_some(plan.ends));
            Found {
                capture,
                status,
                plan,
            }
        })
        .collect();
    (Some(Box::new(recognizer)), Ok(found))
}

fn apply_statuses(state: &mut State, identities: Identities, outcome: Statuses) {
    keep_identities(state, identities, &outcome);
    match outcome {
        Ok(found) => {
            for Found {
                capture,
                status,
                plan,
            } in found
            {
                if let Some(plan) = plan {
                    state.voice.plans.insert(capture, plan);
                }
                let is_running = state
                    .voice
                    .running
                    .as_ref()
                    .is_some_and(|running| running.capture == capture);
                if !is_running {
                    let shown = match status {
                        Ok(summary) => {
                            summary.map_or(Transcription::NotQueued, Transcription::Settled)
                        }
                        Err(error) => Transcription::Unavailable(error),
                    };
                    state.voice.transcriptions.insert(capture, shown);
                }
            }
        }
        Err(error) => state.voice.message = format!("transcriptions unavailable: {error}"),
    }
}

/// Keep identities a background read produced; a recognizer whose
/// identities cannot be read cannot run.
fn keep_identities<T>(state: &mut State, identities: Identities, outcome: &Result<T, String>) {
    let Recognizer::Configured {
        identities: kept, ..
    } = &mut state.voice.recognizer
    else {
        return;
    };
    match (identities, outcome) {
        (Some(identities), _) => *kept = Some(identities),
        (None, Err(error)) if kept.is_none() => {
            state.voice.recognizer = Recognizer::Unusable(error.clone());
        }
        (None, Ok(_) | Err(_)) => {}
    }
}

/// Start transcribing one original of the open note: prepare its job in the
/// background, reading the recognizer's identities afresh so a replaced
/// model is never published under its predecessor's digest.
fn transcribe(state: &mut State, capture: mneme_core::SourcePin) -> iced::Task<Message> {
    if state.voice.running.is_some() {
        state.voice.message = "a transcription is already running".to_owned();
        return iced::Task::none();
    }
    let Recognizer::Configured { settings, .. } = &state.voice.recognizer else {
        state.voice.message = "configure a recognizer to transcribe".to_owned();
        return iced::Task::none();
    };
    let Some(vault) = state.vault.clone() else {
        return iced::Task::none();
    };
    let settings = settings.clone();
    let kept_plan = state.voice.plans.get(&capture).cloned();
    state.voice.running = Some(Running {
        capture,
        control: mneme_recall::inference::InvocationControl::new(),
        job: None,
    });
    state.voice.message.clear();
    let (published, total) = match state.voice.transcriptions.get(&capture) {
        Some(Transcription::Settled(summary)) => (summary.published, summary.total),
        Some(
            Transcription::NotQueued
            | Transcription::Running { .. }
            | Transcription::Unavailable(_),
        )
        | None => (0, 0),
    };
    state
        .voice
        .transcriptions
        .insert(capture, Transcription::Running { published, total });
    iced::Task::perform(
        async move {
            let recognizer = settings.recognizer()?;
            let (plan, _) = plan_for(&vault, &settings, (capture, kept_plan))?;
            Ok(Box::new(mneme_desktop::notes::workers::recognizer::job(
                recognizer,
                &plan,
                vault.scope(),
            )))
        },
        move |outcome| Message::Voice(Event::Prepared { capture, outcome }),
    )
}

/// A transcription's job is prepared: keep its plan and identities, and run
/// it unless it was stopped meanwhile.
fn prepared(
    state: &mut State,
    capture: mneme_core::SourcePin,
    outcome: PreparedJob,
) -> iced::Task<Message> {
    let is_running = state
        .voice
        .running
        .as_ref()
        .is_some_and(|running| running.capture == capture);
    if !is_running {
        return iced::Task::none();
    }
    let job = match outcome {
        Ok(job) => job,
        Err(error) => {
            state.voice.running = None;
            state
                .voice
                .transcriptions
                .insert(capture, Transcription::Unavailable(error));
            return iced::Task::none();
        }
    };
    if let mneme_consolidation::recognition::UnitPlan::AudioSpans { ends } = &job.plan {
        state.voice.plans.insert(capture, ends.clone());
    }
    let identities = Some(Box::new(job.recognizer.clone()));
    keep_identities::<()>(state, identities, &Ok(()));
    let (Some(running), Some(vault)) = (state.voice.running.as_mut(), state.vault.clone()) else {
        return iced::Task::none();
    };
    running.job = Some(job.clone());
    let control = running.control.clone();
    iced::Task::perform(
        async move {
            vault
                .run_job(&job, &control)
                .map(|report| Summary::of(&report))
                .map_err(|error| error.to_string())
        },
        move |outcome| {
            Message::Voice(Event::Transcribed {
                capture,
                identities: None,
                outcome,
            })
        },
    )
}

/// Read the running job's saved progress.
fn progress(state: &mut State) -> iced::Task<Message> {
    let (Some(running), Some(vault)) = (state.voice.running.as_ref(), state.vault.clone()) else {
        return iced::Task::none();
    };
    let Some(job) = running.job.clone() else {
        return iced::Task::none();
    };
    let capture = running.capture;
    iced::Task::perform(
        async move {
            vault
                .job_status(&job)
                .map(|report| report.as_ref().map(Summary::of))
                .map_err(|error| error.to_string())
        },
        move |outcome| Message::Voice(Event::Progress { capture, outcome }),
    )
}

fn apply_progress(
    state: &mut State,
    capture: mneme_core::SourcePin,
    outcome: Result<Option<Summary>, String>,
) {
    let is_running = state
        .voice
        .running
        .as_ref()
        .is_some_and(|running| running.capture == capture);
    if let (true, Ok(Some(summary))) = (is_running, outcome) {
        state.voice.transcriptions.insert(
            capture,
            Transcription::Running {
                published: summary.published,
                total: summary.total,
            },
        );
    }
}

/// A transcription finished: show its outcome and read the note's text again.
fn transcribed(
    state: &mut State,
    capture: mneme_core::SourcePin,
    identities: Identities,
    outcome: Result<Summary, String>,
) -> iced::Task<Message> {
    keep_identities(state, identities, &outcome);
    state.voice.running = None;
    let status = match outcome {
        Ok(summary) => Transcription::Settled(summary),
        Err(error) => Transcription::Unavailable(error),
    };
    state.voice.transcriptions.insert(capture, status);
    let media = reads::begin_media(state);
    let notes = reads::begin_read(state, reads::ReadKind::Notes, None);
    iced::Task::batch([media, notes])
}

/// Recording, importing and recovering audio as notes.
fn intake(state: &mut State, event: Event) -> iced::Task<Message> {
    match event {
        Event::StartRecording => {
            start_recording(state);
            iced::Task::none()
        }
        Event::StopRecording => stop_recording(state),
        Event::ImportPathChanged(path) => {
            state.voice.import_path = path;
            iced::Task::none()
        }
        Event::Import => import(state),
        Event::Recover(path) => recover(state, path),
        Event::Discard(path) => {
            state.voice.pending_discard = Some(path);
            iced::Task::none()
        }
        Event::KeepRecording => {
            state.voice.pending_discard = None;
            iced::Task::none()
        }
        Event::ConfirmDiscard(path) => {
            state.voice.pending_discard = None;
            match std::fs::remove_file(&path) {
                Ok(()) => state.voice.interrupted.retain(|known| *known != path),
                Err(error) => {
                    state.voice.message = format!("cannot discard {}: {error}", path.display());
                }
            }
            iced::Task::none()
        }
        Event::Imported { outcome, finished } => imported(state, outcome, finished),
        Event::Statuses { .. }
        | Event::Transcribe(_)
        | Event::Prepared { .. }
        | Event::Cancel
        | Event::Tick
        | Event::Progress { .. }
        | Event::Transcribed { .. }
        | Event::DiarizationsLoaded { .. }
        | Event::RunDiarization(_)
        | Event::Diarized { .. }
        | Event::BindInputChanged { .. }
        | Event::BindSpeaker { .. }
        | Event::BindSpeakerEntity { .. }
        | Event::UnbindSpeaker { .. }
        | Event::ReassignTurnSpeaker { .. }
        | Event::StartEditTurn { .. }
        | Event::TurnEditChanged(_)
        | Event::SaveTurnEdit
        | Event::CancelTurnEdit
        | Event::PlayTurn { .. }
        | Event::ExtractProposals(_)
        | Event::ProposalsExtracted { .. } => iced::Task::none(),
    }
}

fn start_recording(state: &mut State) {
    if state.voice.recording.is_some() || state.voice.finishing.is_some() {
        return;
    }
    let directory = state
        .vault
        .as_ref()
        .and_then(|vault| mneme_desktop::model::audio::recordings_directory(vault.root()));
    let Some(directory) = directory else {
        state.voice.message = "no state directory is set for recordings".to_owned();
        return;
    };
    if let Err(error) = std::fs::create_dir_all(&directory) {
        state.voice.message = format!("cannot create {}: {error}", directory.display());
        return;
    }
    let Some(path) = (1..=MAX_INTERRUPTED.saturating_add(1))
        .map(|number| directory.join(format!("recording-{number}.wav")))
        .find(|path| !path.exists())
    else {
        state.voice.message = "too many recordings wait for recovery".to_owned();
        return;
    };
    match mneme_desktop::model::audio::Recording::start(path) {
        Ok(recording) => {
            state.voice.recording = Some(recording);
            state.voice.message.clear();
        }
        Err(error) => state.voice.message = error,
    }
}

/// The title of a note made from a recording now.
fn recording_title() -> String {
    mneme_desktop::notes::daily::now().map_or_else(
        || "Voice note".to_owned(),
        |local| {
            format!(
                "Voice note {} {}",
                local.date_time.date_text(),
                local.date_time.time_text()
            )
        },
    )
}

/// Stop the recording and commit it, off the interface's thread: finishing
/// the file waits for the input.
fn stop_recording(state: &mut State) -> iced::Task<Message> {
    let (Some(recording), Some(vault)) = (state.voice.recording.take(), state.vault.clone()) else {
        return iced::Task::none();
    };
    let path = recording.path().to_path_buf();
    state.voice.finishing = Some(path.clone());
    state.voice.message = "finishing the recording".to_owned();
    let title = recording_title();
    iced::Task::perform(
        async move {
            let recorded = recording.stop()?;
            let notice = recorded_notice(&recorded);
            import_file(
                &vault,
                &recorded.path,
                &title,
                &mneme_desktop::model::media::intake::AudioOrigin::Recording,
            )
            .map(|document| (document, notice))
        },
        move |outcome| {
            Message::Voice(Event::Imported {
                outcome,
                finished: Some(path),
            })
        },
    )
}

/// What the reader should know about a finished recording.
fn recorded_notice(recorded: &mneme_desktop::model::audio::Recorded) -> String {
    let mut notice = if recorded.is_unresponsive {
        "the input stopped answering; the note holds what was written until then".to_owned()
    } else if recorded.is_cut_short {
        "the input stopped before Stop; the note holds what was heard until then".to_owned()
    } else {
        "recorded a voice note".to_owned()
    };
    let per_second = u64::from(recorded.sample_rate).saturating_mul(u64::from(recorded.channels));
    let lost_ms = recorded
        .lost_samples
        .saturating_mul(1000)
        .checked_div(per_second)
        .filter(|ms| *ms > 0);
    if let Some(lost_ms) = lost_ms {
        notice.push_str(&format!(
            "; the disk fell behind and {lost_ms} ms of audio were not kept"
        ));
    }
    notice
}

/// Read a recording or audio file and import it as a note; a recording file is
/// removed once its note is committed.
fn import_file(
    vault: &mneme_desktop::notes::Vault,
    path: &std::path::Path,
    title: &str,
    origin: &mneme_desktop::model::media::intake::AudioOrigin,
) -> Result<mneme_core::RecordId, String> {
    let length = std::fs::metadata(path)
        .map_err(|error| format!("cannot read {}: {error}", path.display()))?
        .len();
    if length > mneme_desktop::model::audio::MAX_AUDIO_FILE_BYTES {
        return Err(format!("{} is larger than the audio bound", path.display()));
    }
    let bytes =
        std::fs::read(path).map_err(|error| format!("cannot read {}: {error}", path.display()))?;
    let bytes = match origin {
        mneme_desktop::model::media::intake::AudioOrigin::Recording => {
            mneme_desktop::model::audio::recovered_wav(bytes)
                .ok_or("the recording holds no sound")?
        }
        mneme_desktop::model::media::intake::AudioOrigin::File { .. } => bytes,
    };
    let imported = vault
        .import_audio(&bytes, title, origin)
        .map_err(|error| error.to_string())?;
    if matches!(
        origin,
        mneme_desktop::model::media::intake::AudioOrigin::Recording
    ) {
        std::fs::remove_file(path).map_err(|error| {
            format!(
                "the note was made, but {} could not be removed: {error}",
                path.display()
            )
        })?;
    }
    Ok(imported.document)
}

fn import(state: &mut State) -> iced::Task<Message> {
    let path = std::path::PathBuf::from(state.voice.import_path.trim());
    let Some(vault) = state.vault.clone().filter(|_| path.is_absolute()) else {
        state.voice.message = "enter the absolute path of an audio file".to_owned();
        return iced::Task::none();
    };
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let title = path
        .file_stem()
        .map_or_else(|| name.clone(), |stem| stem.to_string_lossy().into_owned());
    iced::Task::perform(
        async move {
            import_file(
                &vault,
                &path,
                &title,
                &mneme_desktop::model::media::intake::AudioOrigin::File { name },
            )
            .map(|document| (document, "imported the audio as a note".to_owned()))
        },
        |outcome| {
            Message::Voice(Event::Imported {
                outcome,
                finished: None,
            })
        },
    )
}

fn recover(state: &mut State, path: std::path::PathBuf) -> iced::Task<Message> {
    let Some(vault) = state.vault.clone() else {
        return iced::Task::none();
    };
    if state.voice.finishing.is_some() {
        state.voice.message =
            "another recording is being finished; recover this one after it".to_owned();
        return iced::Task::none();
    }
    state.voice.interrupted.retain(|known| *known != path);
    state.voice.finishing = Some(path.clone());
    let finished = path.clone();
    iced::Task::perform(
        async move {
            import_file(
                &vault,
                &path,
                "Recovered recording",
                &mneme_desktop::model::media::intake::AudioOrigin::Recording,
            )
            .map(|document| {
                (
                    document,
                    "recovered the recording; the last moments before the program stopped may be missing"
                        .to_owned(),
                )
            })
        },
        move |outcome| {
            Message::Voice(Event::Imported {
                outcome,
                finished: Some(finished),
            })
        },
    )
}

/// Open the note an import made, at its media.
fn imported(
    state: &mut State,
    outcome: Result<(mneme_core::RecordId, String), String>,
    finished: Option<std::path::PathBuf>,
) -> iced::Task<Message> {
    if finished.is_some() && finished == state.voice.finishing {
        state.voice.finishing = None;
    }
    match outcome {
        Ok((document, notice)) => {
            state.voice.message = notice;
            state.voice.import_path.clear();
            state.context_tab = ContextTab::Media;
            // Begin loading the new note before the note list is re-read, as
            // a created note is: a list read finishing first would refresh
            // the note being left.
            let open = super::super::update(state, Message::OpenNote(document));
            let notes = reads::begin_read(state, reads::ReadKind::Notes, None);
            iced::Task::batch([open, notes])
        }
        Err(error) => {
            state.voice.message = error;
            // A recording that was not committed is offered for recovery.
            scan_interrupted(state);
            iced::Task::none()
        }
    }
}

fn load_diarizations(
    vault: &mneme_desktop::notes::Vault,
    captures: Vec<mneme_core::SourcePin>,
) -> (
    Vec<DiarizationSnapshot>,
    Vec<mneme_desktop::notes::workers::recognizer::diarization::SpeakerEntityCandidate>,
) {
    let entities = vault.speaker_entity_candidates("").unwrap_or_default();
    let items = captures
        .into_iter()
        .map(|capture| {
            let diarization = vault
                .read_diarization(capture)
                .map_err(|error| error.to_string());
            let proposals = vault
                .meeting_proposals_for_capture(capture)
                .unwrap_or_default();
            DiarizationSnapshot {
                capture,
                diarization,
                proposals,
            }
        })
        .collect();
    (items, entities)
}

fn diarization_update(state: &mut State, event: Event) -> iced::Task<Message> {
    match event {
        Event::DiarizationsLoaded { items, entities } => {
            state.voice.entity_candidates = entities;
            for item in items {
                match item.diarization {
                    Ok(Some(persisted)) => {
                        state
                            .voice
                            .diarizations
                            .insert(item.capture, DiarizationView::Ready(Box::new(persisted)));
                    }
                    Ok(None) => {
                        state.voice.diarizations.remove(&item.capture);
                    }
                    Err(reason) => {
                        state
                            .voice
                            .diarizations
                            .insert(item.capture, DiarizationView::Unavailable(reason));
                    }
                }
                state.voice.proposals.insert(item.capture, item.proposals);
            }
            iced::Task::none()
        }
        Event::RunDiarization(capture) => run_diarization(state, capture),
        Event::Diarized {
            capture,
            outcome,
            refresh,
        } => {
            match outcome {
                Ok(persisted) => {
                    let count = persisted.diarization.speakers.len();
                    let turns = persisted.diarization.turns.len();
                    state
                        .voice
                        .diarizations
                        .insert(capture, DiarizationView::Ready(persisted));
                    state.voice.message =
                        format!("diarization updated: {count} speaker(s), {turns} turn(s)");
                    if refresh == DiarizationRefresh::ReloadMedia {
                        return reads::begin_media(state);
                    }
                }
                Err(error) => {
                    state.voice.message = format!("speaker diarization failed: {error}");
                    if matches!(
                        state.voice.diarizations.get(&capture),
                        Some(DiarizationView::Running)
                    ) {
                        state
                            .voice
                            .diarizations
                            .insert(capture, DiarizationView::Unavailable(error));
                    }
                }
            }
            iced::Task::none()
        }
        Event::BindInputChanged {
            capture,
            speaker_id,
            value,
        } => {
            state.voice.bind_inputs.insert((capture, speaker_id), value);
            iced::Task::none()
        }
        Event::BindSpeaker {
            capture,
            speaker_id,
        } => bind_speaker_by_input(state, capture, speaker_id),
        Event::BindSpeakerEntity {
            capture,
            speaker_id,
            entity_id,
        } => bind_speaker_entity(state, capture, speaker_id, entity_id),
        Event::UnbindSpeaker {
            capture,
            speaker_id,
        } => unbind_speaker(state, capture, speaker_id),
        Event::ReassignTurnSpeaker {
            capture,
            turn_index,
            speaker_id,
        } => reassign_turn_speaker(state, capture, turn_index, speaker_id),
        Event::StartEditTurn {
            capture,
            turn_index,
            text,
        } => {
            state.voice.turn_edit = Some(TurnEdit {
                capture,
                turn_index,
                buffer: text,
            });
            iced::Task::none()
        }
        Event::TurnEditChanged(buffer) => {
            if let Some(edit) = state.voice.turn_edit.as_mut() {
                edit.buffer = buffer;
            }
            iced::Task::none()
        }
        Event::CancelTurnEdit => {
            state.voice.turn_edit = None;
            iced::Task::none()
        }
        Event::SaveTurnEdit => save_turn_edit(state),
        Event::PlayTurn {
            capture,
            start_tick,
            end_tick,
            time_base,
            channel,
        } => play_turn(state, capture, start_tick, end_tick, time_base, channel),
        Event::ExtractProposals(capture) => extract_proposals(state, capture),
        Event::ProposalsExtracted { capture, outcome } => {
            match outcome {
                Ok(extracted) => {
                    state.voice.message = format!(
                        "extracted {} new proposed meeting record(s) into Inbox ({} already present)",
                        extracted.committed, extracted.existing
                    );
                    state.voice.proposals.insert(capture, extracted.proposals);
                    return reads::begin_read(state, reads::ReadKind::Inbox, None);
                }
                Err(error) => {
                    state.voice.message = format!("meeting proposal extraction failed: {error}");
                }
            }
            iced::Task::none()
        }
        Event::Statuses { .. }
        | Event::Transcribe(_)
        | Event::Prepared { .. }
        | Event::Cancel
        | Event::Tick
        | Event::Progress { .. }
        | Event::Transcribed { .. }
        | Event::StartRecording
        | Event::StopRecording
        | Event::ImportPathChanged(_)
        | Event::Import
        | Event::Recover(_)
        | Event::Discard(_)
        | Event::ConfirmDiscard(_)
        | Event::KeepRecording
        | Event::Imported { .. } => iced::Task::none(),
    }
}

fn run_diarization(state: &mut State, capture: mneme_core::SourcePin) -> iced::Task<Message> {
    let Some(vault) = state.vault.clone() else {
        return iced::Task::none();
    };
    state
        .voice
        .diarizations
        .insert(capture, DiarizationView::Running);
    state.voice.message = "running local speaker diarization…".to_owned();
    iced::Task::perform(
        async move {
            vault
                .diarize_audio_capture(
                    capture,
                    mneme_desktop::model::audio::diarization::DiarizationConfig::default(),
                )
                .map(Box::new)
                .map_err(|error| error.to_string())
        },
        move |outcome| {
            Message::Voice(Event::Diarized {
                capture,
                outcome,
                refresh: DiarizationRefresh::Keep,
            })
        },
    )
}

fn bind_speaker_by_input(
    state: &mut State,
    capture: mneme_core::SourcePin,
    speaker_id: String,
) -> iced::Task<Message> {
    let Some(vault) = state.vault.clone() else {
        return iced::Task::none();
    };
    let query = state
        .voice
        .bind_inputs
        .get(&(capture, speaker_id.clone()))
        .cloned()
        .unwrap_or_default();
    if query.trim().is_empty() {
        state.voice.message = "enter an entity name, alias, or record id to bind".to_owned();
        return iced::Task::none();
    }
    state
        .voice
        .bind_inputs
        .remove(&(capture, speaker_id.clone()));
    iced::Task::perform(
        async move {
            vault
                .bind_speaker_by_query(capture, &speaker_id, &query)
                .map(Box::new)
                .map_err(|error| error.to_string())
        },
        move |outcome| {
            Message::Voice(Event::Diarized {
                capture,
                outcome,
                refresh: DiarizationRefresh::Keep,
            })
        },
    )
}

fn bind_speaker_entity(
    state: &mut State,
    capture: mneme_core::SourcePin,
    speaker_id: String,
    entity_id: mneme_core::RecordId,
) -> iced::Task<Message> {
    let Some(vault) = state.vault.clone() else {
        return iced::Task::none();
    };
    state
        .voice
        .bind_inputs
        .remove(&(capture, speaker_id.clone()));
    iced::Task::perform(
        async move {
            vault
                .bind_speaker_entity(capture, &speaker_id, entity_id)
                .map(Box::new)
                .map_err(|error| error.to_string())
        },
        move |outcome| {
            Message::Voice(Event::Diarized {
                capture,
                outcome,
                refresh: DiarizationRefresh::Keep,
            })
        },
    )
}

fn unbind_speaker(
    state: &mut State,
    capture: mneme_core::SourcePin,
    speaker_id: String,
) -> iced::Task<Message> {
    let Some(vault) = state.vault.clone() else {
        return iced::Task::none();
    };
    iced::Task::perform(
        async move {
            vault
                .unbind_speaker_entity(capture, &speaker_id)
                .map(Box::new)
                .map_err(|error| error.to_string())
        },
        move |outcome| {
            Message::Voice(Event::Diarized {
                capture,
                outcome,
                refresh: DiarizationRefresh::Keep,
            })
        },
    )
}

fn reassign_turn_speaker(
    state: &mut State,
    capture: mneme_core::SourcePin,
    turn_index: u32,
    speaker_id: String,
) -> iced::Task<Message> {
    let Some(vault) = state.vault.clone() else {
        return iced::Task::none();
    };
    iced::Task::perform(
        async move {
            vault
                .reassign_turn_speaker(capture, turn_index, &speaker_id)
                .map(Box::new)
                .map_err(|error| error.to_string())
        },
        move |outcome| {
            Message::Voice(Event::Diarized {
                capture,
                outcome,
                refresh: DiarizationRefresh::Keep,
            })
        },
    )
}

fn save_turn_edit(state: &mut State) -> iced::Task<Message> {
    let (Some(edit), Some(vault)) = (state.voice.turn_edit.take(), state.vault.clone()) else {
        return iced::Task::none();
    };
    let capture = edit.capture;
    let turn_index = edit.turn_index;
    let buffer = edit.buffer;
    iced::Task::perform(
        async move {
            vault
                .correct_diarized_turn_text(capture, turn_index, &buffer)
                .map(Box::new)
                .map_err(|error| error.to_string())
        },
        move |outcome| {
            Message::Voice(Event::Diarized {
                capture,
                outcome,
                refresh: DiarizationRefresh::ReloadMedia,
            })
        },
    )
}

fn play_turn(
    state: &mut State,
    capture: mneme_core::SourcePin,
    start_tick: u64,
    end_tick: u64,
    time_base: mneme_core::TimeBase,
    channel: u32,
) -> iced::Task<Message> {
    let location = mneme_core::MediaLocation::Audio {
        start_tick,
        end_tick,
        time_base,
        channel,
    };
    let Some(interval) = mneme_desktop::model::audio::Interval::of_location(capture, &location)
    else {
        state.voice.message = "turn has an invalid audio interval".to_owned();
        return iced::Task::none();
    };
    state.media.focus = Some(super::media::Focus {
        capture,
        location: Some(location),
        segment: None,
    });
    super::media::play_interval(state, interval)
}

fn extract_proposals(state: &mut State, capture: mneme_core::SourcePin) -> iced::Task<Message> {
    let Some(vault) = state.vault.clone() else {
        return iced::Task::none();
    };
    state.voice.message = "extracting meeting-memory proposals into Inbox…".to_owned();
    iced::Task::perform(
        async move {
            vault
                .extract_meeting_proposals(capture)
                .map_err(|error| error.to_string())
        },
        move |outcome| Message::Voice(Event::ProposalsExtracted { capture, outcome }),
    )
}
