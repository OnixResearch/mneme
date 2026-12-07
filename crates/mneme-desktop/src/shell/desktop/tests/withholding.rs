//! Content the workspace withholds, erases or supersedes leaves the window
//! with everything derived from it: the note index and listing, background
//! reads, cached panels and plugin answers.

use super::*;

/// Mark the workspace's restore pending and deliver a notes refresh, which
/// the engine refuses until the restore's suppression ledger is applied.
fn withhold_index(state: &mut State) {
    let root = state.vault.as_ref().expect("vault").root().to_path_buf();
    mneme_store::Workspace::open_restored(
        &root,
        mneme_store::WorkspaceConfig::new(
            Box::new(mneme_store::SystemClock),
            Box::new(mneme_store::NoFaults),
        ),
    )
    .expect("mark the restore pending");
    let _notes = reads::begin_read(state, reads::ReadKind::Notes, None);
    let generation = state.work.reads.generation(reads::ReadKind::Notes);
    deliver_read(state, reads::ReadKind::Notes, generation, None);
}

#[test]
fn a_withheld_index_refresh_clears_the_installed_index_and_reads_derived_from_it() {
    let (_temp, mut state) = demo_state();
    let alpha = note_document(&state, "Alpha");
    let _ = update(&mut state, Message::OpenNote(alpha));
    let installed = state.index.clone().expect("an index is installed");
    assert!(!state.notes.is_empty());
    state.work.dispatch = LoadDispatch::Background;
    // A mention scan was handed the installed index and is still running.
    let _mentions = reads::begin_read(&mut state, reads::ReadKind::Mentions, Some(alpha));
    let mentions = state.work.reads.generation(reads::ReadKind::Mentions);
    // The workspace is replaced by a restore whose suppression ledger is not
    // applied yet: the engine refuses to serve anything until it is.
    withhold_index(&mut state);
    assert!(
        state.index.is_none(),
        "a denied refresh left the old index installed"
    );
    assert!(state.notes.is_empty(), "the old listing stayed on screen");
    assert_eq!(state.notes_total, 0);
    assert!(
        state.links.is_none(),
        "links derived from the old index stayed"
    );
    assert!(state.search.is_none());
    assert!(
        state.notes_message.contains("suppression ledger"),
        "the engine's denial is shown: {}",
        state.notes_message
    );
    // The scan that was handed the old index finishes after the denial: its
    // result is stale and never reaches the screen.
    assert_ne!(
        state.work.reads.generation(reads::ReadKind::Mentions),
        mentions,
        "the read derived from the old index was not invalidated"
    );
    let result = reads::run_read(reads::ReadRequest {
        kind: reads::ReadKind::Mentions,
        generation: mentions,
        vault: state.vault.clone().expect("vault"),
        controller: state.controller.clone(),
        target: Some(alpha),
        images: Vec::new(),
        image_pixel_budget: 0,
        index: Some(installed),
        history_action: None,
    });
    let _ = update(
        &mut state,
        Message::ReadFinished {
            result: Delivery::new(result),
        },
    );
    assert!(state.index.is_none());
    assert!(state.links.is_none());
    // No later read is handed an index: a new mention scan has none to scan.
    state.work.dispatch = LoadDispatch::Inline;
    let _again = reads::begin_read(&mut state, reads::ReadKind::Mentions, Some(alpha));
    assert!(
        state.links_message.contains("unavailable"),
        "{}",
        state.links_message
    );
    assert!(state.links.is_none());
}

#[test]
fn a_refused_oversized_history_is_withheld_rather_than_kept() {
    let refused = mneme_desktop::model::UiError::Store(mneme_store::Failure::HistoryLimitExceeded);
    assert!(matches!(
        reads::NotesFailure::from(refused),
        reads::NotesFailure::Withheld(_)
    ));
}

/// A plugin whose command reads the note `note` and answers with its source
/// as the message.
fn echo_wat(note: &str) -> String {
    let prefix = "{\"message\":";
    let escaped = prefix.replace('"', "\\\"");
    let buffer = 64_usize.saturating_add(prefix.len());
    format!(
        r#"(module
          (import "mneme" "read_note" (func $read (param i32 i32 i32 i32) (result i32)))
          (import "mneme" "output" (func $output (param i32 i32) (result i32)))
          (memory (export "memory") 1)
          (data (i32.const 0) "{note}")
          (data (i32.const 64) "{escaped}")
          (data (i32.const 8192) "}}")
          (func (export "mneme_run") (result i32) (local $length i32)
            (local.set $length (call $read (i32.const 0) (i32.const {name}) (i32.const {buffer}) (i32.const 8000)))
            (if (i32.lt_s (local.get $length) (i32.const 0)) (then (return (i32.const 1))))
            (memory.copy (i32.add (i32.const {buffer}) (local.get $length)) (i32.const 8192) (i32.const 1))
            (drop (call $output (i32.const 64) (i32.add (i32.const {extra}) (local.get $length))))
            (i32.const 0)))"#,
        name = note.len(),
        extra = prefix.len().saturating_add(1),
    )
}

