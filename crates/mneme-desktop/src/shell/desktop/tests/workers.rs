//! Worker-backed features: the note assistant's shell dispatch and proposal
//! editing, the web clipper's configuration handling, and plugins: grants,
//! palette commands and the edits that wait in the Inbox.

use super::*;

#[test]
fn opening_without_profile_shows_actionable_configuration_help() {
    let mut state = State::initial();
    let _ = update(&mut state, Message::AssistantOpen);
    assert_eq!(state.context_tab, ContextTab::Assistant);
    assert!(state.assistant.message.contains("note-assistant.json"));
    assert!(state.assistant.message.contains("mneme-note-assistant-v1"));
    assert!(state.assistant.message.contains("max_wall_time_ms"));
    assert!(state.assistant.active.is_none());
    assert!(state.assistant.output.is_none());
}

#[test]
fn escape_cancels_the_active_worker() {
    let mut state = State::initial();
    let control = mneme_recall::inference::InvocationControl::new();
    state.assistant.active = Some(AssistantRun {
        id: 1,
        control: control.clone(),
    });

    let _ = update(&mut state, Message::Escape);

    assert!(control.is_cancelled());
    assert_eq!(state.assistant.message, "cancellation requested");
}

#[test]
fn insertion_is_one_undoable_unsaved_proposal_edit() {
    let (_temp, mut state) = model_state();
    let document = state
        .controller
        .as_ref()
        .expect("open note")
        .state()
        .document;
    let original = state.editor.text();
    let revision = state
        .controller
        .as_ref()
        .expect("open note")
        .state()
        .revision;
    state.assistant.output = Some(mneme_desktop::notes::workers::assistant::Output::Proposal {
        kind: mneme_desktop::notes::workers::assistant::ProposalKind::Draft,
        text: "A proposed ending.".to_owned(),
        sources: vec![mneme_desktop::notes::workers::assistant::Source {
            document,
            title: "Cedar Notes".to_owned(),
            marker: "selection".to_owned(),
            is_cited: true,
        }],
    });

    let _ = update(&mut state, Message::AssistantInsert);
    let inserted = state.editor.text();
    assert!(inserted.contains("A proposed ending."), "{inserted:?}");
    assert_ne!(inserted, original);
    let controller = state.controller.as_ref().expect("open note");
    assert_eq!(controller.state().revision, revision);
    assert_eq!(controller.draft_source(), inserted);
    assert!(controller.state().source != inserted);

    let _ = update(&mut state, Message::Editor(editing::EditorMessage::Undo));
    assert_eq!(state.editor.text(), original);
    assert_eq!(
        state.controller.as_ref().expect("open note").draft_source(),
        original
    );
}

#[test]
fn discarding_a_proposal_does_not_change_the_note() {
    let (_temp, mut state) = model_state();
    let original = state.editor.text();
    state.assistant.output = Some(mneme_desktop::notes::workers::assistant::Output::Proposal {
        kind: mneme_desktop::notes::workers::assistant::ProposalKind::Summary,
        text: "A proposed summary.".to_owned(),
        sources: Vec::new(),
    });
    let _ = update(&mut state, Message::AssistantDiscard);
    assert!(state.assistant.output.is_none());
    assert_eq!(state.editor.text(), original);
}

#[test]
fn absent_worker_configuration_has_no_side_effects() {
    let mut state = State::initial();
    let _task = navigation::update(&mut state, navigation::Action::ClipUrl);
    assert!(!state.is_clip_form_open);
    assert!(state.message.contains("not configured"));
    assert!(state.work.command.instruction.is_none());
}

/// A plugin that reads the note \`note\` and proposes its source with one more
/// line, or answers "refused" when the read is refused.
fn reader_wat(note: &str) -> String {
    let prefix = format!("{{\"edits\":[{{\"note\":\"{note}\",\"text\":");
    let escaped = prefix.replace('"', "\\\"");
    let buffer = 64_usize.saturating_add(prefix.len());
    format!(
        r#"(module
          (import "mneme" "read_note" (func $read (param i32 i32 i32 i32) (result i32)))
          (import "mneme" "output" (func $output (param i32 i32) (result i32)))
          (memory (export "memory") 1)
          (data (i32.const 0) "{note}")
          (data (i32.const 16) "{{\"message\":\"refused\"}}")
          (data (i32.const 64) "{escaped}")
          (data (i32.const 8192) "\\n- added by a plugin\"}}]}}")
          (func (export "mneme_run") (result i32) (local $length i32)
            (local.set $length (call $read (i32.const 0) (i32.const {name}) (i32.const {buffer}) (i32.const 8000)))
            (if (i32.lt_s (local.get $length) (i32.const 0))
              (then (drop (call $output (i32.const 16) (i32.const 21))) (return (i32.const 0))))
            (memory.copy (i32.add (i32.const {last}) (local.get $length)) (i32.const 8192) (i32.const 25))
            (drop (call $output (i32.const 64) (i32.add (i32.const {extra}) (local.get $length))))
            (i32.const 0)))"#,
        name = note.len(),
        last = buffer.saturating_sub(1),
        extra = prefix.len().saturating_add(24),
    )
}

