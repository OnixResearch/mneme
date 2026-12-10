//! Execution of vault-level note, import, clip, and folder-sync commands.

use super::*;

/// Forget the open note for good.
fn delete_note_command(
    vault: &mneme_desktop::notes::Vault,
    document: Option<mneme_core::RecordId>,
) -> Result<CommandOutcome, CommandFailure> {
    let document = open_document(document)?;
    vault
        .delete_note(document)
        .map(|outcome| deletion_outcome(document, outcome))
        .map_err(|error| failure(error.to_string(), false))
}

fn deletion_outcome(
    document: mneme_core::RecordId,
    outcome: mneme_retention::Outcome,
) -> CommandOutcome {
    let message = if outcome.physical_cleanup_complete {
        "note deleted: its content and file were forgotten".to_owned()
    } else {
        format!(
            "note forgotten; managed cleanup is incomplete. Retention operation: {}",
            outcome.operation_id
        )
    };
    CommandOutcome::Deleted(document, message)
}

/// Set another note's property, as a board card move does, and say how.
fn set_property_command(
    vault: &mneme_desktop::notes::Vault,
    document: mneme_core::RecordId,
    name: &str,
    value: &str,
) -> Result<CommandOutcome, CommandFailure> {
    vault
        .set_property(document, name, value)
        .map(|title| {
            CommandOutcome::PropertySet(if value.is_empty() {
                format!("cleared {name} of \"{title}\"")
            } else {
                format!("moved \"{title}\" to {name} {value}")
            })
        })
        .map_err(|error| failure(error.to_string(), false))
}

/// Import a note file from outside the vault as a new note and announce it.
fn import_file_command(
    vault: &mneme_desktop::notes::Vault,
    path: &std::path::Path,
    control: &CommandControl,
) -> Result<CommandOutcome, CommandFailure> {
    if !control.begin_commit() {
        return Err(cancelled("the file import was stopped before committing"));
    }
    vault
        .import_note(path)
        .map(|document| CommandOutcome::Opened {
            document,
            announcement: NoteAnnouncement {
                message: Some(format!("imported {} as a new note", path.display())),
                settings: None,
                suffix: None,
                is_focus_requested: true,
            },
        })
        .map_err(|error| failure(error.to_string(), false))
}

pub(super) fn web_clip_command(
    vault: &mneme_desktop::notes::Vault,
    url: &str,
    settings: &mneme_desktop::notes::workers::clip::Settings,
    control: &CommandControl,
) -> Result<CommandOutcome, CommandFailure> {
    let clipped = clip_page(url, settings, control)?;
    // The command's last stop point: a stop that wins this transition discards
    // the page, and one that arrives later is refused as uncancellable while
    // this one commit finishes.
    if !control.begin_commit() {
        return Err(cancelled(
            "the page was read but stopped before it was committed",
        ));
    }
    let document = commit_clip(vault, &clipped)?;
    Ok(clip_outcome(&clipped, document))
}

/// Read and convert the page, honouring stops up to the commit point.
fn clip_page(
    url: &str,
    settings: &mneme_desktop::notes::workers::clip::Settings,
    control: &CommandControl,
) -> Result<mneme_desktop::notes::workers::clip::ImportedSource, CommandFailure> {
    let page =
        mneme_desktop::notes::workers::clip::fetch_with(settings, url, &control.invocation())
            .map_err(|error| stop_or_failure(control, error))?;
    let captured = mneme_desktop::notes::workers::clip::captured_now()
        .map_err(|error| stop_or_failure(control, error))?;
    mneme_desktop::notes::workers::clip::import_html(&page.html, &page.final_url, &captured)
        .map_err(|error| stop_or_failure(control, error))
}

/// Commit the clipped page as a note, after its stop point.
fn commit_clip(
    vault: &mneme_desktop::notes::Vault,
    clipped: &mneme_desktop::notes::workers::clip::ImportedSource,
) -> Result<mneme_core::RecordId, CommandFailure> {
    vault
        .create_note_from_source(mneme_desktop::notes::creation::AuthoredNote {
            title: &clipped.title,
            format: mneme_notes::Format::Markdown,
            source: &clipped.source,
        })
        .map_err(|error| failure(error.to_string(), false))
}

