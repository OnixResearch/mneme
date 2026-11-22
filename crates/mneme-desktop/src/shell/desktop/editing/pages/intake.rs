//! Intake/export use the common admission and exact-original read, not previews.

use super::*;

const MAX_QUEUED_IMPORTS: usize = 32;

#[derive(Debug)]
pub(super) enum Input {
    File(std::path::PathBuf),
    Clipboard(Vec<u8>),
}

pub(super) fn update(state: &mut State, event: Event) -> iced::Task<Message> {
    match event {
        Event::ImportPath(path) => {
            state.pages.import_path = path;
            iced::Task::none()
        }
        Event::Import => enqueue(state, Input::File(state.pages.import_path.trim().into())),
        Event::Paste => {
            let lifetime = state.pages.lifetime;
            iced::Task::perform(
                async { mneme_desktop::notes::intake::transfer::read_clipboard() },
                move |outcome| {
                    Message::Pages(Event::Clipboard {
                        lifetime,
                        outcome: Delivery::new(outcome),
                    })
                },
            )
        }
        Event::Clipboard { lifetime, outcome } if lifetime == state.pages.lifetime => {
            clipboard(state, &outcome)
        }
        Event::Imported {
            generation,
            outcome,
        } => imported(state, generation, &outcome),
        Event::ExportPath(path) => {
            state.pages.export_path = path;
            iced::Task::none()
        }
        Event::Export(capture) => export(state, capture),
        Event::Exported {
            generation,
            outcome,
        } => {
            if generation == state.pages.export_generation {
                state.pages.message =
                    outcome.unwrap_or_else(|error| format!("Original was not exported: {error}"));
            }
            iced::Task::none()
        }
        _ => iced::Task::none(),
    }
}

pub(super) fn enqueue(state: &mut State, input: Input) -> iced::Task<Message> {
    if matches!(&input, Input::Clipboard(bytes) if bytes.len() > mneme_doc::images::MAX_ENCODED_BYTES)
    {
        state.pages.message = "Clipboard image exceeds the 8 MiB encoded-original bound; no reduced copy was retained.".to_owned();
        return iced::Task::none();
    }
    if state.pages.queue.len() >= MAX_QUEUED_IMPORTS {
        state.pages.message =
            "The page import queue is full (32); wait before adding another original.".to_owned();
        return iced::Task::none();
    }
    state.pages.queue.push_back(input);
    start(state)
}

fn start(state: &mut State) -> iced::Task<Message> {
    if state.pages.importing {
        return iced::Task::none();
    }
    let Some(vault) = state.vault.clone() else {
        state.pages.message = "Open a vault before importing handwriting.".to_owned();
        return iced::Task::none();
    };
    let Some(input) = state.pages.queue.pop_front() else {
        return iced::Task::none();
    };
    state.pages.importing = true;
    state.pages.import_generation = state.pages.import_generation.saturating_add(1);
    let generation = state.pages.import_generation;
    let renderer = state.pages.renderer.clone();
    state.pages.message = "Retaining the original and its note before recognition…".to_owned();
    iced::Task::perform(
        async move {
            let (bytes, title, name) = read(input)?;
            vault
                .import_pages(&bytes, &title, &name, renderer.as_ref())
                .map_err(|error| error.to_string())
        },
        move |outcome| {
            Message::Pages(Event::Imported {
                generation,
                outcome: Delivery::new(outcome),
            })
        },
    )
}

