//! Shell behavior for richer property cells and rendered layouts.

use super::*;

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
