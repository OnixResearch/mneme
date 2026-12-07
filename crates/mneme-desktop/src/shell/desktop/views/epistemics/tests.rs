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
    let _task = crate::shell::desktop::update(state, message);
}

fn is_historical(state: &State) -> bool {
    state
        .epistemics
        .exploration
        .as_ref()
        .is_some_and(Exploration::is_historical)
}

/// The demo vault with one more note, so the timeline has three stops.
fn three_note_state() -> (tempfile::TempDir, State) {
    let (temp, state) = crate::shell::desktop::tests::demo_state();
    state
        .vault
        .as_ref()
        .expect("vault")
        .create_note("Gamma", mneme_notes::Format::AsciiDoc)
        .expect("gamma");
    (temp, state)
}

fn config() -> mneme_store::WorkspaceConfig {
    mneme_store::WorkspaceConfig::new(
        Box::new(mneme_store::SystemClock),
        Box::new(mneme_store::NoFaults),
    )
}

/// Forget the retained source of the note titled `title`.
fn forget(root: &std::path::Path, title: &str) {
    let mut workspace = mneme_store::Workspace::open(root, config()).expect("workspace");
    let scope = parse_scope("project:cedar").expect("scope");
    let vault = mneme_desktop::notes::Vault::open(root, "ui-test", scope.clone());
    let document = vault
        .notes()
        .expect("notes")
        .notes
        .into_iter()
        .find(|note| note.title == title)
        .expect("note")
        .document;
    let source = mneme_doc::Documents::new(&mut workspace)
        .document(document)
        .expect("document")
        .source
        .source;
    let base = workspace.current_revision().expect("base");
    mneme_retention::Engine::new(&mut workspace)
        .execute(mneme_retention::Request {
            actor: "ui-test".to_owned(),
            scope,
            base_revision: base,
            idempotency_key: format!("forget-{title}"),
            operation: mneme_retention::OperationKind::Forget,
            selector: mneme_retention::Selector::Source(source),
            effective: None,
            policy: mneme_retention::Policy {
                version: mneme_retention::POLICY_VERSION.to_owned(),
                retain_assertion_after_prune: true,
                block_content_replay: true,
                retain_withdrawn_evidence_metadata: true,
            },
        })
        .expect("forget");
}

fn render(element: iced::Element<'_, Message>) -> Vec<u8> {
    let mut surface = iced_widgets::headless::HeadlessSurface::new(1080, 720, iced::Color::WHITE)
        .expect("headless surface");
    surface
        .render::<()>(element.map(|_| ()), &iced::Theme::Light)
        .rgba()
        .to_vec()
}

#[test]
fn every_palette_action_dispatches_through_the_shell_and_scrubs_the_view() {
    let (_temp, mut state) = three_note_state();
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
    run(&mut state, "Jump to Oldest Revision");
    assert_eq!(state.epistemics.timeline.recorded_index(), Some(0));
    run(&mut state, "Select Next Explorer Node");
    assert!(state.epistemics.selected.is_some());
    run(&mut state, "Toggle Retraction Preview");
    assert!(state.epistemics.is_previewing);
    run(&mut state, "Focus Valid-Time Filter");
    run(&mut state, "Jump to Revision…");
    assert!(render(pane(&state)).iter().any(|byte| *byte != 255));
    run(&mut state, "Close Time-Travel Explorer");
    assert!(!state.epistemics.is_open());
}

