//! The Media tab: the media a note references, their recognized text,
//! corrections, alternatives and playback.
//!
//! Every result is checked against the note it was read for: a review, an
//! original's bytes or a correction that finishes after another note opened is
//! dropped, so a late result never attaches to the wrong note or replaces a
//! correction being written.

use super::*;

/// What the Media tab shows and holds between messages.
#[derive(Debug, Default)]
pub(in crate::shell::desktop) struct Panel {
    pub(in crate::shell::desktop) review: Option<mneme_desktop::model::media::Review>,
    pub(in crate::shell::desktop) message: String,
    /// The location shown in its original.
    pub(in crate::shell::desktop) focus: Option<Focus>,
    /// An unsaved correction of one segment.
    pub(in crate::shell::desktop) edit: Option<Edit>,
    /// The capture and alternative compared with its selected text.
    pub(in crate::shell::desktop) compare: Option<(mneme_core::SourcePin, mneme_core::SourcePin)>,
    /// The corrected text whose machine output is shown.
    pub(in crate::shell::desktop) machine_shown: Option<mneme_core::SourcePin>,
    /// A location to show once the note it belongs to is open and read.
    pub(in crate::shell::desktop) pending: Option<Target>,
    pub(in crate::shell::desktop) player: mneme_desktop::model::audio::Player,
    pub(in crate::shell::desktop) playback: mneme_desktop::model::audio::State,
    /// The newest request for an original's bytes; older answers are dropped.
    playback_generation: u64,
}

/// A note's medium and a location in it.
#[derive(Clone, Debug, PartialEq)]
pub(in crate::shell::desktop) struct Target {
    pub(in crate::shell::desktop) document: mneme_core::RecordId,
    pub(in crate::shell::desktop) capture: mneme_core::SourcePin,
    pub(in crate::shell::desktop) location: Option<mneme_core::MediaLocation>,
}

/// The location shown in an original, and the segment it came from.
#[derive(Clone, Debug, PartialEq)]
pub(in crate::shell::desktop) struct Focus {
    pub(in crate::shell::desktop) capture: mneme_core::SourcePin,
    /// `None` when the passage has no location: its text was not aligned.
    pub(in crate::shell::desktop) location: Option<mneme_core::MediaLocation>,
    pub(in crate::shell::desktop) segment: Option<(mneme_core::SourcePin, usize)>,
}

/// The input that corrects a segment, focused when a correction starts.
pub(in crate::shell::desktop) const SEGMENT_EDITOR: &str = "mneme.focus.media-segment";

/// An unsaved correction of one segment of the text shown.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::shell::desktop) struct Edit {
    pub(in crate::shell::desktop) document: mneme_core::RecordId,
    pub(in crate::shell::desktop) capture: mneme_core::SourcePin,
    pub(in crate::shell::desktop) text: mneme_core::SourcePin,
    pub(in crate::shell::desktop) segment: usize,
    /// The segment's span as shown, so a changed passage is a conflict.
    pub(in crate::shell::desktop) span: mneme_core::SourceSpan,
    pub(in crate::shell::desktop) buffer: String,
}

/// A Media tab message.
#[derive(Clone, Debug)]
pub(in crate::shell::desktop) enum Event {
    /// Open a note's media at a location, from a search passage.
    Open(Target),
    /// Open the note that references `capture` at `location`, from a recall
    /// citation.
    OpenCitation {
        capture: mneme_core::SourcePin,
        location: Option<mneme_core::MediaLocation>,
    },
    /// Show one segment of a text in its original.
    Focus {
        capture: mneme_core::SourcePin,
        text: mneme_core::SourcePin,
        segment: usize,
    },
    /// Move the focus to the next or previous segment.
    Step(bool),
    /// Start correcting the focused segment, from the keyboard.
    EditFocused,
    /// Play the focused audio location.
    Play,
    Stop,
    /// Stop what plays, or play the focused audio location.
    Toggle,
    /// The bytes of an original arrived for playback.
    Loaded {
        generation: u64,
        interval: mneme_desktop::model::audio::Interval,
        outcome: Delivery<Result<Vec<u8>, String>>,
    },
    /// Advance the playback position.
    Tick,
    /// Start correcting one segment.
    Edit {
        capture: mneme_core::SourcePin,
        text: mneme_core::SourcePin,
        segment: usize,
    },
    EditChanged(String),
    SaveEdit,
    CancelEdit,
    /// Show the machine output a corrected text replaced, or hide it.
    ShowMachineOutput(Option<mneme_core::SourcePin>),
    /// Compare an alternative with the selected text, or stop comparing.
    Compare(Option<(mneme_core::SourcePin, mneme_core::SourcePin)>),
    /// Where a recall citation lies on a capture a note references, or why it
    /// could not be placed.
    CitationResolved(Result<Option<(mneme_core::SourcePin, mneme_core::MediaLocation)>, String>),
    /// Choose an alternative as the selected text of its part.
    Choose {
        capture: mneme_core::SourcePin,
        alternative: mneme_core::SourcePin,
    },
}

