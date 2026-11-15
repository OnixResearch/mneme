//! Shell tests for bookmarks.

use super::*;

fn choose_palette_command(state: &mut State, label: &str) {
    let command = navigation::commands(state)
        .into_iter()
        .find(|command| command.label == label)
        .expect("palette command");
    let _ = update(state, command.message);
}

fn workspace_entries(path: &std::path::Path) -> Vec<String> {
    let mut entries: Vec<String> = std::fs::read_dir(path)
        .expect("workspace directory")
        .map(|entry| {
            entry
                .expect("workspace entry")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    entries.sort();
    entries
}

#[test]
fn note_bookmarks_persist_per_vault_without_workspace_files() {
    let (temp, initial) = demo_state();
    let document = note_document(&initial, "Alpha");
    drop(initial);
    let settings = tempfile::tempdir().expect("settings directory");
    let config = Config {
        workspace: temp.path().to_path_buf(),
        scope: parse_scope("project:cedar").expect("scope"),
        document: Some(document),
        is_folder: false,
        settings: Some(settings.path().to_path_buf()),
    };
    let mut state = State::new(config.clone());
    let before = workspace_entries(temp.path());
    choose_palette_command(&mut state, "Bookmark current note");
    let expected = vec![mneme_desktop::notes::pins::Target::document(document)];
    assert_eq!(state.bookmarks, expected);
    let store = state.prefs.as_ref().expect("vault settings");
    assert_eq!(store.section("bookmarks"), Some(expected.clone()));
    assert!(store.file().starts_with(settings.path()));
    assert!(!store.file().starts_with(temp.path()));
    assert_eq!(workspace_entries(temp.path()), before);
    drop(state);
    let restarted = State::new(config);
    assert_eq!(restarted.bookmarks, expected);
}

#[test]
fn bookmarks_without_a_store_last_only_for_the_session() {
    let (temp, initial) = demo_state();
    let document = note_document(&initial, "Alpha");
    drop(initial);
    let config = Config {
        workspace: temp.path().to_path_buf(),
        scope: parse_scope("project:cedar").expect("scope"),
        document: Some(document),
        is_folder: false,
        settings: None,
    };
    let mut state = State::new(config.clone());
    choose_palette_command(&mut state, "Bookmark current note");
    assert_eq!(state.bookmarks.len(), 1);
    assert!(state.prefs.is_none());
    let restarted = State::new(config);
    assert!(restarted.bookmarks.is_empty());
}

#[test]
fn palette_bookmarks_open_the_note_heading_and_both_search_modes() {
    let (_temp, mut state) = demo_state();
    let alpha = note_document(&state, "Alpha");
    let beta = note_document(&state, "Beta");
    choose_palette_command(&mut state, "Bookmark current note");
    let source = "= Alpha\n\n== Section\n\nBody text.\n\n== Section\n\nSecond body.\n";
    state
        .controller
        .as_mut()
        .expect("Alpha controller")
        .set_draft(source)
        .expect("draft with duplicate headings");
    state.editor = iced::widget::text_editor::Content::with_text(source);
    state.refresh_preview();
    state.editor.move_to(iced::widget::text_editor::Cursor {
        position: iced::widget::text_editor::Position { line: 8, column: 0 },
        selection: None,
    });
    assert_eq!(state.editor.cursor().position.line, 8);
    assert_eq!(
        navigation::heading_at_caret(&state)
            .map(|(heading, occurrence)| { (heading.text.as_str(), heading.level, occurrence) }),
        Some(("Section", 2, 1))
    );
    choose_palette_command(&mut state, "Bookmark heading at caret");
    assert_eq!(state.bookmarks.len(), 2);
    assert!(matches!(
        &state.bookmarks[1],
        mneme_desktop::notes::pins::Target::Heading {
            heading,
            level: 2,
            occurrence: 1,
            ..
        } if heading == "Section"
    ));
    let _ = update(&mut state, Message::OpenBookmark(1));
    assert_eq!(opened(&state), Some(alpha));
    assert_eq!(state.editor.cursor().position.line, 6);
    let _ = update(&mut state, Message::OpenNote(beta));
    let _ = update(&mut state, Message::OpenBookmark(0));
    assert_eq!(opened(&state), Some(alpha));
    assert_eq!(
        state.controller.as_ref().expect("alpha").state().title,
        "Alpha"
    );
    state.note_filter = "Beta".to_owned();
    let _ = update(&mut state, Message::SearchNotes);
    choose_palette_command(&mut state, "Bookmark current search");
    state.search = None;
    state.note_filter.clear();
    let _ = update(&mut state, Message::OpenBookmark(2));
    assert_eq!(
        state.search.as_ref().map(|search| search.query.as_str()),
        Some("Beta")
    );
    state.search = None;
    let _ = update(&mut state, Message::NoteFilter("Al".to_owned()));
    choose_palette_command(&mut state, "Bookmark current search");
    state.note_filter.clear();
    let _ = update(&mut state, Message::OpenBookmark(3));
    assert_eq!(state.note_filter, "Al");
    assert!(state.search.is_none());
}

#[test]
fn renamed_note_bookmark_uses_current_title_and_opens_stable_identity() {
    let (_temp, mut state) = demo_state();
    let alpha = note_document(&state, "Alpha");
    let beta = note_document(&state, "Beta");
    choose_palette_command(&mut state, "Bookmark current note");
    state.rename_title = "Renamed Alpha".to_owned();
    state.rename_path = "renamed-alpha.adoc".to_owned();
    let _ = update(&mut state, Message::RenameNote);
    assert_eq!(
        mneme_desktop::notes::pins::label(&state.bookmarks[0], state.index.as_deref()),
        "Renamed Alpha"
    );
    let _ = update(&mut state, Message::OpenNote(beta));
    let _ = update(&mut state, Message::OpenBookmark(0));
    assert_eq!(opened(&state), Some(alpha));
    assert_eq!(
        state
            .controller
            .as_ref()
            .expect("renamed note")
            .state()
            .title,
        "Renamed Alpha"
    );
}

#[test]
fn archived_bookmark_is_missing_and_can_still_be_removed() {
    let (_temp, mut state) = demo_state();
    let alpha = note_document(&state, "Alpha");
    let _ = update(
        &mut state,
        Message::AddBookmark(mneme_desktop::notes::pins::Target::document(alpha)),
    );
    state
        .vault
        .as_ref()
        .expect("vault")
        .archive_note(alpha)
        .expect("archive note");
    let index = state.vault.as_ref().expect("vault").index().expect("index");
    state.index = Some(std::sync::Arc::new(index));
    assert!(
        mneme_desktop::notes::pins::label(&state.bookmarks[0], state.index.as_deref())
            .starts_with("Missing note")
    );
    let _ = update(&mut state, Message::OpenBookmark(0));
    assert!(state.message.contains("missing or archived"));
    let _ = update(&mut state, Message::RemoveBookmark(0));
    assert!(state.bookmarks.is_empty());
}

#[test]
fn bookmarks_section_renders_notes_headings_and_searches() {
    let (_temp, mut state) = demo_state();
    let alpha = note_document(&state, "Alpha");
    state.bookmarks = vec![
        mneme_desktop::notes::pins::Target::document(alpha),
        mneme_desktop::notes::pins::Target::heading(alpha, "Section", 2, 0),
        mneme_desktop::notes::pins::Target::Search {
            query: "garden".to_owned(),
            mode: mneme_desktop::notes::pins::SearchMode::Content,
        },
    ];
    let mut surface = iced_widgets::headless::HeadlessSurface::new(640, 280, iced::Color::WHITE)
        .expect("headless surface");
    let capture = surface.render::<()>(
        views::bookmarks_section(&state).map(|_| ()),
        &iced::Theme::Light,
    );
    assert!(capture.rgba().iter().any(|byte| *byte != 255));
    assert_eq!(
        mneme_desktop::notes::pins::label(&state.bookmarks[0], state.index.as_deref()),
        "Alpha"
    );
    assert_eq!(
        mneme_desktop::notes::pins::label(&state.bookmarks[1], state.index.as_deref()),
        "Alpha · Section"
    );
}
