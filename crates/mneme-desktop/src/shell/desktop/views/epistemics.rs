//! Bitemporal time-travel scrubber and support/blast-radius explorer.
//!
//! Every read is the read-only [`mneme_desktop::model::views::epistemics`]
//! adapter, run where the shell's dispatch mode says. One worker reads at a
//! time and its slot is held until its answer arrives, even across an
//! invalidation: a scrub made meanwhile is queued and read once the worker
//! is done, and an answer the shell moved past is discarded on arrival. A
//! refusal the engine means as withholding is always acted on first,
//! whatever was queued after it: it goes through the shell's withholding
//! path ([`invalidate_content_caches`]) before any newer read may start.
//!
//! An answer is installed only for the read it was started under, under the
//! pinned engine's (`mneme-core@aab5be1`) read-only
//! [`mneme_store::Workspace::custody_guard`] acquired on a fresh handle
//! ([`mneme_desktop::model::views::epistemics::recheck_guarded`]), which
//! orders restore markers, portable retention merges, key punctures and
//! eligibility barriers after the install finishes; custody is checked again
//! right after the guard drops and a mismatch withdraws the view, as the note
//! catalog withdraws a cached index.
//! While a view is installed, every revalidation tick rechecks its custody
//! ([`poll`]), with or without an open note and whether or not a scrub
//! worker is reading another position: a custody check waits only for
//! another custody check. A check that cannot establish custody withdraws
//! the view, whatever the reason; only a fresh successful read shows it
//! again. A refusal never shows a generation, sequence or record identity.
//!
//! Workspace-supplied state (the timeline's stops, the loaded view) is purged
//! on every refusal or erasure change; the position the reader asked for and
//! the text they typed are theirs and are kept, so the next read re-reads the
//! same position under the current barriers.

use super::*;

const FOCUS_VALID: &str = "mneme.focus.epistemics.valid";
const FOCUS_REVISION: &str = "mneme.focus.epistemics.revision";

#[derive(Default)]
pub(in crate::shell::desktop) struct Panel {
    is_open: bool,
    /// The workspace's stops and the cursor over them.
    timeline: mneme_notes::direction::epistemics::timeline::Cursor,
    /// The newest position the reader asked for, kept across refusals.
    intent: mneme_desktop::model::views::epistemics::Request,
    exploration: Option<mneme_desktop::model::views::epistemics::Exploration>,
    selected: Option<String>,
    /// The record to select once the next view arrives.
    target: Option<Target>,
    is_previewing: bool,
    valid_input: String,
    revision_input: String,
    /// Advanced for every read started and every invalidation: only an
    /// answer for the current serial may be installed.
    serial: u64,
    /// The one worker reading, held until its answer arrives.
    active: Option<Active>,
    /// A newer position waits for the worker.
    is_queued: bool,
    /// A custody check of the installed view is in flight.
    is_polling: bool,
    /// Advanced whenever a view is installed or purged: a custody check
    /// answers only for the view it checked.
    shown: u64,
    message: String,
}

impl Panel {
    pub(in crate::shell::desktop) fn is_open(&self) -> bool {
        self.is_open
    }
}

/// The worker reading, with the position it reads.
#[derive(Clone, Debug)]
struct Active {
    serial: u64,
    request: mneme_desktop::model::views::epistemics::Request,
}

/// A record another view asks the explorer to show.
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub(in crate::shell::desktop) enum Target {
    /// A record by identity: its node, or the newest pin of a source.
    Record(String),
    /// One exact source pin, by its node identity: the open note's own
    /// source revision. Display labels are never used to find it.
    Pin(String),
}

#[derive(Clone, Debug)]
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub(in crate::shell::desktop) enum Action {
    Open,
    Close,
    Earlier,
    Later,
    Live,
    Jump(u32),
    ValidInput(String),
    ApplyValid,
    FocusValid,
    RevisionInput(String),
    ApplyRevision,
    FocusRevision,
    ClearScrub,
    Select(String),
    SelectNext,
    SelectPrevious,
    TogglePreview,
    Inspect(Target),
    Loaded(
        u64,
        Delivery<Result<mneme_desktop::model::views::epistemics::Exploration, reads::NotesFailure>>,
    ),
    Polled(u64, Delivery<Result<(), reads::NotesFailure>>),
}

/// Drop everything read from the workspace after a withholding or erasure
/// change. The worker keeps its slot, so no second read starts beside it;
/// its answer is discarded when it arrives. The requested position and the
/// typed text are the reader's and are kept.
pub(in crate::shell::desktop) fn invalidate(state: &mut State, reason: &str) {
    let panel = &mut state.epistemics;
    panel.serial = panel.serial.wrapping_add(1);
    purge(panel);
    if panel.is_open {
        panel.message = format!("time-travel view cleared: {reason}; scrub or reopen to re-read");
    }
}

/// Drop a view read under another erasure generation than `generation`.
pub(in crate::shell::desktop) fn observe_generation(state: &mut State, generation: u64) {
    let is_erased = state
        .epistemics
        .exploration
        .as_ref()
        .is_some_and(|exploration| !exploration.custody().is_generation(generation));
    if is_erased {
        invalidate(state, "erasure generation changed");
    }
}

/// Recheck the installed view's whole custody on a fresh read-only handle:
/// vault-scoped, so it runs on every revalidation tick whether or not a note
/// is open. A scrub worker reading another position never defers it: that
/// read is checked when it arrives, the view on screen is checked now. Only
/// a custody check already in flight does.
pub(in crate::shell::desktop) fn poll(state: &mut State) -> iced::Task<Message> {
    let panel = &state.epistemics;
    let shown = panel.shown;
    let custody = panel
        .exploration
        .as_ref()
        .map(|view| view.custody().clone());
    let (Some(custody), Some(vault), false) = (custody, state.vault.as_ref(), panel.is_polling)
    else {
        return iced::Task::none();
    };
    let reader = vault.view_reader();
    let check = move || {
        mneme_desktop::model::views::epistemics::recheck(&reader, &custody)
            .map_err(reads::NotesFailure::from)
    };
    debug_assert!(!state.epistemics.is_polling);
    debug_assert!(state.epistemics.exploration.is_some());
    if matches!(state.work.dispatch, LoadDispatch::Background) {
        state.epistemics.is_polling = true;
        iced::Task::perform(async move { check() }, move |result| {
            Message::Epistemics(Action::Polled(shown, Delivery::new(result)))
        })
    } else {
        polled(state, shown, Some(check()))
    }
}