#[test]
fn the_palette_applies_a_valid_time_and_jumps_straight_to_a_revision() {
    let (_temp, mut state) = three_note_state();
    run(&mut state, BRIEF_LABELS[0]);
    let first = state.epistemics.timeline.stops()[0].clone();
    let _task = update(
        &mut state,
        Action::RevisionInput(format!("#{}", first.sequence)),
    );
    run(&mut state, "Apply Revision Jump");
    let viewed = state.epistemics.exploration.as_ref().expect("view");
    assert_eq!(viewed.viewed.to_hex(), first.revision);
    assert_eq!(viewed.viewed_sequence, first.sequence);
    assert!(applied(viewed).contains(&format!("sequence {}", first.sequence)));
    let _task = update(
        &mut state,
        Action::ValidInput("2026-01-01T00:00:00Z".to_owned()),
    );
    run(&mut state, "Apply Valid-Time Filter");
    let viewed = state.epistemics.exploration.as_ref().expect("view");
    assert!(viewed.request.valid_at.is_some());
    assert_eq!(viewed.viewed_sequence, first.sequence);
    let serial = state.epistemics.serial;
    let _task = update(&mut state, Action::RevisionInput("#999999".to_owned()));
    run(&mut state, "Apply Revision Jump");
    assert_eq!(state.epistemics.serial, serial);
    assert!(state.epistemics.message.starts_with("no revision"));
}

#[test]
fn opening_the_explorer_takes_the_main_pane_from_research_and_the_graph() {
    let (_temp, mut state) = three_note_state();
    state.research.is_open = true;
    state.navigation.link_graph = Some(navigation::GraphScope::Whole);
    let covered = render(super::super::main_pane(
        &state,
        mneme_desktop::design::ShellLayout::Wide,
    ));
    run(&mut state, BRIEF_LABELS[0]);
    assert!(!state.research.is_open);
    assert!(state.navigation.link_graph.is_none());
    let shown = render(super::super::main_pane(
        &state,
        mneme_desktop::design::ShellLayout::Wide,
    ));
    assert_eq!(shown, render(pane(&state)));
    assert_ne!(shown, covered);
}

#[test]
fn withholding_purges_the_workspace_stops_but_keeps_the_requested_position() {
    let (_temp, mut state) = three_note_state();
    run(&mut state, BRIEF_LABELS[0]);
    run(&mut state, "Scrub Earlier");
    run(&mut state, "Select Next Explorer Node");
    let intent = state.epistemics.intent.clone();
    assert!(intent.recorded.is_some());
    crate::shell::desktop::invalidate_content_caches(&mut state, "erasure generation changed");
    assert!(state.epistemics.exploration.is_none());
    assert!(state.epistemics.selected.is_none());
    assert_eq!(state.epistemics.timeline.stop_count(), 0);
    assert!(state.epistemics.message.contains("cleared"));
    assert_eq!(state.epistemics.intent, intent);
    let _task = update(&mut state, Action::ApplyValid);
    assert!(is_historical(&state));
    assert_eq!(
        state.epistemics.timeline.recorded_revision(),
        intent.recorded.as_deref()
    );
}

#[test]
fn an_outstanding_answer_is_refused_when_a_barrier_advances_before_it_arrives() {
    let (temp, mut state) = three_note_state();
    assert!(state.index.is_some());
    state.work.dispatch = LoadDispatch::Background;
    let _task = update(&mut state, Action::Open);
    let (serial, request) = state.epistemics.active.clone().expect("a read in flight");
    // The background read finishes while its custody still holds.
    let reader = state.vault.as_ref().expect("vault").view_reader();
    let answer = mneme_desktop::model::views::epistemics::explore(&reader, &request)
        .map_err(reads::NotesFailure::from);
    assert!(answer.is_ok());
    // A forget commits its barrier before the answer is delivered.
    forget(temp.path(), "Alpha");
    let _task = update(&mut state, Action::Loaded(serial, Delivery::new(answer)));
    assert!(state.epistemics.exploration.is_none());
    assert_eq!(state.epistemics.timeline.stop_count(), 0);
    assert!(
        state.epistemics.message.contains("withheld"),
        "{}",
        state.epistemics.message
    );
    assert!(state.index.is_none(), "the shell-wide withholding ran");
}