/// Announce the committed clip with its retained source.
fn clip_outcome(
    clipped: &mneme_desktop::notes::workers::clip::ImportedSource,
    document: mneme_core::RecordId,
) -> CommandOutcome {
    CommandOutcome::Opened {
        document,
        announcement: NoteAnnouncement {
            message: Some(format!("clipped \"{}\"", clipped.title)),
            settings: None,
            suffix: Some(format!("source {}", clipped.final_url)),
            is_focus_requested: true,
        },
    }
}

/// Report work stopped by its own request as a cancellation, and any other
/// reason as a failure.
fn stop_or_failure(control: &CommandControl, error: String) -> CommandFailure {
    if control.is_cancelled() {
        cancelled("the page was stopped before it was imported")
    } else {
        failure(error, false)
    }
}

/// Create one note and announce it.
fn create_command(
    vault: &mneme_desktop::notes::Vault,
    title: &str,
    format: mneme_notes::Format,
) -> Result<CommandOutcome, CommandFailure> {
    match vault.create_note(title, format) {
        Ok(document) => Ok(CommandOutcome::Opened {
            document,
            announcement: NoteAnnouncement {
                message: Some(format!("created note \"{title}\"")),
                settings: None,
                suffix: None,
                is_focus_requested: true,
            },
        }),
        Err(error) => Err(failure(error.to_string(), false)),
    }
}

fn create_from_template_command(
    vault: &mneme_desktop::notes::Vault,
    note: TemplateNote,
) -> Result<CommandOutcome, CommandFailure> {
    vault
        .create_note_from_source(mneme_desktop::notes::creation::AuthoredNote {
            title: &note.title,
            format: note.format,
            source: &note.source,
        })
        .map(|document| CommandOutcome::Opened {
            document,
            announcement: NoteAnnouncement {
                message: Some(format!("created note from template \"{}\"", note.title)),
                settings: None,
                suffix: template_status(&note.unknown_variables, note.is_utc_fallback),
                is_focus_requested: true,
            },
        })
        .map_err(|error| failure(error.to_string(), false))
}

fn daily_command(
    vault: &mneme_desktop::notes::Vault,
    note: DailyNote,
) -> Result<CommandOutcome, CommandFailure> {
    let (document, is_created) = vault
        .open_or_create_daily(crate::notes::creation::SourceAtPath {
            title: &note.title,
            path: &note.path,
            text: &note.source,
        })
        .map_err(|error| failure(error.to_string(), false))?;
    Ok(daily_outcome(&note, document, is_created))
}

/// Announce today's note with the template details that created it.
fn daily_outcome(
    note: &DailyNote,
    document: mneme_core::RecordId,
    is_created: bool,
) -> CommandOutcome {
    let message = daily_message(note, is_created);
    let unknown = if is_created {
        note.unknown_variables.as_slice()
    } else {
        &[]
    };
    CommandOutcome::Opened {
        document,
        announcement: NoteAnnouncement {
            message: Some(message),
            settings: None,
            suffix: template_status(unknown, note.is_utc_fallback),
            is_focus_requested: true,
        },
    }
}

/// Say whether today's note was created or merely opened.
fn daily_message(note: &DailyNote, is_created: bool) -> String {
    if is_created {
        format!("created today's note · {}", note.path)
    } else {
        format!("opened today's note · {}", note.path)
    }
}

fn template_status(unknown_variables: &[String], is_utc_fallback: bool) -> Option<String> {
    let mut details = Vec::with_capacity(2);
    if !unknown_variables.is_empty() {
        details.push(format!(
            "unknown template variables left as written: {}",
            unknown_variables.join(", ")
        ));
    }
    if is_utc_fallback {
        details.push("local time zone unavailable; using UTC".to_owned());
    }
    (!details.is_empty()).then(|| details.join(" · "))
}