/// Act on one custody check of the view `shown` named. A withholding
/// refusal of the view on screen revokes shell-wide. One that arrives after
/// a newer view replaced the one it checked says nothing about the newer
/// view, which passed its own checks after it, but everything else the
/// shell holds may have been read under the custody it refused
/// ([`revoke_superseded`]). Any other failure withdraws the view it
/// checked, since its custody could not be established.
fn polled(
    state: &mut State,
    shown: u64,
    result: Option<Result<(), reads::NotesFailure>>,
) -> iced::Task<Message> {
    state.epistemics.is_polling = false;
    let is_current = shown == state.epistemics.shown;
    match result {
        Some(Err(reads::NotesFailure::Withheld(_))) if is_current => withhold(state),
        Some(Err(reads::NotesFailure::Withheld(_))) => return revoke_superseded(state),
        Some(Err(reads::NotesFailure::Failed(error))) if is_current => {
            purge(&mut state.epistemics);
            state.epistemics.message = format!(
                "time-travel view withdrawn: its custody could not be checked ({error}); \
                 scrub or reopen to re-read"
            );
        }
        Some(Ok(()) | Err(reads::NotesFailure::Failed(_))) | None => {}
    }
    debug_assert!(!state.epistemics.is_polling);
    iced::Task::none()
}

/// Revoke every shell cache read under a custody a late answer refused,
/// keeping only the view on screen: the note index, panels and reads in
/// flight go through the shell's withholding path, and the kept view, which
/// the refusal says nothing about, is rechecked at once and stays only if
/// its own check passes.
fn revoke_superseded(state: &mut State) -> iced::Task<Message> {
    let panel = &mut state.epistemics;
    let kept = (
        std::mem::take(&mut panel.timeline),
        panel.exploration.take(),
        panel.selected.take(),
        panel.is_previewing,
        std::mem::take(&mut panel.message),
    );
    invalidate_content_caches(state, "a replaced time-travel view was withheld");
    let panel = &mut state.epistemics;
    debug_assert!(panel.exploration.is_none());
    (
        panel.timeline,
        panel.exploration,
        panel.selected,
        panel.is_previewing,
        panel.message,
    ) = kept;
    panel.shown = panel.shown.wrapping_add(1);
    debug_assert!(!panel.is_polling);
    poll(state)
}

fn purge(panel: &mut Panel) {
    panel.shown = panel.shown.wrapping_add(1);
    panel.timeline = mneme_notes::direction::epistemics::timeline::Cursor::new(Vec::new());
    panel.exploration = None;
    panel.selected = None;
    panel.is_previewing = false;
}

pub(in crate::shell::desktop) fn update(state: &mut State, action: Action) -> iced::Task<Message> {
    match action {
        Action::Open => open(state),
        Action::Close => edit(state, |panel| panel.is_open = false),
        Action::Earlier => scrub(state, Move::Earlier),
        Action::Later => scrub(state, Move::Later),
        Action::Live => scrub(state, Move::Live),
        Action::Jump(index) => scrub(state, Move::Jump(index)),
        Action::ClearScrub => clear_scrub(state),
        Action::ValidInput(text) => edit(state, |panel| panel.valid_input = text),
        Action::ApplyValid => apply_valid(state),
        Action::FocusValid => iced::widget::operation::focus(FOCUS_VALID),
        Action::RevisionInput(text) => edit(state, |panel| panel.revision_input = text),
        Action::ApplyRevision => apply_revision(state),
        Action::FocusRevision => iced::widget::operation::focus(FOCUS_REVISION),
        Action::Select(id) => edit(state, |panel| panel.selected = Some(id)),
        Action::SelectNext => edit(state, |panel| step_selection(panel, Step::Next)),
        Action::SelectPrevious => edit(state, |panel| step_selection(panel, Step::Previous)),
        Action::TogglePreview => edit(state, |panel| panel.is_previewing = !panel.is_previewing),
        Action::Inspect(target) => inspect(state, target),
        Action::Loaded(serial, result) => finish(state, serial, result.take()),
        Action::Polled(shown, result) => polled(state, shown, result.take()),
    }
}

/// Apply a change that needs no read.
fn edit(state: &mut State, change: impl FnOnce(&mut Panel)) -> iced::Task<Message> {
    change(&mut state.epistemics);
    iced::Task::none()
}

/// Whether an open ink or canvas editor holds the main pane.
fn is_editor_open(state: &State) -> bool {
    state.ink.is_open() || state.canvas.mode != CanvasMode::Closed
}

/// Open the explorer in the main pane, closing the views drawn above it. An
/// open ink or canvas editor is never closed or hidden from here: its
/// unsaved work is the reader's, so opening waits, visibly, until it closes.
fn open(state: &mut State) -> iced::Task<Message> {
    if is_editor_open(state) {
        state.epistemics.target = None;
        state.message = "close the ink or canvas editor to open the time-travel explorer; \
             its unsaved work is kept until you save or discard it"
            .to_owned();
        return iced::Task::none();
    }
    state.research.is_open = false;
    state.navigation.link_graph = None;
    state.plugins.is_panel_open = false;
    state.navigation.is_inbox_open = false;
    state.sync_panel.close();
    state.epistemics.is_open = true;
    read(state)
}

/// Open the explorer on `target` at live with no valid-time filter.
fn inspect(state: &mut State, target: Target) -> iced::Task<Message> {
    let panel = &mut state.epistemics;
    panel.target = Some(target);
    panel.intent = mneme_desktop::model::views::epistemics::Request::default();
    panel.valid_input.clear();
    panel.timeline = std::mem::take(&mut panel.timeline).clear_scrub();
    open(state)
}

/// One change of the requested position.
#[derive(Clone)]
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
enum Move {
    Earlier,
    Later,
    Live,
    Jump(u32),
    Revision(String),
    Valid(Option<i64>),
    Clear,
}

fn clear_scrub(state: &mut State) -> iced::Task<Message> {
    state.epistemics.valid_input.clear();
    scrub(state, Move::Clear)
}

