//! Bitemporal time-travel scrubber and support/blast-radius explorer.
//!
//! Every read is the read-only [`mneme_desktop::model::views::epistemics`]
//! adapter, run where the shell's dispatch mode says. At most one read is in
//! flight: a scrub made meanwhile is queued, and the answer it supersedes is
//! dropped when it arrives. An answer is applied only for the serial it was
//! started under, and only after the workspace's custody is checked again on
//! a fresh handle, so a forget or a pending restore that lands while it is
//! delivered is never shown past. A refusal the engine means as withholding
//! goes through the shell's withholding path ([`invalidate_content_caches`]).
//!
//! Workspace-supplied state (the timeline's stops, the loaded view) is purged
//! on every refusal or erasure change; the position the reader asked for and
//! the text they typed are theirs and are kept, so the next read re-reads the
//! same position under the current barriers.

use super::*;

use mneme_desktop::model::views::epistemics::{Exploration, Request};
use mneme_notes::direction::epistemics::support::{Retraction, Standing};
use mneme_notes::direction::epistemics::timeline::Timeline;

const FOCUS_VALID: &str = "mneme.focus.epistemics.valid";
const FOCUS_REVISION: &str = "mneme.focus.epistemics.revision";

#[derive(Default)]
pub(in crate::shell::desktop) struct Panel {
    is_open: bool,
    /// The workspace's stops and the cursor over them.
    timeline: Timeline,
    /// The position the reader asked for, kept across refusals.
    intent: Request,
    exploration: Option<Exploration>,
    selected: Option<String>,
    is_previewing: bool,
    valid_input: String,
    revision_input: String,
    serial: u64,
    /// The serial and the request of the read in flight.
    active: Option<(u64, Request)>,
    /// A newer position was asked for while a read was in flight.
    is_queued: bool,
    message: String,
}

impl Panel {
    pub(in crate::shell::desktop) fn is_open(&self) -> bool {
        self.is_open
    }
}

#[derive(Clone, Debug)]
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
    Loaded(u64, Delivery<Result<Exploration, reads::NotesFailure>>),
}

/// Drop everything read from the workspace after a withholding or erasure
/// change, and disarm the read in flight. The requested position and the
/// typed text are the reader's and are kept.
pub(in crate::shell::desktop) fn invalidate(state: &mut State, reason: &str) {
    let panel = &mut state.epistemics;
    panel.serial = panel.serial.wrapping_add(1);
    panel.active = None;
    panel.is_queued = false;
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
        .is_some_and(|exploration| exploration.metadata.generation != generation);
    if is_erased {
        invalidate(state, "erasure generation changed");
    }
}

fn purge(panel: &mut Panel) {
    panel.timeline = Timeline::default();
    panel.exploration = None;
    panel.selected = None;
    panel.is_previewing = false;
}

pub(in crate::shell::desktop) fn update(state: &mut State, action: Action) -> iced::Task<Message> {
    let panel = &mut state.epistemics;
    match action {
        Action::Open => return open(state),
        Action::Close => panel.is_open = false,
        Action::Earlier => return scrub(state, Move::Earlier),
        Action::Later => return scrub(state, Move::Later),
        Action::Live => return scrub(state, Move::Live),
        Action::Jump(index) => return scrub(state, Move::Jump(index)),
        Action::ClearScrub => {
            panel.valid_input.clear();
            return scrub(state, Move::Clear);
        }
        Action::ValidInput(text) => panel.valid_input = text,
        Action::ApplyValid => return apply_valid(state),
        Action::FocusValid => return iced::widget::operation::focus(FOCUS_VALID),
        Action::RevisionInput(text) => panel.revision_input = text,
        Action::ApplyRevision => return apply_revision(state),
        Action::FocusRevision => return iced::widget::operation::focus(FOCUS_REVISION),
        Action::Select(id) => panel.selected = Some(id),
        Action::SelectNext => step_selection(panel, Step::Next),
        Action::SelectPrevious => step_selection(panel, Step::Previous),
        Action::TogglePreview => panel.is_previewing = !panel.is_previewing,
        Action::Loaded(serial, result) => return finish(state, serial, result.take()),
    }
    iced::Task::none()
}

