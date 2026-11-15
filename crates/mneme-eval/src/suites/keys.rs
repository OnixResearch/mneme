//! Acceptance suite for dictionary-aware spelling, Vim editing and shortcut maps.

use serde::Deserialize;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SpellExpectation {
    expanded: Vec<String>,
    misspelling: String,
    suggestions: Vec<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ProtectedExpectation {
    source: String,
    misspellings: Vec<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SequenceExpectation {
    keys: Vec<String>,
    actions: Vec<String>,
    final_mode: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct MapExpectation {
    conflicts: Vec<String>,
    retained: Vec<(String, Vec<String>)>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PersistenceExpectation {
    spelling_enabled: bool,
    words: Vec<String>,
    vim_enabled: bool,
    shortcut: (String, String),
}

fn run_case(case: &crate::cases::Case) -> Result<(), String> {
    match case.id.as_str() {
        "affixes-expand-and-suggestions-rank" => spelling_case(case),
        "protected-source-regions-are-skipped" => protected_case(case),
        "vim-sequences-produce-editor-actions" => sequence_case(case),
        "remaps-refuse-conflicts-and-retain-defaults" => map_case(case),
        "settings-survive-reopening" => persistence_case(case),
        other => Err(format!("unknown keyboard acceptance case {other}")),
    }
}

/// Exercise spelling, mode transitions, remapping and settings retention.
pub fn run(
    _root: &std::path::Path,
    fixtures: &[crate::cases::ResolvedFixture],
) -> Result<crate::summary::SuiteOutcome, crate::HarnessError> {
    super::ui::load_and_run(fixtures, "ui/keys", "keys-and-spelling", run_case)
}

fn dictionary() -> Result<mneme_notes::editing::Dictionary, String> {
    mneme_notes::editing::Dictionary::parse_hunspell(
        include_str!("../../../mneme-notes/tests/fixtures/synthetic.aff"),
        include_str!("../../../mneme-notes/tests/fixtures/synthetic.dic"),
    )
}

fn spelling_case(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: SpellExpectation = super::ui::decode(case)?;
    let dictionary = dictionary()?;
    for word in &expectation.expanded {
        if !dictionary.is_correct(word, &[]) {
            return Err(format!("Hunspell expansion omitted {word}"));
        }
    }
    let suggestions = dictionary.suggestions(&expectation.misspelling, 5);
    if suggestions != expectation.suggestions {
        return Err(format!(
            "suggestions for {:?} were {suggestions:?}",
            expectation.misspelling
        ));
    }
    Ok(())
}

fn protected_case(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: ProtectedExpectation = super::ui::decode(case)?;
    let state = mneme_notes::editing::highlight::LineState::start(mneme_notes::Format::Markdown);
    let dictionary = dictionary()?;
    let mut scanner = state;
    let mut found = Vec::with_capacity(expectation.source.len().min(8_192) / 4);
    for line in expectation.source.lines() {
        let (spans, next) = mneme_notes::editing::spellcheck_line(scanner, line, &dictionary, &[]);
        scanner = next;
        for span in spans
            .iter()
            .filter(|span| span.category == mneme_notes::editing::highlight::Category::Misspelling)
        {
            if found.len() >= 2_048 {
                return Err("protected-region fixture has too many misspellings".to_owned());
            }
            if let Some(word) = line.get(span.start..span.end) {
                found.push(word.to_owned());
            }
        }
    }
    if found != expectation.misspellings {
        return Err(format!("protected-region scan returned {found:?}"));
    }
    Ok(())
}

fn sequence_case(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: SequenceExpectation = super::ui::decode(case)?;
    let mut state = mneme_notes::editing::VimState::disabled().enable();
    let mut actions = Vec::with_capacity(expectation.keys.len());
    for key in &expectation.keys {
        let key = match key.as_str() {
            "Escape" => mneme_notes::editing::VimKey::Escape,
            value if value.chars().count() == 1 => mneme_notes::editing::VimKey::Character(
                value
                    .chars()
                    .next()
                    .ok_or_else(|| "empty Vim key".to_owned())?,
            ),
            _ => return Err(format!("unsupported Vim fixture key {key:?}")),
        };
        let (next, action) = state.process(key);
        state = next;
        actions.push(format!("{action:?}"));
    }
    let mode = match state.mode() {
        mneme_notes::editing::VimMode::Normal => "normal",
        mneme_notes::editing::VimMode::Insert => "insert",
        mneme_notes::editing::VimMode::VisualLine => "visual-line",
    };
    if actions != expectation.actions || mode != expectation.final_mode {
        return Err(format!("Vim sequence produced {actions:?} in {mode} mode"));
    }
    Ok(())
}

fn map_case(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: MapExpectation = super::ui::decode(case)?;
    let overrides = std::collections::BTreeMap::from([
        ("open_palette".to_owned(), "Alt+P".to_owned()),
        ("undo".to_owned(), "Ctrl+A".to_owned()),
        ("save".to_owned(), "Alt+Q".to_owned()),
        ("unknown".to_owned(), "Alt+Z".to_owned()),
    ]);
    let (keymap, diagnostics) = mneme_desktop::keys::Keymap::resolve(
        mneme_desktop::keys::DEFAULT_SHORTCUTS,
        Some(&overrides),
    );
    for conflict in &expectation.conflicts {
        if !diagnostics
            .iter()
            .any(|diagnostic| diagnostic.contains(conflict))
        {
            return Err(format!(
                "keymap did not report {conflict:?}: {diagnostics:?}"
            ));
        }
    }
    for (command, chords) in &expectation.retained {
        if keymap.chords_for(command) != *chords {
            return Err(format!(
                "command {command} has chords {:?}",
                keymap.chords_for(command)
            ));
        }
    }
    Ok(())
}

fn persistence_case(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: PersistenceExpectation = super::ui::decode(case)?;
    let configuration = tempfile::tempdir().map_err(|error| error.to_string())?;
    let vault_root = tempfile::tempdir().map_err(|error| error.to_string())?;
    let mut window = mneme_desktop::notes::prefs::Store::window(configuration.path())?;
    window.put(
        "vim",
        &mneme_desktop::notes::prefs::Vim {
            is_enabled: expectation.vim_enabled,
        },
    )?;
    window.put(
        "shortcuts",
        &std::collections::BTreeMap::from([expectation.shortcut.clone()]),
    )?;
    let mut vault =
        mneme_desktop::notes::prefs::Store::open(configuration.path(), vault_root.path())?;
    vault.put(
        "spelling",
        &mneme_desktop::notes::prefs::Spelling {
            is_enabled: expectation.spelling_enabled,
            words: expectation.words.clone(),
        },
    )?;
    let reopened_window = mneme_desktop::notes::prefs::Store::window(configuration.path())?;
    let reopened_vault =
        mneme_desktop::notes::prefs::Store::open(configuration.path(), vault_root.path())?;
    let vim = reopened_window
        .section::<mneme_desktop::notes::prefs::Vim>("vim")
        .ok_or_else(|| "Vim section was not retained".to_owned())?;
    let shortcuts = reopened_window
        .section::<std::collections::BTreeMap<String, String>>("shortcuts")
        .ok_or_else(|| "shortcut section was not retained".to_owned())?;
    let spelling = reopened_vault
        .section::<mneme_desktop::notes::prefs::Spelling>("spelling")
        .ok_or_else(|| "spell section was not retained".to_owned())?;
    if vim.is_enabled != expectation.vim_enabled
        || shortcuts.get(&expectation.shortcut.0) != Some(&expectation.shortcut.1)
        || spelling.is_enabled != expectation.spelling_enabled
        || spelling.words != expectation.words
    {
        return Err("reopened settings differ from the saved preferences".to_owned());
    }
    Ok(())
}
