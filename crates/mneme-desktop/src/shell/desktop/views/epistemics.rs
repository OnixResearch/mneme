//! Bitemporal time-travel scrubber and support/blast-radius explorer.
//!
//! Every read is the read-only [`mneme_desktop::model::views::epistemics`]
//! adapter, run where the shell's dispatch mode says. A result is applied only
//! for the serial it was started under, and any withholding or erasure change
//! clears the loaded view (see [`invalidate`]); the cursors stay, so the next
//! read re-reads the same position under the current barriers.

use super::*;

use mneme_desktop::model::views::epistemics::{Exploration, Request};
use mneme_notes::direction::epistemics::support::{Retraction, Standing};
use mneme_notes::direction::epistemics::timeline::Timeline;

#[derive(Default)]
pub(in crate::shell::desktop) struct Panel {
    is_open: bool,
    timeline: Timeline,
    exploration: Option<Exploration>,
    selected: Option<String>,
    is_previewing: bool,
    valid_input: String,
    serial: u64,
    active: Option<u64>,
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
    ClearScrub,
    Select(String),
    SelectNext,
    SelectPrevious,
    TogglePreview,
    Loaded(u64, Delivery<Result<Exploration, String>>),
}

/// Drop the loaded view after a withholding or erasure change. The cursors
/// and the typed valid-time text are the operator's and are kept.
pub(in crate::shell::desktop) fn invalidate(state: &mut State, reason: &str) {
    let panel = &mut state.epistemics;
    panel.serial = panel.serial.wrapping_add(1);
    panel.active = None;
    panel.exploration = None;
    panel.selected = None;
    panel.is_previewing = false;
    if panel.is_open {
        panel.message = format!("time-travel view cleared: {reason}; scrub or reopen to re-read");
    }
}

pub(in crate::shell::desktop) fn update(state: &mut State, action: Action) -> iced::Task<Message> {
    let panel = &mut state.epistemics;
    match action {
        Action::Open => {
            panel.is_open = true;
            return read(state);
        }
        Action::Close => panel.is_open = false,
        Action::Earlier => return scrub(state, Timeline::step_earlier),
        Action::Later => return scrub(state, Timeline::step_later),
        Action::Live => return scrub(state, Timeline::jump_to_live),
        Action::Jump(index) => return scrub(state, |timeline| timeline.jump_to_index(index)),
        Action::ClearScrub => {
            panel.valid_input.clear();
            return scrub(state, Timeline::clear_scrub);
        }
        Action::ValidInput(text) => panel.valid_input = text,
        Action::ApplyValid => return apply_valid(state),
        Action::Select(id) => panel.selected = Some(id),
        Action::SelectNext => step_selection(panel, Step::Next),
        Action::SelectPrevious => step_selection(panel, Step::Previous),
        Action::TogglePreview => panel.is_previewing = !panel.is_previewing,
        Action::Loaded(serial, result) => finish(panel, serial, result.take()),
    }
    iced::Task::none()
}

