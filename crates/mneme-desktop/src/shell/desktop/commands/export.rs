//! Cancellable background export jobs on the Long-Running Job Lane.

use super::*;

/// Open the export form for the current note or the whole scope.
pub(in crate::shell::desktop) fn open_export(
    state: &mut State,
    kind: ExportKind,
) -> iced::Task<Message> {
    if state.vault.is_none() {
        state.message = "the vault is not ready to export".to_owned();
        return iced::Task::none();
    }
    if kind != ExportKind::Site && state.controller.is_none() {
        state.message = "open a note before exporting it".to_owned();
        return iced::Task::none();
    }
    state.export_form = Some(ExportForm {
        kind,
        destination: String::new(),
        selection: String::new(),
        message: "Exports read the committed note source in this vault scope.".to_owned(),
        is_running: false,
    });
    iced::widget::operation::focus(super::super::EXPORT_DESTINATION)
}

/// Run the export on the cancellable Long-Running Job Lane after form submission.
pub(in crate::shell::desktop) fn start_export(state: &mut State) -> iced::Task<Message> {
    let Some(form) = state.export_form.as_mut() else {
        return iced::Task::none();
    };
    if form.is_running || state.work.job.is_export_running() {
        return iced::Task::none();
    }
    if form.destination.trim().is_empty() {
        form.message = "enter a destination directory".to_owned();
        return iced::Task::none();
    }
    let kind = form.kind;
    let destination = std::path::PathBuf::from(form.destination.trim());
    let selection = form.selection.clone();
    let document = match kind {
        ExportKind::NoteHtml | ExportKind::NotePdf => state
            .controller
            .as_ref()
            .map(|controller| controller.state().document),
        ExportKind::Site => None,
    };
    let Some(vault) = state.vault.clone() else {
        form.message = "the vault is no longer available".to_owned();
        return iced::Task::none();
    };
    form.is_running = true;
    form.message = "Reading committed notes and writing the export…".to_owned();
    state.work.job.export_generation = state.work.job.export_generation.saturating_add(1);
    let generation = state.work.job.export_generation;
    let control = CommandControl::new();
    let job = lanes::ExportJob {
        generation,
        kind,
        control: control.clone(),
        is_cancel_requested: false,
        status: String::new(),
    };
    let label = job.label();
    state.work.job.export = Some(lanes::ExportJob {
        status: format!("{label} …"),
        ..job
    });
    match state.work.dispatch {
        LoadDispatch::Inline => {
            let result = write_export(&vault, kind, document, &selection, &destination, &control);
            finish_export(state, generation, result);
            iced::Task::none()
        }
        LoadDispatch::Background => iced::Task::perform(
            async move { write_export(&vault, kind, document, &selection, &destination, &control) },
            move |result| Message::ExportFinished { generation, result },
        ),
    }
}

/// Request cancellation of an active export job, or close the export modal when idle.
pub(in crate::shell::desktop) fn cancel_export_modal(state: &mut State) -> iced::Task<Message> {
    if state.work.job.is_export_running() {
        let _ = cancel_running_export(state);
    }
    state.export_form = None;
    iced::Task::none()
}

/// Ask an active background export job to stop and drop its late completion.
pub(super) fn cancel_running_export(state: &mut State) -> iced::Task<Message> {
    let Some(job) = state.work.job.export.as_mut() else {
        return iced::Task::none();
    };
    let label = job.label();
    if job.is_cancel_requested {
        state.message = format!("{label} is already stopping");
        return iced::Task::none();
    }
    let _ = job.control.cancel();
    job.is_cancel_requested = true;
    // Bump the export generation so any late completion from the cancelled task
    // is discarded cleanly while immediately freeing the UI.
    state.work.job.export_generation = state.work.job.export_generation.saturating_add(1);
    state.work.job.export = None;
    if let Some(form) = state.export_form.as_mut() {
        form.is_running = false;
        form.message = format!("cancelled {label}");
    }
    state.message = format!("cancelled {label}");
    iced::Task::none()
}