/// Apply one Media tab message.
pub(in crate::shell::desktop) fn update(state: &mut State, event: Event) -> iced::Task<Message> {
    match event {
        Event::Open(target) => open(state, target),
        Event::OpenCitation { capture, location } => open_citation(state, capture, location),
        Event::CitationResolved(outcome) => citation_resolved(state, outcome),
        Event::Focus {
            capture,
            text,
            segment,
        } => {
            focus_segment(state, capture, (text, segment));
            iced::Task::none()
        }
        Event::Step(_) | Event::EditFocused if state.context_tab != ContextTab::Media => {
            super::super::handle_context_tab(state, ContextTab::Media)
        }
        Event::Step(is_forward) => {
            step(state, is_forward);
            iced::Task::none()
        }
        Event::Play => play(state),
        Event::Stop => {
            stop(state);
            iced::Task::none()
        }
        Event::Toggle => {
            if state.media.playback != mneme_desktop::model::audio::State::Idle {
                stop(state);
                iced::Task::none()
            } else if state.context_tab == ContextTab::Media {
                play(state)
            } else {
                super::super::handle_context_tab(state, ContextTab::Media)
            }
        }
        Event::Loaded {
            generation,
            interval,
            outcome,
        } => {
            loaded(state, generation, interval, outcome);
            iced::Task::none()
        }
        Event::Tick => {
            state.media.playback = state.media.player.poll();
            iced::Task::none()
        }
        event @ (Event::Edit { .. }
        | Event::EditFocused
        | Event::EditChanged(_)
        | Event::SaveEdit
        | Event::CancelEdit
        | Event::Compare(_)
        | Event::ShowMachineOutput(_)
        | Event::Choose { .. }) => review(state, event),
    }
}

/// Apply one message about the texts shown: corrections, comparisons and
/// choices.
fn review(state: &mut State, event: Event) -> iced::Task<Message> {
    match event {
        Event::Edit {
            capture,
            text,
            segment,
        } => {
            start_edit(state, capture, text, segment);
            focus_editor(state)
        }
        Event::EditFocused => edit_focused(state),
        Event::EditChanged(buffer) => {
            if let Some(edit) = state.media.edit.as_mut() {
                edit.buffer = buffer;
            }
            iced::Task::none()
        }
        Event::SaveEdit => save_edit(state),
        Event::CancelEdit => {
            state.media.edit = None;
            iced::Task::none()
        }
        Event::Compare(pair) => {
            state.media.compare = pair;
            iced::Task::none()
        }
        Event::ShowMachineOutput(text) => {
            state.media.machine_shown = text;
            iced::Task::none()
        }
        Event::Choose {
            capture,
            alternative,
        } => choose(state, capture, alternative),
        // Navigation and playback are applied by `update`.
        Event::Open(_)
        | Event::OpenCitation { .. }
        | Event::CitationResolved(_)
        | Event::Focus { .. }
        | Event::Step(_)
        | Event::Play
        | Event::Stop
        | Event::Toggle
        | Event::Loaded { .. }
        | Event::Tick => iced::Task::none(),
    }
}

/// Show the Media tab of `target`'s note at its location, opening the note
/// first when another note is open.
fn open(state: &mut State, target: Target) -> iced::Task<Message> {
    state.context_tab = ContextTab::Media;
    let is_open = state
        .controller
        .as_ref()
        .is_some_and(|controller| controller.state().document == target.document);
    let document = target.document;
    state.media.pending = Some(target);
    if is_open {
        reads::begin_media(state)
    } else {
        open_note(state, document)
    }
}

