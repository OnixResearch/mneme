use super::*;

const AFF: &str = include_str!("../../../mneme-notes/tests/fixtures/synthetic.aff");
const DIC: &str = include_str!("../../../mneme-notes/tests/fixtures/synthetic.dic");

fn synthetic() -> mneme_notes::editing::Dictionary {
    mneme_notes::editing::Dictionary::parse_hunspell(AFF, DIC).expect("synthetic dictionary")
}

#[test]
fn counted_motion_line_delete_and_insert_escape_update_the_source() {
    let mut state = State::initial();
    state.editing.writing = editing::Writing::Source;
    state.editing.vim = mneme_notes::editing::VimState::disabled().enable();
    state.editor = iced::widget::text_editor::Content::with_text("one\ntwo\nthree");
    for character in ['3', 'j'] {
        let _ = update(
            &mut state,
            Message::Editor(editing::EditorMessage::VimKey(
                mneme_notes::editing::VimKey::Character(character),
            )),
        );
    }
    assert_eq!(state.editor.cursor().position.line, 2);
    for character in ['d', 'd'] {
        let _ = update(
            &mut state,
            Message::Editor(editing::EditorMessage::VimKey(
                mneme_notes::editing::VimKey::Character(character),
            )),
        );
    }
    assert_eq!(state.editor.text(), "one\ntwo");
    let _ = update(
        &mut state,
        Message::Editor(editing::EditorMessage::VimKey(
            mneme_notes::editing::VimKey::Character('i'),
        )),
    );
    assert_eq!(
        state.editing.vim.mode(),
        mneme_notes::editing::VimMode::Insert
    );
    let _ = update(
        &mut state,
        Message::Editor(editing::EditorMessage::VimKey(
            mneme_notes::editing::VimKey::Escape,
        )),
    );
    assert_eq!(
        state.editing.vim.mode(),
        mneme_notes::editing::VimMode::Normal
    );
}

#[test]
fn misspelling_palette_correction_edits_only_the_captured_word() {
    let mut state = State::initial();
    state.dictionary = Some(std::sync::Arc::new(synthetic()));
    state.spelling.is_enabled = true;
    state.editor = iced::widget::text_editor::Content::with_text(
        "hello wurld [[wurld]] https://wurld.example `wurld`",
    );
    state.editor.move_to(iced::widget::text_editor::Cursor {
        position: iced::widget::text_editor::Position { line: 0, column: 8 },
        selection: None,
    });
    let target = editing::spelling_target_at_caret(&state).expect("word under caret");
    assert_eq!(target.word, "wurld");
    let correction = navigation::commands(&state)
        .into_iter()
        .find_map(|command| {
            let Message::Editor(editing::EditorMessage::ReplaceSpelling {
                target,
                replacement,
            }) = command.message
            else {
                return None;
            };
            (replacement == "world").then_some((target, replacement))
        })
        .expect("offered correction");
    let _ = update(
        &mut state,
        Message::Editor(editing::EditorMessage::ReplaceSpelling {
            target: correction.0,
            replacement: correction.1,
        }),
    );
    assert_eq!(
        state.editor.text(),
        "hello world [[wurld]] https://wurld.example `wurld`"
    );
}

#[test]
fn spelling_and_window_choices_reload_from_separate_settings_sections() {
    let configuration = tempfile::tempdir().expect("configuration");
    let vault_root = tempfile::tempdir().expect("vault root");
    let mut state = State::initial();
    state.dictionary = Some(std::sync::Arc::new(synthetic()));
    state.window_prefs = Some(
        mneme_desktop::notes::prefs::Store::window(configuration.path()).expect("window store"),
    );
    state.prefs = Some(
        mneme_desktop::notes::prefs::Store::open(configuration.path(), vault_root.path())
            .expect("vault store"),
    );
    let _ = update(
        &mut state,
        Message::Editor(editing::EditorMessage::ToggleVim),
    );
    let _ = update(
        &mut state,
        Message::Editor(editing::EditorMessage::ToggleSpellcheck),
    );
    state.editor = iced::widget::text_editor::Content::with_text("MnemeWord");
    state.editor.move_to(iced::widget::text_editor::Cursor {
        position: iced::widget::text_editor::Position { line: 0, column: 4 },
        selection: None,
    });
    let target = editing::spelling_target_at_caret(&state).expect("user word candidate");
    let _ = update(
        &mut state,
        Message::Editor(editing::EditorMessage::AddDictionaryWord(target)),
    );
    state
        .window_prefs
        .as_mut()
        .expect("window store")
        .put(
            "shortcuts",
            &std::collections::BTreeMap::from([("open_palette".to_owned(), "Alt+Q".to_owned())]),
        )
        .expect("save shortcut");

    let mut reopened = State::initial();
    reopened.dictionary = state.dictionary.clone();
    recall_window(&mut reopened, configuration.path());
    reopened.prefs = Some(
        mneme_desktop::notes::prefs::Store::open(configuration.path(), vault_root.path())
            .expect("reopened vault store"),
    );
    recall_spelling(&mut reopened);
    assert!(reopened.editing.vim.is_enabled());
    assert!(reopened.spelling.is_enabled);
    assert_eq!(reopened.spelling.words, ["MnemeWord"]);
    assert_eq!(reopened.keymap.chords_for("open_palette"), ["Alt+Q"]);
}

#[test]
fn unavailable_dictionary_keeps_spellchecking_disabled_after_reopening() {
    let configuration = tempfile::tempdir().expect("configuration");
    let vault_root = tempfile::tempdir().expect("vault root");
    let mut store =
        mneme_desktop::notes::prefs::Store::open(configuration.path(), vault_root.path())
            .expect("vault store");
    store
        .put(
            "spelling",
            &mneme_desktop::notes::prefs::Spelling {
                is_enabled: true,
                words: vec!["localword".to_owned()],
            },
        )
        .expect("write setting");
    let mut state = State::initial();
    state.dictionary = None;
    state.prefs = Some(store);
    let _ = recall_spelling(&mut state);
    assert!(!state.spelling.is_enabled);
    let reopened =
        mneme_desktop::notes::prefs::Store::open(configuration.path(), vault_root.path())
            .expect("reopened store");
    let spelling = reopened
        .section::<mneme_desktop::notes::prefs::Spelling>("spelling")
        .expect("saved disabled setting");
    assert!(!spelling.is_enabled);
    assert_eq!(spelling.words, ["localword"]);
}