fn read(input: Input) -> Result<(Vec<u8>, String, String), String> {
    match input {
        Input::Clipboard(bytes) => Ok((
            bytes,
            "Pasted handwriting".to_owned(),
            "clipboard.png".to_owned(),
        )),
        Input::File(path) => {
            let name = path
                .file_name()
                .ok_or("Choose an image or PDF file, not a directory.")?
                .to_string_lossy()
                .into_owned();
            let title = path
                .file_stem()
                .ok_or("The file has no title.")?
                .to_string_lossy()
                .replace(['\r', '\n'], " ");
            let bound = mneme_desktop::model::media::pages::MAX_PAGES_ORIGINAL_BYTES;
            let metadata = std::fs::symlink_metadata(&path)
                .map_err(|error| format!("{}: {error}", path.display()))?;
            if !metadata.is_file()
                || metadata.len() > u64::try_from(bound).map_err(|error| error.to_string())?
            {
                return Err("The input must be a regular image or PDF at most 256 MiB; no reduced copy was retained.".to_owned());
            }
            let file = std::fs::File::open(&path)
                .map_err(|error| format!("{}: {error}", path.display()))?;
            let opened = file.metadata().map_err(|error| error.to_string())?;
            if !opened.is_file() || opened.len() != metadata.len() {
                return Err("The input changed while it was opened.".to_owned());
            }
            use std::io::Read as _;
            let mut bytes = Vec::with_capacity(
                usize::try_from(opened.len()).map_err(|error| error.to_string())?,
            );
            file.take(
                u64::try_from(bound)
                    .map_err(|error| error.to_string())?
                    .saturating_add(1),
            )
            .read_to_end(&mut bytes)
            .map_err(|error| error.to_string())?;
            if bytes.len() > bound {
                return Err("The input grew beyond the original-byte bound.".to_owned());
            }
            if u64::try_from(bytes.len()).map_err(|error| error.to_string())? != opened.len() {
                return Err("The input changed while it was read.".to_owned());
            }
            Ok((bytes, title, name))
        }
    }
}

fn imported(
    state: &mut State,
    generation: u64,
    outcome: &Delivery<Result<mneme_desktop::model::media::pages::Imported, String>>,
) -> iced::Task<Message> {
    if generation != state.pages.import_generation {
        return iced::Task::none();
    }
    let Some(outcome) = outcome.take() else {
        return iced::Task::none();
    };
    state.pages.importing = false;
    let open = match outcome {
        Ok(imported) => {
            state.pages.message = format!(
                "Saved {} ({} page(s)); original retained, not recognized yet.",
                imported.title, imported.page_count
            );
            state.context_tab = ContextTab::Media;
            open_note(state, imported.document)
        }
        Err(error) => {
            state.pages.message = format!("Handwriting import refused: {error}");
            iced::Task::none()
        }
    };
    iced::Task::batch([
        open,
        reads::begin_read(state, reads::ReadKind::Notes, None),
        start(state),
    ])
}

fn clipboard(
    state: &mut State,
    outcome: &Delivery<Result<Option<mneme_desktop::notes::intake::transfer::Held>, String>>,
) -> iced::Task<Message> {
    match outcome.take() {
        Some(Ok(Some(mneme_desktop::notes::intake::transfer::Held::Image(bytes)))) => {
            enqueue(state, Input::Clipboard(bytes))
        }
        Some(Ok(Some(mneme_desktop::notes::intake::transfer::Held::Files(paths)))) => {
            let tasks: Vec<_> = paths
                .into_iter()
                .map(|path| enqueue(state, Input::File(path)))
                .collect();
            iced::Task::batch(tasks)
        }
        Some(Ok(None)) => {
            state.pages.message = "The clipboard holds no image or copied files.".to_owned();
            iced::Task::none()
        }
        Some(Err(error)) => {
            state.pages.message = format!("Clipboard unavailable: {error}");
            iced::Task::none()
        }
        None => iced::Task::none(),
    }
}

fn export(state: &mut State, capture: mneme_core::SourcePin) -> iced::Task<Message> {
    let Some(vault) = state.vault.clone() else {
        return iced::Task::none();
    };
    let path = std::path::PathBuf::from(state.pages.export_path.trim());
    if path.as_os_str().is_empty() {
        state.pages.message = "Choose a new destination file for the exact original.".to_owned();
        return iced::Task::none();
    }
    state.pages.export_generation = state.pages.export_generation.saturating_add(1);
    let generation = state.pages.export_generation;
    iced::Task::perform(
        async move {
            let bytes = vault
                .page_original(capture)
                .map_err(|error| error.to_string())?;
            let mut options = std::fs::OpenOptions::new();
            options.write(true).create_new(true);
            #[cfg(unix)]
            std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
            let mut file = options.open(&path).map_err(|error| {
                format!(
                    "{}: {error}; existing files are never overwritten",
                    path.display()
                )
            })?;
            use std::io::Write as _;
            file.write_all(&bytes)
                .and_then(|()| file.sync_all())
                .map_err(|error| {
                    format!(
                        "{}: {error}; a partial export may remain at this path",
                        path.display()
                    )
                })?;
            Ok(format!(
                "Exported exact original bytes to {} (not a page render).",
                path.display()
            ))
        },
        move |outcome| {
            Message::Pages(Event::Exported {
                generation,
                outcome,
            })
        },
    )
}