/// Open the first note, in listing order, whose source references `capture`.
fn open_citation(
    state: &mut State,
    capture: mneme_core::SourcePin,
    location: Option<mneme_core::MediaLocation>,
) -> iced::Task<Message> {
    let document = state
        .index
        .as_ref()
        .and_then(|index| index.referencing(capture).first().map(|note| note.document));
    match (document, state.vault.clone(), location) {
        (Some(document), _, location) => open(
            state,
            Target {
                document,
                capture,
                location,
            },
        ),
        // The citation names a processed copy of a capture: place it on the
        // capture a note references.
        (None, Some(vault), Some(location)) => {
            let captures: Vec<mneme_core::SourcePin> = state
                .index
                .as_ref()
                .map(|index| index.recognized_media().into_iter().collect())
                .unwrap_or_default();
            iced::Task::perform(
                async move {
                    vault
                        .citation_on_capture(&captures, capture, &location)
                        .map_err(|error| error.to_string())
                },
                |outcome| Message::Media(Event::CitationResolved(outcome)),
            )
        }
        (None, _, _) => {
            state.message = UNREFERENCED_ORIGINAL.to_owned();
            iced::Task::none()
        }
    }
}

const UNREFERENCED_ORIGINAL: &str =
    "no note in this vault references the cited original; open it from a note that embeds it";

/// Open the note that references the capture a citation was placed on.
fn citation_resolved(
    state: &mut State,
    outcome: Result<Option<(mneme_core::SourcePin, mneme_core::MediaLocation)>, String>,
) -> iced::Task<Message> {
    match outcome {
        Ok(Some((capture, location))) => {
            let document = state
                .index
                .as_ref()
                .and_then(|index| index.referencing(capture).first().map(|note| note.document));
            let Some(document) = document else {
                state.message = UNREFERENCED_ORIGINAL.to_owned();
                return iced::Task::none();
            };
            open(
                state,
                Target {
                    document,
                    capture,
                    location: Some(location),
                },
            )
        }
        Ok(None) => {
            state.message = UNREFERENCED_ORIGINAL.to_owned();
            iced::Task::none()
        }
        Err(error) => {
            state.message = format!("the citation could not be placed: {error}");
            iced::Task::none()
        }
    }
}

/// Install a note's media when they belong to the note still open, and show a
/// waiting location.
pub(in crate::shell::desktop) fn apply_review(
    state: &mut State,
    outcome: Result<mneme_desktop::model::media::Review, String>,
) {
    match outcome {
        Ok(review) => {
            let is_current_note = state
                .controller
                .as_ref()
                .is_some_and(|controller| controller.state().document == review.document);
            if !is_current_note {
                return;
            }
            state.media.message = if review.media.is_empty() {
                "This note references no media.".to_owned()
            } else {
                String::new()
            };
            let pending = state
                .media
                .pending
                .take_if(|target| target.document == review.document);
            state.media.review = Some(review);
            remap_focus(state);
            if let Some(target) = pending {
                focus_location(state, target.capture, target.location);
            }
        }
        Err(error) => {
            state.media.review = None;
            state.media.message = format!("media unavailable: {error}");
        }
    }
}

/// Keep the focus on its passage when a newer read shows it in a new text
/// revision: the same record corrected, or the selected passage at the same
/// place.
fn remap_focus(state: &mut State) {
    let (Some(focus), Some(review)) = (state.media.focus.as_ref(), state.media.review.as_ref())
    else {
        return;
    };
    let Some(medium) = review.medium(focus.capture) else {
        state.media.focus = None;
        return;
    };
    let Some((text, segment)) = focus.segment else {
        return;
    };
    if medium.selected.iter().any(|shown| shown.pin == text) {
        return;
    }
    let same_record = medium
        .selected
        .iter()
        .find(|shown| shown.pin.source() == text.source())
        .filter(|shown| segment < shown.segments.len())
        .map(|shown| (shown.pin, segment));
    let same_place = || {
        medium.selected.iter().find_map(|shown| {
            shown
                .segments
                .iter()
                .position(|candidate| {
                    candidate.location.is_some() && candidate.location == focus.location
                })
                .map(|position| (shown.pin, position))
        })
    };
    let remapped = same_record.or_else(same_place);
    if let Some(focus) = state.media.focus.as_mut() {
        focus.segment = remapped;
    }
}

/// Forget everything the tab held for the previous note.
pub(in crate::shell::desktop) fn reset(state: &mut State) {
    state.media.review = None;
    state.media.focus = None;
    state.media.edit = None;
    state.media.compare = None;
    state.media.machine_shown = None;
    state.media.message.clear();
    state.media.player.stop();
    state.media.playback = mneme_desktop::model::audio::State::Idle;
    state.media.playback_generation = state.media.playback_generation.saturating_add(1);
}

