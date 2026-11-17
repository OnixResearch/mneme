//! What a scan of a folder of notes means for its committed notes.
//!
//! A folder vault's files are written by Mneme and by other editors. A scan
//! lists every note file in the folder with the digest of its bytes, and
//! [`plan`] compares it with one index: a note file at no committed note's
//! path is new, a file whose bytes differ from its note's committed source has
//! changed, and a committed note whose file is gone is missing. A missing note
//! stays committed; removing a note is a separate, explicit act. A new file
//! named as a file-sync tool names the copy it keeps beside a note it could not
//! merge is a conflict, not a note. Nothing here reads a file.

/// Note files one folder scan reports at most.
pub const SCAN_FILE_LIMIT: usize = 100_000;

/// One note file a folder scan found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    /// The path relative to the folder, with `/` separators.
    pub path: String,
    /// The digest of the file's exact bytes.
    pub digest: mneme_core::ContentDigest,
}

/// One committed note and its path.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Located {
    pub document: mneme_core::RecordId,
    pub path: String,
}

/// What one folder scan means for the committed notes. Every list is in path
/// order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan {
    /// Paths of note files without a committed note: imported as new notes.
    pub added: Vec<String>,
    /// Notes whose file holds other bytes than their committed source:
    /// imported as new revisions.
    pub changed: Vec<Located>,
    /// Notes whose file is gone. They stay committed.
    pub missing: Vec<Located>,
    /// Notes whose committed source could not be read, so a file at their path
    /// is not compared and not imported.
    pub unreadable: Vec<Located>,
    /// Copies a file-sync tool left beside a note in the folder or committed:
    /// not imported.
    pub conflicts: Vec<super::sync::Conflict>,
}

impl Plan {
    /// Whether the folder holds exactly the committed notes.
    pub fn is_settled(&self) -> bool {
        self.added.is_empty() && self.changed.is_empty()
    }
}

/// Why a scan cannot be planned.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// The index holds only part of the scope, so a file at an unindexed
    /// note's path would look new.
    PartialIndex,
    /// The scan found more note files than [`SCAN_FILE_LIMIT`].
    TooManyFiles,
}

impl Refusal {
    /// A sentence for the status line.
    pub fn reason(self) -> String {
        match self {
            Refusal::PartialIndex => format!(
                "the folder was not compared: the index holds only the first {} notes",
                super::INDEX_NOTE_LIMIT
            ),
            Refusal::TooManyFiles => format!(
                "the folder was not compared: it holds more than {SCAN_FILE_LIMIT} note files"
            ),
        }
    }
}

/// Whether a path names a note file: `.md`, `.markdown` or `.adoc`, compared
/// without letter case.
pub fn is_note_file(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    name.rsplit_once('.')
        .filter(|(stem, _)| !stem.is_empty())
        .is_some_and(|(_, extension)| {
            ["md", "markdown", "adoc"]
                .iter()
                .any(|known| extension.eq_ignore_ascii_case(known))
        })
}

