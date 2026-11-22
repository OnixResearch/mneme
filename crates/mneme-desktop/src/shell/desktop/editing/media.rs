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
    /// Why the last correction or choice was not saved, as shown; a re-read
    /// of the tab keeps it.
    pub(in crate::shell::desktop) failure: Option<String>,
    /// The capture and alternative compared with its selected text.
    pub(in crate::shell::desktop) compare: Option<(mneme_core::SourcePin, mneme_core::SourcePin)>,
    /// The corrected text whose machine output is shown.
    pub(in crate::shell::desktop) machine_shown: Option<mneme_core::SourcePin>,
    /// A location to show once the note it belongs to is open and read.
    pub(in crate::shell::desktop) pending: Option<Target>,
    player: mneme_desktop::model::audio::Player,
    pub(in crate::shell::desktop) playback: mneme_desktop::model::audio::State,
    pending_playback: Option<mneme_desktop::model::audio::Interval>,
    pub(in crate::shell::desktop) playback_error:
        Option<(mneme_desktop::model::audio::Interval, String)>,
    /// The newest request for an original's bytes; older answers are dropped.
    playback_generation: u64,
    /// The recall citation being placed on its capture, by request number;
    /// an answer for an older request, or after the note changed, is dropped.
    citation: Option<u64>,
    citation_generation: u64,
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
#[derive(Clone, Debug, PartialEq)]
pub(in crate::shell::desktop) struct Edit {
    pub(in crate::shell::desktop) document: mneme_core::RecordId,
    pub(in crate::shell::desktop) capture: mneme_core::SourcePin,
    pub(in crate::shell::desktop) text: mneme_core::SourcePin,
    pub(in crate::shell::desktop) segment: usize,
    /// The segment's span as shown, so a changed passage is a conflict.
    pub(in crate::shell::desktop) span: mneme_core::SourceSpan,
    /// Where the passage lies on the original, to find it again in a newer
    /// revision of its text.
    pub(in crate::shell::desktop) location: Option<mneme_core::MediaLocation>,
    /// The passage could not be found again: the typed text is shown and
    /// can be copied, but not saved.
    pub(in crate::shell::desktop) is_detached: bool,
    /// The passage's wording when the correction began, to show a newer one.
    pub(in crate::shell::desktop) started_from: String,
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
    CitationResolved {
        request: u64,
        outcome: Result<Option<(mneme_core::SourcePin, mneme_core::MediaLocation)>, String>,
    },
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
        Event::CitationResolved { request, outcome } => citation_resolved(state, request, outcome),
        Event::Focus {
            capture,
            text,
            segment,
        } => {
            focus_segment(state, capture, (text, segment));
            super::pages::preview::follow_focus(state)
        }
        Event::Step(_) | Event::EditFocused if state.context_tab != ContextTab::Media => {
            super::super::handle_context_tab(state, ContextTab::Media)
        }
        Event::Step(is_forward) => {
            step(state, is_forward);
            super::pages::preview::follow_focus(state)
        }
        Event::Play => play(state),
        Event::Stop => {
            stop(state);
            iced::Task::none()
        }
        Event::Toggle => {
            if state.media.pending_playback.is_some()
                || state.media.playback != mneme_desktop::model::audio::State::Idle
            {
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
            focus_segment(state, capture, (text, segment));
            iced::Task::batch([
                super::pages::preview::follow_focus(state),
                focus_editor(state),
            ])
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
            state.media.failure = None;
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
        | Event::CitationResolved { .. }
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
            state.media.citation_generation = state.media.citation_generation.saturating_add(1);
            let request = state.media.citation_generation;
            state.media.citation = Some(request);
            state.message = "placing the citation on its original…".to_owned();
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
                move |outcome| Message::Media(Event::CitationResolved { request, outcome }),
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
    request: u64,
    outcome: Result<Option<(mneme_core::SourcePin, mneme_core::MediaLocation)>, String>,
) -> iced::Task<Message> {
    if state.media.citation != Some(request) {
        return iced::Task::none();
    }
    state.media.citation = None;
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
            remap_edit(state);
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

/// Find a passage again in a newer read: in the same text revision or a
/// newer revision of the same record, by where it lies on the original,
/// else by its span.
fn relocate(
    medium: &mneme_desktop::model::media::Medium,
    text: mneme_core::SourcePin,
    location: Option<&mneme_core::MediaLocation>,
    span: Option<mneme_core::SourceSpan>,
) -> Option<(mneme_core::SourcePin, usize)> {
    let same_pin = medium.selected.iter().filter(|shown| shown.pin == text);
    let same_record = medium
        .selected
        .iter()
        .filter(|shown| shown.pin != text && shown.pin.source() == text.source());
    same_pin.chain(same_record).find_map(|shown| {
        let at_location = location.and_then(|location| {
            shown
                .segments
                .iter()
                .position(|segment| segment.location.as_ref() == Some(location))
        });
        let at_span = || {
            span.and_then(|span| {
                shown
                    .segments
                    .iter()
                    .position(|segment| segment.span == span)
            })
        };
        at_location
            .or_else(at_span)
            .map(|position| (shown.pin, position))
    })
}

/// Keep the focus on its passage when a newer read shows it moved: found by
/// location first, else at the same position of the same text.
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
    let same_position = medium
        .selected
        .iter()
        .find(|shown| shown.pin.source() == text.source() && segment < shown.segments.len())
        .map(|shown| (shown.pin, segment));
    let remapped = relocate(medium, text, focus.location.as_ref(), None).or(same_position);
    let location = remapped.and_then(|(pin, position)| {
        medium
            .selected
            .iter()
            .find(|shown| shown.pin == pin)
            .and_then(|shown| shown.segments.get(position))
            .map(|segment| segment.location.clone())
    });
    if let Some(focus) = state.media.focus.as_mut() {
        focus.segment = remapped;
        if let Some(location) = location {
            focus.location = location;
        }
    }
}

/// Keep a correction being written on its passage when a newer read shows
/// the passage moved or its text in a new revision; a passage that cannot
/// be found again leaves the correction detached.
fn remap_edit(state: &mut State) {
    let (Some(edit), Some(review)) = (state.media.edit.as_ref(), state.media.review.as_ref())
    else {
        return;
    };
    let Some(medium) = review.medium(edit.capture) else {
        // The note no longer embeds the original: the typed text stays.
        if let Some(edit) = state.media.edit.as_mut() {
            edit.is_detached = true;
        }
        return;
    };
    let found = relocate(medium, edit.text, edit.location.as_ref(), Some(edit.span)).and_then(
        |(pin, position)| {
            medium
                .selected
                .iter()
                .find(|shown| shown.pin == pin)
                .and_then(|shown| shown.segments.get(position))
                .map(|segment| (pin, position, segment.span))
        },
    );
    if let Some(edit) = state.media.edit.as_mut() {
        match found {
            Some((pin, position, span)) => {
                edit.text = pin;
                edit.segment = position;
                edit.span = span;
                edit.is_detached = false;
            }
            None => edit.is_detached = true,
        }
    }
}

/// Forget everything the tab held for the previous note.
pub(in crate::shell::desktop) fn reset(state: &mut State) {
    state.media.review = None;
    state.media.focus = None;
    state.media.edit = None;
    state.media.failure = None;
    state.media.compare = None;
    state.media.machine_shown = None;
    state.media.citation = None;
    state.media.message.clear();
    stop(state);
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

pub(in crate::shell::desktop) fn stop(state: &mut State) {
    state.media.playback_generation = state.media.playback_generation.saturating_add(1);
    state.media.pending_playback = None;
    state.media.playback_error = None;
    state.media.player.stop();
    state.media.playback = mneme_desktop::model::audio::State::Idle;
}

pub(super) fn is_loading(state: &State, interval: mneme_desktop::model::audio::Interval) -> bool {
    state.media.pending_playback == Some(interval)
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
    play_interval(state, interval)
}

/// One transport for recognized passages and retained dictation utterances.
pub(super) fn play_interval(
    state: &mut State,
    interval: mneme_desktop::model::audio::Interval,
) -> iced::Task<Message> {
    stop(state);
    let Some(vault) = state.vault.clone() else {
        state.media.playback_error = Some((interval, "no workspace is open".to_owned()));
        return iced::Task::none();
    };
    state.media.pending_playback = Some(interval);
    let generation = state.media.playback_generation;
    let read = move || {
        vault
            .audio_bytes(interval.capture)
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
    if generation != state.media.playback_generation || !is_loading(state, interval) {
        return;
    }
    let Some(outcome) = outcome.take() else {
        return;
    };
    state.media.pending_playback = None;
    let played = outcome.and_then(|bytes| state.media.player.play(interval, bytes));
    match played {
        Ok(()) => {
            state.media.playback = state.media.player.poll();
        }
        Err(error) => state.media.playback_error = Some((interval, error)),
    }
}

#[cfg(test)]
#[test]
fn stop_rejects_a_pending_original_read() {
    let (_temp, mut state) = super::super::tests::demo_state();
    state.work.dispatch = LoadDispatch::Background;
    let interval = mneme_desktop::model::audio::Interval {
        capture: mneme_core::SourcePin::new(
            mneme_core::RecordId::from_bytes([1; 16]),
            mneme_core::RevisionId::from_bytes([2; 16]),
        ),
        start_seconds: 2.0,
        end_seconds: 3.0,
    };
    let _load = play_interval(&mut state, interval);
    assert!(is_loading(&state, interval));
    let generation = state.media.playback_generation;
    let _stop = update(&mut state, Event::Stop);
    let _finished = update(
        &mut state,
        Event::Loaded {
            generation,
            interval,
            outcome: Delivery::new(Err("original unavailable".to_owned())),
        },
    );
    assert_eq!(
        state.media.playback,
        mneme_desktop::model::audio::State::Idle
    );
    assert!(!is_loading(&state, interval));
    assert!(state.media.playback_error.is_none());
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
        location: current.location.clone(),
        is_detached: false,
        started_from: current.text.clone(),
        buffer: current.text.clone(),
    });
    state.media.failure = None;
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
    if edit.is_detached {
        state.media.message =
            "the passage changed since the correction began; open it again to correct it"
                .to_owned();
        return iced::Task::none();
    }
    // The edit stays until its commit succeeds, so a refused or failed save
    // keeps what was typed.
    if let Some(running) = state.work.command.instruction.as_ref() {
        state.media.failure = Some(format!(
            "The correction is kept: {} must finish before it can be saved.",
            running.label()
        ));
        return iced::Task::none();
    }
    commands::begin_command(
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
    )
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
    // Text typed while the save ran stays in the editor.
    let is_saved_edit = state.media.edit.as_ref().is_some_and(|edit| {
        edit.capture == saved.capture
            && edit.text.source() == saved.text.source()
            && edit.buffer == saved.replacement
    });
    if is_saved_edit {
        state.media.edit = None;
        state.media.failure = None;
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
    let (capture, is_choice) = if let Some(commands::CommandInstruction::Note(
        commands::NoteInstruction::Review(commands::ReviewInstruction::CorrectRecognition(edit)),
    )) = finished
    {
        (edit.capture, false)
    } else if let Some(commands::CommandInstruction::Note(commands::NoteInstruction::Review(
        commands::ReviewInstruction::ChooseRecognition { capture, .. },
    ))) = finished
    {
        (*capture, true)
    } else {
        return iced::Task::none();
    };
    // A failure for media another note shows stays with that note.
    let is_open_note_media = state
        .media
        .review
        .as_ref()
        .is_some_and(|review| review.medium(capture).is_some());
    if !is_open_note_media {
        return iced::Task::none();
    }
    let reread = reads::begin_media(state);
    state.media.failure = Some(if is_choice {
        format!("The choice was not saved: {reason}")
    } else {
        format!("The correction is kept: {reason}")
    });
    reread
}

fn choose(
    state: &mut State,
    capture: mneme_core::SourcePin,
    alternative: mneme_core::SourcePin,
) -> iced::Task<Message> {
    state.media.compare = None;
    state.media.failure = None;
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
