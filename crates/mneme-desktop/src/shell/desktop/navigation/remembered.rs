//! What the window and each vault remember between runs: zoom, theme,
//! sidebar, daily-note, spelling and assistant settings.

use super::*;

/// Apply the zoom, theme and sidebar the window settings remember; a damaged
/// settings file leaves the defaults and is reported once the vault opens.
pub(in crate::shell::desktop) fn recall_window(state: &mut State, directory: &std::path::Path) {
    match mneme_desktop::notes::prefs::Store::window(directory) {
        Ok(store) => {
            if let Some(remembered) = store.section::<Remembered>(WINDOW_SECTION) {
                if let Some(zoom) = mneme_desktop::design::Zoom::of_percent(remembered.zoom_percent)
                {
                    state.zoom = zoom;
                }
                state.dark = remembered.is_dark;
                state.navigation.sidebar = if remembered.sidebar == "folders" {
                    navigation::SidebarMode::Folders
                } else {
                    navigation::SidebarMode::List
                };
            }
            let shortcuts =
                store.section::<std::collections::BTreeMap<String, String>>("shortcuts");
            let (keymap, diagnostics) = mneme_desktop::keys::Keymap::resolve(
                mneme_desktop::keys::DEFAULT_SHORTCUTS,
                shortcuts.as_ref(),
            );
            state.keymap = keymap;
            state.keymap_problem = diagnostics.join("; ");
            let vim = store
                .section::<mneme_desktop::notes::prefs::Vim>("vim")
                .unwrap_or_default();
            state.editing.vim = if vim.is_enabled {
                state.editing.vim.enable()
            } else {
                state.editing.vim.disable()
            };
            state.window_prefs = Some(store);
        }
        Err(error) => {
            state.window_problem = Some(format!("{error}; the window starts with its defaults"));
        }
    }
}

/// Load the opt-in worker profile without making a missing file an error.
pub(in crate::shell::desktop) fn load_assistant_settings(
    state: &mut State,
    directory: Option<&std::path::Path>,
) {
    match mneme_desktop::notes::workers::assistant::Settings::load(directory) {
        Ok(settings) => state.assistant_settings = settings,
        Err(error) => state.assistant_config_problem = Some(error),
    }
}

/// Write the zoom, theme and sidebar to the window settings, when there are
/// any; a failed write is reported and the window keeps working.
pub(in crate::shell::desktop) fn remember_window(state: &mut State) {
    let remembered = Remembered {
        zoom_percent: state.zoom.percent(),
        is_dark: state.dark,
        sidebar: match state.navigation.sidebar {
            // Search results are not kept between runs, so a window left in
            // search mode reopens on the note list.
            navigation::SidebarMode::List | navigation::SidebarMode::Search => "list",
            navigation::SidebarMode::Folders => "folders",
        }
        .to_owned(),
    };
    let Some(store) = state.window_prefs.as_mut() else {
        return;
    };
    let result = store.put(WINDOW_SECTION, &remembered).and_then(|()| {
        store.put(
            "vim",
            &mneme_desktop::notes::prefs::Vim {
                is_enabled: state.editing.vim.is_enabled(),
            },
        )
    });
    if let Err(error) = result {
        state.message = format!("window settings not saved: {error}");
    }
}

/// The window's theme: the vault's theme file's palette for the mode, or
/// Mneme's own.
pub(in crate::shell::desktop) fn window_theme(state: &State) -> iced::Theme {
    let mode = if state.dark {
        mneme_desktop::design::ThemeMode::Dark
    } else {
        mneme_desktop::design::ThemeMode::Light
    };
    match state.custom_theme.as_ref() {
        Some(palettes) => palettes.theme(mode),
        None => mneme_desktop::design::theme(mode),
    }
}

/// List the theme files in the configuration directory's `themes` folder,
/// by name, for the palette.
pub(in crate::shell::desktop) fn scan_themes(state: &mut State) {
    let found = state
        .settings_dir
        .as_ref()
        .and_then(|directory| std::fs::read_dir(directory.join("themes")).ok())
        .map(|entries| {
            let mut names: Vec<String> = entries
                .filter_map(Result::ok)
                .filter_map(|entry| {
                    let path = entry.path();
                    let is_theme = path
                        .extension()
                        .is_some_and(|extension| extension == "json");
                    is_theme
                        .then(|| path.file_stem()?.to_str().map(str::to_owned))
                        .flatten()
                })
                .take(THEME_LIMIT)
                .collect();
            names.sort();
            names
        });
    state.themes_found = found.unwrap_or_default();
}

/// Read and check the theme file `name` from the configuration directory.
pub(in crate::shell::desktop) fn load_theme(
    state: &State,
    name: &str,
) -> Result<mneme_desktop::design::Palettes, String> {
    if name.is_empty() || name.contains(['/', '\\']) || name.starts_with('.') {
        return Err(format!("{name:?} is not a theme file name"));
    }
    let directory = state
        .settings_dir
        .as_ref()
        .ok_or_else(|| "there is no configuration directory for theme files".to_owned())?;
    let path = directory.join("themes").join(format!("{name}.json"));
    let text = std::fs::read_to_string(&path)
        .map_err(|error| format!("theme {}: {error}", path.display()))?;
    mneme_desktop::design::Palettes::parse(&text)
        .map_err(|error| format!("theme {name} refused: {error}"))
}

