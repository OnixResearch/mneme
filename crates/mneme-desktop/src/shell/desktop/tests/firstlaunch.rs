use super::*;

fn config(temp: &tempfile::TempDir) -> Config {
    Config {
        workspace: temp.path().join("default"),
        scope: parse_scope("user:default").expect("scope"),
        document: None,
        is_folder: false,
        settings: None,
    }
}

fn folder_action(state: &mut State, action: onboarding::Action) -> iced::Task<Message> {
    update(state, Message::FolderOpen(action))
}

fn actions(task: iced::Task<Message>) -> Vec<iced_runtime::Action<Message>> {
    use iced::futures::StreamExt as _;

    iced_runtime::task::into_stream(task)
        .map(|stream| iced::futures::executor::block_on(stream.collect()))
        .unwrap_or_default()
}

fn reply(task: iced::Task<Message>) -> Message {
    actions(task)
        .into_iter()
        .find_map(|action| match action {
            iced_runtime::Action::Output(message) => Some(message),
            iced_runtime::Action::LoadFont { .. }
            | iced_runtime::Action::Widget(_)
            | iced_runtime::Action::Clipboard(_)
            | iced_runtime::Action::Window(_)
            | iced_runtime::Action::System(_)
            | iced_runtime::Action::Image(_)
            | iced_runtime::Action::Reload
            | iced_runtime::Action::Exit => None,
        })
        .expect("worker reply")
}

struct Keyboard {
    renderer: iced::Renderer,
    cache: iced_runtime::user_interface::Cache,
    effects: iced::Task<Message>,
}

impl Keyboard {
    fn new() -> Self {
        let renderer = iced::futures::executor::block_on(
            <iced::Renderer as iced::advanced::renderer::Headless>::new(
                iced_widgets::headless::embedded_font(),
                iced::Pixels(iced_widgets::headless::DEFAULT_TEXT_SIZE),
                Some(iced_widgets::headless::RENDERER_NAME),
            ),
        )
        .expect("software renderer");
        Self {
            renderer,
            cache: iced_runtime::user_interface::Cache::default(),
            effects: iced::Task::none(),
        }
    }

    fn send(&mut self, state: &mut State, events: &[iced::Event]) {
        let mut interface = iced_runtime::UserInterface::build(
            view(state),
            iced::Size::new(1100.0, 760.0),
            std::mem::take(&mut self.cache),
            &mut self.renderer,
        );
        let pending = std::mem::replace(&mut self.effects, iced::Task::none());
        for action in actions(pending) {
            assert!(
                matches!(&action, iced_runtime::Action::Widget(_)),
                "expected a widget effect, got {action:?}"
            );
            if let iced_runtime::Action::Widget(mut operation) = action {
                interface.operate(&self.renderer, operation.as_mut());
            }
        }
        let mut messages = Vec::new();
        let (_, statuses) = interface.update(
            events,
            iced::mouse::Cursor::Unavailable,
            &mut self.renderer,
            &mut iced::advanced::clipboard::Null,
            &mut messages,
        );
        assert_eq!(
            statuses.len(),
            events.len(),
            "each dispatched event must produce exactly one status"
        );
        self.cache = interface.into_cache();
        self.effects =
            iced::Task::batch(messages.into_iter().map(|message| update(state, message)));
    }

    fn named(&mut self, state: &mut State, key: iced::keyboard::key::Named) {
        self.send(
            state,
            &[iced::Event::Keyboard(key_event(
                iced::keyboard::Key::Named(key),
                iced::keyboard::Modifiers::empty(),
            ))],
        );
    }

    fn type_text(&mut self, state: &mut State, text: &str) {
        let events: Vec<_> = text
            .chars()
            .map(|character| {
                let character = character.to_string();
                let mut event = key_event(
                    iced::keyboard::Key::Character(character.as_str().into()),
                    iced::keyboard::Modifiers::empty(),
                );
                if let iced::keyboard::Event::KeyPressed { text, .. } = &mut event {
                    *text = Some(character.as_str().into());
                }
                iced::Event::Keyboard(event)
            })
            .collect();
        self.send(state, &events);
    }

    fn choose_open_folder(&mut self, state: &mut State) {
        self.send(
            state,
            &[iced::Event::Keyboard(key_event(
                iced::keyboard::Key::Character("k".into()),
                iced::keyboard::Modifiers::CTRL,
            ))],
        );
        self.type_text(state, "open existing folder");
        self.named(state, iced::keyboard::key::Named::Enter);
        assert!(state.folder_open.has_dialog());
    }
}

#[test]
fn keyboard_opens_in_place_and_drops_the_initial_vaults_late_inbox() {
    let temp = tempfile::tempdir().expect("temp");
    let config = config(&temp);
    let root = config.workspace.clone();
    let target = temp.path().join("Existing notes");
    std::fs::create_dir(&target).expect("folder");
    let note = target.join("existing.md");
    let source = b"# From the folder\n\nKeep these bytes.\n";
    std::fs::write(&note, source).expect("note");
    let hidden = target
        .canonicalize()
        .expect("canonical folder")
        .join(mneme_store::FOLDER_WORKSPACE_DIRECTORY);

    let (mut state, startup) = State::with_dispatch(
        config,
        LoadDispatch::Background,
        WorkspaceChoice::DefaultPath,
    );
    let late_inbox = reply(update(&mut state, reply(startup)));
    let default = state.vault.as_ref().expect("default vault").clone();
    let genesis = onboarding::pristine_revision(&default).expect("genesis");
    let mut keyboard = Keyboard::new();
    keyboard.choose_open_folder(&mut state);
    keyboard.type_text(&mut state, target.to_str().expect("text path"));
    keyboard.named(&mut state, iced::keyboard::key::Named::Escape);
    assert!(!state.folder_open.has_dialog());
    assert!(!hidden.exists(), "Escape did not open the target");

    keyboard.choose_open_folder(&mut state);
    keyboard.type_text(&mut state, target.to_str().expect("text path"));
    keyboard.named(&mut state, iced::keyboard::key::Named::Enter);
    let opened = reply(keyboard.effects);
    let _ = update(&mut state, opened);
    assert_eq!(state.vault.as_ref().expect("folder vault").root(), hidden);
    assert!(
        state
            .notes
            .iter()
            .any(|note| note.title == "From the folder")
    );
    assert_eq!(std::fs::read(note).expect("existing bytes"), source);
    assert!(root.join(mneme_store::LEDGER_FILE).is_file());
    assert_eq!(onboarding::pristine_revision(&default), Some(genesis));

    // The new vault's own first Inbox read has not run. The old completion
    // must not occupy that slot, even though both first reads use the same ID.
    let _ = update(&mut state, late_inbox);
    assert!(state.inbox.is_none());
    assert!(!onboarding::is_offered(&state));
}