/// Announce one renamed, archived or restored note.
fn move_command(
    document: mneme_core::RecordId,
    label: &'static str,
    result: Result<mneme_desktop::notes::creation::NoteChange, mneme_desktop::model::UiError>,
) -> Result<CommandOutcome, CommandFailure> {
    match result {
        Ok(change) => Ok(CommandOutcome::Opened {
            document,
            announcement: NoteAnnouncement {
                message: Some(match change.relinked {
                    0 => format!(
                        "note {label} · {} · revision {}",
                        change.path, change.revision
                    ),
                    1 => format!(
                        "note {label} · {} · revision {} · links updated in 1 note",
                        change.path, change.revision
                    ),
                    count => format!(
                        "note {label} · {} · revision {} · links updated in {count} notes",
                        change.path, change.revision
                    ),
                }),
                settings: Some(format!("{} · {}", change.title, change.path)),
                suffix: None,
                is_focus_requested: true,
            },
        }),
        Err(error) => Err(failure(error.to_string(), false)),
    }
}

/// Toggle one task through the note-list command path.
fn toggle_task_command(
    vault: &mneme_desktop::notes::Vault,
    document: mneme_core::RecordId,
    task: mneme_notes::editing::tasks::Item,
) -> Result<CommandOutcome, CommandFailure> {
    let action = if task.is_done {
        "reopened"
    } else {
        "completed"
    };
    vault
        .toggle_task(document, &task)
        .map(|title| CommandOutcome::TaskToggled(format!("{action} a task in \"{title}\"")))
        .map_err(|error| failure(error.to_string(), false))
}

/// Run one cancellable graph import through the vault.
fn import_graph_command(
    vault: &mneme_desktop::notes::Vault,
    kind: mneme_notes::vault::imports::SourceKind,
    directory: &std::path::Path,
    control: &CommandControl,
) -> Result<CommandOutcome, CommandFailure> {
    if !control.begin_commit() {
        return Err(cancelled("the graph import was stopped before committing"));
    }
    vault
        .ingest_graph(kind, directory)
        .map(|document| CommandOutcome::Opened {
            document,
            announcement: NoteAnnouncement {
                message: Some(format!(
                    "{} import finished; the report note lists converted, preserved and omitted items",
                    kind.label()
                )),
                settings: None,
                suffix: None,
                is_focus_requested: true,
            },
        })
        .map_err(|error| failure(error.to_string(), false))
}

fn preview_replace_command(
    vault: &mneme_desktop::notes::Vault,
    request: mneme_desktop::notes::replace::PreviewRequest<'_>,
) -> Result<CommandOutcome, CommandFailure> {
    vault
        .preview_replace(request)
        .map(|preview| CommandOutcome::ReplacementPreview(Box::new(preview)))
        .map_err(|error| failure(error.to_string(), false))
}

fn commit_replace_command(
    vault: &mneme_desktop::notes::Vault,
    preview: std::sync::Arc<mneme_desktop::notes::replace::ReplacementPreview>,
) -> Result<CommandOutcome, CommandFailure> {
    let documents = preview.sources.len();
    vault
        .commit_replace(&preview)
        .map(|revision| CommandOutcome::Replaced {
            documents,
            revision,
        })
        .map_err(|error| failure(error.to_string(), false))
}

pub(super) fn run_folder_sync(
    vault: &mneme_desktop::notes::Vault,
    scan: &mneme_desktop::notes::folder::Scan,
    control: &CommandControl,
) -> Result<CommandOutcome, CommandFailure> {
    if !control.begin_commit() {
        return Err(cancelled("folder sync was stopped before committing"));
    }
    vault
        .sync_folder(scan)
        .map(|report| CommandOutcome::FolderSynced(Box::new(report)))
        .map_err(|error| failure(error.to_string(), false))
}