/// A window with the `echo` plugin granted, its settings and workspace
/// directories, and the source of the note Alpha it echoes.
fn echo_state() -> (tempfile::TempDir, tempfile::TempDir, State, String) {
    let settings = tempfile::tempdir().expect("settings");
    let (temp, _) = demo_state();
    let mut state = State::new(Config {
        workspace: temp.path().to_path_buf(),
        scope: parse_scope("project:cedar").expect("scope"),
        document: None,
        is_folder: false,
        settings: Some(settings.path().to_path_buf()),
    });
    super::workers::install_plugin(settings.path(), "echo", &echo_wat("Alpha"));
    let _ = update(&mut state, Message::Plugin(plugins::Action::Reload));
    let _ = update(
        &mut state,
        Message::Plugin(plugins::Action::Grant("echo".to_owned())),
    );
    let alpha = note_document(&state, "Alpha");
    let source = state
        .vault
        .as_ref()
        .expect("vault")
        .open_note(alpha)
        .expect("alpha")
        .state()
        .source
        .clone();
    (settings, temp, state, source)
}

#[test]
fn a_plugin_answer_read_from_a_withheld_index_never_reaches_the_screen() {
    let (_settings, _temp, mut state, source) = echo_state();
    // An answer read from the installed index shows the note's text.
    plugins::run_command_now(&mut state, "echo", "append");
    assert!(state.message.contains(&source), "{}", state.message);

    // A second call is handed the installed index; the workspace withholds
    // the index before its answer arrives.
    let late = plugins::command_answer_now(&mut state, "echo", "append")
        .expect("the command was dispatched");
    state.work.dispatch = LoadDispatch::Background;
    withhold_index(&mut state);
    assert!(state.index.is_none());
    assert!(
        state.plugins.index_seen.is_none(),
        "the plugin host kept the withheld index"
    );
    let _ = update(
        &mut state,
        Message::Plugin(plugins::Action::Answered(Box::new(late))),
    );
    assert!(
        !state.message.contains(&source),
        "a late answer showed text read from the withheld index: {}",
        state.message
    );
    assert!(state.message.contains("dropped"), "{}", state.message);
    assert!(state.plugins.pending.is_empty());
}

#[test]
fn a_plugin_call_running_after_its_index_is_withheld_reads_no_note() {
    let (_settings, _temp, mut state, source) = echo_state();
    // The call is handed the installed index; the workspace withholds the
    // index before the call reads any note.
    let dispatched = plugins::command_dispatched_now(&mut state, "echo", "append")
        .expect("the command was dispatched");
    state.work.dispatch = LoadDispatch::Background;
    withhold_index(&mut state);
    assert!(state.index.is_none());
    let late = dispatched.run();
    // The echo plugin gives up when `read_note` refuses: the host copied
    // none of Alpha's text into it.
    assert!(
        matches!(
            &late.result,
            Err(mneme_desktop::notes::workers::plugins::Stop::Silent(reason)) if reason.contains("returned 1")
        ),
        "the plugin read a note of the withheld index: {:?}",
        late.result
    );
    let _ = update(
        &mut state,
        Message::Plugin(plugins::Action::Answered(Box::new(late))),
    );
    assert!(!state.message.contains(&source), "{}", state.message);
}

#[test]
fn a_plugin_answer_shown_before_its_index_is_withheld_leaves_the_screen() {
    let (_settings, _temp, mut state, source) = echo_state();
    plugins::run_command_now(&mut state, "echo", "append");
    assert!(state.message.contains(&source), "{}", state.message);
    state.work.dispatch = LoadDispatch::Background;
    withhold_index(&mut state);
    assert!(
        !state.message.contains(&source),
        "the answer read from the withheld index stayed on screen: {}",
        state.message
    );
    assert!(state.message.contains("cleared"), "{}", state.message);
}

