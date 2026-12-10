//! Native dictation input. Provisional hypotheses stay here, never in the text
//! widget or undo stack. All finalized insertions use the ordinary draft path.

use super::*;

#[cfg(test)]
mod tests;

pub(in crate::shell::desktop) const TICK: std::time::Duration =
    std::time::Duration::from_millis(50);
const MAX_SHOWN_UTTERANCES: usize = 64;

#[derive(Debug)]
struct Opening {
    token: u64,
    target: Target,
    cancel: std::sync::Arc<std::sync::atomic::AtomicBool>,
    is_cancelled: bool,
}

#[derive(Debug)]
pub(in crate::shell::desktop) struct Panel {
    pub(in crate::shell::desktop) active: Option<Active>,
    starting: Option<Opening>,
    next: u64,
    finishing: bool,
    pub(in crate::shell::desktop) keep_audio: bool,
    pub(in crate::shell::desktop) last: Option<mneme_desktop::model::dictation::Journal>,
    sessions: Vec<mneme_desktop::model::dictation::files::Recovered>,
    session_scan: u64,
    selected: Option<String>,
    pub(in crate::shell::desktop) message: String,
}

impl Default for Panel {
    fn default() -> Self {
        Self {
            active: None,
            starting: None,
            next: 0,
            finishing: false,
            keep_audio: true,
            last: None,
            sessions: Vec::new(),
            session_scan: 0,
            selected: None,
            message: String::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Target {
    document: mneme_core::RecordId,
    generation: u64,
    edit: u64,
    load: u64,
    command: u64,
    caret: (usize, usize),
    selection: Option<(usize, usize)>,
}

impl Target {
    fn capture(state: &State) -> Option<Self> {
        let controller = state.controller.as_ref()?;
        if controller.state().unavailable.is_some() {
            return None;
        }
        let cursor = state.editor.cursor();
        Some(Self {
            document: controller.state().document,
            generation: controller.state().generation,
            edit: state.edit_sequence,
            load: state.work.load_generation,
            command: state.work.command.generation,
            caret: (cursor.position.line, cursor.position.column),
            selection: cursor.selection.map(|p| (p.line, p.column)),
        })
    }
}

#[derive(Debug)]
pub(in crate::shell::desktop) struct Active {
    pub(in crate::shell::desktop) journal: mneme_desktop::model::dictation::Journal,
    store: mneme_desktop::model::dictation::files::Store,
    runner: Option<mneme_desktop::model::dictation::streaming::Runner>,
    recording: Option<mneme_desktop::model::audio::Recording>,
    target: Target,
}

type Started = std::sync::Arc<std::sync::Mutex<Option<Result<Active, String>>>>;
type Sessions = Result<Vec<mneme_desktop::model::dictation::files::Recovered>, String>;

#[derive(Clone, Debug)]
pub(in crate::shell::desktop) enum Event {
    Start,
    Stop,
    Cancel,
    KeepAudio(bool),
    Tick,
    Started {
        token: u64,
        result: Started,
    },
    Finished {
        journal: Box<mneme_desktop::model::dictation::Journal>,
        result: Result<(), String>,
    },
    FindSessions,
    Sessions {
        scan: u64,
        result: Delivery<Sessions>,
    },
    ViewSession(String),
    Recover(String),
    Recovered {
        token: u64,
        result: Started,
    },
    Play {
        capture: mneme_core::SourcePin,
        sequence: u64,
    },
}

pub(in crate::shell::desktop) fn is_active(state: &State) -> bool {
    state.dictating.active.is_some() || state.dictating.starting.is_some()
}

/// True while live dictation owns or is still tearing down an input session.
pub(in crate::shell::desktop) fn is_busy(state: &State) -> bool {
    is_active(state) || state.dictating.finishing
}

pub(in crate::shell::desktop) fn update(state: &mut State, event: Event) -> iced::Task<Message> {
    match event {
        Event::Start => start(state, None),
        Event::Recover(session) => start(state, Some(session)),
        Event::Stop => update_stop(state),
        Event::Cancel => update_cancel(state),
        Event::KeepAudio(keep) => {
            if !is_active(state) {
                state.dictating.keep_audio = keep;
            }
            iced::Task::none()
        }
        Event::Tick => poll(state),
        Event::Started { token, result } => started(state, token, result, false),
        Event::Recovered { token, result } => started(state, token, result, true),
        Event::Finished { journal, result } => {
            state.dictating.finishing = false;
            if !same_note(state, &journal) {
                state.dictating.message =
                    "dictation finished for its original target; no text was inserted here"
                        .to_owned();
                return iced::Task::none();
            }
            state.dictating.message = match result {
                Ok(()) => journal
                    .last_error
                    .clone()
                    .unwrap_or_else(|| "dictation finished".to_owned()),
                Err(error) if journal.audio_has_gaps => error,
                Err(error) => {
                    format!("dictation stopped; recovery/publication remains available: {error}")
                }
            };
            state.dictating.last = Some(*journal);
            state.dictating.selected = None;
            reads::begin_images(state)
        }
        Event::FindSessions => find_sessions(state),
        Event::Sessions { scan, result } => {
            apply_sessions(state, scan, result);
            iced::Task::none()
        }
        Event::ViewSession(session) => {
            view_session(state, session);
            iced::Task::none()
        }
        Event::Play { capture, sequence } => play(state, capture, sequence),
    }
}

fn cancel_pending_open(state: &mut State, message: &str) {
    if let Some(opening) = state.dictating.starting.as_mut() {
        // Keep the opening lease until its result arrives, but revoke its
        // token and signal the opener immediately so a late microphone never
        // starts capturing or races a second open.
        opening
            .cancel
            .store(true, std::sync::atomic::Ordering::Release);
        opening.is_cancelled = true;
        state.dictating.next = state.dictating.next.saturating_add(1);
        state.dictating.message = message.to_owned();
    }
}

fn update_stop(state: &mut State) -> iced::Task<Message> {
    cancel_pending_open(state, "stopping the pending dictation input");
    stop(
        state,
        mneme_desktop::model::dictation::Lifecycle::Complete,
        "stopped; provisional text was not committed",
        false,
    )
}

fn update_cancel(state: &mut State) -> iced::Task<Message> {
    cancel_pending_open(state, "cancelling the pending dictation input");
    stop(
        state,
        mneme_desktop::model::dictation::Lifecycle::Cancelled,
        "cancelled; finalized draft text is preserved, temporary audio is discarded",
        true,
    )
}

/// Called after every native message, not just the next backend tick. Cursor
/// movement, undo, draft close, note switching and dispatched commands fence
/// immediately. A final's own draft write updates this captured target.
pub(in crate::shell::desktop) fn guard(state: &mut State) -> iced::Task<Message> {
    if state
        .dictating
        .last
        .as_ref()
        .is_some_and(|j| !same_note(state, j))
        || state
            .dictating
            .sessions
            .first()
            .is_some_and(|s| !same_note(state, &s.journal))
    {
        super::media::stop(state);
        reset_review(state);
    }
    let is_delete = matches!(
        state.work.command.instruction.as_ref(),
        Some(commands::CommandInstruction::Note(
            commands::NoteInstruction::Delete
        ))
    );
    let current_target = Target::capture(state);
    if let Some(opening) = state.dictating.starting.as_mut()
        && current_target.as_ref() != Some(&opening.target)
    {
        if !opening
            .cancel
            .swap(true, std::sync::atomic::Ordering::AcqRel)
        {
            state.dictating.next = state.dictating.next.saturating_add(1);
        }
        if is_delete {
            opening.is_cancelled = true;
            state.dictating.message =
                "dictation opening cancelled before forgetting the note".to_owned();
        }
    }
    let has_changed = state
        .dictating
        .active
        .as_ref()
        .is_some_and(|active| current_target.as_ref() != Some(&active.target));
    if has_changed {
        if is_delete {
            // Do not race the forget barrier by admitting this active recording.
            return stop(
                state,
                mneme_desktop::model::dictation::Lifecycle::Cancelled,
                "dictation cancelled before forgetting the note",
                true,
            );
        }
        stop(
            state,
            mneme_desktop::model::dictation::Lifecycle::TargetClosed,
            "dictation detached: draft, caret, note, scope or command changed",
            false,
        )
    } else {
        iced::Task::none()
    }
}

fn same_note(state: &State, journal: &mneme_desktop::model::dictation::Journal) -> bool {
    state.controller.as_ref().is_some_and(|c| {
        mneme_core::RecordId::from_hex(&journal.target_document) == Ok(c.state().document)
            && c.state().generation == journal.generation
            && c.state().unavailable.is_none()
    }) && state
        .vault
        .as_ref()
        .is_some_and(|v| v.scope().to_string() == journal.target_scope)
}

fn start(state: &mut State, recover: Option<String>) -> iced::Task<Message> {
    if is_active(state)
        || state.dictating.finishing
        || state.voice.recording.is_some()
        || state.voice.finishing.is_some()
        || state.work.command.instruction.is_some()
    {
        state.dictating.message =
            "finish the current capture or workspace command first".to_owned();
        return iced::Task::none();
    }
    let (Some(vault), Some(controller), Some(target)) = (
        state.vault.clone(),
        state.controller.clone(),
        Target::capture(state),
    ) else {
        state.dictating.message = "open an editable note before dictating".to_owned();
        return iced::Task::none();
    };
    let directory = state.settings_dir.clone();
    let selection = state.editor.selection().unwrap_or_default();
    if selection.len() > mneme_desktop::model::dictation::MAX_UTTERANCE_BYTES {
        state.dictating.message = "dictation selection exceeds 16 KiB".to_owned();
        return iced::Task::none();
    }
    let cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let launch = Launch {
        vault,
        controller,
        target: target.clone(),
        directory,
        selection,
        is_audio_kept: state.dictating.keep_audio,
        cancel: cancel.clone(),
    };
    state.dictating.next = state.dictating.next.saturating_add(1);
    let token = state.dictating.next;
    state.dictating.starting = Some(Opening {
        token,
        target,
        cancel,
        is_cancelled: false,
    });
    state.dictating.message =
        "opening the pinned streaming backend; no provisional words enter the draft".to_owned();
    let is_recovery = recover.is_some();
    iced::Task::perform(
        async move {
            let prepared = match recover {
                Some(session) => reopen(launch, &session),
                None => open_streaming(launch),
            };
            std::sync::Arc::new(std::sync::Mutex::new(Some(prepared)))
        },
        move |result| {
            Message::Dictation(if is_recovery {
                Event::Recovered { token, result }
            } else {
                Event::Started { token, result }
            })
        },
    )
}

/// Everything the background session opener needs, owned across the task
/// boundary.
struct Launch {
    vault: crate::notes::Vault,
    controller: mneme_desktop::model::WorkspaceController,
    target: Target,
    directory: Option<std::path::PathBuf>,
    selection: String,
    is_audio_kept: bool,
    cancel: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

/// An explicit recovery reopens the retained session it names instead of
/// touching the microphone again.
fn reopen(launch: Launch, session: &str) -> Result<Active, String> {
    let (store, journal) = mneme_desktop::model::dictation::files::Store::reopen(
        &launch.vault,
        launch.target.document,
        session,
    )?;
    Ok(Active {
        store,
        journal,
        runner: None,
        recording: None,
        target: launch.target,
    })
}

fn abort_cancelled_open(
    store: &mut mneme_desktop::model::dictation::files::Store,
    journal: &mut mneme_desktop::model::dictation::Journal,
    recording: Option<mneme_desktop::model::audio::Recording>,
    runner: Option<mneme_desktop::model::dictation::streaming::Runner>,
) -> Result<Active, String> {
    if let Some(runner) = runner {
        runner.cancel();
    }
    if let Some(recording) = recording {
        let _stopped = recording.stop();
    }
    let reason = mneme_desktop::model::audio::CANCELLED_OPEN_ERROR;
    journal.fence(
        mneme_desktop::model::dictation::Lifecycle::Cancelled,
        reason,
    );
    journal.original_unavailable_reason =
        Some("dictation cancelled: temporary audio discarded".to_owned());
    store.discard_audio()?;
    store.save(journal)?;
    Err(reason.to_owned())
}

/// A new session pins the backend, then creates the durable store and journal
/// before any audio is captured. Cancellation is checked at every step so a
/// cancelled open never starts streaming or strands an open microphone.
fn open_streaming(launch: Launch) -> Result<Active, String> {
    if launch.cancel.load(std::sync::atomic::Ordering::Acquire) {
        return Err(mneme_desktop::model::audio::CANCELLED_OPEN_ERROR.to_owned());
    }
    let settings =
        mneme_desktop::model::dictation::streaming::Settings::load(launch.directory.as_deref())?
            .ok_or("no dictation.json is configured; record-then-transcribe remains available")?;
    // Check large artifact identities before starting capture.
    let (connection, identity) =
        mneme_desktop::model::dictation::streaming::Connection::connect(&settings)?;
    if launch.cancel.load(std::sync::atomic::Ordering::Acquire) {
        drop(connection);
        return Err(mneme_desktop::model::audio::CANCELLED_OPEN_ERROR.to_owned());
    }
    let (mut store, mut journal) = mneme_desktop::model::dictation::files::Store::create(
        &launch.vault,
        &launch.controller,
        if launch.is_audio_kept {
            mneme_desktop::model::dictation::Retention::Retained
        } else {
            mneme_desktop::model::dictation::Retention::NonRetained
        },
        launch.selection,
    )?;
    journal.backend_identity = Some(identity);
    let (recording, audio) =
        store.start_recording_cancellable(&mut journal, launch.cancel.clone())?;
    if launch.cancel.load(std::sync::atomic::Ordering::Acquire) {
        drop(connection);
        return abort_cancelled_open(&mut store, &mut journal, Some(recording), None);
    }
    let (channels, rate) = recording.format();
    journal.channels = channels;
    journal.sample_rate = rate;
    let runner = match mneme_desktop::model::dictation::streaming::Runner::start(
        connection, audio, channels, rate,
    ) {
        Ok(value) => value,
        Err(error) => {
            let _stopped = recording.stop();
            journal.fence(
                mneme_desktop::model::dictation::Lifecycle::Failed,
                error.clone(),
            );
            journal.original_unavailable_reason = Some("dictation stream did not start".to_owned());
            store.discard_audio()?;
            store.save(&journal)?;
            return Err(error);
        }
    };
    if launch.cancel.load(std::sync::atomic::Ordering::Acquire) {
        return abort_cancelled_open(&mut store, &mut journal, Some(recording), Some(runner));
    }
    journal.lifecycle = mneme_desktop::model::dictation::Lifecycle::Listening;
    store.save(&journal)?;
    Ok(Active {
        journal,
        store,
        runner: Some(runner),
        recording: Some(recording),
        target: launch.target,
    })
}

fn started(state: &mut State, token: u64, result: Started, recovery: bool) -> iced::Task<Message> {
    let result = result.lock().ok().and_then(|mut result| result.take());
    let Some(result) = result else {
        return iced::Task::none();
    };
    let mut active = match result {
        Ok(active) => active,
        Err(error) => {
            if state
                .dictating
                .starting
                .as_ref()
                .is_some_and(|opening| opening.token == token)
            {
                state.dictating.starting = None;
                state.dictating.message = error;
            }
            return iced::Task::none();
        }
    };
    let expected = if state
        .dictating
        .starting
        .as_ref()
        .is_some_and(|opening| opening.token == token)
    {
        state.dictating.starting.take()
    } else {
        None
    };
    let is_stale = token != state.dictating.next
        || expected.as_ref().is_none_or(|opening| {
            opening.token != token || opening.target != active.target || opening.is_cancelled
        })
        || Target::capture(state).as_ref() != Some(&active.target);
    if is_stale {
        if recovery {
            drop(active);
            state.dictating.message =
                "dictation recovery cancelled because the target changed".to_owned();
            return iced::Task::none();
        }
        let is_cancelled = expected
            .as_ref()
            .is_some_and(|opening| opening.is_cancelled);
        fence_stale_open(&mut active, is_cancelled);
        return finish_active(state, active, true);
    }
    if recovery {
        return replay_finals(state, active);
    }
    let source = state.editor.text();
    listen(state, active, source)
}

fn fence_stale_open(active: &mut Active, is_cancelled: bool) {
    if is_cancelled {
        active.journal.fence(
            mneme_desktop::model::dictation::Lifecycle::Cancelled,
            "dictation was cancelled while input opened",
        );
    } else {
        active.journal.fence(
            mneme_desktop::model::dictation::Lifecycle::TargetClosed,
            "dictation target changed while input opened",
        );
    }
}

/// Explicit replay only: receipts acknowledge delivery without replacing a
/// person's corrections; missing receipts require the exact old draft.
fn replay_finals(state: &mut State, mut active: Active) -> iced::Task<Message> {
    let is_replay_allowed = active.journal.may_recover_finals();
    let pending: Vec<_> = active
        .journal
        .finalized
        .iter()
        .filter(|u| !active.journal.delivered.contains(&u.sequence))
        .map(|u| u.sequence)
        .collect();
    for sequence in pending.into_iter().filter(|_| is_replay_allowed) {
        if let Err(error) = insert_final(state, &mut active, sequence) {
            active.journal.fence(
                mneme_desktop::model::dictation::Lifecycle::TargetClosed,
                error,
            );
            return finish_active(state, active, false);
        }
    }
    if is_replay_allowed {
        active.journal.fence(
            mneme_desktop::model::dictation::Lifecycle::Interrupted,
            "durable finals recovered; restart a new dictation session explicitly",
        );
    }
    finish_active(state, active, false)
}

/// Place the session anchor in the draft before any word can be delivered; a
/// refusal fences the journal and ends the session instead of typing into
/// another note.
fn listen(state: &mut State, mut active: Active, source: String) -> iced::Task<Message> {
    let cursor = state.editor.cursor();
    let position = cursor.selection.map_or(cursor.position, |selected| {
        if (selected.line, selected.column) > (cursor.position.line, cursor.position.column) {
            selected
        } else {
            cursor.position
        }
    });
    let offset = super::caret_offset(&source, position.line, position.column);
    let insertion =
        mneme_desktop::model::dictation::place_anchor(&source, offset, &active.journal.session_id);
    let insertion = match insertion {
        Ok(i) => i,
        Err(error) => {
            active
                .journal
                .fence(mneme_desktop::model::dictation::Lifecycle::Failed, error);
            return finish_active(state, active, true);
        }
    };
    let mut updated = source;
    let prefix = match active.journal.source_prefix() {
        Ok(prefix) => prefix,
        Err(error) => {
            active
                .journal
                .fence(mneme_desktop::model::dictation::Lifecycle::Failed, error);
            return finish_active(state, active, true);
        }
    };
    updated.insert_str(
        insertion.start,
        &format!("{prefix}{}", active.journal.anchor_line()),
    );
    active.journal.expected_source_digest =
        mneme_desktop::model::dictation::source_digest(&updated);
    // Persist the expected anchor before the draft; an interrupted start is
    // never resumed without an explicit exact-draft recovery.
    if let Err(error) = active.store.save(&active.journal) {
        active
            .journal
            .fence(mneme_desktop::model::dictation::Lifecycle::Failed, error);
        return finish_active(state, active, true);
    }
    let task = super::replace_source(state, &updated, super::caret(cursor.position));
    accept_anchor(state, active, updated, task)
}

/// The inserted anchor must be the draft the controller actually holds; a
/// divergence finishes the session rather than leaving a listening journal
/// attached to text no one saved.
fn accept_anchor(
    state: &mut State,
    mut active: Active,
    updated: String,
    task: iced::Task<Message>,
) -> iced::Task<Message> {
    if state
        .controller
        .as_ref()
        .is_none_or(|c| c.draft_source() != updated)
    {
        active.journal.fence(
            mneme_desktop::model::dictation::Lifecycle::Failed,
            "dictation insertion point could not be persisted",
        );
        return iced::Task::batch([task, finish_active(state, active, true)]);
    }
    if let Some(target) = Target::capture(state) {
        active.target = target;
    }
    state.dictating.message =
        "Listening · provisional text is separate; only endpoint finals enter this draft"
            .to_owned();
    state.dictating.active = Some(active);
    task
}

fn insert_final(state: &mut State, active: &mut Active, sequence: u64) -> Result<(), String> {
    active.store.check()?;
    if state
        .controller
        .as_ref()
        .is_none_or(|c| c.state().document.to_hex() != active.journal.target_document)
    {
        return Err("dictation final belongs to another note".to_owned());
    }
    let mut source = state.editor.text();
    let generation = state
        .controller
        .as_ref()
        .ok_or("dictation target closed")?
        .state()
        .generation;
    let insertion = if active.journal.accepts_output() {
        mneme_desktop::model::dictation::delivery(&active.journal, &source, sequence, generation)?
    } else {
        mneme_desktop::model::dictation::recovery_delivery(
            &active.journal,
            &source,
            sequence,
            generation,
        )?
    };
    if let Some(insertion) = insertion {
        source.replace_range(insertion.start..insertion.end, &insertion.replacement);
        let cursor = super::caret(state.editor.cursor().position);
        let _draft_effect = super::replace_source(state, &source, cursor);
        if state
            .controller
            .as_ref()
            .is_none_or(|c| c.draft_source() != source)
        {
            return Err(
                "dictation final was not durably persisted; recovery remains available".to_owned(),
            );
        }
    }
    active.journal.delivered.insert(sequence);
    active.journal.expected_source_digest = mneme_desktop::model::dictation::source_digest(&source);
    active.store.save(&active.journal)?;
    active.target = Target::capture(state).ok_or("dictation target closed")?;
    Ok(())
}

fn poll(state: &mut State) -> iced::Task<Message> {
    let Some(mut active) = state.dictating.active.take() else {
        return iced::Task::none();
    };
    if let Err(error) = active.store.check() {
        active.journal.fence(
            mneme_desktop::model::dictation::Lifecycle::TargetClosed,
            error,
        );
        return finish_active(state, active, true);
    }
    if Target::capture(state).as_ref() != Some(&active.target) {
        active.journal.fence(
            mneme_desktop::model::dictation::Lifecycle::TargetClosed,
            "dictation target changed",
        );
        return finish_active(state, active, false);
    }
    let events: Vec<_> = active
        .runner
        .as_ref()
        .map(|r| r.events.try_iter().take(64).collect())
        .unwrap_or_default();
    for event in events {
        if let Err(error) = accept_hypothesis(state, &mut active, event) {
            active.journal.fence(
                mneme_desktop::model::dictation::Lifecycle::Interrupted,
                error,
            );
            return finish_active(state, active, false);
        }
    }
    let done = active
        .runner
        .as_mut()
        .and_then(mneme_desktop::model::dictation::streaming::Runner::finished);
    if let Some(done) = done {
        let reason = match done {
            Ok(_) => "dictation stream ended".to_owned(),
            Err(error) => error,
        };
        active.journal.fence(
            mneme_desktop::model::dictation::Lifecycle::Interrupted,
            reason,
        );
        return finish_active(state, active, false);
    }
    state.dictating.active = Some(active);
    iced::Task::none()
}

fn accept_hypothesis(
    state: &mut State,
    active: &mut Active,
    event: mneme_desktop::model::dictation::streaming::Hypothesis,
) -> Result<(), String> {
    active.journal.captured_frames = active.journal.captured_frames.max(event.end_frame);
    active.journal.elapsed_ms = event.elapsed_ms;
    if event.is_final {
        let latency = event
            .elapsed_ms
            .saturating_sub(mneme_desktop::model::dictation::frame_ms(
                event.start_frame,
                active.journal.sample_rate,
            )?);
        if active.journal.finalize(
            event.sequence,
            event.text,
            event.start_frame,
            event.end_frame,
            latency,
        )? {
            active.store.save(&active.journal)?;
            insert_final(state, active, event.sequence)?;
        }
    } else {
        active.journal.revise(
            event.sequence,
            event.text,
            event.start_frame,
            event.end_frame,
            event.elapsed_ms,
        )?;
    }
    Ok(())
}

fn stop(
    state: &mut State,
    lifecycle: mneme_desktop::model::dictation::Lifecycle,
    reason: &str,
    cancelled: bool,
) -> iced::Task<Message> {
    let Some(mut active) = state.dictating.active.take() else {
        return iced::Task::none();
    };
    active.journal.fence(lifecycle, reason);
    finish_active(state, active, cancelled)
}

fn finish_active(state: &mut State, mut active: Active, cancelled: bool) -> iced::Task<Message> {
    if let Some(runner) = active.runner.take() {
        runner.cancel();
    }
    state.dictating.message = active
        .journal
        .last_error
        .clone()
        .unwrap_or_else(|| "finishing dictation".to_owned());
    state.dictating.last = Some(active.journal.clone());
    state.dictating.selected = None;
    state.dictating.finishing = true;
    // Fence is durable before waiting for the microphone. A barrier refusal is
    // visible, and no further text delivery occurs in either case.
    let saved = active.store.save(&active.journal);
    iced::Task::perform(
        async move { complete_session(active, cancelled, saved) },
        |(journal, result)| Message::Dictation(Event::Finished { journal, result }),
    )
}

/// Close the capture and publish the session. No error path is allowed to leave
/// non-retained audio visible.
fn complete_session(
    mut active: Active,
    is_discard_requested: bool,
    saved: Result<(), String>,
) -> (
    Box<mneme_desktop::model::dictation::Journal>,
    Result<(), String>,
) {
    let result = close_capture(&mut active, is_discard_requested, saved);
    if result.is_err()
        && (is_discard_requested
            || active.journal.lifecycle == mneme_desktop::model::dictation::Lifecycle::Cancelled
            || active.journal.retention == mneme_desktop::model::dictation::Retention::NonRetained)
        && let Err(cleanup) = active.store.discard_audio()
    {
        return (
            Box::new(active.journal),
            Err(format!(
                "{}; temporary audio cleanup failed: {cleanup}",
                result.err().unwrap_or_default()
            )),
        );
    }
    (Box::new(active.journal), result)
}

/// Stop the microphone, record what was actually captured, and run the
/// publication. Lost samples rule out a timed original even after recovery.
fn close_capture(
    active: &mut Active,
    is_discard_requested: bool,
    saved: Result<(), String>,
) -> Result<(), String> {
    if let Some(recording) = active.recording.take()
        && let Err(error) = active.journal.finish_capture(recording.stop())
    {
        active.store.save(&active.journal)?;
        return Err(error);
    }
    saved?;
    mneme_desktop::model::dictation::publication::finish(
        &mut active.store,
        &mut active.journal,
        if is_discard_requested {
            mneme_desktop::model::dictation::publication::Ending::Cancelled
        } else {
            mneme_desktop::model::dictation::publication::Ending::Stopped
        },
        mneme_desktop::model::dictation::publication::sibling_worker,
    )
}

fn find_sessions(state: &mut State) -> iced::Task<Message> {
    let (Some(vault), Some(controller)) = (state.vault.clone(), state.controller.as_ref()) else {
        return iced::Task::none();
    };
    let document = controller.state().document;
    state.dictating.session_scan = state.dictating.session_scan.saturating_add(1);
    let scan = state.dictating.session_scan;
    iced::Task::perform(
        async move {
            let mut found = mneme_desktop::model::dictation::files::discover(&vault, document)?;
            for session in found.iter_mut().filter(|s| {
                s.journal.retention == mneme_desktop::model::dictation::Retention::NonRetained
            }) {
                // Reopen acquires the exclusive lease before cleaning an abandoned
                // non-retained capture. A live owner's files are never removed.
                match mneme_desktop::model::dictation::files::Store::reopen(
                    &vault,
                    document,
                    &session.session,
                ) {
                    Ok((_, journal)) => session.journal = journal,
                    Err(error) if error.starts_with("dictation is owned by another process:") => {}
                    Err(error) => return Err(error),
                }
            }
            Ok(found)
        },
        move |result| {
            Message::Dictation(Event::Sessions {
                scan,
                result: Delivery::new(result),
            })
        },
    )
}

fn apply_sessions(state: &mut State, scan: u64, result: Delivery<Sessions>) {
    if scan != state.dictating.session_scan {
        return;
    }
    match result.take() {
        Some(Ok(found)) if found.first().is_none_or(|s| same_note(state, &s.journal)) => {
            state.dictating.sessions = found;
        }
        Some(Err(error)) => state.dictating.message = error,
        Some(Ok(_)) | None => {}
    }
}

pub(in crate::shell::desktop) fn reset_review(state: &mut State) {
    state.dictating.session_scan = state.dictating.session_scan.saturating_add(1);
    state.dictating.sessions.clear();
    state.dictating.last = None;
    state.dictating.selected = None;
    state.dictating.message.clear();
}

pub(in crate::shell::desktop) fn opened(state: &mut State) -> iced::Task<Message> {
    find_sessions(state)
}

fn view_session(state: &mut State, session: String) {
    if state
        .dictating
        .sessions
        .iter()
        .any(|entry| entry.session == session && same_note(state, &entry.journal))
    {
        super::media::stop(state);
        state.dictating.selected = Some(session);
        state.dictating.message.clear();
    }
}

fn shown(panel: &Panel) -> Option<&mneme_desktop::model::dictation::Journal> {
    if let Some(session) = panel.selected.as_deref()
        && !panel
            .last
            .as_ref()
            .is_some_and(|last| last.session_id == session)
    {
        return panel
            .sessions
            .iter()
            .find(|entry| entry.session == session)
            .map(|entry| &entry.journal);
    }
    panel.last.as_ref()
}

fn retained_pin(
    journal: &mneme_desktop::model::dictation::Journal,
) -> Option<mneme_core::SourcePin> {
    if !journal.original_available {
        return None;
    }
    mneme_desktop::model::dictation::publication::capture_pin(journal).ok()
}

fn utterance_interval(
    capture: mneme_core::SourcePin,
    time_base: mneme_core::TimeBase,
    utterance: &mneme_desktop::model::dictation::Utterance,
) -> Option<mneme_desktop::model::audio::Interval> {
    Some(mneme_desktop::model::audio::Interval {
        capture,
        start_seconds: mneme_desktop::model::audio::seconds(
            utterance.source_start_frame,
            time_base,
        )?,
        end_seconds: mneme_desktop::model::audio::seconds(utterance.end_frame, time_base)?,
    })
}

fn play(state: &mut State, capture: mneme_core::SourcePin, sequence: u64) -> iced::Task<Message> {
    let interval = shown(&state.dictating).and_then(|journal| {
        if !same_note(state, journal) || retained_pin(journal) != Some(capture) {
            return None;
        }
        let utterance = journal.finalized.get(usize::try_from(sequence).ok()?)?;
        let time_base = mneme_core::TimeBase::new(1, u64::from(journal.sample_rate)).ok()?;
        utterance_interval(capture, time_base, utterance)
    });
    match interval {
        Some(interval) => super::media::play_interval(state, interval),
        None => iced::Task::none(),
    }
}

pub(in crate::shell::desktop) fn section(state: &State) -> iced::Element<'_, Message> {
    let mut content = section_steps(state);
    if !state.dictating.message.is_empty() {
        content = content.push(
            iced::widget::text(state.dictating.message.as_str())
                .size(mneme_desktop::design::TEXT_XS),
        );
    }
    if let Some(journal) = shown(&state.dictating) {
        content = content.push(iced::widget::text(format!(
            "{:?} · original: {}",
            journal.lifecycle,
            if journal.original_available {
                "retained"
            } else {
                journal
                    .original_unavailable_reason
                    .as_deref()
                    .unwrap_or("unavailable")
            }
        )));
        let original = retained_pin(journal)
            .zip(mneme_core::TimeBase::new(1, u64::from(journal.sample_rate)).ok());
        for utterance in journal
            .finalized
            .iter()
            .filter(|u| !u.text.is_empty())
            .take(MAX_SHOWN_UTTERANCES)
        {
            let interval =
                original.and_then(|(pin, time_base)| utterance_interval(pin, time_base, utterance));
            content = content.push(utterance_control(state, interval, utterance));
        }
    }
    content.into()
}

fn utterance_control<'a>(
    state: &State,
    interval: Option<mneme_desktop::model::audio::Interval>,
    utterance: &'a mneme_desktop::model::dictation::Utterance,
) -> iced::Element<'a, Message> {
    let number = utterance.sequence.saturating_add(1);
    let (label, press) = interval.map_or_else(
        || (format!("Utterance {number} · audio unavailable"), None),
        |interval| playback_button(state, interval, utterance.sequence),
    );
    let mut row = iced::widget::column![
        iced::widget::button(iced::widget::text(label)).on_press_maybe(press),
        iced::widget::text(utterance.text.as_str()).size(mneme_desktop::design::TEXT_XS),
    ];
    if let Some((failed, error)) = state.media.playback_error.as_ref()
        && interval == Some(*failed)
    {
        row = row.push(
            iced::widget::text(format!("Playback unavailable: {error}"))
                .size(mneme_desktop::design::TEXT_XS),
        );
    }
    row.into()
}

fn playback_button(
    state: &State,
    interval: mneme_desktop::model::audio::Interval,
    sequence: u64,
) -> (String, Option<Message>) {
    let number = sequence.saturating_add(1);
    if let mneme_desktop::model::audio::State::Playing {
        interval: playing,
        position_seconds,
    } = state.media.playback
        && interval == playing
    {
        (
            format!("Stop {number} · playing at {position_seconds:.1} s"),
            Some(Message::Media(super::media::Event::Stop)),
        )
    } else if super::media::is_loading(state, interval) {
        (
            format!("Stop {number} · loading audio"),
            Some(Message::Media(super::media::Event::Stop)),
        )
    } else {
        (
            format!("Play {number}"),
            Some(Message::Dictation(Event::Play {
                capture: interval.capture,
                sequence,
            })),
        )
    }
}

fn section_steps(state: &State) -> iced::widget::Column<'_, Message> {
    let mut content = iced::widget::column![
        iced::widget::text("Live dictation").size(mneme_desktop::design::TEXT_MD),
        iced::widget::text("Speech is note content, never commands. Cursor movement or manual edits stop insertion.").size(mneme_desktop::design::TEXT_XS),
    ].spacing(mneme_desktop::design::SPACE_SM);
    if let Some(active) = state.dictating.active.as_ref() {
        content = content.push(
            iced::widget::row![
                iced::widget::button("Stop dictation").on_press(Message::Dictation(Event::Stop)),
                iced::widget::button("Cancel dictation")
                    .on_press(Message::Dictation(Event::Cancel)),
            ]
            .spacing(mneme_desktop::design::SPACE_SM),
        );
        if let Some(provisional) = active.journal.provisional.as_ref() {
            content = content.push(
                iced::widget::text(format!("Provisional — {}", provisional.text))
                    .style(mneme_desktop::design::muted_text),
            );
        }
        content = content.push(iced::widget::text(format!(
            "Listening · {} finalized utterances",
            active.journal.next_sequence
        )));
    } else if state.dictating.starting.is_some() {
        content = content.push(
            iced::widget::button("Cancel opening dictation")
                .on_press(Message::Dictation(Event::Cancel)),
        );
    } else if !state.dictating.finishing {
        content = content.push(
            iced::widget::checkbox(state.dictating.keep_audio)
                .label("Retain original audio")
                .on_toggle(|keep| Message::Dictation(Event::KeepAudio(keep))),
        );
        content = content.push(
            iced::widget::button("Dictate into this note")
                .on_press(Message::Dictation(Event::Start)),
        );
        content = content.push(
            iced::widget::button("Find dictation sessions")
                .on_press(Message::Dictation(Event::FindSessions)),
        );
        for session in &state.dictating.sessions {
            content = content.push(iced::widget::column![
                iced::widget::text(format!(
                    "{} · {:?}",
                    session.session, session.journal.lifecycle
                ))
                .size(mneme_desktop::design::TEXT_XS),
                iced::widget::button("View utterances").on_press(Message::Dictation(
                    Event::ViewSession(session.session.clone())
                )),
                iced::widget::button("Recover finals / publication")
                    .on_press(Message::Dictation(Event::Recover(session.session.clone()))),
            ]);
        }
    }
    content
}
