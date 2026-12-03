//! Inputs for creating notes and resolving a new workspace root.

/// Maximum title length accepted by note creation.
pub const NOTE_TITLE_LIMIT: usize = 200;

/// Author-supplied identity and source for one new note.
pub struct AuthoredNote<'a> {
    pub title: &'a str,
    pub format: mneme_notes::Format,
    pub source: &'a str,
}

/// Borrowed note inputs for committing already-authored text at a logical path.
pub struct SourceAtPath<'a> {
    /// Human-readable note title.
    pub title: &'a str,
    /// Vault-relative logical path.
    pub path: &'a str,
    /// Exact source text to commit.
    pub text: &'a str,
}

/// Borrowed note inputs for renaming a note's title and logical path.
pub struct RenameRequest<'a> {
    /// New human-readable note title.
    pub title: &'a str,
    /// New vault-relative logical path.
    pub path: &'a str,
}

/// A committed note after a rename, archive, or restore.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NoteChange {
    pub document: mneme_core::RecordId,
    pub title: String,
    pub path: String,
    pub revision: mneme_core::WorkspaceRevisionId,
    /// Other notes whose links to this one were pointed at its new name in
    /// the same revision.
    #[allow(unknown_lints, usize_in_public_api)] // a count of notes
    pub relinked: usize,
}

pub fn workspace_path_for(
    explicit: Option<std::path::PathBuf>,
    xdg_data_home: Option<std::path::PathBuf>,
    home: Option<std::path::PathBuf>,
) -> std::path::PathBuf {
    // An empty variable is an unset variable, and a relative data directory is
    // not a data directory: both fall through to the next documented choice
    // instead of resolving to a path relative to whatever the cwd happens to be.
    if let Some(path) = explicit.filter(|path| !path.as_os_str().is_empty()) {
        return path;
    }
    let data_home = xdg_data_home
        .filter(|path| is_usable_base(path))
        .or_else(|| {
            home.filter(|path| is_usable_base(path))
                .map(|home| home.join(".local/share"))
        });
    data_home
        .unwrap_or_else(|| std::path::PathBuf::from("."))
        .join("mneme")
}

fn is_usable_base(path: &std::path::Path) -> bool {
    !path.as_os_str().is_empty() && path.is_absolute()
}
