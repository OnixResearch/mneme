use std::path::{Path, PathBuf};

use android_activity::AndroidApp;
use iced::Element;
use iced::widget::{column, container, scrollable, text};
use mneme_desktop::design;
use mneme_desktop::notes::{NoteListing, Vault};

const SEEDED_NOTE: &str = "# Welcome to Mneme\n\nThis sample note is stored in the app's private folder vault.\n";
const ACTOR: &str = "android-user";
const FOLDER_NAME: &str = "vault";
const NOTE_NAME: &str = "Welcome to Mneme.md";

pub(crate) struct AppState {
    folder: PathBuf,
    listing: Option<NoteListing>,
    error: Option<String>,
}

impl AppState {
    pub(crate) fn open(android_app: &AndroidApp) -> AppState {
        match open_folder(android_app) {
            Ok((folder, listing)) => AppState {
                folder,
                listing: Some(listing),
                error: None,
            },
            Err(error) => AppState {
                folder: PathBuf::new(),
                listing: None,
                error: Some(error),
            },
        }
    }
}

fn open_folder(android_app: &AndroidApp) -> Result<(PathBuf, NoteListing), String> {
    let internal = android_app
        .internal_data_path()
        .ok_or_else(|| "Android did not provide the app-private files directory".to_owned())?;
    let folder = internal.join(FOLDER_NAME);
    std::fs::create_dir_all(&folder).map_err(|error| error.to_string())?;
    seed_note(&folder)?;
    let scope = mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "android")
        .map_err(str::to_owned)?;
    let vault = Vault::ensure_folder(&folder, ACTOR, scope).map_err(|error| error.to_string())?;
    vault
        .sync_folder(&mneme_desktop::notes::folder::Scan::empty())
        .map_err(|error| error.to_string())?;
    let listing = vault.notes().map_err(|error| error.to_string())?;
    Ok((folder, listing))
}

fn seed_note(folder: &Path) -> Result<(), String> {
    let note = folder.join(NOTE_NAME);
    if note.exists() {
        return Ok(());
    }
    std::fs::write(note, SEEDED_NOTE).map_err(|error| error.to_string())
}

pub(crate) fn view(state: &AppState) -> Element<'_, ()> {
    let mut rows = column![].spacing(design::SPACE_SM);
    if let Some(listing) = &state.listing {
        for note in &listing.notes {
            rows = rows.push(note_row(&note.title, &note.path));
        }
        if listing.notes.is_empty() {
            rows = rows.push(text("This folder has no notes yet.").size(design::TEXT_BODY));
        }
    } else if let Some(error) = &state.error {
        rows = rows.push(
            container(text(error.clone()).size(design::TEXT_BODY))
                .padding(design::SPACE_MD)
                .style(design::card),
        );
    }

    let count = state.listing.as_ref().map_or(0, |listing| listing.notes.len());
    let count_label = format!("{count} notes · folder vault");
    let location = if state.folder.as_os_str().is_empty() {
        "Vault unavailable".to_owned()
    } else {
        state.folder.display().to_string()
    };
    container(
        column![
            text("Mneme").size(design::TEXT_TITLE),
            text(count_label).size(design::TEXT_SM).style(design::muted_text),
            container(text(location).size(design::TEXT_XS).style(design::muted_text))
                .padding(design::SPACE_SM)
                .style(design::card),
            scrollable(rows).height(iced::Length::Fill),
        ]
        .spacing(design::SPACE_MD)
        .padding(design::SPACE_LG),
    )
    .width(iced::Length::Fill)
    .height(iced::Length::Fill)
    .style(design::card)
    .into()
}

fn note_row<'a>(title: &'a str, path: &'a str) -> Element<'a, ()> {
    container(
        column![
            text(title.to_owned()).size(design::TEXT_MD),
            text(path.to_owned())
                .size(design::TEXT_SM)
                .style(design::muted_text),
        ]
        .spacing(design::SPACE_XS),
    )
    .padding(design::SPACE_MD)
    .width(iced::Length::Fill)
    .style(design::card)
    .into()
}
