use super::*;

const OPEN: &str = "Open Time-Travel & Blast-Radius Explorer";

const BRIEF_LABELS: [&str; 5] = [
    OPEN,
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
        .is_some_and(mneme_desktop::model::views::epistemics::Exploration::is_historical)
}

fn view(state: &State) -> &mneme_desktop::model::views::epistemics::Exploration {
    state
        .epistemics
        .exploration
        .as_ref()
        .expect("a view is installed")
}

/// The demo vault with one more note, so the timeline has three stops.
fn three_note_state() -> (tempfile::TempDir, State) {
    let (temp, state) = crate::shell::desktop::tests::demo_state();
    let vault = state.vault.as_ref().expect("vault");
    vault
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

/// The document of the note titled `title`.
fn document_of(root: &std::path::Path, title: &str) -> mneme_core::RecordId {
    let scope = parse_scope("project:cedar").expect("scope");
    let vault = mneme_desktop::notes::Vault::open(root, "ui-test", scope);
    let notes = vault.notes().expect("notes").notes;
    let note = notes.into_iter().find(|note| note.title == title);
    note.expect("note").document
}

fn retention_policy() -> mneme_retention::Policy {
    mneme_retention::Policy {
        version: mneme_retention::POLICY_VERSION.to_owned(),
        retain_assertion_after_prune: true,
        block_content_replay: true,
        retain_withdrawn_evidence_metadata: true,
    }
}

/// The exact source pin of the note titled `title`.
fn pin_of(root: &std::path::Path, title: &str) -> mneme_core::SourcePin {
    let mut workspace = mneme_store::Workspace::open(root, config()).expect("workspace");
    let document = document_of(root, title);
    let documents = mneme_doc::Documents::new(&mut workspace);
    let pin = documents.document(document).expect("document").source;
    mneme_core::SourcePin::new(pin.source, pin.revision)
}

/// The retained source of the note titled `title`.
fn source_of(root: &std::path::Path, title: &str) -> mneme_core::RecordId {
    pin_of(root, title).source()
}

/// Forget the retained source of the note titled `title`.
fn forget(root: &std::path::Path, title: &str) {
    let source = source_of(root, title);
    let mut workspace = mneme_store::Workspace::open(root, config()).expect("workspace");
    let base = workspace.current_revision().expect("base");
    let request = mneme_retention::Request {
        actor: "ui-test".to_owned(),
        scope: parse_scope("project:cedar").expect("scope"),
        base_revision: base,
        idempotency_key: format!("forget-{title}"),
        operation: mneme_retention::OperationKind::Forget,
        selector: mneme_retention::Selector::Source(source),
        effective: None,
        policy: retention_policy(),
    };
    let engine = mneme_retention::Engine::new(&mut workspace).execute(request);
    engine.expect("forget");
}

fn mark_restore_pending(root: &std::path::Path) {
    mneme_store::Workspace::open_restored(root, config()).expect("mark restore pending");
}

fn render(element: iced::Element<'_, Message>) -> Vec<u8> {
    let mut surface = iced_widgets::headless::HeadlessSurface::new(1080, 720, iced::Color::WHITE)
        .expect("headless surface");
    surface
        .render::<()>(element.map(|_| ()), &iced::Theme::Light)
        .rgba()
        .to_vec()
}

/// Deliver the answer `serial` would read for `request` now.
fn deliver(
    state: &mut State,
    serial: u64,
    request: &mneme_desktop::model::views::epistemics::Request,
) {
    let reader = state.vault.as_ref().expect("vault").view_reader();
    let answer = mneme_desktop::model::views::epistemics::explore(&reader, request)
        .map_err(reads::NotesFailure::from);
    let _task = update(state, Action::Loaded(serial, Delivery::new(answer)));
}

fn active(state: &State) -> Active {
    state.epistemics.active.clone().expect("a read in flight")
}

#[test]
fn every_palette_action_dispatches_and_scrubs_the_view() {
    let (_temp, mut state) = three_note_state();
    assert!(palette_message(&state, OPEN).is_some());
    assert!(palette_message(&state, "Scrub Earlier").is_none());
    run(&mut state, OPEN);
    assert!(state.epistemics.is_open());
    for label in BRIEF_LABELS {
        assert!(palette_message(&state, label).is_some(), "{label}");
    }
    assert!(view(&state).stops.len() >= 3);
    assert!(!is_historical(&state));
    let newest = state.epistemics.timeline.stop_count() - 1;
    run(&mut state, "Scrub Earlier");
    assert_eq!(state.epistemics.timeline.recorded_index(), Some(newest));
    assert!(is_historical(&state));
    run(&mut state, "Scrub Earlier");
    assert_eq!(state.epistemics.timeline.recorded_index(), Some(newest - 1));
    run(&mut state, "Scrub Later");
    assert!(is_historical(&state));
    run(&mut state, "Scrub Later");
    assert!(!is_historical(&state));
    run(&mut state, "Jump to Oldest Revision");
    assert_eq!(state.epistemics.timeline.recorded_index(), Some(0));
    run(&mut state, "Return to Live Head");
    assert!(state.epistemics.timeline.is_live());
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
fn the_newest_stop_reads_its_own_revision_not_live() {
    let (_temp, mut state) = three_note_state();
    run(&mut state, OPEN);
    let newest = state.epistemics.timeline.stop_count() - 1;
    let stop = state.epistemics.timeline.newest().cloned();
    let _task = update(&mut state, Action::Jump(newest));
    let viewed = view(&state)
        .viewed
        .as_ref()
        .map(|stop| stop.revision.clone());
    assert_eq!(viewed, stop.map(|stop| stop.revision));
    assert!(is_historical(&state));
    let _task = update(&mut state, Action::Live);
    assert_eq!(view(&state).viewed, None);
}

#[test]
fn the_palette_applies_a_valid_time_and_jumps_straight_to_a_revision() {
    let (_temp, mut state) = three_note_state();
    run(&mut state, OPEN);
    let first = state.epistemics.timeline.stops()[0].clone();
    let _task = update(
        &mut state,
        Action::RevisionInput(format!("#{}", first.ordinal)),
    );
    run(&mut state, "Apply Revision Jump");
    let viewed = view(&state).viewed.clone();
    assert_eq!(
        viewed.map(|stop| stop.revision),
        Some(first.revision.clone())
    );
    assert!(applied(view(&state)).contains(&format!("#{}", first.ordinal)));
    let _task = update(
        &mut state,
        Action::ValidInput("2026-01-01T00:00:00Z".to_owned()),
    );
    run(&mut state, "Apply Valid-Time Filter");
    assert!(view(&state).request.valid_at.is_some());
    assert_eq!(view(&state).request.recorded, Some(first.revision));
    let serial = state.epistemics.serial;
    let _task = update(&mut state, Action::RevisionInput("#999999".to_owned()));
    run(&mut state, "Apply Revision Jump");
    assert_eq!(state.epistemics.serial, serial);
    assert!(state.epistemics.message.starts_with("no revision"));
}

fn stop_named(ordinal: u64, revision: &str) -> mneme_notes::direction::epistemics::timeline::Stop {
    mneme_notes::direction::epistemics::timeline::Stop {
        revision: revision.to_owned(),
        ordinal,
        recorded_at: 0,
        counts: None,
    }
}

#[test]
fn a_numeric_revision_prefix_and_a_hash_sequence_name_different_stops() {
    let timeline = mneme_notes::direction::epistemics::timeline::Cursor::new(vec![
        stop_named(3, "1234abcd"),
        stop_named(1234, "ffee0011"),
        stop_named(7, "55aa0000"),
    ]);
    assert_eq!(named_stop(&timeline, "1234"), Some("1234abcd".to_owned()));
    assert_eq!(named_stop(&timeline, "#1234"), Some("ffee0011".to_owned()));
    assert_eq!(named_stop(&timeline, "7"), Some("55aa0000".to_owned()));
    assert_eq!(named_stop(&timeline, "#3"), Some("1234abcd".to_owned()));
    assert_eq!(named_stop(&timeline, "9999"), None);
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
    run(&mut state, OPEN);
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
fn an_open_canvas_keeps_the_pane_and_opening_waits_visibly() {
    let (_temp, mut state) = three_note_state();
    state.canvas.mode = CanvasMode::Drawing;
    run(&mut state, OPEN);
    assert!(!state.epistemics.is_open());
    assert!(state.epistemics.active.is_none());
    assert_eq!(state.canvas.mode, CanvasMode::Drawing);
    assert!(state.message.contains("close the ink or canvas editor"));
    state.canvas.mode = CanvasMode::Closed;
    run(&mut state, OPEN);
    assert!(state.epistemics.is_open());
    let shown = render(super::super::main_pane(
        &state,
        mneme_desktop::design::ShellLayout::Wide,
    ));
    assert_eq!(shown, render(pane(&state)));
}

/// The demo vault with the note titled Alpha open.
fn note_state() -> (tempfile::TempDir, State) {
    let (temp, _) = three_note_state();
    with_open_note(temp, "Alpha")
}

/// A fresh shell over the vault in `temp` with the note titled `title` open.
fn with_open_note(temp: tempfile::TempDir, title: &str) -> (tempfile::TempDir, State) {
    let document = document_of(temp.path(), title);
    let state = State::new(Config {
        workspace: temp.path().to_path_buf(),
        scope: parse_scope("project:cedar").expect("scope"),
        document: Some(document),
        is_folder: false,
        settings: None,
    });
    (temp, state)
}

#[test]
fn the_open_note_jumps_into_the_explorer_with_its_source_selected() {
    let (_temp, mut state) = note_state();
    let path = state
        .controller
        .as_ref()
        .expect("a note is open")
        .state()
        .path
        .clone();
    run(&mut state, "Inspect Support / Blast Radius of Open Note");
    assert!(state.epistemics.is_open());
    let selected = state
        .epistemics
        .selected
        .clone()
        .expect("the note's source is selected");
    let node = view(&state)
        .graph
        .node(&selected)
        .expect("the node is in the view");
    assert_eq!(node.label, path);
    assert_eq!(
        node.kind,
        mneme_notes::direction::epistemics::support::NodeKind::Source
    );
}

#[test]
fn withholding_purges_the_workspace_stops_but_keeps_the_requested_position() {
    let (_temp, mut state) = three_note_state();
    run(&mut state, OPEN);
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
    let worker = active(&state);
    let reader = state.vault.as_ref().expect("vault").view_reader();
    let answer = mneme_desktop::model::views::epistemics::explore(&reader, &worker.request)
        .map_err(reads::NotesFailure::from);
    assert!(answer.is_ok());
    forget(temp.path(), "Alpha");
    let _task = update(
        &mut state,
        Action::Loaded(worker.serial, Delivery::new(answer)),
    );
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
fn a_writer_landing_right_after_the_install_withdraws_the_view() {
    let (temp, mut state) = three_note_state();
    assert!(state.index.is_some());
    let root = temp.path().to_path_buf();
    BEFORE_RECHECKING.with(|hook| {
        *hook.borrow_mut() = Some(Box::new(move || mark_restore_pending(&root)));
    });
    run(&mut state, OPEN);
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
    let (temp, mut state) = three_note_state();
    run(&mut state, OPEN);
    let generation = mneme_store::Workspace::open_read_only(temp.path(), config())
        .expect("handle")
        .eligibility_generation()
        .expect("generation");
    crate::shell::desktop::clear_erased_caches(&mut state, generation);
    assert!(state.epistemics.exploration.is_some());
    crate::shell::desktop::clear_erased_caches(&mut state, generation + 1);
    assert!(state.epistemics.exploration.is_none());
    assert_eq!(state.epistemics.timeline.stop_count(), 0);
}

#[test]
fn a_pending_restore_withholds_the_explorer_on_the_next_scrub() {
    let (temp, mut state) = three_note_state();
    run(&mut state, OPEN);
    assert!(state.index.is_some());
    mark_restore_pending(temp.path());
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

/// An installed view with no note open, as after opening the explorer from
/// an empty vault window.
fn noteless_view() -> (tempfile::TempDir, State) {
    let (temp, mut state) = three_note_state();
    run(&mut state, OPEN);
    state.controller = None;
    assert!(state.epistemics.exploration.is_some());
    (temp, state)
}

fn tick(state: &mut State) {
    let _task = crate::shell::desktop::update(state, Message::Revalidate);
}

#[test]
fn the_revalidation_tick_purges_a_noteless_view_after_a_forget() {
    let (temp, mut state) = noteless_view();
    tick(&mut state);
    assert!(
        state.epistemics.exploration.is_some(),
        "an unchanged custody keeps the view"
    );
    forget(temp.path(), "Alpha");
    tick(&mut state);
    assert!(state.epistemics.exploration.is_none());
    assert_eq!(state.epistemics.timeline.stop_count(), 0);
    assert!(state.index.is_none(), "the shell-wide withholding ran");
}

#[test]
fn the_revalidation_tick_purges_a_noteless_view_once_a_restore_is_pending() {
    let (temp, mut state) = noteless_view();
    mark_restore_pending(temp.path());
    tick(&mut state);
    assert!(state.epistemics.exploration.is_none());
    assert_eq!(state.epistemics.timeline.stop_count(), 0);
    assert!(
        state.epistemics.message.contains("withheld"),
        "{}",
        state.epistemics.message
    );
}

#[test]
fn a_withheld_answer_revokes_before_a_queued_scrub_reads() {
    let (temp, mut state) = three_note_state();
    run(&mut state, OPEN);
    assert!(state.index.is_some());
    state.work.dispatch = LoadDispatch::Background;
    run(&mut state, "Scrub Earlier");
    let worker = active(&state);
    run(&mut state, "Scrub Earlier");
    assert!(state.epistemics.is_queued);
    mark_restore_pending(temp.path());
    deliver(&mut state, worker.serial, &worker.request);
    assert!(state.epistemics.exploration.is_none());
    assert_eq!(state.epistemics.timeline.stop_count(), 0);
    assert!(
        state.index.is_none(),
        "the shell-wide withholding ran first"
    );
    let next = active(&state);
    assert!(
        next.serial > worker.serial,
        "the queued read starts afterwards"
    );
    assert_eq!(next.request, state.epistemics.intent);
}

#[test]
fn an_invalidation_keeps_the_worker_slot_so_one_read_follows_it() {
    let (_temp, mut state) = three_note_state();
    run(&mut state, OPEN);
    state.work.dispatch = LoadDispatch::Background;
    run(&mut state, "Scrub Earlier");
    let worker = active(&state);
    crate::shell::desktop::invalidate_content_caches(&mut state, "erasure generation changed");
    assert_eq!(
        active(&state).serial,
        worker.serial,
        "the slot is still held"
    );
    run(&mut state, "Scrub Later");
    assert!(
        state.epistemics.is_queued,
        "no second read runs beside the first"
    );
    deliver(&mut state, worker.serial, &worker.request);
    assert!(
        state.epistemics.exploration.is_none(),
        "the stale answer is discarded"
    );
    let next = active(&state);
    assert!(next.serial > worker.serial);
    assert!(!state.epistemics.is_queued);
}

#[test]
fn scrubs_during_a_read_coalesce_and_the_banner_keeps_each_position_apart() {
    let (_temp, mut state) = three_note_state();
    run(&mut state, OPEN);
    let live = applied(view(&state));
    state.work.dispatch = LoadDispatch::Background;
    run(&mut state, "Scrub Earlier");
    let worker = active(&state);
    run(&mut state, "Scrub Earlier");
    let _task = update(
        &mut state,
        Action::ValidInput("2026-01-01T00:00:00Z".to_owned()),
    );
    let _task = update(&mut state, Action::ApplyValid);
    assert!(state.epistemics.is_queued);
    assert_eq!(
        state.epistemics.serial, worker.serial,
        "no second read was dispatched"
    );
    assert_eq!(applied(view(&state)), live);
    let lines = pending(&state.epistemics);
    assert_eq!(lines.len(), 2, "{lines:?}");
    assert!(lines[0].starts_with("reading #"), "{lines:?}");
    assert!(lines[1].contains("valid at 2026-01-01"), "{lines:?}");
    deliver(&mut state, worker.serial, &worker.request);
    assert_eq!(
        applied(view(&state)),
        live,
        "the superseded answer is dropped"
    );
    let next = active(&state);
    assert_eq!(next.request, state.epistemics.intent);
}

#[test]
fn the_banner_and_status_ignore_another_scope_s_commits() {
    let (temp, mut state) = three_note_state();
    run(&mut state, OPEN);
    let before = (applied(view(&state)), status(view(&state)));
    let oak = parse_scope("project:oak").expect("scope");
    let elsewhere = mneme_desktop::notes::Vault::open(temp.path(), "ui-test", oak);
    elsewhere
        .create_note("Elsewhere", mneme_notes::Format::AsciiDoc)
        .expect("elsewhere");
    run(&mut state, "Return to Live Head");
    assert_eq!((applied(view(&state)), status(view(&state))), before);
}

#[test]
fn an_unparsable_valid_time_is_refused_without_a_read() {
    let (_temp, mut state) = three_note_state();
    run(&mut state, OPEN);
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

/// An installed noteless view with a scrub worker deliberately left
/// outstanding: its answer is never delivered.
fn view_with_outstanding_worker() -> (tempfile::TempDir, State, Active) {
    let (temp, mut state) = noteless_view();
    state.work.dispatch = LoadDispatch::Background;
    run(&mut state, "Scrub Earlier");
    let worker = active(&state);
    state.work.dispatch = LoadDispatch::Inline;
    (temp, state, worker)
}

#[test]
fn a_tick_rechecks_the_view_on_screen_while_a_scrub_worker_reads_after_a_forget() {
    let (temp, mut state, worker) = view_with_outstanding_worker();
    forget(temp.path(), "Alpha");
    tick(&mut state);
    assert!(state.epistemics.exploration.is_none());
    assert!(state.index.is_none(), "the shell-wide withholding ran");
    assert_eq!(
        active(&state).serial,
        worker.serial,
        "the worker keeps its slot"
    );
    let message = &state.epistemics.message;
    assert!(message.contains("withheld"), "{message}");
    assert!(!message.chars().any(|c| c.is_ascii_digit()), "{message}");
}

#[test]
fn a_tick_rechecks_the_view_on_screen_while_a_scrub_worker_reads_after_a_restore() {
    let (temp, mut state, _worker) = view_with_outstanding_worker();
    mark_restore_pending(temp.path());
    tick(&mut state);
    assert!(state.epistemics.exploration.is_none());
    assert_eq!(state.epistemics.timeline.stop_count(), 0);
}

#[test]
fn a_custody_check_that_cannot_read_the_vault_withdraws_the_view() {
    let (temp, mut state) = noteless_view();
    let ledger = temp.path().join(mneme_store::LEDGER_FILE);
    std::fs::rename(&ledger, temp.path().join("ledger-moved-away")).expect("hide the ledger");
    tick(&mut state);
    assert!(state.epistemics.exploration.is_none());
    assert_eq!(state.epistemics.timeline.stop_count(), 0);
    assert_eq!(
        state.epistemics.message,
        "time-travel view withdrawn: its custody could not be checked \
         (UI state: the workspace ledger is missing or has a layout this reader does not \
         support); scrub or reopen to re-read"
    );
    tick(&mut state);
    assert!(
        state.epistemics.exploration.is_none(),
        "nothing redisplays it"
    );
    let _task = update(&mut state, Action::Live);
    assert_eq!(
        state.epistemics.message,
        "time-travel view unavailable: UI state: the workspace ledger is missing or has a \
         layout this reader does not support"
    );
}

/// A late withholding answer for the view `replaced`, after a scrub
/// installed a newer one.
fn deliver_late_withholding(state: &mut State, replaced: u64) {
    assert_ne!(
        state.epistemics.shown, replaced,
        "a newer view is on screen"
    );
    let late = Err(reads::NotesFailure::Withheld(
        "the replaced view's custody moved".to_owned(),
    ));
    let _task = update(state, Action::Polled(replaced, Delivery::new(late)));
}

#[test]
fn a_late_withholding_answer_keeps_a_view_read_after_a_forget_and_revokes_older_caches() {
    let (temp, mut state) = noteless_view();
    let replaced = state.epistemics.shown;
    forget(temp.path(), "Alpha");
    run(&mut state, "Scrub Earlier");
    assert!(
        is_historical(&state),
        "the newer view was read after the forget"
    );
    assert!(
        state.index.is_some(),
        "the pre-forget index is still installed"
    );
    deliver_late_withholding(&mut state, replaced);
    assert!(
        state.epistemics.exploration.is_some(),
        "the newer view passed its own recheck"
    );
    assert!(state.index.is_none(), "the pre-forget index was revoked");
}

#[test]
fn a_late_withholding_answer_rechecks_the_view_on_screen_and_acts_on_its_answer() {
    let (temp, mut state) = noteless_view();
    let replaced = state.epistemics.shown;
    run(&mut state, "Scrub Earlier");
    forget(temp.path(), "Alpha");
    deliver_late_withholding(&mut state, replaced);
    assert!(state.epistemics.exploration.is_none());
    assert!(state.index.is_none(), "the view on screen was withheld");
}

/// Identity or revision bytes numbered `byte`.
fn bytes(byte: u8) -> [u8; 16] {
    [byte; 16]
}

/// A proposed claim with one excerpt of `pin` that challenges it, and its
/// subject.
fn challenged_claim(
    scope: &mneme_core::ScopeId,
    pin: mneme_core::SourcePin,
) -> Vec<mneme_store::RecordDraft> {
    let excerpt = mneme_core::RecordId::from_bytes(bytes(0xe9));
    let roster = [mneme_core::Reference::local(
        excerpt,
        mneme_core::RecordKind::Evidence,
    )];
    let claim = mneme_core::RecordId::from_bytes(bytes(0xc9));
    let proposal = mneme_memory::ProposedAssertionOptions {
        subject: mneme_core::fixtures::entity_id(),
        predicate: "storage-engine",
        value: mneme_core::Value::string("SQLite"),
        stance: mneme_memory::Stance::Affirm,
        origin: mneme_memory::Origin::AuthoredStatement,
        asserted_by: "synthetic author",
        valid_time: mneme_core::ValidTime::Unknown,
        evidence: &roster,
        extraction: None,
        superseded_by: None,
    };
    let challenge = mneme_memory::EvidenceOptions {
        assertion: claim,
        source: pin.source(),
        source_revision: pin.revision(),
        span: Some(mneme_core::SourceSpan::new(0, 4).expect("span")),
        anchor: None,
        relation: mneme_memory::SupportRelation::Challenges,
        origin: mneme_memory::Origin::AuthoredStatement,
        ancestry: &[],
    };
    let subject = mneme_store::RecordDraft {
        schema_version: 1,
        kind: mneme_core::RecordKind::Entity,
        record_id: mneme_core::fixtures::entity_id(),
        revision_id: mneme_core::RevisionId::from_bytes(bytes(0x0b)),
        predecessor: None,
        scope: scope.clone(),
        payload: mneme_core::fixtures::entity().payload,
    };
    let revision = |byte| mneme_core::RevisionId::from_bytes(bytes(byte));
    let assertion = mneme_memory::build_proposed_assertion(claim, revision(0xc9), scope, proposal);
    let evidence = mneme_memory::build_evidence(excerpt, revision(0xe9), scope, challenge);
    assert_eq!(assertion.record_id, claim);
    assert_eq!(evidence.kind, mneme_core::RecordKind::Evidence);
    vec![subject, assertion, evidence]
}

/// Commit to the demo vault a claim, an excerpt of Alpha's source that
/// challenges it, and an episode that names only that excerpt; the episode.
fn commit_challenged_episode(root: &std::path::Path) -> mneme_core::RecordId {
    let scope = parse_scope("project:cedar").expect("scope");
    let mut records = challenged_claim(&scope, pin_of(root, "Alpha"));
    let related = [mneme_core::Reference::local(
        mneme_core::RecordId::from_bytes(bytes(0xe9)),
        mneme_core::RecordKind::Evidence,
    )];
    let episode = mneme_core::RecordId::from_bytes(bytes(0x59));
    let options = mneme_memory::EpisodeOptions {
        actor: "ui-test",
        episode_type: "observation",
        occurred: mneme_core::ValidTime::Unknown,
        summary: "read the challenge",
        source: None,
        related: &related,
    };
    let revision = mneme_core::RevisionId::from_bytes(bytes(0x59));
    records.push(mneme_memory::build_episode(
        episode, revision, &scope, options,
    ));
    assert_eq!(records.len(), 4, "subject, claim, excerpt and episode");
    assert!(
        records
            .iter()
            .any(|record| record.kind == mneme_core::RecordKind::Episode)
    );
    let mut workspace = mneme_store::Workspace::open(root, config()).expect("workspace");
    let mut engine = mneme_memory::Engine::new(&mut workspace, mneme_memory::Access::Operator);
    let batch = mneme_memory::Batch {
        actor: "ui-test".to_owned(),
        scope,
        idempotency_key: "challenged-episode".to_owned(),
        records,
        source_blobs: Vec::new(),
        publications: Vec::new(),
    };
    engine.commit(batch).expect("commit");
    episode
}

#[test]
fn an_episode_resting_on_a_challenging_excerpt_never_reads_complete() {
    let (temp, mut state) = noteless_view();
    assert_eq!(state.epistemics.message, "read complete");
    let episode = commit_challenged_episode(temp.path());
    let _task = update(&mut state, Action::Live);
    let id = mneme_desktop::model::views::epistemics::node_id(episode);
    assert_eq!(
        view(&state).graph.standing(&id),
        Some(mneme_notes::direction::epistemics::support::Standing::Indeterminate)
    );
    assert_eq!(view(&state).undisclosed, 1);
    assert_eq!(
        state.epistemics.message,
        "incomplete: 1 dependency(ies) lie outside this view; what rests on them is not fully \
         shown"
    );
}

#[test]
fn losing_the_key_tree_purges_an_installed_encrypted_view_on_an_idle_tick() {
    let (temp, mut state) = three_note_state();
    let scope = parse_scope("project:cedar").expect("scope");
    mneme_store::Workspace::open(temp.path(), config())
        .expect("workspace")
        .enable_scope_encryption(&scope)
        .expect("encrypt the scope");
    let vault = state.vault.as_ref().expect("vault");
    vault
        .create_note("Sealed", mneme_notes::Format::AsciiDoc)
        .expect("sealed");
    run(&mut state, OPEN);
    state.controller = None;
    tick(&mut state);
    assert!(
        state.epistemics.exploration.is_some(),
        "an unchanged key tree keeps the view"
    );
    let keys = temp.path().join(mneme_store::keytree::KEYTREE_DIRECTORY);
    std::fs::remove_dir_all(keys).expect("remove the key tree");
    tick(&mut state);
    assert!(state.epistemics.exploration.is_none());
    assert_eq!(state.epistemics.timeline.stop_count(), 0);
}

#[test]
fn the_banner_shows_a_queued_return_to_the_position_on_screen() {
    let (_temp, mut state) = three_note_state();
    run(&mut state, OPEN);
    state.work.dispatch = LoadDispatch::Background;
    run(&mut state, "Scrub Earlier");
    run(&mut state, "Return to Live Head");
    assert!(state.epistemics.is_queued);
    assert_eq!(
        Some(&state.epistemics.intent),
        state
            .epistemics
            .exploration
            .as_ref()
            .map(|view| &view.request)
    );
    let lines = pending(&state.epistemics);
    assert_eq!(lines.len(), 2, "{lines:?}");
    assert_eq!(lines[1], "requested live, read next");
}

/// The demo vault with a note whose path is longer than any label, open.
fn long_note_state() -> (tempfile::TempDir, State) {
    let (temp, state) = three_note_state();
    let title = "Storage engine decision record ".repeat(6);
    state
        .vault
        .as_ref()
        .expect("vault")
        .create_note(title.trim(), mneme_notes::Format::AsciiDoc)
        .expect("long note");
    with_open_note(temp, title.trim())
}

#[test]
fn a_note_with_a_path_longer_than_a_label_is_found_by_its_exact_pin() {
    let (_temp, mut state) = long_note_state();
    let controller = state.controller.as_ref().expect("a note is open");
    let pin = controller.state().source_pin;
    assert!(controller.state().path.len() > 160);
    run(&mut state, "Inspect Support / Blast Radius of Open Note");
    let expected =
        mneme_desktop::model::views::epistemics::source_node_id(pin.source, pin.revision);
    assert_eq!(state.epistemics.selected, Some(expected));
}

fn labelled_pin(id: &str) -> mneme_notes::direction::epistemics::support::Node {
    mneme_notes::direction::epistemics::support::Node {
        id: id.to_owned(),
        kind: mneme_notes::direction::epistemics::support::NodeKind::Source,
        label: "notes/same.adoc".to_owned(),
        grounding: mneme_notes::direction::epistemics::support::Grounding::Root,
        eligible: true,
        observation: None,
    }
}

#[test]
fn pins_sharing_a_display_path_are_told_apart_by_revision() {
    let graph = mneme_notes::direction::epistemics::support::Graph::new(
        vec![labelled_pin("source:aa@01"), labelled_pin("source:aa@02")],
        Vec::new(),
        mneme_notes::direction::epistemics::support::Limits::STANDARD,
    );
    let older = Target::Pin("source:aa@01".to_owned());
    assert_eq!(targeted(&graph, &older), Some("source:aa@01".to_owned()));
    let absent = Target::Pin("source:aa@03".to_owned());
    assert_eq!(targeted(&graph, &absent), None);
}

#[test]
fn an_unconfirmed_key_tree_absence_withdraws_only_the_explorer_until_a_re_read() {
    let (temp, mut state) = noteless_view();
    let workspace = std::fs::File::open(temp.path()).expect("the workspace directory");
    workspace
        .set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(1))
        .expect("move the workspace directory's change state");
    tick(&mut state);
    assert!(state.epistemics.exploration.is_none());
    assert!(state.index.is_some(), "no shell-wide withholding ran");
    assert_eq!(
        state.epistemics.message,
        "time-travel view withdrawn: its custody could not be checked (UI state: the workspace \
         directory changed around its encryption key tree, so the time-travel view's key \
         custody cannot be confirmed); scrub or reopen to re-read"
    );
    let _task = update(&mut state, Action::Live);
    assert!(
        state.epistemics.exploration.is_some(),
        "a fresh read confirms the absence again"
    );
}

#[test]
fn a_regular_file_replacing_a_valid_key_tree_clears_the_graph_and_the_index() {
    let (temp, mut state) = three_note_state();
    let keys = temp.path().join(mneme_store::keytree::KEYTREE_DIRECTORY);
    std::fs::create_dir(&keys).expect("a key tree");
    run(&mut state, OPEN);
    state.controller = None;
    assert!(state.epistemics.exploration.is_some());
    assert!(state.index.is_some(), "the note index is installed");
    std::fs::remove_dir(&keys).expect("the key tree goes");
    std::fs::write(&keys, b"not a tree").expect("a file takes its place");
    tick(&mut state);
    assert!(
        state.epistemics.exploration.is_none(),
        "the graph is cleared"
    );
    assert!(state.index.is_none(), "the note index is cleared");
    assert_eq!(
        state.epistemics.message,
        "time-travel view withheld: the workspace no longer vouches for it; scrub or reopen to \
         re-read"
    );
}

#[test]
fn epistemics_panel_renders_wave16_signal_badges_and_details_headlessly() {
    let (_temp, mut state) = three_note_state();
    run(&mut state, OPEN);
    let node_id = view(&state)
        .graph
        .nodes()
        .next()
        .expect("at least one node")
        .id
        .clone();
    if let Some(exploration) = state.epistemics.exploration.as_mut() {
        exploration.signals.regime_by_node.insert(
            node_id.clone(),
            mneme_desktop::model::views::epistemics::v2::RegimeIndicator {
                node_id: node_id.clone(),
                state: mneme_desktop::model::views::epistemics::v2::RegimeState::Drifted {
                    violated_keys: vec!["vault_size".to_owned()],
                },
            },
        );
        let debt = mneme_desktop::model::views::epistemics::v2::DebtIndicator {
            node_id: node_id.clone(),
            fragility_rank: 1,
            role: mneme_desktop::model::views::epistemics::v2::DebtRole::HardCore,
            is_spof: true,
            downstream_blast_radius: 3,
            independent_support_roots: 1,
            uncertainty_milli: 250,
            conflict_milli: 0,
            is_regime_drifted: true,
            fragility_score: 1_500,
        };
        exploration.signals.debt_ranked.push(debt.clone());
        exploration
            .signals
            .debt_by_node
            .insert(node_id.clone(), debt);
        exploration.signals.producer_trust.push(
            mneme_desktop::model::views::epistemics::v2::ProducerTrustSummary {
                producer_id: "agent-alpha".to_owned(),
                sample_count: 4,
                brier_ppm: 62_500,
                log_loss_milli: 210,
                false_positive_num: 0,
                false_positive_denom: 3,
                trust_belief_milli: 750,
                trust_disbelief_milli: 50,
                trust_uncertainty_milli: 200,
            },
        );
        exploration.signals.bound_attacks.push(
            mneme_desktop::model::views::epistemics::v2::BoundAttackIndicator {
                attacker_node_id: "obs-1".to_owned(),
                target_node_id: node_id.clone(),
                kind: mneme_desktop::model::views::epistemics::v2::BoundAttackKind::RebutsQuantitativeBound,
                entity: "first-journey".to_owned(),
                metric: "open_note_p95".to_owned(),
                explanation: "observed 120 ms violates <= 50 ms".to_owned(),
            },
        );
    }
    state.epistemics.selected = Some(node_id);
    let pixels = render(pane(&state));
    assert!(!pixels.is_empty());
}