/// Open the explorer in the main pane. The views drawn above it there are
/// closed; an open ink or canvas editor keeps the pane until it is closed.
fn open(state: &mut State) -> iced::Task<Message> {
    state.research.is_open = false;
    state.navigation.link_graph = None;
    state.plugins.is_panel_open = false;
    state.navigation.is_inbox_open = false;
    state.epistemics.is_open = true;
    let task = read(state);
    if state.ink.is_open() || state.canvas.mode != CanvasMode::Closed {
        state.epistemics.message =
            "close the ink or canvas editor to see the time-travel explorer".to_owned();
    }
    task
}

/// One change of the requested position.
#[derive(Clone)]
enum Move {
    Earlier,
    Later,
    Live,
    Jump(u32),
    Revision(String),
    Valid(Option<i64>),
    Clear,
}

fn scrub(state: &mut State, change: Move) -> iced::Task<Message> {
    let panel = &mut state.epistemics;
    let timeline = std::mem::take(&mut panel.timeline);
    if timeline.stop_count() == 0 {
        // No stops are held: only the request moves, by what needs none.
        let intent = std::mem::take(&mut panel.intent);
        panel.intent = match change {
            Move::Live => Request {
                recorded: None,
                ..intent
            },
            Move::Clear => Request::default(),
            Move::Valid(valid_at) => Request { valid_at, ..intent },
            Move::Revision(revision) => Request {
                recorded: Some(revision),
                ..intent
            },
            Move::Earlier | Move::Later | Move::Jump(_) => intent,
        };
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
    panel.intent = Request {
        recorded: next.recorded_revision().map(str::to_owned),
        valid_at: next.valid_time(),
    };
    panel.timeline = next;
    read(state)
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

/// Jump to the stop the typed text names: `#12` or `12` by sequence, or a
/// unique prefix of its revision.
fn apply_revision(state: &mut State) -> iced::Task<Message> {
    let panel = &mut state.epistemics;
    match named_stop(&panel.timeline, panel.revision_input.trim()) {
        Some(revision) => scrub(state, Move::Revision(revision)),
        None => {
            panel.message = format!(
                "no revision in the timeline matches {:?}",
                panel.revision_input.trim()
            );
            iced::Task::none()
        }
    }
}

fn named_stop(timeline: &Timeline, text: &str) -> Option<String> {
    let number = text.strip_prefix('#').unwrap_or(text);
    if let Ok(sequence) = number.parse::<u64>() {
        return timeline
            .stops()
            .iter()
            .find(|stop| stop.sequence == sequence)
            .map(|stop| stop.revision.clone());
    }
    let prefix = text.to_ascii_lowercase();
    let mut matches = timeline
        .stops()
        .iter()
        .filter(|stop| prefix.len() >= 4 && stop.revision.starts_with(&prefix));
    let found = matches.next()?;
    matches.next().is_none().then(|| found.revision.clone())
}

#[derive(Clone, Copy)]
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
    let next = match (step, current) {
        (Step::Next, Some(index)) => index.saturating_add(1).min(ids.len().saturating_sub(1)),
        (Step::Previous, Some(index)) => index.saturating_sub(1),
        (Step::Next, None) => 0,
        (Step::Previous, None) => ids.len().saturating_sub(1),
    };
    panel.selected = ids.get(next).map(|id| (*id).to_owned());
}

/// Start a read of the requested position under the current barriers, or
/// queue it behind the read in flight.
fn read(state: &mut State) -> iced::Task<Message> {
    let Some(vault) = state.vault.as_ref() else {
        state.epistemics.message = "open a vault first".to_owned();
        return iced::Task::none();
    };
    let reader = vault.view_reader();
    let is_background = matches!(state.work.dispatch, LoadDispatch::Background);
    let panel = &mut state.epistemics;
    if is_background && panel.active.is_some() {
        panel.is_queued = true;
        panel.message = "a newer position waits for the read in flight …".to_owned();
        return iced::Task::none();
    }
    panel.serial = panel.serial.wrapping_add(1);
    let serial = panel.serial;
    let request = panel.intent.clone();
    panel.active = Some((serial, request.clone()));
    panel.is_queued = false;
    panel.message = "reading the timeline under the current erasure barriers …".to_owned();
    let load = move || {
        mneme_desktop::model::views::epistemics::explore(&reader, &request)
            .map_err(reads::NotesFailure::from)
    };
    if is_background {
        iced::Task::perform(async move { load() }, move |result| {
            Message::Epistemics(Action::Loaded(serial, Delivery::new(result)))
        })
    } else {
        finish(state, serial, Some(load()))
    }
}

/// Apply one answer: only the current serial's, only if no newer position
/// is queued, and only after the custody it was read under still holds.
fn finish(
    state: &mut State,
    serial: u64,
    result: Option<Result<Exploration, reads::NotesFailure>>,
) -> iced::Task<Message> {
    let panel = &mut state.epistemics;
    let is_current = panel
        .active
        .as_ref()
        .is_some_and(|(active, _)| *active == serial);
    if !is_current || serial != panel.serial {
        return iced::Task::none();
    }
    panel.active = None;
    if panel.is_queued {
        // The reader moved on while this ran: read the newest position.
        return read(state);
    }
    let Some(result) = result else {
        return iced::Task::none();
    };
    match result.and_then(|exploration| still_served(state, exploration)) {
        Ok(exploration) => install(&mut state.epistemics, exploration),
        Err(reads::NotesFailure::Withheld(error)) => {
            invalidate_content_caches(state, "the workspace withheld the time-travel view");
            state.epistemics.message = format!("time-travel view withheld: {error}");
        }
        Err(reads::NotesFailure::Failed(error)) => {
            purge(&mut state.epistemics);
            state.epistemics.message = format!("time-travel view unavailable: {error}");
        }
    }
    iced::Task::none()
}

/// Check, right before an answer is installed, that the workspace may still
/// serve it: a forget or a pending restore can land after the read finished.
fn still_served(
    state: &State,
    exploration: Exploration,
) -> Result<Exploration, reads::NotesFailure> {
    let Some(vault) = state.vault.as_ref() else {
        return Err(reads::NotesFailure::Failed(
            "the vault was closed".to_owned(),
        ));
    };
    mneme_desktop::model::views::epistemics::recheck(&vault.view_reader(), &exploration)?;
    Ok(exploration)
}

fn install(panel: &mut Panel, exploration: Exploration) {
    let timeline = Timeline::new(exploration.stops.clone())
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
    panel.exploration = Some(exploration);
}

fn status(exploration: &Exploration) -> String {
    let mut notes = Vec::new();
    if exploration.unreadable > 0 {
        notes.push(format!(
            "incomplete: {} record(s) could not be read and are missing",
            exploration.unreadable
        ));
    }
    if exploration.truncated || exploration.graph.is_truncated() {
        notes.push("incomplete: the graph was cut at its node or support bound".to_owned());
    }
    if exploration.stops_truncated {
        notes.push("older revisions lie beyond the timeline window".to_owned());
    }
    if exploration.is_complete() && notes.is_empty() {
        "read complete".to_owned()
    } else {
        notes.join(" · ")
    }
}

/// Palette entries: opening is always offered; the rest while open.
pub(in crate::shell::desktop) fn palette(state: &State) -> Vec<navigation::Command> {
    let command = |label, action| navigation::Command {
        label,
        message: Message::Epistemics(action),
    };
    let mut commands = vec![command(
        "Open Time-Travel & Blast-Radius Explorer",
        Action::Open,
    )];
    if state.epistemics.is_open {
        commands.extend([
            command("Scrub Earlier", Action::Earlier),
            command("Scrub Later", Action::Later),
            command("Return to Live Head", Action::Live),
            command("Jump to Oldest Revision", Action::Jump(0)),
            command("Jump to Revision…", Action::FocusRevision),
            command("Apply Revision Jump", Action::ApplyRevision),
            command("Focus Valid-Time Filter", Action::FocusValid),
            command("Apply Valid-Time Filter", Action::ApplyValid),
            command("Toggle Retraction Preview", Action::TogglePreview),
            command("Clear Time-Travel Scrub", Action::ClearScrub),
            command("Select Next Explorer Node", Action::SelectNext),
            command("Select Previous Explorer Node", Action::SelectPrevious),
            command("Close Time-Travel Explorer", Action::Close),
        ]);
    }
    commands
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

/// The snapshot on screen: its own revision, sequence and valid time.
fn applied(exploration: &Exploration) -> String {
    let mut line = format!(
        "revision {} · sequence {} · current erasure generation {}",
        short(&exploration.viewed.to_hex()),
        exploration.viewed_sequence,
        exploration.metadata.generation
    );
    if let Some(at) = exploration.request.valid_at {
        line.push_str(&format!(
            " · valid at {}",
            mneme_core::Timestamp::from_nanos(at).to_rfc3339()
        ));
    }
    line
}

/// The position being read when it differs from the one on screen.
fn pending(panel: &Panel) -> Option<String> {
    let (_, request) = panel.active.as_ref()?;
    if panel
        .exploration
        .as_ref()
        .is_some_and(|exploration| exploration.request == *request)
    {
        return None;
    }
    let position = match request.recorded.as_deref() {
        None => "the live head".to_owned(),
        Some(revision) => panel
            .timeline
            .stops()
            .iter()
            .find(|stop| stop.revision == revision)
            .map_or_else(
                || short(revision).to_owned(),
                |stop| format!("#{}", stop.sequence),
            ),
    };
    Some(format!("reading {position} …"))
}

fn banner(panel: &Panel) -> iced::Element<'static, Message> {
    let mut column = iced::widget::column![];
    match &panel.exploration {
        Some(exploration) => column = column.push(applied_row(exploration)),
        None => column = column.push(small("No view loaded")),
    }
    if let Some(line) = pending(panel) {
        column = column.push(small(line).style(mneme_desktop::design::muted_text));
    }
    column.into()
}

fn applied_row(exploration: &Exploration) -> iced::Element<'static, Message> {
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

fn scrubber(panel: &Panel) -> iced::Element<'_, Message> {
    let controls = iced::widget::row![
        action_button("◀ Earlier", Action::Earlier),
        action_button("Later ▶", Action::Later),
        action_button("Live", Action::Live),
        iced::widget::text_input("Valid at (RFC 3339)", &panel.valid_input)
            .id(FOCUS_VALID)
            .on_input(|text| Message::Epistemics(Action::ValidInput(text)))
            .on_submit(Message::Epistemics(Action::ApplyValid))
            .style(mneme_desktop::design::text_input_style)
            .width(iced::Length::Fixed(220.0)),
        action_button("Apply", Action::ApplyValid),
        iced::widget::text_input("Revision # or id", &panel.revision_input)
            .id(FOCUS_REVISION)
            .on_input(|text| Message::Epistemics(Action::RevisionInput(text)))
            .on_submit(Message::Epistemics(Action::ApplyRevision))
            .style(mneme_desktop::design::text_input_style)
            .width(iced::Length::Fixed(140.0)),
        action_button("Clear", Action::ClearScrub),
    ]
    .spacing(mneme_desktop::design::SPACE_XS)
    .align_y(iced::Alignment::Center);
    let selected = panel.timeline.selected_index();
    let stops = panel
        .timeline
        .stops()
        .iter()
        .zip(0_u32..)
        .map(|(stop, index)| {
            let marker = if selected == Some(index) {
                mneme_desktop::design::Selected::Yes
            } else {
                mneme_desktop::design::Selected::No
            };
            iced::Element::from(
                iced::widget::button(small(format!("#{}", stop.sequence)))
                    .padding([3, 6])
                    .style(mneme_desktop::design::selectable(marker))
                    .on_press(Message::Epistemics(Action::Jump(index))),
            )
        });
    iced::widget::column![controls, iced::widget::row(stops).spacing(2).wrap()]
        .spacing(mneme_desktop::design::SPACE_SM)
        .into()
}