pub(super) fn run_note_command(
    vault: &mneme_desktop::notes::Vault,
    document: Option<mneme_core::RecordId>,
    instruction: NoteInstruction,
    control: &CommandControl,
) -> Result<CommandOutcome, CommandFailure> {
    match instruction {
        NoteInstruction::Create { title, format } => create_command(vault, &title, format),
        NoteInstruction::CreateFromTemplate(note) => create_from_template_command(vault, note),
        NoteInstruction::OpenDaily(note) => daily_command(vault, note),
        NoteInstruction::Rename { title, path } => rename_note_command(
            vault,
            document,
            mneme_desktop::notes::creation::RenameRequest {
                title: &title,
                path: &path,
            },
        ),
        NoteInstruction::Archive => archive_note_command(vault, document),
        NoteInstruction::Restore => restore_note_command(vault, document),
        NoteInstruction::Delete => delete_note_command(vault, document),
        NoteInstruction::SetProperty {
            document,
            name,
            value,
        } => set_property_command(vault, document, &name, &value),
        NoteInstruction::LinkMention { target, occurrence } => vault
            .link_mention(target, &occurrence)
            .map(CommandOutcome::NoteUpdated)
            .map_err(|error| failure(error.to_string(), false)),
        NoteInstruction::ToggleTask { document, task } => {
            toggle_task_command(vault, document, task)
        }
        NoteInstruction::ImportFile(path) => import_file_command(vault, &path, control),
        NoteInstruction::ImportGraph { kind, directory } => {
            import_graph_command(vault, kind, &directory, control)
        }
        NoteInstruction::Settle { review, resolution } => {
            settle_command(vault, &review, resolution)
        }
        NoteInstruction::IgnoreWorkspace => ignore_workspace_command(vault),
        NoteInstruction::RestoreMissing(file) => restore_missing_command(vault, file),
        NoteInstruction::ForgetMissing(file) => forget_missing_command(vault, &file),
        NoteInstruction::PreviewReplace {
            query,
            find,
            replacement,
        } => preview_replace_command(
            vault,
            mneme_desktop::notes::replace::PreviewRequest {
                query: &query,
                find: &find,
                replacement: &replacement,
            },
        ),
        NoteInstruction::CommitReplace(preview) => commit_replace_command(vault, preview),
        NoteInstruction::Review(review) => review_command(vault, review),
    }
}

fn restore_missing_command(
    vault: &mneme_desktop::notes::Vault,
    file: Box<mneme_desktop::notes::folder::MissingFile>,
) -> Result<CommandOutcome, CommandFailure> {
    vault
        .restore_missing_file(&file)
        .map(|()| CommandOutcome::FileRestored(file))
        .map_err(|error| failure(error.to_string(), false))
}

fn forget_missing_command(
    vault: &mneme_desktop::notes::Vault,
    file: &mneme_desktop::notes::folder::MissingFile,
) -> Result<CommandOutcome, CommandFailure> {
    vault
        .forget_missing_file(file)
        .map(|outcome| deletion_outcome(file.document(), outcome))
        .map_err(|error| failure(error.to_string(), false))
}

/// Commit what the reader decided on.
fn review_command(
    vault: &mneme_desktop::notes::Vault,
    review: ReviewInstruction,
) -> Result<CommandOutcome, CommandFailure> {
    let committed = match review {
        ReviewInstruction::AcceptPluginEdit(proposed) => {
            return accept_plugin_edit(vault, &proposed);
        }
        ReviewInstruction::ImportCreated { title, created } => {
            return imported(vault, &title, &created);
        }
        ReviewInstruction::Comment {
            document,
            text,
            reply_to,
        } => vault.add_comment(document, &text, reply_to),
        ReviewInstruction::ResolveComment(comment) => vault.resolve_comment(comment),
        ReviewInstruction::DecideComment { comment, decision } => {
            vault.decide_comment(comment, decision)
        }
        ReviewInstruction::CorrectRecognition(edit) => vault.correct_recognized_segment(&edit),
        ReviewInstruction::ChooseRecognition {
            capture,
            alternative,
            selected,
        } => vault.choose_recognized_text(capture, alternative, &selected),
    };
    committed
        .map(CommandOutcome::NoteUpdated)
        .map_err(|error| failure(error.to_string(), false))
}

/// Commit an edit a plugin proposed, which the reader accepted.
fn accept_plugin_edit(
    vault: &mneme_desktop::notes::Vault,
    proposed: &mneme_desktop::notes::workers::plugins::Proposed,
) -> Result<CommandOutcome, CommandFailure> {
    vault
        .accept_proposed(proposed)
        .map(CommandOutcome::NoteUpdated)
        .map_err(|error| failure(error.to_string(), false))
}