fn scrub(state: &mut State, change: impl FnOnce(Timeline) -> Timeline) -> iced::Task<Message> {
    let panel = &mut state.epistemics;
    panel.timeline = change(std::mem::take(&mut panel.timeline));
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
    scrub(state, |timeline| timeline.set_valid_time_filter(at))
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

/// Start a read of the cursors' position under the current barriers.
fn read(state: &mut State) -> iced::Task<Message> {
    let Some(vault) = state.vault.as_ref() else {
        state.epistemics.message = "open a vault first".to_owned();
        return iced::Task::none();
    };
    let reader = vault.view_reader();
    let panel = &mut state.epistemics;
    panel.serial = panel.serial.wrapping_add(1);
    let serial = panel.serial;
    panel.active = Some(serial);
    panel.message = "reading the timeline under the current erasure barriers …".to_owned();
    let request = Request {
        recorded: panel.timeline.recorded_revision().map(str::to_owned),
        valid_at: panel.timeline.valid_time(),
    };
    let load = move || {
        mneme_desktop::model::views::epistemics::explore(&reader, &request)
            .map_err(|error| error.to_string())
    };
    match state.work.dispatch {
        LoadDispatch::Inline => {
            finish(&mut state.epistemics, serial, Some(load()));
            iced::Task::none()
        }
        LoadDispatch::Background => iced::Task::perform(async move { load() }, move |result| {
            Message::Epistemics(Action::Loaded(serial, Delivery::new(result)))
        }),
    }
}

fn finish(panel: &mut Panel, serial: u64, result: Option<Result<Exploration, String>>) {
    if panel.active != Some(serial) || serial != panel.serial {
        return;
    }
    panel.active = None;
    match result {
        Some(Ok(exploration)) => {
            panel.timeline = std::mem::take(&mut panel.timeline).reload(exploration.stops.clone());
            let is_present = |id: &String| exploration.graph.node(id).is_some();
            if !panel.selected.as_ref().is_some_and(is_present) {
                panel.selected = None;
            }
            panel.message = status(&exploration);
            panel.exploration = Some(exploration);
        }
        Some(Err(error)) => {
            panel.exploration = None;
            panel.selected = None;
            panel.message = format!("time-travel view unavailable: {error}");
        }
        None => {}
    }
}

fn status(exploration: &Exploration) -> String {
    let mut notes = Vec::new();
    if exploration.graph.is_truncated() {
        notes.push("graph truncated at its node/edge bound");
    }
    if exploration.stops_truncated {
        notes.push("older revisions lie beyond the timeline window");
    }
    if notes.is_empty() {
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

fn banner(panel: &Panel) -> iced::Element<'static, Message> {
    let Some(exploration) = &panel.exploration else {
        return small("No view loaded").into();
    };
    let viewed = exploration.viewed.to_hex();
    let sequence = panel.timeline.selected().map_or(0, |stop| stop.sequence);
    let generation = exploration.metadata.generation;
    let (badge, role) = if exploration.is_historical() || panel.timeline.valid_time().is_some() {
        (
            "Historical View (erasure barriers active)",
            mneme_desktop::design::Role::Warning,
        )
    } else {
        ("Live head", mneme_desktop::design::Role::Success)
    };
    let mut line = format!(
        "revision {} · sequence {sequence} · current erasure generation {generation}",
        short(&viewed)
    );
    if let Some(at) = panel.timeline.valid_time() {
        line.push_str(&format!(
            " · valid at {}",
            mneme_core::Timestamp::from_nanos(at).to_rfc3339()
        ));
    }
    iced::widget::row![mneme_desktop::design::badge(badge, role), small(line)]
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
            .on_input(|text| Message::Epistemics(Action::ValidInput(text)))
            .on_submit(Message::Epistemics(Action::ApplyValid))
            .style(mneme_desktop::design::text_input_style)
            .width(iced::Length::Fixed(240.0)),
        action_button("Apply", Action::ApplyValid),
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
        Some(Standing::Unsupported) => "unsupported",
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
    if preview.target == id {
        " · ✕ retracted (preview)"
    } else if preview.collapsing.iter().any(|collapsing| collapsing == id) {
        " · ▼ COLLAPSES"
    } else if preview.surviving.iter().any(|survivor| survivor.id == id) {
        " · ▲ survives"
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
        for edge in &upstream.edges {
            column = column.push(
                small(format!(
                    "{} → {} ({:?})",
                    short(&edge.from),
                    short(&edge.to),
                    edge.kind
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
        "Preview only, nothing is written: {} collapse, {} survive",
        preview.collapsing.len(),
        preview.surviving.len()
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
    column.into()
}

#[cfg(test)]
mod tests {
    use super::*;

    const BRIEF_LABELS: [&str; 5] = [
        "Open Time-Travel & Blast-Radius Explorer",
        "Scrub Earlier",
        "Scrub Later",
        "Return to Live Head",
        "Toggle Retraction Preview",
    ];

    fn palette_message(state: &State, label: &str) -> Option<Message> {
        navigation::commands(state)
            .into_iter()
            .find(|command| command.label == label)
            .map(|command| command.message)
    }

    fn run(state: &mut State, label: &str) {
        let message = palette_message(state, label).expect("palette offers the command");
        let _task = super::super::super::update(state, message);
    }

    fn is_historical(state: &State) -> bool {
        state
            .epistemics
            .exploration
            .as_ref()
            .is_some_and(Exploration::is_historical)
    }

    #[test]
    fn every_palette_action_dispatches_through_the_shell_and_scrubs_the_view() {
        let (_temp, mut state) = crate::shell::desktop::tests::demo_state();
        assert!(palette_message(&state, BRIEF_LABELS[0]).is_some());
        assert!(palette_message(&state, "Scrub Earlier").is_none());
        run(&mut state, BRIEF_LABELS[0]);
        assert!(state.epistemics.is_open());
        for label in BRIEF_LABELS {
            assert!(palette_message(&state, label).is_some(), "{label}");
        }
        let live = state.epistemics.exploration.as_ref().expect("live view");
        assert!(live.stops.len() >= 3);
        assert!(!is_historical(&state));
        run(&mut state, "Scrub Earlier");
        run(&mut state, "Scrub Earlier");
        assert!(is_historical(&state));
        assert_eq!(
            state.epistemics.timeline.recorded_index(),
            Some(state.epistemics.timeline.stop_count() - 3)
        );
        run(&mut state, "Scrub Later");
        assert!(is_historical(&state));
        run(&mut state, "Return to Live Head");
        assert!(!is_historical(&state));
        assert!(state.epistemics.timeline.is_live());
        run(&mut state, "Select Next Explorer Node");
        assert!(state.epistemics.selected.is_some());
        run(&mut state, "Toggle Retraction Preview");
        assert!(state.epistemics.is_previewing);
        run(&mut state, "Scrub Earlier");
        let mut surface =
            iced_widgets::headless::HeadlessSurface::new(1080, 720, iced::Color::WHITE)
                .expect("headless surface");
        let capture = surface.render::<()>(pane(&state).map(|_| ()), &iced::Theme::Light);
        assert!(capture.rgba().iter().any(|byte| *byte != 255));
        run(&mut state, "Close Time-Travel Explorer");
        assert!(!state.epistemics.is_open());
    }

    #[test]
    fn withholding_clears_the_loaded_view_and_drops_stale_results() {
        let (_temp, mut state) = crate::shell::desktop::tests::demo_state();
        run(&mut state, BRIEF_LABELS[0]);
        run(&mut state, "Scrub Earlier");
        run(&mut state, "Select Next Explorer Node");
        let cursor = state.epistemics.timeline.recorded_index();
        let stale_serial = state.epistemics.serial;
        let loaded = state.epistemics.exploration.clone().expect("loaded view");
        crate::shell::desktop::invalidate_content_caches(&mut state, "erasure generation changed");
        assert!(state.epistemics.exploration.is_none());
        assert!(state.epistemics.selected.is_none());
        assert!(state.epistemics.message.contains("cleared"));
        assert_eq!(state.epistemics.timeline.recorded_index(), cursor);
        let _task = update(
            &mut state,
            Action::Loaded(stale_serial, Delivery::new(Ok(loaded))),
        );
        assert!(state.epistemics.exploration.is_none());
        let _task = update(&mut state, Action::ApplyValid);
        assert!(is_historical(&state));
    }

    #[test]
    fn an_unparsable_valid_time_is_refused_without_a_read() {
        let (_temp, mut state) = crate::shell::desktop::tests::demo_state();
        run(&mut state, BRIEF_LABELS[0]);
        let serial = state.epistemics.serial;
        let _task = update(&mut state, Action::ValidInput("yesterday".to_owned()));
        let _task = update(&mut state, Action::ApplyValid);
        assert_eq!(state.epistemics.serial, serial);
        assert!(
            state
                .epistemics
                .message
                .starts_with("valid time not applied")
        );
        assert_eq!(state.epistemics.timeline.valid_time(), None);
        let _task = update(
            &mut state,
            Action::ValidInput("2026-01-01T00:00:00Z".to_owned()),
        );
        let _task = update(&mut state, Action::ApplyValid);
        assert!(state.epistemics.timeline.valid_time().is_some());
        assert!(state.epistemics.exploration.is_some());
    }
}