fn standing_label(standing: Option<Standing>) -> &'static str {
    match standing {
        Some(Standing::IndependentRoot) => "independent root",
        Some(Standing::DerivedSummary) => "derived summary",
        Some(Standing::Corroborated) => "corroborated",
        Some(Standing::Recorded) => "recorded decision",
        Some(Standing::Unsupported) => "unsupported",
        Some(Standing::Indeterminate) => "support not fully shown",
        Some(Standing::Ineligible) => "ineligible: withdrawn, unaccepted or incomplete",
        None => "withheld",
    }
}

fn explorer<'a>(panel: &'a Panel, exploration: &'a Exploration) -> iced::Element<'a, Message> {
    let counts = exploration.counts;
    let mut column = iced::widget::column![small(format!(
        "sources {} · claims {} · decisions {} · summaries {} · {} claims outside valid time",
        counts.sources,
        counts.claims,
        counts.decisions,
        counts.summaries,
        exploration.outside_valid_time
    ))]
    .spacing(mneme_desktop::design::SPACE_XS);
    let preview = panel
        .selected
        .as_deref()
        .filter(|_| panel.is_previewing)
        .and_then(|id| exploration.graph.retract_preview(id));
    for node in exploration.graph.nodes() {
        let marker = if panel.selected.as_deref() == Some(node.id.as_str()) {
            mneme_desktop::design::Selected::Yes
        } else {
            mneme_desktop::design::Selected::No
        };
        let outcome = preview
            .as_ref()
            .map_or("", |preview| fate(preview, &node.id));
        let label = format!(
            "{:?} · {} · {}{outcome}",
            node.kind,
            standing_label(exploration.graph.standing(&node.id)),
            node.label
        );
        column = column.push(
            iced::widget::button(small(label))
                .padding([3, 8])
                .width(iced::Length::Fill)
                .style(mneme_desktop::design::selectable(marker))
                .on_press(Message::Epistemics(Action::Select(node.id.clone()))),
        );
    }
    if let Some(id) = panel.selected.as_deref() {
        column = column.push(details(panel, exploration, id, preview.as_ref()));
    }
    column.into()
}