fn scrub(state: &mut State, change: Move) -> iced::Task<Message> {
    let panel = &mut state.epistemics;
    let timeline = std::mem::take(&mut panel.timeline);
    if timeline.stop_count() == 0 {
        panel.intent = moved_without_stops(std::mem::take(&mut panel.intent), change);
        return read(state);
    }
    let next = match change {
        Move::Earlier => timeline.step_earlier(),
        Move::Later => timeline.step_later(),
        Move::Live => timeline.jump_to_live(),
        Move::Jump(index) => timeline.jump_to_index(index),
        Move::Revision(revision) => timeline.jump_to_revision(&revision),
        Move::Valid(at) => timeline.set_valid_time_filter(at),
        Move::Clear => timeline.clear_scrub(),
    };
    debug_assert!(next.stop_count() <= mneme_notes::direction::epistemics::timeline::MAX_STOPS);
    debug_assert!(
        next.recorded_index()
            .is_none_or(|index| index < next.stop_count())
    );
    panel.intent = mneme_desktop::model::views::epistemics::Request {
        recorded: next.recorded_revision().map(str::to_owned),
        valid_at: next.valid_time(),
    };
    panel.timeline = next;
    read(state)
}

/// With no stops held, only the moves that need none change the request.
fn moved_without_stops(
    intent: mneme_desktop::model::views::epistemics::Request,
    change: Move,
) -> mneme_desktop::model::views::epistemics::Request {
    match change {
        Move::Live => mneme_desktop::model::views::epistemics::Request {
            recorded: None,
            ..intent
        },
        Move::Clear => mneme_desktop::model::views::epistemics::Request::default(),
        Move::Valid(valid_at) => {
            mneme_desktop::model::views::epistemics::Request { valid_at, ..intent }
        }
        Move::Revision(revision) => mneme_desktop::model::views::epistemics::Request {
            recorded: Some(revision),
            ..intent
        },
        Move::Earlier | Move::Later | Move::Jump(_) => intent,
    }
}

fn apply_valid(state: &mut State) -> iced::Task<Message> {
    let panel = &mut state.epistemics;
    let text = panel.valid_input.trim();
    let at = if text.is_empty() {
        None
    } else {
        match mneme_core::Timestamp::parse(text) {
            Ok(at) => Some(at.nanos()),
            Err(reason) => {
                panel.message = format!("valid time not applied: {reason}");
                return iced::Task::none();
            }
        }
    };
    scrub(state, Move::Valid(at))
}

/// Jump to the stop the typed text names: `#12` by its number on this
/// scope's timeline, a unique revision prefix of at least four characters,
/// or a plain number that is no such prefix by its number.
fn apply_revision(state: &mut State) -> iced::Task<Message> {
    let panel = &mut state.epistemics;
    let text = panel.revision_input.trim().to_owned();
    match named_stop(&panel.timeline, &text) {
        Some(revision) => scrub(state, Move::Revision(revision)),
        None => {
            panel.message = format!("no revision in the timeline matches {text:?}");
            iced::Task::none()
        }
    }
}

fn named_stop(
    timeline: &mneme_notes::direction::epistemics::timeline::Cursor,
    text: &str,
) -> Option<String> {
    let by_ordinal = |number: &str| {
        let ordinal = number.parse::<u64>().ok()?;
        let stop = timeline
            .stops()
            .iter()
            .find(|stop| stop.ordinal == ordinal)?;
        Some(stop.revision.clone())
    };
    if let Some(number) = text.strip_prefix('#') {
        return by_ordinal(number);
    }
    let prefix = text.to_ascii_lowercase();
    debug_assert!(prefix.len() == text.len());
    debug_assert!(timeline.stop_count() <= mneme_notes::direction::epistemics::timeline::MAX_STOPS);
    let mut matches = timeline
        .stops()
        .iter()
        .filter(|stop| prefix.len() >= 4 && stop.revision.starts_with(&prefix));
    match (matches.next(), matches.next()) {
        (Some(found), None) => Some(found.revision.clone()),
        (Some(_), Some(_)) => None,
        (None, _) => by_ordinal(text),
    }
}

#[derive(Clone, Copy)]
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
enum Step {
    Next,
    Previous,
}

fn step_selection(panel: &mut Panel, step: Step) {
    let Some(exploration) = &panel.exploration else {
        return;
    };
    let ids: Vec<&str> = exploration
        .graph
        .nodes()
        .map(|node| node.id.as_str())
        .collect();
    let current = panel
        .selected
        .as_deref()
        .and_then(|selected| ids.iter().position(|id| *id == selected));
    let last = ids.len().saturating_sub(1);
    debug_assert!(current.is_none_or(|index| index <= last));
    debug_assert!(ids.windows(2).all(|pair| pair.first() < pair.last()));
    let next = match (step, current) {
        (Step::Next, Some(index)) => index.saturating_add(1).min(last),
        (Step::Previous, Some(index)) => index.saturating_sub(1),
        (Step::Next, None) => 0,
        (Step::Previous, None) => last,
    };
    panel.selected = ids.get(next).map(|id| (*id).to_owned());
}

/// Start a read of the requested position under the current barriers, or
/// queue it behind the worker.
fn read(state: &mut State) -> iced::Task<Message> {
    let Some(vault) = state.vault.as_ref() else {
        state.epistemics.message = "open a vault first".to_owned();
        return iced::Task::none();
    };
    let reader = vault.view_reader();
    let panel = &mut state.epistemics;
    if panel.active.is_some() {
        panel.is_queued = true;
        panel.message = "a newer position waits for the read in flight …".to_owned();
        return iced::Task::none();
    }
    panel.serial = panel.serial.wrapping_add(1);
    let serial = panel.serial;
    let request = panel.intent.clone();
    panel.active = Some(Active {
        serial,
        request: request.clone(),
    });
    panel.is_queued = false;
    panel.message = "reading the timeline under the current erasure barriers …".to_owned();
    debug_assert!(
        panel
            .active
            .as_ref()
            .is_some_and(|active| active.serial == serial)
    );
    debug_assert!(!panel.is_queued);
    let load = move || {
        mneme_desktop::model::views::epistemics::explore(&reader, &request)
            .map_err(reads::NotesFailure::from)
    };
    if matches!(state.work.dispatch, LoadDispatch::Background) {
        iced::Task::perform(async move { load() }, move |result| {
            Message::Epistemics(Action::Loaded(serial, Delivery::new(result)))
        })
    } else {
        finish(state, serial, Some(load()))
    }
}