/// Create the confirmed notes of a plugin import and say what happened.
fn imported(
    vault: &mneme_desktop::notes::Vault,
    title: &str,
    created: &[mneme_notes::vault::plugins::Created],
) -> Result<CommandOutcome, CommandFailure> {
    let (committed, failed) = vault.commit_created(created);
    let failures: Vec<String> = failed
        .iter()
        .map(|(path, reason)| format!("{path}: {reason}"))
        .collect();
    Ok(CommandOutcome::NoteUpdated(if failures.is_empty() {
        format!(
            "{title} imported {}",
            plugins::counted(committed.len(), "note", "notes")
        )
    } else {
        format!(
            "{title} imported {}; {} failed: {}",
            plugins::counted(committed.len(), "note", "notes"),
            failures.len(),
            failures.join("; ")
        )
    }))
}

fn rename_note_command(
    vault: &mneme_desktop::notes::Vault,
    document: Option<mneme_core::RecordId>,
    request: mneme_desktop::notes::creation::RenameRequest<'_>,
) -> Result<CommandOutcome, CommandFailure> {
    let document = open_document(document)?;
    move_command(document, "renamed", vault.rename_note(document, request))
}

fn archive_note_command(
    vault: &mneme_desktop::notes::Vault,
    document: Option<mneme_core::RecordId>,
) -> Result<CommandOutcome, CommandFailure> {
    let document = open_document(document)?;
    move_command(document, "archived", vault.archive_note(document))
}

fn restore_note_command(
    vault: &mneme_desktop::notes::Vault,
    document: Option<mneme_core::RecordId>,
) -> Result<CommandOutcome, CommandFailure> {
    let document = open_document(document)?;
    move_command(document, "restored", vault.restore_note(document))
}

fn settle_command(
    vault: &mneme_desktop::notes::Vault,
    review: &mneme_desktop::notes::folder::ConflictReview,
    resolution: mneme_desktop::notes::folder::Resolution,
) -> Result<CommandOutcome, CommandFailure> {
    vault
        .settle_conflict(review, resolution)
        .map(|message| CommandOutcome::FolderChanged {
            settled: Some(review.copy().to_owned()),
            message,
        })
        .map_err(|error| failure(error.to_string(), false))
}

fn ignore_workspace_command(
    vault: &mneme_desktop::notes::Vault,
) -> Result<CommandOutcome, CommandFailure> {
    vault
        .ignore_workspace()
        .map(|written| CommandOutcome::FolderChanged {
            settled: None,
            message: if written.is_empty() {
                "the workspace has rules in .gitignore and .stignore".to_owned()
            } else {
                format!(
                    "added the workspace ignore rule to {}",
                    written.join(" and ")
                )
            },
        })
        .map_err(|error| failure(error.to_string(), false))
}

/// Import images in order, each committed on the revision the previous one
/// left, stopping at the first that fails.
pub(super) fn import_images_command(
    vault: &mneme_desktop::notes::Vault,
    images: Vec<ImageSource>,
    scope: mneme_core::ScopeId,
    base: mneme_core::WorkspaceRevisionId,
    key: String,
) -> Result<CommandOutcome, CommandFailure> {
    let mut workspace = vault
        .open_workspace_handle()
        .map_err(|error| failure(error.to_string(), false))?;
    let mut imported = Vec::with_capacity(images.len());
    let mut revision = base;
    for (index, image) in images.into_iter().enumerate() {
        let bytes = match image.origin {
            ImageOrigin::File(path) => mneme_doc::images::read_file(&path)
                .map_err(|error| format!("{}: {error}", path.display())),
            ImageOrigin::Bytes(bytes) => Ok(bytes),
        };
        let result = bytes.and_then(|bytes| {
            mneme_doc::images::import(
                &mut workspace,
                mneme_doc::images::ImportRequest {
                    actor: DESKTOP_ACTOR.to_owned(),
                    scope: scope.clone(),
                    base: revision,
                    key: format!("{key}-{index}"),
                },
                &bytes,
            )
            .map_err(|error| error.to_string())
        });
        match result {
            Ok(image) => {
                revision = image.workspace_revision;
                imported.push(image);
            }
            Err(reason) => {
                if imported.is_empty() {
                    return Err(failure(reason, false));
                }
                return Ok(CommandOutcome::ImagesImported {
                    imported,
                    failure: Some(reason),
                });
            }
        }
    }
    Ok(CommandOutcome::ImagesImported {
        imported,
        failure: None,
    })
}