/// Focus the selected segment at `location`, or the medium alone when no
/// selected segment lies there.
fn focus_location(
    state: &mut State,
    capture: mneme_core::SourcePin,
    location: Option<mneme_core::MediaLocation>,
) {
    let segment = state
        .media
        .review
        .as_ref()
        .and_then(|review| review.medium(capture))
        .and_then(|medium| {
            medium.selected.iter().find_map(|text| {
                text.segments
                    .iter()
                    .position(|segment| segment.location.is_some() && segment.location == location)
                    .map(|position| (text.pin, position))
            })
        });
    state.media.focus = Some(Focus {
        capture,
        location,
        segment,
    });
}

fn focus_segment(
    state: &mut State,
    capture: mneme_core::SourcePin,
    (text, segment): (mneme_core::SourcePin, usize),
) {
    let location =
        segment_of(state, capture, text, segment).and_then(|found| found.location.clone());
    state.media.focus = Some(Focus {
        capture,
        location,
        segment: Some((text, segment)),
    });
}

/// One segment of a text the tab shows.
fn segment_of(
    state: &State,
    capture: mneme_core::SourcePin,
    text: mneme_core::SourcePin,
    segment: usize,
) -> Option<&mneme_desktop::model::media::Segment> {
    state
        .media
        .review
        .as_ref()?
        .medium(capture)?
        .selected
        .iter()
        .chain(&state.media.review.as_ref()?.medium(capture)?.alternatives)
        .find(|candidate| candidate.pin == text)?
        .segments
        .get(segment)
}

/// Move the focus along the selected segments of the focused medium.
fn step(state: &mut State, is_forward: bool) {
    let Some(review) = state.media.review.as_ref() else {
        return;
    };
    let order: Vec<(mneme_core::SourcePin, mneme_core::SourcePin, usize)> = review
        .media
        .iter()
        .flat_map(|medium| {
            medium.selected.iter().flat_map(move |text| {
                (0..text.segments.len()).map(move |segment| (medium.pin, text.pin, segment))
            })
        })
        .collect();
    if order.is_empty() {
        return;
    }
    let current = state.media.focus.as_ref().and_then(|focus| {
        let (text, segment) = focus.segment?;
        order
            .iter()
            .position(|entry| *entry == (focus.capture, text, segment))
    });
    let next = match (current, is_forward) {
        (None, _) => 0,
        (Some(position), true) => position
            .saturating_add(1)
            .min(order.len().saturating_sub(1)),
        (Some(position), false) => position.saturating_sub(1),
    };
    if let Some((capture, text, segment)) = order.get(next).copied() {
        focus_segment(state, capture, (text, segment));
    }
}

fn stop(state: &mut State) {
    state.media.player.stop();
    state.media.playback = mneme_desktop::model::audio::State::Idle;
}

/// Read the focused audio original and play its location.
fn play(state: &mut State) -> iced::Task<Message> {
    let interval = state.media.focus.as_ref().and_then(|focus| {
        let location = focus.location.as_ref()?;
        mneme_desktop::model::audio::Interval::of_location(focus.capture, location)
    });
    let Some(interval) = interval else {
        state.media.message = "the focused passage has no audio location to play".to_owned();
        return iced::Task::none();
    };
    let Some(vault) = state.vault.clone() else {
        state.media.message = "no workspace is open".to_owned();
        return iced::Task::none();
    };
    state.media.playback_generation = state.media.playback_generation.saturating_add(1);
    let generation = state.media.playback_generation;
    let read = move || {
        vault
            .medium_bytes(interval.capture)
            .map_err(|error| error.to_string())
    };
    match state.work.dispatch {
        LoadDispatch::Inline => {
            let outcome = Delivery::new(read());
            loaded(state, generation, interval, outcome);
            iced::Task::none()
        }
        LoadDispatch::Background => iced::Task::perform(async move { read() }, move |outcome| {
            Message::Media(Event::Loaded {
                generation,
                interval,
                outcome: Delivery::new(outcome),
            })
        }),
    }
}

/// Play an original's bytes when they answer the newest request.
fn loaded(
    state: &mut State,
    generation: u64,
    interval: mneme_desktop::model::audio::Interval,
    outcome: Delivery<Result<Vec<u8>, String>>,
) {
    if generation != state.media.playback_generation {
        return;
    }
    let Some(outcome) = outcome.take() else {
        return;
    };
    let played = outcome.and_then(|bytes| state.media.player.play(interval, bytes));
    match played {
        Ok(()) => {
            state.media.playback = state.media.player.poll();
            state.media.message.clear();
        }
        Err(error) => state.media.message = format!("playback unavailable: {error}"),
    }
}