/// Take one worker's answer. A withholding refusal is acted on first, even
/// when the reader moved on; otherwise only the current serial's answer,
/// with no newer position queued, is installed. Then the queued read starts.
fn finish(
    state: &mut State,
    serial: u64,
    result: Option<
        Result<mneme_desktop::model::views::epistemics::Exploration, reads::NotesFailure>,
    >,
) -> iced::Task<Message> {
    let panel = &mut state.epistemics;
    if panel
        .active
        .as_ref()
        .is_none_or(|active| active.serial != serial)
    {
        return iced::Task::none();
    }
    panel.active = None;
    debug_assert!(serial <= panel.serial);
    debug_assert!(panel.active.is_none());
    if matches!(result, Some(Err(reads::NotesFailure::Withheld(_)))) {
        withhold(state);
        return follow_up(state);
    }
    let panel = &state.epistemics;
    let is_superseded = serial != panel.serial || panel.is_queued;
    match result {
        Some(Ok(candidate)) if !is_superseded => publish(state, candidate),
        Some(Err(reads::NotesFailure::Failed(error))) if !is_superseded => {
            purge(&mut state.epistemics);
            state.epistemics.message = format!("time-travel view unavailable: {error}");
        }
        Some(Ok(_) | Err(_)) | None => {}
    }
    follow_up(state)
}

/// Start the read a scrub queued while the worker ran.
fn follow_up(state: &mut State) -> iced::Task<Message> {
    if state.epistemics.is_queued {
        read(state)
    } else {
        iced::Task::none()
    }
}

/// Revoke every view the workspace withheld, shell-wide. The engine's own
/// refusal may name generations or records, so the reader is told only that
/// the view was withheld.
fn withhold(state: &mut State) {
    invalidate_content_caches(state, "the workspace withheld the time-travel view");
    state.epistemics.message =
        "time-travel view withheld: the workspace no longer vouches for it; \
         scrub or reopen to re-read"
            .to_owned();
}

/// Install `candidate` under a read-only custody guard on a fresh handle,
/// then recheck custody once the guard drops. Holding `guard` across
/// [`install`] prevents exclusive restore markers, portable retention merges,
/// key punctures and eligibility barriers from landing between the pre-install
/// check and installation; the recheck after dropping catches any writer that
/// lands immediately afterward and withdraws the view through the shell's
/// withholding path.
fn publish(state: &mut State, candidate: mneme_desktop::model::views::epistemics::Exploration) {
    let guard = match still_served_guarded(state, candidate.custody()) {
        Ok(guard) => guard,
        Err(failure) => return refuse(state, failure),
    };
    let custody = candidate.custody().clone();
    install(&mut state.epistemics, candidate);
    drop(guard);
    before_rechecking();
    if let Err(failure) = still_served(state, &custody) {
        refuse(state, failure);
    }
}

fn refuse(state: &mut State, failure: reads::NotesFailure) {
    if let reads::NotesFailure::Failed(error) = failure {
        purge(&mut state.epistemics);
        state.epistemics.message = format!("time-travel view unavailable: {error}");
    } else {
        withhold(state);
    }
}

#[cfg(test)]
thread_local! {
    /// Work a test lands between an install and the check after it.
    static BEFORE_RECHECKING: std::cell::RefCell<Option<Box<dyn FnOnce()>>> =
        std::cell::RefCell::new(None);
}

/// Run the work a test landed between an install and its recheck.
fn before_rechecking() {
    #[cfg(test)]
    if let Some(work) = BEFORE_RECHECKING.with(|hook| hook.borrow_mut().take()) {
        work();
    }
}

/// Check on a fresh handle under [`mneme_store::Workspace::custody_guard`]
/// that the workspace may still serve a view read under `custody`, returning
/// the live guard.
fn still_served_guarded(
    state: &State,
    custody: &mneme_desktop::model::views::epistemics::Custody,
) -> Result<mneme_store::CustodyGuard, reads::NotesFailure> {
    let Some(vault) = state.vault.as_ref() else {
        return Err(reads::NotesFailure::Failed(
            "the vault was closed".to_owned(),
        ));
    };
    Ok(mneme_desktop::model::views::epistemics::recheck_guarded(
        &vault.view_reader(),
        custody,
    )?)
}

/// Check on a fresh handle that the workspace may still serve a view read
/// under `custody`.
fn still_served(
    state: &State,
    custody: &mneme_desktop::model::views::epistemics::Custody,
) -> Result<(), reads::NotesFailure> {
    still_served_guarded(state, custody).map(|_guard| ())
}

fn install(panel: &mut Panel, exploration: mneme_desktop::model::views::epistemics::Exploration) {
    let timeline =
        mneme_notes::direction::epistemics::timeline::Cursor::new(exploration.stops.clone())
            .set_valid_time_filter(exploration.request.valid_at);
    panel.timeline = match exploration.request.recorded.as_deref() {
        Some(revision) => timeline.jump_to_revision(revision),
        None => timeline,
    };
    let is_present = |id: &String| exploration.graph.node(id).is_some();
    if !panel.selected.as_ref().is_some_and(is_present) {
        panel.selected = None;
    }
    panel.message = status(&exploration);
    if let Some(target) = panel.target.take() {
        panel.selected = targeted(&exploration.graph, &target);
        if panel.selected.is_none() {
            panel.message = "the inspected record is not in this scope's view".to_owned();
        }
    }
    debug_assert!(panel.target.is_none());
    debug_assert!(
        panel.timeline.stop_count() <= mneme_notes::direction::epistemics::timeline::MAX_STOPS
    );
    panel.exploration = Some(exploration);
    panel.shown = panel.shown.wrapping_add(1);
}

/// The node `target` names: a record's own node, the newest pin of a source
/// by identity, or one exact pin.
fn targeted(
    graph: &mneme_notes::direction::epistemics::support::Graph,
    target: &Target,
) -> Option<String> {
    match target {
        Target::Record(record) => {
            let pin = format!("source:{record}@");
            let matching = graph
                .nodes()
                .filter(|node| node.id == *record || node.id.starts_with(&pin));
            matching.last().map(|node| node.id.clone())
        }
        Target::Pin(pin) => graph.node(pin).map(|node| node.id.clone()),
    }
}

fn status(exploration: &mneme_desktop::model::views::epistemics::Exploration) -> String {
    let notes = incomplete_notes(exploration);
    if notes.is_empty() {
        "read complete".to_owned()
    } else {
        notes.join(" · ")
    }
}

