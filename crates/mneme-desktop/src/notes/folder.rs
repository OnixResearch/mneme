//! The adapter between a folder of note files and its vault.
//!
//! A walk lists the note files under the working tree with the digest of their
//! bytes. A file whose size and modification time match the previous walk keeps
//! its digest without being read again, so a periodic walk of an unchanged
//! folder reads only directory entries. Hidden directories and files, the
//! workspace's own `.mneme` among them, are never walked.

/// Directories one walk enters at most.
const DIRECTORY_LIMIT: usize = 100_000;

/// The note files one walk found, kept so the next walk reads only the files
/// whose size or modification time changed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Scan {
    files: std::collections::BTreeMap<String, Scanned>,
    /// Files whose import failed, with the digest that failed, so an unchanged
    /// file is not imported again on every walk.
    refused: std::collections::BTreeMap<String, mneme_core::ContentDigest>,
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
            (Some(refused), Some(scanned)) => *refused == scanned.digest,
            (Some(_), None) | (None, Some(_)) | (None, None) => false,
        }
    }

    /// This scan, remembering that the import of `path` failed.
    pub(crate) fn refusing(mut self, path: &str) -> Scan {
        if let Some(scanned) = self.files.get(path) {
            self.refused.insert(path.to_owned(), scanned.digest);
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
    /// Files that could not be imported, with the reason.
    pub failed: Vec<(String, String)>,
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
        if let Some((path, reason)) = self.failed.first() {
            parts.push(format!(
                "{} not imported ({path}: {reason})",
                self.failed.len()
            ));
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
