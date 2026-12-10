//! Stopping dispatched desktop work: the worker seam, the command slot and
//! the boundary a commit never crosses.

use super::*;

const CLIP_URL: &str = "https://example.test/page";
const CLIP_RESPONSE: &str = r#"{"status":200,"finalUrl":"https://example.test/page","contentType":"text/html","body":"<html><head><title>Stopped Page</title></head><body><article><p>Body text.</p></article></body></html>"}"#;

/// The shell with a real workspace and a configured fetcher script.
fn clip_state(root: &std::path::Path, script: &str) -> State {
    let workspace = root.join("workspace");
    std::fs::create_dir(&workspace).expect("workspace directory");
    mneme_store::Workspace::create(
        &workspace,
        mneme_store::WorkspaceConfig::new(
            Box::new(mneme_store::SystemClock),
            Box::new(mneme_store::NoFaults),
        ),
    )
    .expect("workspace");
    let settings = root.join("settings");
    std::fs::create_dir(&settings).expect("settings directory");
    write_fetcher(&settings, script);
    State::new(Config {
        workspace,
        scope: parse_scope("project:cedar").expect("scope"),
        document: None,
        is_folder: false,
        settings: Some(settings),
    })
}

/// Install one fetcher script and its configuration.
fn write_fetcher(directory: &std::path::Path, script: &str) {
    let path = directory.join("fetcher.sh");
    std::fs::write(&path, script).expect("fetcher script");
    let mut permissions = std::fs::metadata(&path).expect("metadata").permissions();
    std::os::unix::fs::PermissionsExt::set_mode(&mut permissions, 0o700);
    std::fs::set_permissions(&path, permissions).expect("permissions");
    let configuration = serde_json::json!({"executable": path, "args": []});
    std::fs::write(
        directory.join("web-clipper.json"),
        serde_json::to_vec(&configuration).expect("configuration"),
    )
    .expect("web clipper configuration");
}

/// A fetcher that records that it ran and answers at once.
fn ready_fetcher(marker: &std::path::Path) -> String {
    fetcher_script(marker, "")
}

/// A fetcher that blocks on a FIFO after reading the invocation. The worker
/// has no inherited PATH, and the test never writes to the FIFO.
fn blocked_fetcher(marker: &std::path::Path) -> String {
    let gate = marker.with_extension("fifo");
    rustix::fs::mkfifoat(
        rustix::fs::CWD,
        &gate,
        rustix::fs::Mode::RUSR | rustix::fs::Mode::WUSR,
    )
    .expect("worker gate");
    fetcher_script(
        marker,
        &format!("IFS= read -r gate < '{}'\n", gate.display()),
    )
}

fn fetcher_script(marker: &std::path::Path, pause: &str) -> String {
    format!(
        "#!/bin/sh\nprintf '%s' \"$$\" > '{}'\nwhile IFS= read -r line || [ -n \"$line\" ]; do :; done\n{pause}printf '%s' '{}'\n",
        marker.display(),
        CLIP_RESPONSE,
    )
}

/// Submit the one URL through the desktop's own clip controls.
fn submit_clip(state: &mut State) {
    let _ = update(state, Message::ClipUrl(CLIP_URL.to_owned()));
    let _ = update(state, Message::SubmitClip);
    assert!(
        state.work.job.instruction.is_some(),
        "the clip was not dispatched on the job lane: {}",
        state.clip_message
    );
}

/// The request a background task would run for the background job in flight.
fn request_in_flight(state: &State) -> commands::CommandRequest {
    let instruction = state
        .work
        .job
        .instruction
        .clone()
        .expect("background job in flight");
    commands::CommandRequest {
        lane: lanes::ExecutionLane::LongRunningJob,
        generation: state.work.job.generation,
        document: None,
        controller: None,
        vault: state.vault.clone().expect("vault"),
        instruction,
        control: state
            .work
            .job
            .control
            .clone()
            .expect("the job has a stop point"),
    }
}

/// Deliver one command result as its background task does.
fn deliver(state: &mut State, result: commands::CommandResult) {
    let message = Message::CommandFinished {
        result: Delivery::new(result),
    };
    let _ = update(state, message);
}

