//! The adapter between a folder of note files and its vault.
//!
//! A walk lists the note files under the working tree with the digest of their
//! bytes. A file whose size and modification time match the previous walk keeps
//! its digest without being read again, so a periodic walk of an unchanged
//! folder reads only directory entries. Hidden directories and files, the
//! workspace's own `.mneme` among them, are never walked.
//!
//! A copy a file-sync tool left beside a note is not imported: a sync reports
//! it with how it differs from the note, and [`super::Vault::settle_conflict`]
//! keeps one version or both.

/// Directories one walk enters at most.
const DIRECTORY_LIMIT: usize = 100_000;

/// Conflicts one sync compares with their note at most; later ones are listed
/// with the reason they were not compared.
const CONFLICT_COMPARE_LIMIT: usize = 20;

/// Names a kept copy tries before the rename is refused.
const KEPT_NAME_ATTEMPTS: u32 = 100;

/// The ignore files [`super::Vault::ignore_workspace`] writes: git's and
/// Syncthing's.
const IGNORE_FILES: [&str; 2] = [".gitignore", ".stignore"];

/// The note files one walk found, kept so the next walk reads only the files
/// whose size or modification time changed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Scan {
    files: std::collections::BTreeMap<String, Scanned>,
    /// Files whose import failed, with the bytes that failed and why, so an
    /// unchanged file is not imported again on every walk but is still
    /// reported.
    refused: std::collections::BTreeMap<String, Refusal>,
}

/// Why one file's import failed, kept with the digest of the bytes that failed.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Refusal {
    digest: mneme_core::ContentDigest,
    reason: String,
}

/// What one walk knows about one note file.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Scanned {
    size: u64,
    modified: Option<std::time::SystemTime>,
    digest: mneme_core::ContentDigest,
}

impl Scan {
    /// A scan that knows no file, so the next walk reads every note file.
    pub fn empty() -> Scan {
        Scan {
            files: std::collections::BTreeMap::new(),
            refused: std::collections::BTreeMap::new(),
        }
    }

    /// The note files in path order, as the core compares them.
    pub fn found(&self) -> Vec<mneme_notes::vault::scan::Found> {
        self.files
            .iter()
            .map(|(path, scanned)| mneme_notes::vault::scan::Found {
                path: path.clone(),
                digest: scanned.digest,
            })
            .collect()
    }

    /// How many note files the walk found.
    #[allow(unknown_lints, usize_in_public_api)] // a count of collection entries
    pub fn file_count(&self) -> usize {
        self.files.len()
    }

    /// Whether the import of `path` failed for the bytes it holds now.
    pub(crate) fn is_refused(&self, path: &str) -> bool {
        match (self.refused.get(path), self.files.get(path)) {
            (Some(refused), Some(scanned)) => refused.digest == scanned.digest,
            (Some(_), None) | (None, Some(_)) | (None, None) => false,
        }
    }

    /// The files whose import failed for the bytes they hold now, with the
    /// reason, in path order.
    pub(crate) fn refusals(&self) -> Vec<(String, String)> {
        self.refused
            .iter()
            .filter(|(path, _)| self.is_refused(path))
            .map(|(path, refused)| (path.clone(), refused.reason.clone()))
            .collect()
    }

    /// This scan, remembering that the import of `path` failed for `reason`.
    pub(crate) fn refusing(mut self, path: &str, reason: &str) -> Scan {
        if let Some(scanned) = self.files.get(path) {
            self.refused.insert(
                path.to_owned(),
                Refusal {
                    digest: scanned.digest,
                    reason: reason.to_owned(),
                },
            );
        }
        self
    }
}

/// What one sync of a folder vault did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Report {
    /// The walk to start the next sync from.
    pub scan: Scan,
    /// Notes created from new files.
    #[allow(unknown_lints, usize_in_public_api)] // a count of imported files
    pub added: usize,
    /// Notes updated from changed files.
    #[allow(unknown_lints, usize_in_public_api)] // a count of imported files
    pub changed: usize,
    /// Paths of committed notes whose file is gone; the notes stay committed.
    pub missing: Vec<String>,
    /// Files this sync tried to import and could not, with the reason.
    pub failed: Vec<(String, String)>,
    /// Files not tried again because their bytes are the ones whose import
    /// failed before, with that reason: reported until they change.
    pub refused: Vec<(String, String)>,
    /// Copies a file-sync tool left beside notes, in path order: not imported.
    pub conflicts: Vec<Conflicted>,
}