/// Compare one folder scan with the committed notes of `index`.
pub fn plan(found: &[Found], index: &super::NoteIndex) -> Result<Plan, Refusal> {
    if index.is_truncated() {
        return Err(Refusal::PartialIndex);
    }
    if found.len() > SCAN_FILE_LIMIT {
        return Err(Refusal::TooManyFiles);
    }
    let committed: std::collections::BTreeMap<&str, &super::Entry> = index
        .entries
        .iter()
        .filter_map(|entry| entry.path.as_deref().map(|path| (path, entry)))
        .filter(|(path, _)| is_note_file(path))
        .collect();
    let files: std::collections::BTreeMap<&str, &mneme_core::ContentDigest> = found
        .iter()
        .map(|file| (file.path.as_str(), &file.digest))
        .collect();
    let mut plan = Plan {
        added: Vec::with_capacity(files.len()),
        changed: Vec::with_capacity(files.len()),
        missing: Vec::with_capacity(committed.len()),
        unreadable: Vec::new(),
        conflicts: Vec::new(),
    };
    for (path, digest) in &files {
        let Some(entry) = committed.get(path) else {
            match super::sync::copy_of(path).filter(|original| {
                files.contains_key(original.as_str()) || committed.contains_key(original.as_str())
            }) {
                Some(original) => plan.conflicts.push(super::sync::Conflict {
                    copy: (*path).to_owned(),
                    original,
                }),
                None => plan.added.push((*path).to_owned()),
            }
            continue;
        };
        let located = Located {
            document: entry.summary.document,
            path: (*path).to_owned(),
        };
        match &entry.digest {
            Some(committed_digest) if committed_digest == *digest => {}
            Some(_) => plan.changed.push(located),
            None => plan.unreadable.push(located),
        }
    }
    plan.missing = committed
        .iter()
        .filter(|(path, _)| !files.contains_key(*path))
        .map(|(path, entry)| Located {
            document: entry.summary.document,
            path: (*path).to_owned(),
        })
        .collect();
    Ok(plan)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(path: &str, text: &str) -> Found {
        Found {
            path: path.to_owned(),
            digest: mneme_core::ContentDigest::of_source_bytes(text.as_bytes()),
        }
    }

    fn note(byte: u8, path: &str, text: crate::ports::NoteText) -> crate::ports::CatalogNote {
        crate::ports::CatalogNote {
            document: crate::vault::tests::id(byte),
            title: path.to_owned(),
            path: Some(path.to_owned()),
            text,
            has_draft: false,
            recognized: Vec::new(),
        }
    }

    fn text(value: &str) -> crate::ports::NoteText {
        crate::ports::NoteText::Text(value.to_owned())
    }

    #[test]
    fn note_files_are_recognized_by_extension() {
        for path in ["a.md", "deep/b.MARKDOWN", "c.adoc"] {
            assert!(is_note_file(path), "{path}");
        }
        for path in ["image.png", "notes/.md", "md", "a.mdx", "dir.md/file"] {
            assert!(!is_note_file(path), "{path}");
        }
    }

    #[test]
    fn a_walk_sorts_files_into_added_changed_missing_and_unreadable() {
        let index = crate::vault::tests::index(vec![
            note(1, "same.md", text("# Same\n")),
            note(2, "edited.md", text("# Old\n")),
            note(3, "gone.md", text("# Gone\n")),
            note(
                4,
                "locked.md",
                crate::ports::NoteText::Unavailable("pruned".to_owned()),
            ),
        ]);
        let scan = [
            found("same.md", "# Same\n"),
            found("edited.md", "# New\n"),
            found("locked.md", "# Back\n"),
            found("fresh/new.md", "# New note\n"),
            found("same.sync-conflict-20260501-101010-ABCDEFG.md", "# Other\n"),
            found("lone (conflicted copy 2026-05-01).md", "# Lone\n"),
        ];
        let plan = plan(&scan, &index).expect("plan");
        let located = |byte: u8, path: &str| Located {
            document: crate::vault::tests::id(byte),
            path: path.to_owned(),
        };
        assert_eq!(
            plan.added,
            vec![
                "fresh/new.md".to_owned(),
                "lone (conflicted copy 2026-05-01).md".to_owned()
            ]
        );
        assert_eq!(
            plan.conflicts,
            vec![crate::vault::sync::Conflict {
                copy: "same.sync-conflict-20260501-101010-ABCDEFG.md".to_owned(),
                original: "same.md".to_owned(),
            }]
        );
        assert_eq!(plan.changed, vec![located(2, "edited.md")]);
        assert_eq!(plan.missing, vec![located(3, "gone.md")]);
        assert_eq!(plan.unreadable, vec![located(4, "locked.md")]);
        assert!(!plan.is_settled());
        let settled = super::plan(
            &[
                found("same.md", "# Same\n"),
                found("edited.md", "# Old\n"),
                found("gone.md", "# Gone\n"),
            ],
            &index,
        )
        .expect("plan");
        assert!(settled.is_settled());
    }
}