/// Wait, within a bound, for a marker the real worker writes.
#[allow(unknown_lints, ambient_clock)] // bound the wait for a real supervised subprocess
fn wait_for_marker(marker: &std::path::Path) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while !marker.exists() {
        assert!(
            std::time::Instant::now() < deadline,
            "the configured fetcher never started"
        );
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}

fn has_stopped_page(state: &State) -> bool {
    let vault = state.vault.clone().expect("vault");
    vault
        .index()
        .expect("index")
        .notes()
        .any(|note| note.title == "Stopped Page")
}

#[test]
fn stopping_a_dispatched_fetch_kills_and_reaps_its_worker() {
    let temp = tempfile::tempdir().expect("temp");
    let marker = temp.path().join("worker-ran");
    let mut state = clip_state(temp.path(), &blocked_fetcher(&marker));
    state.work.dispatch = LoadDispatch::Background;
    submit_clip(&mut state);
    let request = request_in_flight(&state);
    let control = request.control.clone();
    let started = marker.clone();
    let stopper = std::thread::spawn(move || {
        wait_for_marker(&started);
        assert!(control.cancel(), "the stop lost the commit transition");
    });

    let result = commands::run_command(request);
    stopper.join().expect("the stopper finished");
    let raw = std::fs::read_to_string(&marker).expect("fetcher reported its pid");
    let pid = rustix::process::Pid::from_raw(raw.parse().expect("pid")).expect("positive pid");
    assert_eq!(
        rustix::process::test_kill_process(pid),
        Err(rustix::io::Errno::SRCH),
        "the cancelled worker was not reaped"
    );
    assert!(
        matches!(&result.outcome, Err(error) if error.is_cancelled),
        "a stopped fetch must report cancellation"
    );

    deliver(&mut state, result);
    assert!(!has_stopped_page(&state), "a stopped page was imported");
    assert!(state.work.job.instruction.is_none());
    assert!(
        state
            .message
            .contains("cancelled fetching and clipping the page"),
        "{}",
        state.message
    );
}

#[test]
fn a_stop_request_keeps_the_slot_until_the_command_answers() {
    let temp = tempfile::tempdir().expect("temp");
    let marker = temp.path().join("worker-ran");
    let mut state = clip_state(temp.path(), &blocked_fetcher(&marker));
    state.work.dispatch = LoadDispatch::Background;
    submit_clip(&mut state);
    let generation = state.work.job.generation;

    let _ = update(&mut state, Message::CancelWork);
    assert!(state.work.job.is_cancel_requested);
    assert!(state.work.job.status.contains("stopping"));
    assert!(
        state
            .message
            .contains("asked fetching and clipping the page to stop"),
        "{}",
        state.message
    );

    // A second job on the Job Lane is refused until the stopped job answers.
    let _ = update(&mut state, Message::ClipUrl(CLIP_URL.to_owned()));
    let _ = update(&mut state, Message::SubmitClip);
    assert!(state.message.contains("is stopping"), "{}", state.message);
    assert_eq!(state.work.job.generation, generation);

    // The real command observes the stop before it starts its worker.
    let request = request_in_flight(&state);
    let result = commands::run_command(request);
    assert!(
        matches!(&result.outcome, Err(error) if error.is_cancelled),
        "a stopped fetch must report cancellation"
    );
    assert!(!marker.exists(), "a stopped command started its worker");

    deliver(&mut state, result);
    assert!(state.work.job.instruction.is_none());
    assert!(!state.work.job.is_cancel_requested);
    assert!(state.work.job.status.is_empty());
    assert!(!has_stopped_page(&state), "a stopped page was imported");
    assert!(
        state
            .message
            .contains("cancelled fetching and clipping the page"),
        "{}",
        state.message
    );

    // The acknowledged stop releases the job lane for another clip.
    submit_clip(&mut state);
    assert!(state.work.job.generation > generation);
}