fn start_edit(
    state: &mut State,
    capture: mneme_core::SourcePin,
    text: mneme_core::SourcePin,
    segment: usize,
) {
    let Some(document) = state
        .controller
        .as_ref()
        .map(|controller| controller.state().document)
    else {
        return;
    };
    let Some(current) = segment_of(state, capture, text, segment) else {
        state.media.message = "the segment is no longer shown".to_owned();
        return;
    };
    state.media.edit = Some(Edit {
        document,
        capture,
        text,
        segment,
        span: current.span,
        buffer: current.text.clone(),
    });
}

/// Start correcting the segment the panel focuses.
fn edit_focused(state: &mut State) -> iced::Task<Message> {
    let Some((capture, (text, segment))) = state
        .media
        .focus
        .as_ref()
        .and_then(|focus| focus.segment.map(|segment| (focus.capture, segment)))
    else {
        state.media.message = "move to a recognized passage first".to_owned();
        return iced::Task::none();
    };
    start_edit(state, capture, text, segment);
    focus_editor(state)
}

/// Put the keyboard in the segment editor when a correction is open.
fn focus_editor(state: &State) -> iced::Task<Message> {
    if state.media.edit.is_some() {
        iced::widget::operation::focus(SEGMENT_EDITOR)
    } else {
        iced::Task::none()
    }
}

/// Commit the correction being written, when it still belongs to the open
/// note.
fn save_edit(state: &mut State) -> iced::Task<Message> {
    let Some(edit) = state.media.edit.clone() else {
        return iced::Task::none();
    };
    let is_current_note = state
        .controller
        .as_ref()
        .is_some_and(|controller| controller.state().document == edit.document);
    if !is_current_note {
        state.media.edit = None;
        state.media.message = "the correction belonged to a note that is no longer open".to_owned();
        return iced::Task::none();
    }
    // The edit stays until its commit succeeds, so a refused or failed save
    // keeps what was typed.
    if let Some(running) = state.work.command.instruction.as_ref() {
        state.media.message = format!(
            "the correction is kept: {} must finish before it can be saved",
            running.label()
        );
        return iced::Task::none();
    }
    let task = commands::begin_command(
        state,
        commands::CommandInstruction::Note(commands::NoteInstruction::Review(
            commands::ReviewInstruction::CorrectRecognition(
                mneme_desktop::model::media::SegmentEdit {
                    capture: edit.capture,
                    text: edit.text,
                    segment: edit.segment,
                    span: edit.span,
                    replacement: edit.buffer,
                },
            ),
        )),
    );
    if state.work.command.instruction.is_none() {
        state.media.message = format!("the correction is kept: {}", state.message);
    }
    task
}

/// A command finished: when it committed the correction being edited, its
/// editor closes.
pub(in crate::shell::desktop) fn committed(
    state: &mut State,
    finished: Option<&commands::CommandInstruction>,
) {
    let Some(commands::CommandInstruction::Note(commands::NoteInstruction::Review(
        commands::ReviewInstruction::CorrectRecognition(saved),
    ))) = finished
    else {
        return;
    };
    let is_saved_edit = state.media.edit.as_ref().is_some_and(|edit| {
        edit.capture == saved.capture && edit.text == saved.text && edit.segment == saved.segment
    });
    if is_saved_edit {
        state.media.edit = None;
    }
}

/// A command failed: when it was a correction or choice, the typed
/// correction stays and the tab reads the note's media again, so a newer
/// text shows.
pub(in crate::shell::desktop) fn not_committed(
    state: &mut State,
    finished: Option<&commands::CommandInstruction>,
    reason: &str,
) -> iced::Task<Message> {
    let is_media_review = matches!(
        finished,
        Some(commands::CommandInstruction::Note(
            commands::NoteInstruction::Review(
                commands::ReviewInstruction::CorrectRecognition(_)
                    | commands::ReviewInstruction::ChooseRecognition { .. }
            )
        ))
    );
    if !is_media_review {
        return iced::Task::none();
    }
    state.media.message = if state.media.edit.is_some() {
        format!("the correction is kept: {reason}")
    } else {
        reason.to_owned()
    };
    reads::begin_media(state)
}

fn choose(
    state: &mut State,
    capture: mneme_core::SourcePin,
    alternative: mneme_core::SourcePin,
) -> iced::Task<Message> {
    state.media.compare = None;
    let selected = state
        .media
        .review
        .as_ref()
        .and_then(|review| review.medium(capture))
        .map(|medium| medium.selected.iter().map(|text| text.pin).collect())
        .unwrap_or_default();
    commands::begin_command(
        state,
        commands::CommandInstruction::Note(commands::NoteInstruction::Review(
            commands::ReviewInstruction::ChooseRecognition {
                capture,
                alternative,
                selected,
            },
        )),
    )
}