/// A copy a file-sync tool left beside a note, and how it differs from the
/// note's committed source.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Conflicted {
    pub conflict: mneme_notes::vault::sync::Conflict,
    /// The note's committed lines against the copy's, or why they were not
    /// compared.
    pub comparison: Result<Vec<mneme_notes::vault::sync::Line>, String>,
}

/// What to keep of a note and the copy a file-sync tool left beside it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Resolution {
    /// Keep the note as it is and delete the copy.
    KeepCurrent,
    /// Replace the note's text with the copy's, then delete the copy.
    UseOther,
    /// Keep the copy as a note of its own, renamed so the next sync imports it.
    KeepBoth,
}

impl Report {
    /// A status line for a sync that changed or found something, or `None`
    /// when the folder held exactly the committed notes.
    pub fn summary(&self) -> Option<String> {
        let mut parts = Vec::with_capacity(4);
        if self.added > 0 {
            parts.push(format!("{} new from the folder", self.added));
        }
        if self.changed > 0 {
            parts.push(format!("{} updated from the folder", self.changed));
        }
        if !self.missing.is_empty() {
            parts.push(format!("{} missing from the folder", self.missing.len()));
        }
        if let Some((path, reason)) = self.failed.first().or(self.refused.first()) {
            let unimported = self.failed.len().saturating_add(self.refused.len());
            parts.push(format!("{unimported} not imported ({path}: {reason})"));
        }
        (!parts.is_empty()).then(|| format!("notes: {}", parts.join(" · ")))
    }
}

/// Walk the working tree of the workspace at `root` for note files.
pub(crate) fn walk(root: &std::path::Path, previous: &Scan) -> Result<Scan, crate::model::UiError> {
    let working = mneme_store::payload::working_directory(root)?;
    let mut scan = Scan {
        files: std::collections::BTreeMap::new(),
        refused: previous.refused.clone(),
    };
    let mut pending = vec![(working, String::new())];
    let mut directories: usize = 0;
    while let Some((directory, prefix)) = pending.pop() {
        let entries = std::fs::read_dir(&directory)
            .map_err(|error| crate::model::UiError::Io(error.to_string()))?;
        for entry in entries {
            let entry = entry.map_err(|error| crate::model::UiError::Io(error.to_string()))?;
            let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
                continue;
            };
            if name.starts_with('.') {
                continue;
            }
            let relative = if prefix.is_empty() {
                name
            } else {
                format!("{prefix}/{name}")
            };
            let file_type = entry
                .file_type()
                .map_err(|error| crate::model::UiError::Io(error.to_string()))?;
            if file_type.is_dir() {
                directories = directories.saturating_add(1);
                if directories > DIRECTORY_LIMIT {
                    return Err(crate::model::UiError::State(format!(
                        "the folder holds more than {DIRECTORY_LIMIT} directories"
                    )));
                }
                pending.push((entry.path(), relative));
                continue;
            }
            if !file_type.is_file() || !mneme_notes::vault::scan::is_note_file(&relative) {
                continue;
            }
            if scan.files.len() >= mneme_notes::vault::scan::SCAN_FILE_LIMIT {
                return Err(crate::model::UiError::State(
                    mneme_notes::vault::scan::Refusal::TooManyFiles.reason(),
                ));
            }
            if let Some(scanned) = scanned_file(root, &entry, &relative, previous) {
                scan.files.insert(relative, scanned);
            }
        }
    }
    let files = &scan.files;
    scan.refused.retain(|path, _| files.contains_key(path));
    Ok(scan)
}