#[test]
fn a_note_load_under_a_newer_generation_clears_the_explorer() {
    let (_temp, mut state) = three_note_state();
    run(&mut state, BRIEF_LABELS[0]);
    let generation = state
        .epistemics
        .exploration
        .as_ref()
        .expect("view")
        .metadata
        .generation;
    crate::shell::desktop::clear_erased_caches(&mut state, generation);
    assert!(state.epistemics.exploration.is_some());
    crate::shell::desktop::clear_erased_caches(&mut state, generation + 1);
    assert!(state.epistemics.exploration.is_none());
    assert_eq!(state.epistemics.timeline.stop_count(), 0);
}

#[test]
fn a_pending_restore_withholds_the_explorer_through_the_shell() {
    let (temp, mut state) = three_note_state();
    run(&mut state, BRIEF_LABELS[0]);
    assert!(state.epistemics.exploration.is_some());
    assert!(state.index.is_some());
    mneme_store::Workspace::open_restored(temp.path(), config()).expect("mark restore pending");
    run(&mut state, "Scrub Earlier");
    assert!(state.epistemics.exploration.is_none());
    assert_eq!(state.epistemics.timeline.stop_count(), 0);
    assert!(
        state.epistemics.message.contains("withheld"),
        "{}",
        state.epistemics.message
    );
    assert!(state.index.is_none(), "the shell-wide withholding ran");
}

#[test]
fn scrubs_during_a_read_coalesce_and_the_banner_keeps_the_applied_snapshot() {
    let (_temp, mut state) = three_note_state();
    run(&mut state, BRIEF_LABELS[0]);
    let live = state.epistemics.exploration.clone().expect("live view");
    state.work.dispatch = LoadDispatch::Background;
    run(&mut state, "Scrub Earlier");
    let (first, request) = state.epistemics.active.clone().expect("a read in flight");
    run(&mut state, "Scrub Earlier");
    run(&mut state, "Scrub Earlier");
    assert!(state.epistemics.is_queued);
    assert_eq!(
        state.epistemics.serial, first,
        "no second read was dispatched"
    );
    // The screen still names the snapshot it shows, and the pending read.
    let shown = state.epistemics.exploration.as_ref().expect("still shown");
    assert_eq!(applied(shown), applied(&live));
    assert!(pending(&state.epistemics).is_some_and(|line| line.starts_with("reading #")));
    let reader = state.vault.as_ref().expect("vault").view_reader();
    let answer = mneme_desktop::model::views::epistemics::explore(&reader, &request)
        .map_err(reads::NotesFailure::from);
    let _task = update(
        &mut state,
        Action::Loaded(first, Delivery::new(answer.clone())),
    );
    assert_eq!(
        state.epistemics.exploration.as_ref().map(|e| e.viewed),
        Some(live.viewed)
    );
    let (second, newest) = state.epistemics.active.clone().expect("the queued read");
    assert!(second > first);
    assert!(!state.epistemics.is_queued);
    assert_eq!(newest, state.epistemics.intent);
    let _task = update(&mut state, Action::Loaded(first, Delivery::new(answer)));
    assert_eq!(
        state.epistemics.active.as_ref().map(|(serial, _)| *serial),
        Some(second)
    );
}

#[test]
fn an_unparsable_valid_time_is_refused_without_a_read() {
    let (_temp, mut state) = three_note_state();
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

#[test]
fn records_that_could_not_be_read_are_reported_never_as_a_complete_read() {
    let (_temp, mut state) = three_note_state();
    run(&mut state, BRIEF_LABELS[0]);
    let mut exploration = state.epistemics.exploration.clone().expect("view");
    assert_eq!(status(&exploration), "read complete");
    exploration.unreadable = 2;
    assert!(!exploration.is_complete());
    let reported = status(&exploration);
    assert!(
        reported.starts_with("incomplete: 2 record(s)"),
        "{reported}"
    );
    exploration.unreadable = 0;
    exploration.truncated = true;
    assert!(status(&exploration).contains("incomplete"));
}
