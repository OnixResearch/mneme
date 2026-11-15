//! Spatial and structured views: canvases, richer property cells and the
//! rendered table, list, gallery and calendar layouts.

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

fn prepare_vault() -> (tempfile::TempDir, mneme_desktop::notes::Vault) {
    let (temp, _) = demo_state();
    let vault = mneme_desktop::notes::Vault::open(
        temp.path(),
        "view-test",
        parse_scope("project:cedar").expect("scope"),
    );
    (temp, vault)
}

fn save_note(
    vault: &mneme_desktop::notes::Vault,
    title: &str,
    source: &str,
) -> mneme_core::RecordId {
    let document = vault
        .create_note(title, mneme_notes::Format::Markdown)
        .expect("note");
    let mut controller = vault.open_note(document).expect("open");
    controller.set_draft(source).expect("draft");
    controller.save_draft().expect("save");
    document
}

fn open_state(
    temp: &tempfile::TempDir,
    document: mneme_core::RecordId,
    settings: Option<std::path::PathBuf>,
) -> State {
    State::new(Config {
        workspace: temp.path().to_path_buf(),
        scope: parse_scope("project:cedar").expect("scope"),
        document: Some(document),
        is_folder: false,
        settings,
    })
}

fn table_source() -> &'static str {
    "# Data\n\n```mneme-view\nlayout: table\nfrom: all\ncolumns: hours\n```\n"
}

#[test]
fn table_edit_updates_the_open_source_as_one_undo_step() {
    let (temp, vault) = prepare_vault();
    let document = save_note(
        &vault,
        "Data",
        "---\nhours: 2\n---\n# Data\n\n```mneme-view\nlayout: table\nfrom: all\ncolumns: hours\n```\n",
    );
    let mut state = open_state(&temp, document, None);
    let before = state.editor.text();
    structured(
        &mut state,
        navigation::Structured::ViewCellValue(document, "hours".to_owned(), "9".to_owned()),
    );
    structured(
        &mut state,
        navigation::Structured::CommitViewCell(document, "hours".to_owned()),
    );
    assert!(
        state.editor.text().contains("hours: 9"),
        "{}",
        state.editor.text()
    );
    let _ = update(&mut state, Message::Editor(editing::EditorMessage::Undo));
    assert_eq!(
        state.editor.text(),
        before,
        "one cell edit is one undo step"
    );
}

#[test]
fn another_note_cell_commit_refuses_a_persisted_draft() {
    let (temp, vault) = prepare_vault();
    let target = save_note(&vault, "Target", "---\nhours: 2\n---\n# Target\n");
    let table = save_note(&vault, "View", table_source());
    let mut controller = vault.open_note(target).expect("open target");
    controller
        .set_draft("---\nhours: 2\n---\n# Target\nUnsaved change.\n".to_owned())
        .expect("draft");
    let mut state = open_state(&temp, table, None);
    structured(
        &mut state,
        navigation::Structured::ViewCellValue(target, "hours".to_owned(), "9".to_owned()),
    );
    structured(
        &mut state,
        navigation::Structured::CommitViewCell(target, "hours".to_owned()),
    );
    assert!(
        state.message.contains("unsaved changes"),
        "{}",
        state.message
    );
    assert_eq!(
        vault
            .open_note(target)
            .expect("reopen target")
            .state()
            .source,
        "---\nhours: 2\n---\n# Target\n"
    );
}

#[test]
fn declared_number_type_is_kept_per_vault_and_rejects_bad_cell_text() {
    let (temp, vault) = prepare_vault();
    let document = save_note(
        &vault,
        "Data",
        "---\nhours: 2\n---\n# Data\n\n```mneme-view\nlayout: table\nfrom: all\ncolumns: hours\n```\n",
    );
    let settings = temp.path().join("settings");
    let mut state = open_state(&temp, document, Some(settings));
    structured(
        &mut state,
        navigation::Structured::CyclePropertyType("hours".to_owned()),
    );
    structured(
        &mut state,
        navigation::Structured::CyclePropertyType("hours".to_owned()),
    );
    assert_eq!(
        state.property_types.get("hours").map(String::as_str),
        Some("number")
    );
    let before = state.editor.text();
    structured(
        &mut state,
        navigation::Structured::ViewCellValue(document, "hours".to_owned(), "tomorrow".to_owned()),
    );
    structured(
        &mut state,
        navigation::Structured::CommitViewCell(document, "hours".to_owned()),
    );
    assert!(
        state.message.contains("expected a finite number"),
        "{}",
        state.message
    );
    assert_eq!(state.editor.text(), before);
    assert_eq!(
        state
            .prefs
            .as_ref()
            .and_then(|store| store
                .section::<std::collections::BTreeMap<String, String>>("property-types"))
            .and_then(|types| types.get("hours").cloned()),
        Some("number".to_owned())
    );
}

#[test]
fn gallery_calendar_and_formula_blocks_render_in_the_note() {
    let (temp, vault) = prepare_vault();
    let document = save_note(
        &vault,
        "Layouts",
        "---\nstatus: active\nhours: 2\ndue: 2026-05-10\n---\n# Layouts\n\n```mneme-view\nlayout: gallery\nfrom: all\ncover: cover\ncolumns: status\n```\n\n```mneme-view\nlayout: calendar\nfrom: all\ndate: due\nmonth: 2026-05\n```\n\n```mneme-view\nlayout: table\nfrom: all\nformula: doubled = hours * 2\ncolumns: doubled\n```\n",
    );
    let state = open_state(&temp, document, None);
    assert!(
        state
            .views
            .values()
            .filter_map(|shown| shown.as_ref().ok())
            .count()
            == 3
    );
    let mut surface = iced_widgets::headless::HeadlessSurface::new(900, 700, iced::Color::WHITE)
        .expect("headless surface");
    let capture = surface.render::<()>(
        views::rendered_parts(&state).map(|_| ()),
        &iced::Theme::Light,
    );
    assert!(capture.rgba().iter().any(|byte| *byte != 255));
}