/// One note file's size, modification time and digest, reusing the previous
/// digest when neither size nor time changed. A file that vanished or cannot be
/// read as a working file is left out.
fn scanned_file(
    root: &std::path::Path,
    entry: &std::fs::DirEntry,
    relative: &str,
    previous: &Scan,
) -> Option<Scanned> {
    let metadata = entry.metadata().ok()?;
    let size = metadata.len();
    let modified = metadata.modified().ok();
    if let Some(known) = previous.files.get(relative)
        && known.size == size
        && modified.is_some()
        && known.modified == modified
    {
        return Some(known.clone());
    }
    let bytes = mneme_store::payload::read_working_file(root, relative).ok()??;
    Some(Scanned {
        size,
        modified,
        digest: mneme_core::ContentDigest::of_source_bytes(&bytes),
    })
}

/// Compare each conflict's copy with its note's committed source in `index`.
pub(crate) fn compared(
    root: &std::path::Path,
    index: &mneme_notes::vault::NoteIndex,
    conflicts: Vec<mneme_notes::vault::sync::Conflict>,
) -> Vec<Conflicted> {
    conflicts
        .into_iter()
        .filter(|conflict| !mneme_notes::vault::templates::is_path(&conflict.original))
        .enumerate()
        .map(|(position, conflict)| {
            let comparison = if position < CONFLICT_COMPARE_LIMIT {
                comparison(root, index, &conflict)
            } else {
                Err(format!(
                    "only the first {CONFLICT_COMPARE_LIMIT} conflicts are compared"
                ))
            };
            Conflicted {
                conflict,
                comparison,
            }
        })
        .collect()
}

/// How one copy differs from its note's committed source.
fn comparison(
    root: &std::path::Path,
    index: &mneme_notes::vault::NoteIndex,
    conflict: &mneme_notes::vault::sync::Conflict,
) -> Result<Vec<mneme_notes::vault::sync::Line>, String> {
    let note = index
        .at_path(&conflict.original)
        .ok_or_else(|| format!("{} is not a committed note yet", conflict.original))?;
    let current = index
        .source(note.document)
        .ok_or_else(|| format!("{} could not be read", conflict.original))?;
    let other = copy_text(root, &conflict.copy).map_err(|error| error.to_string())?;
    Ok(mneme_notes::vault::sync::compare(current, &other))
}

/// The text of a copy: UTF-8 within the index's source bound.
fn copy_text(root: &std::path::Path, copy: &str) -> Result<String, crate::model::UiError> {
    let bytes = mneme_store::payload::read_working_file(root, copy)?
        .ok_or_else(|| crate::model::UiError::State(format!("{copy} is gone")))?;
    if bytes.len() > mneme_notes::vault::INDEX_SOURCE_LIMIT {
        return Err(crate::model::UiError::State(format!(
            "{copy} is larger than {} KiB",
            mneme_notes::vault::INDEX_SOURCE_LIMIT / 1024
        )));
    }
    String::from_utf8(bytes)
        .map_err(|_| crate::model::UiError::State(format!("{copy} is not UTF-8 text")))
}

fn io_error(error: &std::io::Error) -> crate::model::UiError {
    crate::model::UiError::Io(error.to_string())
}

impl super::Vault {
    /// Settle one conflict a folder sync reported and say what was done. The
    /// copy must still be named as a copy of the note, and a note with unsaved
    /// changes is not replaced.
    pub fn settle_conflict(
        &self,
        conflict: &mneme_notes::vault::sync::Conflict,
        resolution: Resolution,
    ) -> Result<String, crate::model::UiError> {
        if mneme_notes::vault::sync::copy_of(&conflict.copy).as_deref()
            != Some(conflict.original.as_str())
        {
            return Err(crate::model::UiError::State(format!(
                "{} is not a copy of {}",
                conflict.copy, conflict.original
            )));
        }
        let working = mneme_store::payload::working_directory(&self.root)?;
        let copy = working.join(mneme_store::payload::validate_relative_path(
            &conflict.copy,
        )?);
        match resolution {
            Resolution::KeepCurrent => {
                std::fs::remove_file(&copy).map_err(|error| io_error(&error))?;
                Ok(format!(
                    "kept {}; the other version was deleted",
                    conflict.original
                ))
            }
            Resolution::UseOther => {
                let text = copy_text(&self.root, &conflict.copy)?;
                let index = self.index()?;
                let note = index.at_path(&conflict.original).ok_or_else(|| {
                    crate::model::UiError::State(format!(
                        "{} is not a committed note yet",
                        conflict.original
                    ))
                })?;
                let mut controller = self.open_note(note.document)?;
                if controller.state().draft.is_some() {
                    return Err(crate::model::UiError::State(format!(
                        "\"{}\" has unsaved changes; save or discard them first",
                        controller.state().title
                    )));
                }
                controller.set_draft(text)?;
                controller.save_draft()?;
                std::fs::remove_file(&copy).map_err(|error| io_error(&error))?;
                Ok(format!("{} now holds the other version", conflict.original))
            }
            Resolution::KeepBoth => {
                let kept = (1..=KEPT_NAME_ATTEMPTS)
                    .map(|attempt| mneme_notes::vault::sync::kept_name(&conflict.original, attempt))
                    .find(|name| !working.join(name).exists())
                    .ok_or_else(|| {
                        crate::model::UiError::State(format!(
                            "no free name is left beside {}",
                            conflict.original
                        ))
                    })?;
                let target = working.join(mneme_store::payload::validate_relative_path(&kept)?);
                std::fs::rename(&copy, target).map_err(|error| io_error(&error))?;
                Ok(format!("kept both: the other version is now {kept}"))
            }
        }
    }