/// Why a view is not a complete read, one note per reason.
fn incomplete_notes(
    exploration: &mneme_desktop::model::views::epistemics::Exploration,
) -> Vec<String> {
    [
        (exploration.unreadable > 0).then(|| {
            format!(
                "incomplete: {} record(s) could not be read and are missing",
                exploration.unreadable
            )
        }),
        (exploration.unresolved > 0).then(|| {
            format!(
                "incomplete: {} dependency read(s) failed; what rests on them is not fully shown",
                exploration.unresolved
            )
        }),
        (exploration.truncated || exploration.graph.is_truncated()).then(|| {
            "incomplete: a bound cut the graph; no conclusion is shown as collapsing".to_owned()
        }),
        (exploration.undisclosed > 0).then(|| {
            format!(
                "incomplete: {} dependency(ies) lie outside this view; what rests on them is not fully shown",
                exploration.undisclosed
            )
        }),
        (exploration.disputed > 0).then(|| {
            format!(
                "incomplete: {} record(s) have concurrent heads and are withheld until resolved",
                exploration.disputed
            )
        }),
        exploration
            .stops_truncated
            .then(|| "older revisions were not examined".to_owned()),
    ]
    .into_iter()
    .flatten()
    .collect()
}

/// Palette entries: opening and inspecting are always offered when they
/// have a target; the scrub controls while the explorer is open.
pub(in crate::shell::desktop) fn palette(state: &State) -> Vec<navigation::Command> {
    let command = |label, action| navigation::Command {
        label,
        message: Message::Epistemics(action),
    };
    let mut commands = vec![command(
        "Open Time-Travel & Blast-Radius Explorer",
        Action::Open,
    )];
    commands.extend(inspection_commands(state));
    if state.epistemics.is_open {
        commands.extend(
            SCRUB_COMMANDS
                .into_iter()
                .map(|(label, action)| command(label, action)),
        );
    }
    commands
}

/// The palette's ways into the explorer from the open note and the claim
/// inspector.
fn inspection_commands(state: &State) -> Vec<navigation::Command> {
    inspection_targets(state)
        .into_iter()
        .filter_map(|(label, target)| {
            Some(navigation::Command {
                label,
                message: Message::Epistemics(Action::Inspect(target?)),
            })
        })
        .collect()
}

/// The open note's exact source pin and the inspected claim, each when
/// there is one.
fn inspection_targets(state: &State) -> [(&'static str, Option<Target>); 2] {
    [
        (
            "Inspect Support / Blast Radius of Open Note",
            state.controller.as_ref().map(|controller| {
                let pin = controller.state().source_pin;
                Target::Pin(mneme_desktop::model::views::epistemics::source_node_id(
                    pin.source,
                    pin.revision,
                ))
            }),
        ),
        (
            "Inspect Support / Blast Radius of Inspected Claim",
            state
                .claim_inspector
                .as_ref()
                .and_then(|inspector| inspector.claim())
                .map(|claim| {
                    Target::Record(mneme_desktop::model::views::epistemics::node_id(claim))
                }),
        ),
    ]
}

const SCRUB_COMMANDS: [(&str, Action); 13] = [
    ("Scrub Earlier", Action::Earlier),
    ("Scrub Later", Action::Later),
    ("Return to Live Head", Action::Live),
    ("Jump to Oldest Revision", Action::Jump(0)),
    ("Jump to Revision…", Action::FocusRevision),
    ("Apply Revision Jump", Action::ApplyRevision),
    ("Focus Valid-Time Filter", Action::FocusValid),
    ("Apply Valid-Time Filter", Action::ApplyValid),
    ("Toggle Retraction Preview", Action::TogglePreview),
    ("Clear Time-Travel Scrub", Action::ClearScrub),
    ("Select Next Explorer Node", Action::SelectNext),
    ("Select Previous Explorer Node", Action::SelectPrevious),
    ("Close Time-Travel Explorer", Action::Close),
];

/// A button that opens the explorer on `target`, for other views.
pub(in crate::shell::desktop) fn inspect_button(target: Target) -> iced::Element<'static, Message> {
    action_button("Inspect support / blast radius", Action::Inspect(target))
}

fn small<'a>(label: impl Into<String>) -> iced::widget::Text<'a> {
    iced::widget::text(label.into()).size(mneme_desktop::design::TEXT_SM)
}

fn action_button(label: &'static str, action: Action) -> iced::Element<'static, Message> {
    iced::widget::button(small(label))
        .padding([5, 10])
        .style(mneme_desktop::design::secondary_button)
        .on_press(Message::Epistemics(action))
        .into()
}

fn short(id: &str) -> &str {
    let id = id.split_once(':').map_or(id, |(_, rest)| rest);
    id.get(..8).unwrap_or(id)
}

/// The explorer pane.
pub(in crate::shell::desktop) fn pane(state: &State) -> iced::Element<'_, Message> {
    let panel = &state.epistemics;
    let stops = panel.timeline.stop_count();
    debug_assert!(stops <= mneme_notes::direction::epistemics::timeline::MAX_STOPS);
    debug_assert!(
        panel
            .timeline
            .recorded_index()
            .is_none_or(|index| index < stops)
    );
    let heading = iced::widget::row![
        iced::widget::text("Time travel & blast radius")
            .size(mneme_desktop::design::TEXT_XL)
            .font(bold_font()),
        iced::widget::space().width(iced::Length::Fill),
        action_button("Close", Action::Close),
    ]
    .align_y(iced::Alignment::Center);
    let mut content = iced::widget::column![heading, banner(panel), scrubber(panel)]
        .spacing(mneme_desktop::design::SPACE_MD);
    content = content.push(small(panel.message.clone()).style(mneme_desktop::design::muted_text));
    if let Some(exploration) = &panel.exploration {
        content = content.push(explorer(panel, exploration));
    }
    iced::widget::container(
        iced::widget::scrollable(content.padding(mneme_desktop::design::SPACE_LG))
            .style(mneme_desktop::design::scrollable_style)
            .height(iced::Length::Fill),
    )
    .width(iced::Length::Fill)
    .height(iced::Length::Fill)
    .style(mneme_desktop::design::card)
    .into()
}