fn fate(preview: &Retraction, id: &str) -> &'static str {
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
    exploration: &'a Exploration,
    id: &str,
    preview: Option<&Retraction>,
) -> iced::Element<'a, Message> {
    let mut column = iced::widget::column![
        iced::widget::text("Upstream corroboration")
            .size(mneme_desktop::design::TEXT_MD)
            .font(bold_font())
    ]
    .spacing(mneme_desktop::design::SPACE_XS);
    if let Some(upstream) = exploration.graph.upstream(id) {
        column = column.push(small(format!(
            "{} independent root(s) reach this node",
            upstream.roots.len()
        )));
        for (member, standing) in &upstream.nodes {
            column = column.push(small(format!(
                "{} · {}",
                standing_label(Some(*standing)),
                exploration
                    .graph
                    .node(member)
                    .map_or("", |n| n.label.as_str())
            )));
        }
        for support in &upstream.supports {
            let premises = support
                .premises
                .iter()
                .map(|premise| short(premise))
                .collect::<Vec<_>>()
                .join(" ∧ ");
            column = column.push(
                small(format!(
                    "{premises} → {} ({:?})",
                    short(&support.conclusion),
                    support.kind
                ))
                .style(mneme_desktop::design::faint_text),
            );
        }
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

fn retraction<'a>(
    exploration: &'a Exploration,
    preview: &Retraction,
) -> iced::Element<'a, Message> {
    let label = |id: &str| {
        exploration
            .graph
            .node(id)
            .map_or_else(|| short(id).to_owned(), |node| node.label.clone())
    };
    let mut column = iced::widget::column![small(format!(
        "Preview only, nothing is written: {} collapse, {} survive, {} unknown, {} did not stand",
        preview.collapsing.len(),
        preview.surviving.len(),
        preview.unknown.len(),
        preview.ungrounded.len()
    ))]
    .spacing(mneme_desktop::design::SPACE_XS);
    for id in &preview.collapsing {
        column = column.push(
            small(format!("▼ collapses · {}", label(id))).style(mneme_desktop::design::danger_text),
        );
    }
    for survivor in &preview.surviving {
        column = column.push(
            small(format!(
                "▲ survives on {} root(s) · {}",
                survivor.roots.len(),
                label(&survivor.id)
            ))
            .style(mneme_desktop::design::accent_text),
        );
    }
    for id in &preview.unknown {
        column = column.push(small(format!("? unknown · {}", label(id))));
    }
    column.into()
}

#[cfg(test)]
mod tests;