#[test]
fn a_clip_past_its_commit_transition_cannot_be_cancelled() {
    let temp = tempfile::tempdir().expect("temp");
    let marker = temp.path().join("worker-ran");
    let mut state = clip_state(temp.path(), &ready_fetcher(&marker));
    state.work.dispatch = LoadDispatch::Background;
    submit_clip(&mut state);
    let request = request_in_flight(&state);
    let result = commands::run_command(request);
    assert!(
        matches!(&result.outcome, Ok(commands::CommandOutcome::Opened { .. })),
        "the ready page did not commit"
    );

    let _ = update(&mut state, Message::CancelWork);
    assert!(
        state
            .message
            .contains("cannot cancel fetching and clipping the page"),
        "{}",
        state.message
    );
    assert!(state.message.contains("has started its one commit"));
    assert!(state.work.job.instruction.is_some());
    assert!(!state.work.job.is_cancel_requested);

    // The committed result stands, and the next command is allowed.
    state.work.dispatch = LoadDispatch::Inline;
    deliver(&mut state, result);
    assert!(state.work.job.instruction.is_none());
    assert!(
        state.notes.iter().any(|note| note.title == "Stopped Page"),
        "{:?}",
        state.notes
    );
    state.new_note_title = "After the clip".to_owned();
    let _ = update(&mut state, Message::CreateNote);
    assert!(
        state
            .notes
            .iter()
            .any(|note| note.title == "After the clip")
    );
}

#[test]
fn a_running_commit_cannot_be_cancelled_and_keeps_the_lock() {
    let (_temp, mut state) = demo_state();
    state.work.dispatch = LoadDispatch::Background;
    state
        .controller
        .as_mut()
        .expect("controller")
        .set_draft("= Alpha\n\none commit\n")
        .expect("draft");
    let _ = update(&mut state, Message::Save);
    let generation = state.work.command.generation;

    let _ = update(&mut state, Message::CancelWork);
    assert!(
        state.message.contains("cannot cancel saving the draft"),
        "{}",
        state.message
    );
    assert!(
        state
            .message
            .contains("must finish before another command starts")
    );
    assert!(state.work.command.instruction.is_some());
    assert!(!state.work.command.is_cancel_requested);
    assert!(state.work.command.control.is_none());

    let _ = update(&mut state, Message::Save);
    assert!(state.message.contains("queued"), "{}", state.message);
    assert_eq!(state.work.command.generation, generation);
    assert_eq!(state.work.queued_commits(), 1);

    let subject = state
        .controller
        .as_ref()
        .map(|controller| controller.state().document);
    deliver_command(&mut state, subject);
    // The queued follow-up commit drained into the active Commit Lane slot.
    assert!(state.work.command.instruction.is_some());
    assert_eq!(state.work.queued_commits(), 0);
    deliver_command(&mut state, subject);
    assert!(state.work.command.instruction.is_none());
}

#[test]
fn a_late_result_does_not_end_a_newer_command() {
    let (_temp, mut state) = demo_state();
    state.work.dispatch = LoadDispatch::Background;
    state
        .controller
        .as_mut()
        .expect("controller")
        .set_draft("= Alpha\n\none commit\n")
        .expect("draft");
    let _ = update(&mut state, Message::Save);
    let generation = state.work.command.generation;
    let status = state.work.command.status.clone();
    let stale = commands::CommandResult {
        lane: lanes::ExecutionLane::SerializedCommit,
        generation: generation.saturating_sub(1),
        subject: None,
        label: "fetching and clipping the page",
        outcome: Err(commands::CommandFailure {
            message: "the page fetch was stopped".to_owned(),
            is_unavailable: false,
            is_cancelled: false,
            controller: None,
        }),
    };

    deliver(&mut state, stale);
    assert!(
        state.message.contains("finished after a newer command"),
        "{}",
        state.message
    );
    assert!(state.work.command.instruction.is_some());
    assert_eq!(state.work.command.generation, generation);
    assert_eq!(state.work.command.status, status);

    let subject = state
        .controller
        .as_ref()
        .map(|controller| controller.state().document);
    deliver_command(&mut state, subject);
    assert!(state.message.contains("committed"), "{}", state.message);
}

#[test]
fn cancelling_with_nothing_running_says_so() {
    let (_temp, mut state) = demo_state();
    let _ = update(&mut state, Message::CancelWork);
    assert_eq!(state.message, "nothing is running to cancel");
}