    /// Add the workspace directory to the folder's `.gitignore` and
    /// `.stignore`, so git and Syncthing leave each device's workspace alone.
    /// Returns the files that changed; other lines are kept.
    pub fn ignore_workspace(&self) -> Result<Vec<String>, crate::model::UiError> {
        let folder = self.folder().ok_or_else(|| {
            crate::model::UiError::State(
                "this vault does not keep its notes in a folder".to_owned(),
            )
        })?;
        let mut written = Vec::with_capacity(IGNORE_FILES.len());
        for name in IGNORE_FILES {
            let path = folder.join(name);
            let existing = match std::fs::read_to_string(&path) {
                Ok(text) => Some(text),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
                Err(error) => return Err(io_error(&error)),
            };
            if let Some(text) = mneme_notes::vault::sync::ignored(existing.as_deref()) {
                std::fs::write(&path, text).map_err(|error| io_error(&error))?;
                written.push(name.to_owned());
            }
        }
        Ok(written)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_unchanged_file_keeps_its_digest_and_a_changed_one_is_read_again() {
        let temp = tempfile::tempdir().expect("temp");
        let folder = temp.path();
        std::fs::create_dir_all(folder.join("deep/.hidden")).expect("dirs");
        std::fs::write(folder.join("a.md"), b"# A\n").expect("a");
        std::fs::write(folder.join("deep/b.adoc"), b"= B\n").expect("b");
        std::fs::write(folder.join("deep/.hidden/c.md"), b"# C\n").expect("hidden");
        std::fs::write(folder.join("image.png"), b"png").expect("image");
        let workspace = mneme_store::Workspace::create_for_folder(
            folder,
            mneme_store::WorkspaceConfig::new(
                Box::new(mneme_store::SystemClock),
                Box::new(mneme_store::NoFaults),
            ),
        )
        .expect("workspace");
        let root = workspace.root().to_path_buf();
        let first = walk(&root, &Scan::empty()).expect("walk");
        let paths: Vec<String> = first.found().into_iter().map(|file| file.path).collect();
        assert_eq!(paths, vec!["a.md".to_owned(), "deep/b.adoc".to_owned()]);
        // A stale entry with the same size and time keeps its recorded digest,
        // which proves the file was not read again.
        let mut remembered = first.clone();
        let stale = mneme_core::ContentDigest::of_source_bytes(b"remembered");
        if let Some(scanned) = remembered.files.get_mut("a.md") {
            scanned.digest = stale;
        }
        let again = walk(&root, &remembered).expect("walk again");
        assert_eq!(again.files.get("a.md").map(|file| file.digest), Some(stale));
        std::fs::write(folder.join("a.md"), b"# A, longer\n").expect("edit");
        let edited = walk(&root, &remembered).expect("walk edited");
        assert_eq!(
            edited.files.get("a.md").map(|file| file.digest),
            Some(mneme_core::ContentDigest::of_source_bytes(b"# A, longer\n"))
        );
    }
}
