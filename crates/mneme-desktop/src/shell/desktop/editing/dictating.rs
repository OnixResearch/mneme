//! Native dictation input. Provisional hypotheses stay here, never in the text
//! widget or undo stack. All finalized insertions use the ordinary draft path.

use super::*;

#[cfg(test)]
mod tests;

pub(in crate::shell::desktop) const TICK: std::time::Duration =
    std::time::Duration::from_millis(50);

#[derive(Debug)]
pub(in crate::shell::desktop) struct Panel {
    pub(in crate::shell::desktop) active: Option<Active>,
    starting: Option<(u64, Target)>,
    next: u64,
    finishing: bool,
    pub(in crate::shell::desktop) keep_audio: bool,
    pub(in crate::shell::desktop) last: Option<mneme_desktop::model::dictation::Journal>,
    pub(in crate::shell::desktop) recovered: Vec<mneme_desktop::model::dictation::files::Recovered>,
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
            recovered: Vec::new(),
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
        document: mneme_core::RecordId,
        generation: u64,
        result: Result<Vec<mneme_desktop::model::dictation::files::Recovered>, String>,
    },
    Recover(String),
    Recovered {
        token: u64,
        result: Started,
    },
    Play(u64),
}

pub(in crate::shell::desktop) fn is_active(state: &State) -> bool {
    state.dictating.active.is_some() || state.dictating.starting.is_some()
}

pub(in crate::shell::desktop) fn update(state: &mut State, event: Event) -> iced::Task<Message> {
    match event {
        Event::Start => start(state, None),
        Event::Recover(session) => start(state, Some(session)),
        Event::Stop => stop(
            state,
            mneme_desktop::model::dictation::Lifecycle::Complete,
            "stopped; provisional text was not committed",
            false,
        ),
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
                Err(error) => {
                    format!("dictation stopped; recovery/publication remains available: {error}")
                }
            };
            state.dictating.last = Some(*journal);
            reads::begin_images(state)
        }
        Event::FindSessions => find_sessions(state),
        Event::Sessions {
            document,
            generation,
            result,
        } => {
            if state.controller.as_ref().is_none_or(|c| {
                c.state().document != document || c.state().generation != generation
            }) {
                return iced::Task::none();
            }
            match result {
                Ok(found) => {
                    state.dictating.recovered = found;
                    state.dictating.message =
                        "sessions inspected; recovery never reconnects a microphone automatically"
                            .to_owned();
                }
                Err(error) => state.dictating.message = error,
            }
            iced::Task::none()
        }
        Event::Play(sequence) => play(state, sequence),
    }
}