/// A position as the reader sees it: an exact stop by its number on this
/// scope's timeline, or live, with its valid time.
fn position(
    request: &mneme_desktop::model::views::epistemics::Request,
    stops: &[mneme_notes::direction::epistemics::timeline::Stop],
) -> String {
    let recorded = match request.recorded.as_deref() {
        None => "live".to_owned(),
        Some(revision) => stops
            .iter()
            .find(|stop| stop.revision == revision)
            .map_or_else(
                || short(revision).to_owned(),
                |stop| format!("#{}", stop.ordinal),
            ),
    };
    with_valid(recorded, request.valid_at)
}

/// `recorded`, with the valid-time instant when one is set.
fn with_valid(recorded: String, valid_at: Option<i64>) -> String {
    match valid_at {
        Some(at) => format!(
            "{recorded} · valid at {}",
            mneme_core::Timestamp::from_nanos(at).to_rfc3339()
        ),
        None => recorded,
    }
}

/// The snapshot on screen, in the scope's own coordinates only: its exact
/// stop, or live with the scope's newest change, and its valid time.
fn applied(exploration: &mneme_desktop::model::views::epistemics::Exploration) -> String {
    with_valid(applied_position(exploration), exploration.request.valid_at)
}

fn applied_position(exploration: &mneme_desktop::model::views::epistemics::Exploration) -> String {
    match &exploration.viewed {
        Some(stop) => format!(
            "exact revision {} · #{}",
            short(&stop.revision),
            stop.ordinal
        ),
        None => match exploration.stops.last() {
            Some(newest) => format!("live · newest change in this scope #{}", newest.ordinal),
            None => "live · no change in this scope within the window".to_owned(),
        },
    }
}

/// The worker's position when it differs from what is on screen, and the
/// newest requested one whenever a read is queued, even when it asks for
/// the position on screen again: the reader sees that it is read next.
fn pending(panel: &Panel) -> Vec<String> {
    let shown = panel
        .exploration
        .as_ref()
        .map(|exploration| &exploration.request);
    let stops = panel.timeline.stops();
    let reading = panel
        .active
        .as_ref()
        .map(|active| &active.request)
        .filter(|request| Some(*request) != shown);
    let waiting = panel.is_queued.then_some(&panel.intent);
    let reading = reading.map(|request| format!("reading {} …", position(request, stops)));
    let waiting = waiting.map(|intent| format!("requested {}, read next", position(intent, stops)));
    reading.into_iter().chain(waiting).collect()
}

fn banner(panel: &Panel) -> iced::Element<'static, Message> {
    let mut column = iced::widget::column![];
    match &panel.exploration {
        Some(exploration) => column = column.push(applied_row(exploration)),
        None => column = column.push(small("No view loaded")),
    }
    for line in pending(panel) {
        column = column.push(small(line).style(mneme_desktop::design::muted_text));
    }
    column.into()
}

fn applied_row(
    exploration: &mneme_desktop::model::views::epistemics::Exploration,
) -> iced::Element<'static, Message> {
    let (badge, role) = if exploration.is_historical() || exploration.request.valid_at.is_some() {
        (
            "Historical View (erasure barriers active)",
            mneme_desktop::design::Role::Warning,
        )
    } else {
        ("Live head", mneme_desktop::design::Role::Success)
    };
    iced::widget::row![
        mneme_desktop::design::badge(badge, role),
        small(applied(exploration))
    ]
    .spacing(mneme_desktop::design::SPACE_SM)
    .align_y(iced::Alignment::Center)
    .into()
}

fn controls(panel: &Panel) -> iced::Element<'_, Message> {
    iced::widget::row![
        action_button("◀ Earlier", Action::Earlier),
        action_button("Later ▶", Action::Later),
        iced::widget::text_input("Valid at (RFC 3339)", &panel.valid_input)
            .id(FOCUS_VALID)
            .on_input(|text| Message::Epistemics(Action::ValidInput(text)))
            .on_submit(Message::Epistemics(Action::ApplyValid))
            .style(mneme_desktop::design::text_input_style)
            .width(iced::Length::Fixed(220.0)),
        action_button("Apply", Action::ApplyValid),
        iced::widget::text_input("#sequence or revision id", &panel.revision_input)
            .id(FOCUS_REVISION)
            .on_input(|text| Message::Epistemics(Action::RevisionInput(text)))
            .on_submit(Message::Epistemics(Action::ApplyRevision))
            .style(mneme_desktop::design::text_input_style)
            .width(iced::Length::Fixed(160.0)),
        action_button("Clear", Action::ClearScrub),
    ]
    .spacing(mneme_desktop::design::SPACE_XS)
    .align_y(iced::Alignment::Center)
    .into()
}

fn marker(is_selected: bool) -> mneme_desktop::design::Selected {
    if is_selected {
        mneme_desktop::design::Selected::Yes
    } else {
        mneme_desktop::design::Selected::No
    }
}

/// The stops, then live, which is not a stop.
fn scrubber(panel: &Panel) -> iced::Element<'_, Message> {
    let recorded = panel.timeline.recorded_index();
    let count = panel.timeline.stop_count();
    debug_assert!(count <= mneme_notes::direction::epistemics::timeline::MAX_STOPS);
    debug_assert!(recorded.is_none_or(|index| index < count));
    let stop_button =
        |(stop, index): (&mneme_notes::direction::epistemics::timeline::Stop, u32)| {
            iced::Element::from(
                iced::widget::button(small(format!("#{}", stop.ordinal)))
                    .padding([3, 6])
                    .style(mneme_desktop::design::selectable(marker(
                        recorded == Some(index),
                    )))
                    .on_press(Message::Epistemics(Action::Jump(index))),
            )
        };
    let live = iced::widget::button(small("Live"))
        .padding([3, 6])
        .style(mneme_desktop::design::selectable(marker(
            panel.timeline.is_live(),
        )))
        .on_press(Message::Epistemics(Action::Live));
    let stops = panel.timeline.stops().iter().zip(0_u32..).map(stop_button);
    let row = iced::widget::row(stops.chain(std::iter::once(live.into())))
        .spacing(2)
        .wrap();
    iced::widget::column![controls(panel), row]
        .spacing(mneme_desktop::design::SPACE_SM)
        .into()
}