#[test]
fn invalid_paths_leave_the_default_open_and_the_form_retryable() {
    let temp = tempfile::tempdir().expect("temp");
    let config = config(&temp);
    let root = config.workspace.clone();
    let file = temp.path().join("not a folder");
    let missing = temp.path().join("does not exist");
    std::fs::write(&file, b"ordinary file").expect("file");
    let (mut state, _) =
        State::with_dispatch(config, LoadDispatch::Inline, WorkspaceChoice::DefaultPath);
    let _ = folder_action(&mut state, onboarding::Action::Begin);
    for (path, reason) in [
        ("relative-path", "absolute directory"),
        (file.to_str().expect("text path"), "not a folder"),
        (missing.to_str().expect("text path"), "Cannot open"),
    ] {
        let _ = folder_action(&mut state, onboarding::Action::Path(path.to_owned()));
        let _ = folder_action(&mut state, onboarding::Action::Submit);
        assert!(
            matches!(&state.folder_open, onboarding::Session::Initial {
                dialog: Some(onboarding::Dialog::Entry { error, .. }),
                ..
            } if error.contains(reason)),
            "the path field should remain open with a refusal containing {reason}"
        );
        assert_eq!(state.vault.as_ref().expect("default vault").root(), root);
    }
    assert!(!missing.exists());
    assert_eq!(
        std::fs::read(file).expect("unchanged file"),
        b"ordinary file"
    );
}

#[test]
fn a_commit_and_durable_draft_after_dispatch_prevent_adoption() {
    let temp = tempfile::tempdir().expect("temp");
    let config = config(&temp);
    let root = config.workspace.clone();
    let target = temp.path().join("notes");
    std::fs::create_dir(&target).expect("folder");
    let (mut state, startup) = State::with_dispatch(
        config,
        LoadDispatch::Background,
        WorkspaceChoice::DefaultPath,
    );
    let _ = update(&mut state, reply(startup));
    let _ = folder_action(&mut state, onboarding::Action::Begin);
    let _ = folder_action(
        &mut state,
        onboarding::Action::Path(target.to_str().expect("text path").to_owned()),
    );
    let opened = reply(folder_action(&mut state, onboarding::Action::Submit));

    let other = mneme_desktop::notes::Vault::open(
        &root,
        "another-window",
        parse_scope("project:elsewhere").expect("other scope"),
    );
    let document = other
        .create_note("Not in the initial index", mneme_notes::Format::Markdown)
        .expect("commit");
    assert!(onboarding::pristine_revision(&other).is_none());
    let mut controller = other.open_note(document).expect("open committed note");
    let working_file = root.join("working/not-in-the-initial-index.md");
    let committed_bytes = std::fs::read(&working_file).expect("source");
    controller
        .set_draft("# Not yet saved\n\nKeep the session.\n")
        .expect("persist draft");
    let candidate = controller
        .available_drafts()
        .expect("inventory")
        .candidates
        .into_iter()
        .find(|candidate| {
            candidate.artifact == mneme_desktop::model::views::persistence::DraftArtifact::Final
        })
        .expect("durable draft");
    let durable_bytes = std::fs::read(candidate.path()).expect("draft bytes");

    let _ = update(&mut state, opened);
    assert_eq!(state.vault.as_ref().expect("default vault").root(), root);
    assert!(state.message.contains("--folder"), "{}", state.message);
    assert!(!onboarding::is_offered(&state));
    assert_eq!(
        std::fs::read(candidate.path()).expect("retained draft"),
        durable_bytes
    );
    assert_eq!(
        std::fs::read(working_file).expect("retained source"),
        committed_bytes
    );
}

#[test]
fn starting_a_note_or_reopening_a_default_disables_the_first_launch_choice() {
    let temp = tempfile::tempdir().expect("temp");
    let config = config(&temp);
    let (mut state, startup) = State::with_dispatch(
        config.clone(),
        LoadDispatch::Background,
        WorkspaceChoice::DefaultPath,
    );
    // Typing before the boot reply still counts as beginning work.
    let _ = update(
        &mut state,
        Message::NewNoteTitle("Keep this title".to_owned()),
    );
    let _ = update(&mut state, reply(startup));
    let _ = folder_action(&mut state, onboarding::Action::Begin);
    assert!(!state.folder_open.has_dialog());
    assert_eq!(state.new_note_title, "Keep this title");

    let (reopened, _) =
        State::with_dispatch(config, LoadDispatch::Inline, WorkspaceChoice::DefaultPath);
    assert!(
        !navigation::commands(&reopened)
            .iter()
            .any(|command| command.label == onboarding::LABEL)
    );
}