/// Advance the erasure generation of the shell's workspace from outside it.
fn advance_generation(state: &State) {
    let mut workspace = mneme_store::Workspace::open(
        state.vault.as_ref().expect("vault").root(),
        mneme_store::WorkspaceConfig::new(
            Box::new(mneme_store::SystemClock),
            Box::new(mneme_store::NoFaults),
        ),
    )
    .expect("workspace");
    workspace.advance_eligibility_barrier().expect("barrier");
}

/// Open Alpha, commit a phrase and leave a search and a recall response for it
/// on screen.
fn state_with_cached_phrase() -> (tempfile::TempDir, State) {
    let (temp, mut state) = demo_state();
    let alpha = note_document(&state, "Alpha");
    let _ = update(&mut state, Message::OpenNote(alpha));
    state
        .controller
        .as_mut()
        .expect("controller")
        .set_draft("= Alpha\n\nsecret phrase\n")
        .expect("draft");
    let _ = update(&mut state, Message::Save);
    state.note_filter = "secret phrase".to_owned();
    let _ = update(&mut state, Message::SearchNotes);
    assert!(
        state
            .search
            .as_ref()
            .is_some_and(|search| !search.hits.is_empty()),
        "the search control case must find the snippet first"
    );
    (temp, state)
}

#[test]
fn a_command_that_crosses_an_erasure_generation_clears_cached_content() {
    // DesktopAudit-1: the periodic poll is not the only way the shell learns
    // of a new generation. A command that runs after the change returns a
    // controller at the new generation, and the poll then sees no difference.
    let (_temp, mut state) = state_with_cached_phrase();
    let before = state
        .controller
        .as_ref()
        .expect("controller")
        .state()
        .generation;
    let draft = "= Alpha\n\nsecret phrase\n\nmore\n";
    state
        .controller
        .as_mut()
        .expect("controller")
        .set_draft(draft)
        .expect("pre-barrier draft");
    state.editor = iced::widget::text_editor::Content::with_text(draft);
    advance_generation(&state);
    let mut stale_controller = state.controller.as_ref().expect("controller").clone();
    assert!(matches!(
        stale_controller.set_draft("= Alpha\n\npost-barrier edit\n"),
        Err(mneme_desktop::model::UiError::Store(
            mneme_store::Failure::BarrierAdvanced { pinned, current }
        )) if pinned == before && current == before.saturating_add(1)
    ));
    let _ = update(&mut state, Message::Save);
    // The model refuses the save, reloads the document at the new generation
    // and keeps the draft.
    assert!(
        state.message.contains("generation changed"),
        "{}",
        state.message
    );
    let generation = state
        .controller
        .as_ref()
        .expect("controller")
        .state()
        .generation;
    assert_ne!(
        generation, before,
        "the control case must cross a generation"
    );
    assert!(
        state.search.is_none(),
        "search snippets survived a command across an erasure generation"
    );
    assert!(
        state.search_message.contains("cleared"),
        "{}",
        state.search_message
    );
    assert!(
        state
            .links
            .as_ref()
            .is_some_and(|links| links.metadata.generation == generation),
        "links must be rebuilt at the current generation"
    );
    assert_eq!(
        state.editor.text(),
        draft,
        "the unsaved draft left the editor"
    );
}

#[test]
fn opening_a_note_across_an_erasure_generation_clears_recall_responses() {
    // A note load replaces every pane except the recall responses, which are
    // not tied to the open note.
    let (_temp, mut state) = state_with_cached_phrase();
    state.recall_message = "1 response".to_owned();
    let beta = note_document(&state, "Beta");
    let _ = update(&mut state, Message::OpenNote(beta));
    assert_eq!(
        state.recall_message, "1 response",
        "a note load within one generation must keep recall responses"
    );
    advance_generation(&state);
    let alpha = note_document(&state, "Alpha");
    let _ = update(&mut state, Message::OpenNote(alpha));
    assert!(
        state.recall_message.contains("cleared"),
        "{}",
        state.recall_message
    );
    assert!(state.search.is_none());
}