fn standing_label(
    standing: Option<mneme_notes::direction::epistemics::support::Standing>,
) -> &'static str {
    match standing {
        Some(mneme_notes::direction::epistemics::support::Standing::IndependentRoot) => {
            "independent root"
        }
        Some(mneme_notes::direction::epistemics::support::Standing::DerivedSummary) => {
            "derived summary"
        }
        Some(mneme_notes::direction::epistemics::support::Standing::Corroborated) => "corroborated",
        Some(mneme_notes::direction::epistemics::support::Standing::Recorded) => {
            "recorded decision"
        }
        Some(mneme_notes::direction::epistemics::support::Standing::Unsupported) => "unsupported",
        Some(mneme_notes::direction::epistemics::support::Standing::Indeterminate) => {
            "support not fully shown"
        }
        Some(mneme_notes::direction::epistemics::support::Standing::Ineligible) => {
            "ineligible: withdrawn, unaccepted or incomplete"
        }
        None => "withheld",
    }
}

fn explorer<'a>(
    panel: &'a Panel,
    exploration: &'a mneme_desktop::model::views::epistemics::Exploration,
) -> iced::Element<'a, Message> {
    let counts = exploration.counts;
    let summary = small(format!(
        "sources {} · claims {} · decisions {} · summaries {} · {} claims outside valid time",
        counts.sources,
        counts.claims,
        counts.decisions,
        counts.summaries,
        exploration.outside_valid_time
    ));
    let preview = panel
        .selected
        .as_deref()
        .filter(|_| panel.is_previewing)
        .and_then(|id| exploration.graph.retract_preview(id));
    let is_viewed_exact = exploration.viewed.is_some();
    debug_assert!(is_viewed_exact == exploration.request.recorded.is_some());
    debug_assert!(preview.as_ref().is_none_or(|_| panel.is_previewing));
    let rows = exploration
        .graph
        .nodes()
        .map(|node| node_row(panel, exploration, node, preview.as_ref()));
    let mut header_items: Vec<iced::Element<'a, Message>> = vec![summary.into()];
    if !exploration.signals.is_empty() {
        header_items.push(signals_summary(&exploration.signals));
    }
    let mut column = iced::widget::column(header_items.into_iter().chain(rows))
        .spacing(mneme_desktop::design::SPACE_XS);
    if let Some(id) = panel.selected.as_deref() {
        column = column.push(details(panel, exploration, id, preview.as_ref()));
    }
    column.into()
}

fn signal_role(
    severity: mneme_desktop::model::views::epistemics::v2::SignalSeverity,
) -> mneme_desktop::design::Role {
    match severity {
        mneme_desktop::model::views::epistemics::v2::SignalSeverity::Info => {
            mneme_desktop::design::Role::Accent
        }
        mneme_desktop::model::views::epistemics::v2::SignalSeverity::Warning => {
            mneme_desktop::design::Role::Warning
        }
        mneme_desktop::model::views::epistemics::v2::SignalSeverity::Danger => {
            mneme_desktop::design::Role::Danger
        }
    }
}

fn signals_summary<'a>(
    signals: &'a mneme_desktop::model::views::epistemics::v2::EpistemicSignals,
) -> iced::Element<'a, Message> {
    let mut column = iced::widget::column![].spacing(mneme_desktop::design::SPACE_XS);
    let summary_badges = signals.summary_badges();
    if !summary_badges.is_empty() {
        let pills = summary_badges
            .into_iter()
            .map(|badge| mneme_desktop::design::badge(badge.label, signal_role(badge.severity)));
        column = column.push(
            iced::widget::row(pills)
                .spacing(mneme_desktop::design::SPACE_XS)
                .wrap(),
        );
    }
    for producer in &signals.producer_trust {
        let line = format!(
            "producer {} · trust b={}‰ d={}‰ u={}‰ · Brier {} ppm (n={})",
            producer.producer_id,
            producer.trust_belief_milli,
            producer.trust_disbelief_milli,
            producer.trust_uncertainty_milli,
            producer.brier_ppm,
            producer.sample_count
        );
        column = column.push(small(line).style(mneme_desktop::design::muted_text));
    }
    column.into()
}

fn node_row<'a>(
    panel: &'a Panel,
    exploration: &'a mneme_desktop::model::views::epistemics::Exploration,
    node: &'a mneme_notes::direction::epistemics::support::Node,
    preview: Option<&mneme_notes::direction::epistemics::support::Retraction>,
) -> iced::Element<'a, Message> {
    let outcome = preview.map_or("", |preview| fate(preview, &node.id));
    let label = format!(
        "{:?} · {} · {}{outcome}",
        node.kind,
        standing_label(exploration.graph.standing(&node.id)),
        node.label
    );
    let is_selected = panel.selected.as_deref() == Some(node.id.as_str());
    let badges = exploration.signals.node_badges(&node.id);
    let content: iced::Element<'a, Message> = if badges.is_empty() {
        small(label).into()
    } else {
        let pills = badges
            .into_iter()
            .map(|badge| mneme_desktop::design::badge(badge.label, signal_role(badge.severity)));
        iced::widget::row(std::iter::once(small(label).into()).chain(pills))
            .spacing(mneme_desktop::design::SPACE_XS)
            .align_y(iced::Alignment::Center)
            .wrap()
            .into()
    };
    iced::widget::button(content)
        .padding([3, 8])
        .width(iced::Length::Fill)
        .style(mneme_desktop::design::selectable(marker(is_selected)))
        .on_press(Message::Epistemics(Action::Select(node.id.clone())))
        .into()
}

fn fate(
    preview: &mneme_notes::direction::epistemics::support::Retraction,
    id: &str,
) -> &'static str {
    let is = |list: &[String]| list.iter().any(|listed| listed == id);
    if preview.target == id {
        " · ✕ retracted (preview)"
    } else if is(&preview.collapsing) {
        " · ▼ COLLAPSES"
    } else if preview.surviving.iter().any(|survivor| survivor.id == id) {
        " · ▲ survives"
    } else if is(&preview.unknown) {
        " · ? may depend on support not shown"
    } else if is(&preview.ungrounded) {
        " · – did not stand before"
    } else {
        ""
    }
}

fn details<'a>(
    panel: &Panel,
    exploration: &'a mneme_desktop::model::views::epistemics::Exploration,
    id: &str,
    preview: Option<&mneme_notes::direction::epistemics::support::Retraction>,
) -> iced::Element<'a, Message> {
    debug_assert!(preview.is_none_or(|preview| preview.target == id));
    debug_assert!(preview.is_none_or(|_| panel.is_previewing));
    let mut column = iced::widget::column![
        iced::widget::text("Upstream corroboration")
            .size(mneme_desktop::design::TEXT_MD)
            .font(bold_font())
    ]
    .spacing(mneme_desktop::design::SPACE_XS);
    if let Some(upstream) = exploration.graph.upstream(id) {
        column = column.push(upstream_view(exploration, &upstream));
    }
    if let Some(signals_block) = node_signals_details(&exploration.signals, id) {
        column = column.push(signals_block);
    }
    let toggle = if panel.is_previewing {
        "What if retracted? · on"
    } else {
        "What if retracted? · off"
    };
    column = column.push(action_button(toggle, Action::TogglePreview));
    if let Some(preview) = preview {
        column = column.push(retraction(exploration, preview));
    }
    column.into()
}