/// Use the theme file `name`, or Mneme's own theme, for this vault, and keep
/// the choice in the vault's settings. A refused file leaves the theme as it
/// was.
pub(in crate::shell::desktop) fn use_theme(
    state: &mut State,
    name: Option<String>,
) -> iced::Task<Message> {
    let chosen = match name {
        Some(name) => match load_theme(state, &name) {
            Ok(palettes) => {
                state.custom_theme = Some(palettes);
                state.message = format!("using the theme {name}");
                Some(ChosenTheme { name })
            }
            Err(error) => {
                state.message = error;
                return iced::Task::none();
            }
        },
        None => {
            state.custom_theme = None;
            state.message = "using Mneme's theme".to_owned();
            None
        }
    };
    if let Some(store) = state.prefs.as_mut()
        && let Err(error) = store.put(THEME_SECTION, &chosen)
    {
        state.message = format!("theme not kept: {error}");
    }
    iced::Task::none()
}

/// Use the theme file the vault's settings name, or return why it was not.
pub(in crate::shell::desktop) fn recall_theme(state: &mut State) -> Option<String> {
    let chosen = state
        .prefs
        .as_ref()
        .and_then(|store| store.section::<Option<ChosenTheme>>(THEME_SECTION))
        .flatten()?;
    match load_theme(state, &chosen.name) {
        Ok(palettes) => {
            state.custom_theme = Some(palettes);
            None
        }
        Err(error) => Some(format!("{error}; using Mneme's theme")),
    }
}

/// Keep the vault's settings store, and return why it, one of its sections
/// or the window's settings could not be read.
pub(in crate::shell::desktop) fn adopt_prefs(
    state: &mut State,
    prefs: Option<Result<mneme_desktop::notes::prefs::Store, String>>,
) -> Option<String> {
    state.daily_settings = mneme_desktop::notes::daily::Settings {
        folder: "journal".to_owned(),
        date_format: "YYYY-MM-DD".to_owned(),
    };
    let vault_problem = match prefs {
        Some(Ok(store)) => {
            let daily_problem = recall_daily(state, &store);
            state.property_types = store
                .section::<std::collections::BTreeMap<String, String>>("property-types")
                .unwrap_or_default()
                .into_iter()
                .filter(|(name, kind)| {
                    !name.is_empty() && navigation::parse_property_kind(kind).is_some()
                })
                .collect();
            state.bookmarks = store
                .section::<Vec<mneme_desktop::notes::pins::Target>>("bookmarks")
                .unwrap_or_default();
            state.prefs = Some(store);
            navigation::recall_graph(state);
            [daily_problem, recall_theme(state)]
                .into_iter()
                .flatten()
                .reduce(|first, second| format!("{first} · {second}"))
        }
        Some(Err(error)) => Some(format!("{error}; settings are kept for this session only")),
        None => None,
    };
    [vault_problem, state.window_problem.take()]
        .into_iter()
        .flatten()
        .reduce(|first, second| format!("{first} · {second}"))
}

/// Use the daily-note settings `store` keeps, or say why they are not used.
pub(in crate::shell::desktop) fn recall_daily(
    state: &mut State,
    store: &mneme_desktop::notes::prefs::Store,
) -> Option<String> {
    let saved = store.section::<mneme_desktop::notes::daily::Settings>("daily");
    let has_invalid = saved.as_ref().is_some_and(|settings| !settings.is_valid());
    if let Some(settings) = saved.filter(mneme_desktop::notes::daily::Settings::is_valid) {
        state.daily_settings = settings;
    }
    has_invalid.then(|| "saved daily-note settings were invalid; defaults are in use".to_owned())
}

/// Load the vault's spell setting and keep its user list bounded. Return what
/// the window should report at start: that this vault had spellcheck on but no
/// dictionary is available, or that a dictionary is present but unusable. A
/// missing dictionary alone is shown by the editor's status line only.
pub(in crate::shell::desktop) fn recall_spelling(state: &mut State) -> Option<String> {
    state.spelling = state
        .prefs
        .as_ref()
        .and_then(|store| store.section::<mneme_desktop::notes::prefs::Spelling>("spelling"))
        .unwrap_or_default();
    let mut seen = std::collections::BTreeSet::new();
    state.spelling.words = state
        .spelling
        .words
        .iter()
        .take(mneme_notes::editing::SPELLING_USER_WORD_LIMIT)
        .filter(|word| {
            !word.is_empty()
                && word.len() <= mneme_notes::editing::SPELLING_WORD_BYTES
                && word.chars().all(|character| {
                    character.is_alphanumeric() || matches!(character, '\'' | '’' | '-')
                })
                && seen.insert(word.to_lowercase())
        })
        .cloned()
        .collect();
    state.spelling_words = std::sync::Arc::new(state.spelling.words.clone());
    if state.spelling.is_enabled && state.dictionary.is_none() {
        state.spelling.is_enabled = false;
        let save_error = state
            .prefs
            .as_mut()
            .and_then(|store| store.put("spelling", &state.spelling).err());
        return Some(save_error.map_or_else(
            || "spellcheck unavailable: no Hunspell dictionary found; it remains off".to_owned(),
            |error| format!("spellcheck unavailable: {error}; it remains off for this session"),
        ));
    }
    state.dictionary_problem.clone()
}
