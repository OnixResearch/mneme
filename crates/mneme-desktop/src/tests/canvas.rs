use super::*;

fn empty_document() -> mneme_desktop::model::canvas::Document {
    mneme_desktop::model::canvas::Document {
        nodes: Vec::new(),
        edges: Vec::new(),
        extra: std::collections::BTreeMap::new(),
    }
}

#[test]
fn palette_exposes_new_and_open_actions() {
    let (_temp, state) = demo_state();
    let labels: Vec<&str> = navigation::commands(&state)
        .iter()
        .map(|command| command.label)
        .collect();
    assert!(labels.contains(&"New canvas…"));
    assert!(labels.contains(&"Open canvas…"));
}

#[test]
fn edits_are_saved_and_one_undo_restores_previous_bytes() {
    let folder = tempfile::tempdir().expect("folder vault");
    let mut state = State::new(Config {
        workspace: folder.path().to_path_buf(),
        scope: parse_scope("project:canvas").expect("scope"),
        document: None,
        is_folder: true,
        settings: None,
    });
    let _ = update(&mut state, Message::Canvas(CanvasAction::New));
    let _ = update(
        &mut state,
        Message::Canvas(CanvasAction::Path("Map.canvas".to_owned())),
    );
    let _ = update(&mut state, Message::Canvas(CanvasAction::Create));
    let _ = update(&mut state, Message::Canvas(CanvasAction::AddText));
    let editor_action = iced::widget::text_editor::Action::Edit(
        iced::widget::text_editor::Edit::Paste(std::sync::Arc::new("Edited text".to_owned())),
    );
    let _ = update(
        &mut state,
        Message::Canvas(CanvasAction::TextEdit(editor_action)),
    );
    let path = folder.path().join("Map.canvas");
    let saved =
        mneme_desktop::model::canvas::Store::read(folder.path(), "Map.canvas").expect("saved file");
    let edited = state.canvas.text.text();
    assert_eq!(saved.nodes[0].text.as_deref(), Some(edited.as_str()));
    assert!(
        path.is_file(),
        "the folder vault holds the file beside notes"
    );
    let _ = update(&mut state, Message::Canvas(CanvasAction::Undo));
    let restored =
        mneme_desktop::model::canvas::Store::read(folder.path(), "Map.canvas").expect("undo file");
    assert_eq!(restored.nodes[0].text.as_deref(), Some("New text"));
}

#[test]
fn workspace_files_stay_outside_workspace() {
    let workspace = tempfile::tempdir().expect("workspace vault");
    let settings = tempfile::tempdir().expect("settings directory");
    let mut state = State::new(Config {
        workspace: workspace.path().to_path_buf(),
        scope: parse_scope("project:canvas").expect("scope"),
        document: None,
        is_folder: false,
        settings: Some(settings.path().to_path_buf()),
    });
    let directory = state
        .canvas
        .directory
        .clone()
        .expect("settings canvas path");
    assert!(directory.starts_with(settings.path().join("canvases")));
    let _ = update(&mut state, Message::Canvas(CanvasAction::New));
    let _ = update(
        &mut state,
        Message::Canvas(CanvasAction::Path("Map.canvas".to_owned())),
    );
    let _ = update(&mut state, Message::Canvas(CanvasAction::Create));
    assert!(directory.join("Map.canvas").is_file());
    assert!(!workspace.path().join("Map.canvas").exists());
}

#[test]
fn spatial_view_draws_file_text_group_and_edge() {
    let folder = tempfile::tempdir().expect("folder vault");
    let vault = mneme_desktop::notes::Vault::ensure_folder(
        folder.path(),
        "canvas-test",
        parse_scope("project:canvas").expect("scope"),
    )
    .expect("vault");
    let document_id = vault
        .create_note("Alpha", mneme_notes::Format::Markdown)
        .expect("note");
    let state_config = Config {
        workspace: folder.path().to_path_buf(),
        scope: parse_scope("project:canvas").expect("scope"),
        document: Some(document_id),
        is_folder: true,
        settings: None,
    };
    let mut state = State::new(state_config);
    let note_path = state
        .index
        .as_ref()
        .and_then(|index| index.notes().find(|note| note.document == document_id))
        .map(|note| note.path.clone())
        .expect("note path");
    let mut document = empty_document();
    let file = document.add_file(&note_path).expect("file card");
    let text = document.add_text().expect("text card");
    let group = document.add_group().expect("group");
    document
        .connect(
            &file,
            mneme_desktop::model::canvas::Side::Right,
            &text,
            mneme_desktop::model::canvas::Side::Left,
        )
        .expect("edge");
    document
        .connect(
            &text,
            mneme_desktop::model::canvas::Side::Right,
            &group,
            mneme_desktop::model::canvas::Side::Left,
        )
        .expect("group edge");
    mneme_desktop::model::canvas::Store::create(folder.path(), "Map.canvas", &document)
        .expect("save");
    state.canvas.document = Some(document);
    state.canvas.path = "Map.canvas".to_owned();
    state.canvas.mode = CanvasMode::Drawing;
    let mut surface = iced_widgets::headless::HeadlessSurface::new(960, 640, iced::Color::WHITE)
        .expect("surface");
    let capture = surface.render::<Message>(views::canvas_pane(&state), &iced::Theme::Light);
    assert!(capture.rgba().iter().any(|byte| *byte != 255));
    assert!(!capture.blake3().is_empty());
}