fn node_signals_details<'a>(
    signals: &'a mneme_desktop::model::views::epistemics::v2::EpistemicSignals,
    id: &str,
) -> Option<iced::Element<'a, Message>> {
    let regime = signals.regime_for(id);
    let debt = signals.debt_for(id);
    let attacks = signals.attacks_targeting(id);
    if regime.is_none() && debt.is_none() && attacks.is_empty() {
        return None;
    }
    let mut column = iced::widget::column![
        iced::widget::text("Epistemic signals")
            .size(mneme_desktop::design::TEXT_MD)
            .font(bold_font())
    ]
    .spacing(mneme_desktop::design::SPACE_XS);
    if let Some(regime) = regime {
        let line = match &regime.state {
            mneme_desktop::model::views::epistemics::v2::RegimeState::Current => {
                "Regime: current".to_owned()
            }
            mneme_desktop::model::views::epistemics::v2::RegimeState::Drifted { violated_keys } => {
                format!("RegimeDrifted · violated: {}", violated_keys.join(", "))
            }
            mneme_desktop::model::views::epistemics::v2::RegimeState::Unverifiable {
                missing_keys,
            } => format!("RegimeUnverifiable · missing: {}", missing_keys.join(", ")),
        };
        let style = if regime.is_drifted() {
            mneme_desktop::design::danger_text
        } else {
            mneme_desktop::design::muted_text
        };
        column = column.push(small(line).style(style));
    }
    if let Some(debt) = debt {
        let spof = if debt.is_spof { " · SPOF" } else { "" };
        let line = format!(
            "Epistemic debt rank #{} · {}{spof} · score {} · blast {} · independent roots {}",
            debt.fragility_rank,
            debt.role.label(),
            debt.fragility_score,
            debt.downstream_blast_radius,
            debt.independent_support_roots
        );
        column = column.push(small(line));
    }
    for attack in attacks {
        let line = format!(
            "Bound attack ({}) on ({}, {}): {}",
            attack.kind.label(),
            attack.entity,
            attack.metric,
            attack.explanation
        );
        column = column.push(small(line).style(mneme_desktop::design::danger_text));
    }
    Some(column.into())
}

/// The credited corroboration first, then the structural ancestry.
fn upstream_view<'a>(
    exploration: &'a mneme_desktop::model::views::epistemics::Exploration,
    upstream: &mneme_notes::direction::epistemics::support::Upstream,
) -> iced::Element<'a, Message> {
    debug_assert!(upstream.observations.len() <= upstream.roots.len());
    debug_assert!(
        upstream
            .nodes
            .iter()
            .any(|(member, _)| *member == upstream.target)
    );
    let credited = small(format!(
        "{} independent observation(s) credited through complete justifications ({} exact root pin(s))",
        upstream.observations.len(),
        upstream.roots.len()
    ));
    let label = |member: &str| {
        exploration
            .graph
            .node(member)
            .map_or_else(|| short(member).to_owned(), |node| node.label.clone())
    };
    let members = upstream.nodes.iter().map(|(member, standing)| {
        small(format!(
            "{} · {}",
            standing_label(Some(*standing)),
            label(member)
        ))
        .into()
    });
    let edges = upstream.justifications.iter().map(|justification| {
        small(justification_line(justification))
            .style(mneme_desktop::design::faint_text)
            .into()
    });
    let heading = small("Structural ancestry (every dependency)");
    iced::widget::column(
        [credited.into(), heading.into()]
            .into_iter()
            .chain(members)
            .chain(edges),
    )
    .spacing(mneme_desktop::design::SPACE_XS)
    .into()
}

fn justification_line(
    justification: &mneme_notes::direction::epistemics::support::Justification,
) -> String {
    let join = |ids: &[String]| {
        ids.iter()
            .map(|id| short(id))
            .collect::<Vec<_>>()
            .join(" ∧ ")
    };
    let needs = if justification.requires.is_empty() {
        String::new()
    } else {
        format!(" · needs {}", join(&justification.requires))
    };
    format!(
        "{} → {} ({:?}){needs}",
        join(&justification.premises),
        short(&justification.conclusion),
        justification.kind
    )
}

fn retraction<'a>(
    exploration: &'a mneme_desktop::model::views::epistemics::Exploration,
    preview: &mneme_notes::direction::epistemics::support::Retraction,
) -> iced::Element<'a, Message> {
    debug_assert!(!preview.collapsing.contains(&preview.target));
    debug_assert!(
        preview
            .surviving
            .iter()
            .all(|survivor| survivor.observations.len() <= survivor.roots.len())
    );
    let label = |id: &str| {
        exploration
            .graph
            .node(id)
            .map_or_else(|| short(id).to_owned(), |node| node.label.clone())
    };
    let heading = small(format!(
        "Preview only, nothing is written: {} collapse, {} survive, {} unknown, {} did not stand",
        preview.collapsing.len(),
        preview.surviving.len(),
        preview.unknown.len(),
        preview.ungrounded.len()
    ));
    let collapsing = preview.collapsing.iter().map(|id| {
        small(format!("▼ collapses · {}", label(id)))
            .style(mneme_desktop::design::danger_text)
            .into()
    });
    let surviving = preview.surviving.iter().map(|survivor| {
        small(format!(
            "▲ survives on {} observation(s) · {}",
            survivor.observations.len(),
            label(&survivor.id)
        ))
        .style(mneme_desktop::design::accent_text)
        .into()
    });
    let unknown = preview
        .unknown
        .iter()
        .map(|id| small(format!("? unknown · {}", label(id))).into());
    iced::widget::column(
        std::iter::once(heading.into())
            .chain(collapsing)
            .chain(surviving)
            .chain(unknown),
    )
    .spacing(mneme_desktop::design::SPACE_XS)
    .into()
}

#[cfg(test)]
mod tests;