/// Close the form after success, or keep it open with the refusal reason.
pub(in crate::shell::desktop) fn finish_export(
    state: &mut State,
    generation: u64,
    result: Result<String, String>,
) {
    if generation != state.work.job.export_generation
        || state
            .work
            .job
            .export
            .as_ref()
            .is_some_and(|job| job.generation != generation)
    {
        return;
    }
    state.work.job.export = None;
    match result {
        Ok(message) => {
            state.export_form = None;
            state.message = message;
        }
        Err(error) => {
            if let Some(form) = state.export_form.as_mut() {
                form.is_running = false;
                form.message = error;
            } else {
                state.message = error;
            }
        }
    }
}

fn write_export(
    vault: &mneme_desktop::notes::Vault,
    kind: ExportKind,
    document: Option<mneme_core::RecordId>,
    selection_text: &str,
    destination: &std::path::Path,
    control: &CommandControl,
) -> Result<String, String> {
    if control.is_cancelled() {
        return Err("export cancelled".to_owned());
    }
    let index = vault.index().map_err(|error| error.to_string())?;
    if control.is_cancelled() {
        return Err("export cancelled".to_owned());
    }
    match kind {
        ExportKind::NotePdf => write_pdf(&index, document, destination, control),
        ExportKind::NoteHtml => {
            let document = document.ok_or_else(|| "no note is open".to_owned())?;
            let documents = mneme_desktop::preview::export::select(
                &index,
                &mneme_desktop::preview::export::Selection::Note(document),
            )?;
            write_html(&index, vault, &documents, destination, control)
        }
        ExportKind::Site => {
            let selection = site_selection(selection_text);
            let documents = mneme_desktop::preview::export::select(&index, &selection)?;
            if documents.is_empty() {
                return Err("no committed notes match that folder or tag".to_owned());
            }
            write_html(&index, vault, &documents, destination, control)
        }
    }
}

fn site_selection(value: &str) -> mneme_desktop::preview::export::Selection {
    let value = value.trim();
    if value.starts_with('#') {
        mneme_desktop::preview::export::Selection::Tag(value.to_owned())
    } else {
        mneme_desktop::preview::export::Selection::Folder(value.to_owned())
    }
}

fn write_html(
    index: &mneme_notes::vault::NoteIndex,
    vault: &mneme_desktop::notes::Vault,
    documents: &[mneme_core::RecordId],
    destination: &std::path::Path,
    control: &CommandControl,
) -> Result<String, String> {
    let (images, unavailable) = load_export_images(index, vault, documents, control)?;
    if control.is_cancelled() {
        return Err("export cancelled".to_owned());
    }
    let files = mneme_desktop::preview::export::site(index, documents, &images)?;
    write_site_files(destination, &files, control)?;
    let unavailable = if unavailable == 0 {
        String::new()
    } else {
        format!("; {unavailable} retained image(s) were unavailable and omitted")
    };
    Ok(format!(
        "Exported {} notes as offline HTML to {}{unavailable}",
        documents.len(),
        destination.display()
    ))
}

fn load_export_images(
    index: &mneme_notes::vault::NoteIndex,
    vault: &mneme_desktop::notes::Vault,
    documents: &[mneme_core::RecordId],
    control: &CommandControl,
) -> Result<(Vec<mneme_desktop::preview::export::ImageAsset>, usize), String> {
    let pins = mneme_desktop::preview::export::image_pins(index, documents)?;
    if pins.is_empty() {
        return Ok((Vec::new(), 0));
    }
    let mut workspace = vault
        .open_workspace_handle()
        .map_err(|error| error.to_string())?;
    let mut images = Vec::with_capacity(pins.len());
    let mut unavailable = 0usize;
    for pin in pins {
        if control.is_cancelled() {
            return Err("export cancelled".to_owned());
        }
        match mneme_doc::images::load(
            &mut workspace,
            &index.key().scope,
            pin,
            Some(index.key().revision),
        ) {
            Ok(image) => images.push(mneme_desktop::preview::export::ImageAsset {
                pin,
                media_type: image.media_type,
                bytes: image.bytes,
            }),
            Err(_) => unavailable = unavailable.saturating_add(1),
        }
    }
    Ok((images, unavailable))
}