pub(super) fn install_plugin(settings: &std::path::Path, name: &str, wat: &str) {
    let directory = mneme_desktop::notes::workers::plugins::directory(settings).join(name);
    std::fs::create_dir_all(&directory).expect("plugin directory");
    let manifest = format!(
        r#"{{"format": "mneme.plugin", "name": "{name}", "title": "Appender", "version": "1.0", "abi": 1,
            "capabilities": ["notes.read", "proposals.write", "palette.command"],
            "commands": [{{"id": "append", "title": "Append a line"}}]}}"#
    );
    std::fs::write(
        directory.join(mneme_desktop::notes::workers::plugins::MANIFEST_FILE),
        manifest,
    )
    .expect("manifest");
    std::fs::write(
        directory.join(mneme_desktop::notes::workers::plugins::MODULE_FILE),
        wat::parse_str(wat).expect("wat"),
    )
    .expect("module");
}

fn palette_has(state: &State, label: &str) -> bool {
    plugins::palette(state)
        .iter()
        .any(|(entry, _)| entry == label)
}

#[test]
fn a_plugin_edit_waits_in_the_inbox_until_accepted_and_changed_code_asks_again() {
    let settings = tempfile::tempdir().expect("settings");
    let (temp, _) = demo_state();
    let mut state = State::new(Config {
        workspace: temp.path().to_path_buf(),
        scope: parse_scope("project:cedar").expect("scope"),
        document: None,
        is_folder: false,
        settings: Some(settings.path().to_path_buf()),
    });
    install_plugin(settings.path(), "appender", &reader_wat("Alpha"));
    let _ = update(&mut state, Message::Plugin(plugins::Action::Reload));
    assert!(
        !palette_has(&state, "Appender: Append a line"),
        "ungranted commands stay out of the palette"
    );
    plugins::run_command_now(&mut state, "appender", "append");
    assert!(
        state.message.contains("the reader has not granted it"),
        "{}",
        state.message
    );

    let _ = update(
        &mut state,
        Message::Plugin(plugins::Action::Grant("appender".to_owned())),
    );
    assert!(palette_has(&state, "Appender: Append a line"));
    let alpha = note_document(&state, "Alpha");
    let vault = state.vault.clone().expect("vault");
    let before = vault
        .open_note(alpha)
        .expect("alpha")
        .state()
        .source
        .clone();
    plugins::run_command_now(&mut state, "appender", "append");
    assert_eq!(state.plugins.pending.len(), 1, "{}", state.message);
    assert_eq!(
        vault.open_note(alpha).expect("alpha").state().source,
        before,
        "a proposed edit commits nothing"
    );
    let kept =
        mneme_desktop::notes::prefs::Store::open(settings.path(), temp.path()).expect("settings");
    assert_eq!(
        mneme_desktop::notes::workers::plugins::pending(&kept).len(),
        1,
        "the edit waits across restarts"
    );

    let _ = update(&mut state, Message::Plugin(plugins::Action::Accept(0)));
    if state.work.command.instruction.is_some() {
        deliver_command(&mut state, None);
    }
    let generation = state.work.reads.generation(reads::ReadKind::Notes);
    deliver_read(&mut state, reads::ReadKind::Notes, generation, None);
    assert_eq!(
        vault.open_note(alpha).expect("alpha").state().source,
        format!("{before}\n- added by a plugin")
    );
    assert!(
        state.plugins.pending.is_empty(),
        "an accepted edit leaves the Inbox"
    );

    install_plugin(settings.path(), "appender", &reader_wat("Beta"));
    let _ = update(&mut state, Message::Plugin(plugins::Action::Reload));
    assert!(
        !palette_has(&state, "Appender: Append a line"),
        "changed code loses its grant"
    );
    plugins::run_command_now(&mut state, "appender", "append");
    assert!(
        state.message.contains("its code changed"),
        "{}",
        state.message
    );
}

#[test]
fn a_picked_file_that_is_not_text_is_left_out_and_named() {
    let folder = tempfile::tempdir().expect("folder");
    let text = folder.path().join("seeds.csv");
    let binary = folder.path().join("photo.bin");
    std::fs::write(&text, "Beans,9\n").expect("text file");
    std::fs::write(&binary, [0xff_u8, 0xfe, 0x00]).expect("binary file");
    let (files, omitted) = plugins::picked(&[text, binary]);
    assert_eq!(
        files,
        vec![("seeds.csv".to_owned(), "Beans,9\n".to_owned())],
        "the plugin gets the file's name and text, not its path"
    );
    assert_eq!(omitted, vec!["photo.bin: not UTF-8 text".to_owned()]);
}