#[test]
fn an_index_read_in_flight_does_not_repopulate_after_an_erasure_generation_change() {
    // DesktopAudit-1: content read before the generation changed must not
    // come back on screen after the caches were cleared. The note index holds
    // committed source text, and search and links are derived from it.
    let (_temp, mut state) = demo_state();
    let alpha = note_document(&state, "Alpha");
    let _ = update(&mut state, Message::OpenNote(alpha));
    state
        .controller
        .as_mut()
        .expect("controller")
        .set_draft("= Alpha\n\nsecret phrase\n")
        .expect("draft");
    let _ = update(&mut state, Message::Save);
    state.work.dispatch = LoadDispatch::Background;
    let _index = reads::begin_read(&mut state, reads::ReadKind::Notes, None);
    let index_generation = state.work.reads.generation(reads::ReadKind::Notes);
    let mut workspace = mneme_store::Workspace::open(
        state.vault.as_ref().expect("vault").root(),
        mneme_store::WorkspaceConfig::new(
            Box::new(mneme_store::SystemClock),
            Box::new(mneme_store::NoFaults),
        ),
    )
    .expect("workspace");
    workspace.advance_eligibility_barrier().expect("barrier");
    let _revalidate = update(&mut state, Message::Revalidate);
    let metadata_generation = state.work.reads.generation(reads::ReadKind::Metadata);
    deliver_read(
        &mut state,
        reads::ReadKind::Metadata,
        metadata_generation,
        None,
    );
    assert!(
        state.index.is_none(),
        "the generation change kept the index of the older generation"
    );
    deliver_read(&mut state, reads::ReadKind::Notes, index_generation, None);
    assert!(
        state.index.is_none(),
        "an index read that started before the generation change was installed"
    );
    state.note_filter = "secret phrase".to_owned();
    let _search = update(&mut state, Message::SearchNotes);
    assert!(state.search.is_none(), "search ran over a superseded index");
    assert!(
        state.search_message.contains("index is still loading"),
        "{}",
        state.search_message
    );
}

/// Forget one note's retained source through the retention engine.
fn forget_document(root: &std::path::Path, document: mneme_core::RecordId) {
    let mut workspace = mneme_store::Workspace::open(
        root,
        mneme_store::WorkspaceConfig::new(
            Box::new(mneme_store::SystemClock),
            Box::new(mneme_store::NoFaults),
        ),
    )
    .expect("workspace");
    let source = mneme_doc::Documents::new(&mut workspace)
        .document(document)
        .expect("document")
        .source
        .source;
    let base = workspace.current_revision().expect("base");
    mneme_retention::Engine::new(&mut workspace)
        .execute(mneme_retention::Request {
            actor: "ui-test".to_owned(),
            scope: parse_scope("project:cedar").expect("scope"),
            base_revision: base,
            idempotency_key: "forget-alpha".to_owned(),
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

/// Prepare a note whose committed source holds a unique phrase.
fn erased_phrase_state(is_background: bool) -> (tempfile::TempDir, State, String) {
    let (temp, mut state) = demo_state();
    let phrase = "zz-erased-phrase-zz".to_owned();
    let body = format!("= Alpha\n\n{phrase}\n");
    state
        .controller
        .as_mut()
        .expect("controller")
        .set_draft(body.as_str())
        .expect("draft");
    let _ = update(&mut state, Message::Save);
    let root = state.vault.as_ref().expect("vault").root().to_path_buf();
    forget_document(&root, note_document(&state, "Alpha"));
    state.work.dispatch = if is_background {
        LoadDispatch::Background
    } else {
        LoadDispatch::Inline
    };
    (temp, state, phrase)
}

#[test]
fn erased_open_note_leaves_the_screen_inline() {
    let (_temp, mut state, phrase) = erased_phrase_state(false);
    let _ = update(&mut state, Message::Revalidate);
    let controller = state.controller.as_ref().expect("controller");
    assert!(controller.state().unavailable.is_some());
    assert!(
        !state.editor.text().contains(&phrase),
        "{}",
        state.editor.text()
    );
    assert!(!controller.state().source.contains(&phrase));
    assert!(
        !controller
            .state()
            .cached_snippets
            .iter()
            .any(|snippet| snippet.contains(&phrase))
    );
    assert!(!format!("{:?}", state.preview).contains(&phrase));
    assert!(!format!("{:?}", state.links).contains(&phrase));
    assert!(!format!("{:?}", state.search).contains(&phrase));
}

#[test]
fn erased_open_note_leaves_the_screen_in_the_background() {
    let (_temp, mut state, phrase) = erased_phrase_state(true);
    let _read = update(&mut state, Message::Revalidate);
    let generation = state.work.reads.generation(reads::ReadKind::Metadata);
    deliver_read(&mut state, reads::ReadKind::Metadata, generation, None);
    let subject = state
        .controller
        .as_ref()
        .map(|controller| controller.state().document);
    deliver_command(&mut state, subject);
    let controller = state.controller.as_ref().expect("controller");
    assert!(controller.state().unavailable.is_some());
    assert!(
        !state.editor.text().contains(&phrase),
        "{}",
        state.editor.text()
    );
    assert!(!controller.state().source.contains(&phrase));
}