fn write_pdf(
    index: &mneme_notes::vault::NoteIndex,
    document: Option<mneme_core::RecordId>,
    destination: &std::path::Path,
    control: &CommandControl,
) -> Result<String, String> {
    let document = document.ok_or_else(|| "no note is open".to_owned())?;
    if control.is_cancelled() {
        return Err("export cancelled".to_owned());
    }
    let output = mneme_desktop::preview::export::pdf(index, document)?;
    if control.is_cancelled() {
        return Err("export cancelled".to_owned());
    }
    prepare_export_directory(destination)?;
    let path = destination.join(format!("note-{}.pdf", document.to_hex()));
    write_new_file(&path, &output.bytes)?;
    let replacement_count = output
        .replacements
        .iter()
        .map(|(_, count)| *count)
        .fold(0usize, usize::saturating_add);
    let mut notices = Vec::with_capacity(3);
    if replacement_count > 0 {
        let characters = output
            .replacements
            .iter()
            .map(|(character, count)| format!("U+{:04X} ({count})", u32::from(*character)))
            .collect::<Vec<_>>()
            .join(", ");
        notices.push(format!(
            "{replacement_count} character(s) outside WinAnsi replaced with ?: {characters}"
        ));
    }
    if output.omitted_images > 0 {
        notices.push(format!(
            "{} image(s) omitted because the PDF writer does not embed raster images",
            output.omitted_images
        ));
    }
    if output.omitted_audio > 0 {
        notices.push(format!(
            "{} audio memo(s) omitted because a PDF does not carry audio",
            output.omitted_audio
        ));
    }
    if output.omitted_pages > 0 {
        notices.push(format!(
            "{} retained page original(s) named, not embedded",
            output.omitted_pages
        ));
    }
    if output.omitted_ink > 0 {
        notices.push(format!(
            "{} editable ink original(s) named, not flattened or exported",
            output.omitted_ink
        ));
    }
    if output.omitted_views > 0 {
        notices.push(format!(
            "{} dynamic vault view(s) not expanded",
            output.omitted_views
        ));
    }
    let notice = if notices.is_empty() {
        String::new()
    } else {
        format!(" · {}", notices.join("; "))
    };
    Ok(format!("Exported PDF to {}{notice}", path.display()))
}

fn prepare_export_directory(directory: &std::path::Path) -> Result<(), String> {
    match std::fs::symlink_metadata(directory) {
        Ok(metadata) if metadata.file_type().is_dir() => {
            let mut entries = std::fs::read_dir(directory).map_err(|error| error.to_string())?;
            if entries.next().is_some() {
                return Err("choose an empty destination directory".to_owned());
            }
        }
        Ok(_) => {
            return Err("destination must be a directory, not a file or symbolic link".to_owned());
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            std::fs::create_dir_all(directory).map_err(|error| error.to_string())?;
        }
        Err(error) => return Err(error.to_string()),
    }
    Ok(())
}

fn write_site_files(
    destination: &std::path::Path,
    files: &[mneme_desktop::preview::export::SiteFile],
    control: &CommandControl,
) -> Result<(), String> {
    prepare_export_directory(destination)?;
    for file in files {
        if control.is_cancelled() {
            return Err("export cancelled".to_owned());
        }
        let relative = std::path::Path::new(&file.path);
        if relative.is_absolute()
            || relative.components().any(|part| {
                matches!(
                    part,
                    std::path::Component::ParentDir | std::path::Component::RootDir
                )
            })
        {
            return Err("an export artifact has an unsafe relative path".to_owned());
        }
        write_new_file(&destination.join(relative), &file.bytes)?;
    }
    Ok(())
}

fn write_new_file(path: &std::path::Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    }
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|error| format!("cannot create {}: {error}", path.display()))?;
    std::io::Write::write_all(&mut file, bytes)
        .map_err(|error| format!("cannot write {}: {error}", path.display()))
}