fn update_cancel(state: &mut State) -> iced::Task<Message> {
    if state.dictating.starting.is_some() {
        // Keep the opening lease until its result arrives, but revoke
        // its token. A second microphone must not race this one.
        state.dictating.next = state.dictating.next.saturating_add(1);
        state.dictating.message = "cancelling the pending dictation input".to_owned();
    }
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
    {
        state.dictating.last = None;
        state.dictating.recovered.clear();
    }
    let has_changed = state
        .dictating
        .active
        .as_ref()
        .is_some_and(|active| Target::capture(state).as_ref() != Some(&active.target));
    if has_changed {
        if matches!(
            state.work.command.instruction.as_ref(),
            Some(commands::CommandInstruction::Note(
                commands::NoteInstruction::Delete
            ))
        ) {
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
        c.state().document.to_hex() == journal.target_document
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
    let launch = Launch {
        vault,
        controller,
        target: target.clone(),
        directory,
        selection,
        is_audio_kept: state.dictating.keep_audio,
    };
    state.dictating.next = state.dictating.next.saturating_add(1);
    let token = state.dictating.next;
    state.dictating.starting = Some((token, target));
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

/// A new session pins the backend, then creates the durable store and journal
/// before any audio is captured.
fn open_streaming(launch: Launch) -> Result<Active, String> {
    let settings =
        mneme_desktop::model::dictation::streaming::Settings::load(launch.directory.as_deref())?
            .ok_or("no dictation.json is configured; record-then-transcribe remains available")?;
    // Check large artifact identities before starting capture.
    let (connection, identity) =
        mneme_desktop::model::dictation::streaming::Connection::connect(&settings)?;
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
    let (recording, audio) = store.start_recording(&mut journal)?;
    let (channels, rate) = recording.format();
    journal.channels = channels;
    journal.sample_rate = rate;
    let runner = mneme_desktop::model::dictation::streaming::Runner::start(
        connection, audio, channels, rate,
    );
    let runner = match runner {
        Ok(value) => value,
        Err(error) => {
            let _stopped = recording.stop();
            journal.fence(
                mneme_desktop::model::dictation::Lifecycle::Failed,
                error.clone(),
            );
            if journal.retention == mneme_desktop::model::dictation::Retention::NonRetained {
                store.discard_audio()?;
            }
            store.save(&journal)?;
            return Err(error);
        }
    };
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
                .is_some_and(|(id, _)| *id == token)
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
        .is_some_and(|(id, _)| *id == token)
    {
        state.dictating.starting.take()
    } else {
        None
    };
    if token != state.dictating.next
        || expected.as_ref().map(|(id, target)| (*id, target)) != Some((token, &active.target))
        || Target::capture(state).as_ref() != Some(&active.target)
    {
        fence_stale_open(
            &mut active,
            expected.is_some() && token != state.dictating.next && !recovery,
        );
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
    if let Some(recording) = active.recording.take() {
        let recorded = recording.stop()?;
        active.journal.captured_frames = active.journal.captured_frames.max(recorded.frames()?);
        if recorded.lost_samples != 0 || recorded.is_unresponsive {
            active.journal.audio_has_gaps = true;
            active.journal.original_available = false;
            active.journal.original_unavailable_reason = Some(
                "capture lost samples or did not close; original time cannot be established"
                    .to_owned(),
            );
            if active.journal.lifecycle != mneme_desktop::model::dictation::Lifecycle::Cancelled {
                active.journal.fence(
                    mneme_desktop::model::dictation::Lifecycle::Interrupted,
                    "capture lost samples or input did not stop",
                );
            }
            active.store.save(&active.journal)?;
            return Err(
                "capture lost samples or input did not stop; no timed original was published"
                    .to_owned(),
            );
        }
        if recorded.is_cut_short
            && active.journal.lifecycle == mneme_desktop::model::dictation::Lifecycle::Complete
        {
            active.journal.fence(
                mneme_desktop::model::dictation::Lifecycle::Interrupted,
                "microphone ended before Stop; only durable finals were inserted",
            );
        }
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
    let generation = controller.state().generation;
    state.dictating.recovered.clear();
    iced::Task::perform(
        async move {
            let found = mneme_desktop::model::dictation::files::discover(&vault, document)?;
            for session in found.iter().filter(|s| {
                s.journal.retention == mneme_desktop::model::dictation::Retention::NonRetained
            }) {
                // Reopen acquires the exclusive lease before cleaning an abandoned
                // non-retained capture. A live owner's files are never removed.
                if let Err(error) = mneme_desktop::model::dictation::files::Store::reopen(
                    &vault,
                    document,
                    &session.session,
                ) && !error.starts_with("dictation is owned by another process:")
                {
                    return Err(error);
                }
            }
            mneme_desktop::model::dictation::files::discover(&vault, document)
        },
        move |result| {
            Message::Dictation(Event::Sessions {
                document,
                generation,
                result,
            })
        },
    )
}

pub(in crate::shell::desktop) fn opened(state: &mut State) -> iced::Task<Message> {
    find_sessions(state)
}

fn play(state: &mut State, sequence: u64) -> iced::Task<Message> {
    let played = || -> Result<(), String> {
        let journal = state
            .dictating
            .last
            .as_ref()
            .ok_or("no dictation session selected")?;
        let vault = state.vault.as_ref().ok_or("vault closed")?;
        if journal.target_scope != vault.scope().to_string() || !journal.original_available {
            return Err(journal
                .original_unavailable_reason
                .clone()
                .unwrap_or_else(|| "original unavailable".to_owned()));
        }
        let utterance = journal
            .finalized
            .get(usize::try_from(sequence).map_err(|e| e.to_string())?)
            .ok_or("no utterance")?;
        let pin = mneme_desktop::model::dictation::publication::capture_pin(journal)?;
        let interval = mneme_desktop::model::audio::Interval {
            start_seconds: utterance.source_start_frame as f64 / f64::from(journal.sample_rate),
            end_seconds: utterance.end_frame as f64 / f64::from(journal.sample_rate),
            capture: pin,
        };
        let bytes = vault.audio_bytes(pin).map_err(|e| e.to_string())?;
        state.media.player.play(interval, bytes)
    };
    let mut played = played;
    if let Err(error) = played() {
        state.dictating.message = error;
    }
    iced::Task::none()
}

pub(in crate::shell::desktop) fn section(state: &State) -> iced::Element<'_, Message> {
    let mut content = section_steps(state);
    if !state.dictating.message.is_empty() {
        content = content.push(
            iced::widget::text(state.dictating.message.as_str())
                .size(mneme_desktop::design::TEXT_XS),
        );
    }
    if let Some(journal) = state.dictating.last.as_ref() {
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
        for utterance in journal
            .finalized
            .iter()
            .filter(|u| !u.text.is_empty())
            .take(64)
        {
            let button = iced::widget::button(iced::widget::text(format!(
                "Play {} · {}",
                utterance.sequence + 1,
                utterance.text
            )));
            content = content.push(if journal.original_available {
                button.on_press(Message::Dictation(Event::Play(utterance.sequence)))
            } else {
                button
            });
        }
    }
    content.into()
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
            iced::widget::button("Find interrupted dictation")
                .on_press(Message::Dictation(Event::FindSessions)),
        );
        for recovered in &state.dictating.recovered {
            content = content.push(
                iced::widget::button(iced::widget::text(format!(
                    "Recover finals / publication · {} · {:?}",
                    recovered.session, recovered.journal.lifecycle
                )))
                .on_press(Message::Dictation(Event::Recover(
                    recovered.session.clone(),
                ))),
            );
        }
    }
    content
}
