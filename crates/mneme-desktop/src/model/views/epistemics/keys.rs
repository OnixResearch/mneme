//! The key-tree state a view's custody binds.
//!
//! An encrypted scope is readable only while its key tree under
//! [`mneme_store::keytree::KEYTREE_DIRECTORY`] is present, and the ledger does
//! not record that: removing or replacing the key tree changes no barrier,
//! generation or suppression, yet a cold read now refuses the content
//! (`mneme_store::payload::decrypt_enc_frame`). Custody therefore binds the
//! directory itself: its absence, or its identity and a complete manifest of
//! the regular files directly under it (name, device, inode, length,
//! modification and change times). A symlink, nested directory, special file
//! or unreadable entry is refused rather than guessed at, as is a directory
//! holding more files than [`MAX_FILES`].

/// Most key-tree files one manifest lists; a larger directory is refused.
const MAX_FILES: usize = 4096;
/// Files a manifest reserves room for up front: a scope's database and its
/// write-ahead files, for a few scopes.
const EXPECTED_FILES: usize = 16;

/// The key-tree directory as one custody read saw it.
#[derive(Clone, PartialEq, Eq)]
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub(super) enum KeyTree {
    /// No key-tree directory: no scope of the workspace is encrypted.
    Absent,
    /// The directory, by identity, and every regular file directly in it.
    Present {
        directory: Identity,
        files: Vec<KeyFile>,
    },
}

/// A file-system object's device and inode.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Identity {
    device: u64,
    inode: u64,
}

/// One regular file of the key tree.
#[derive(Clone, PartialEq, Eq)]
pub(super) struct KeyFile {
    name: std::ffi::OsString,
    identity: Identity,
    length_bytes: u64,
    /// Modification time, seconds and nanoseconds.
    modified: (i64, i64),
    /// Status-change time, seconds and nanoseconds.
    changed: (i64, i64),
}

/// Read the key-tree state of the workspace at `root`.
pub(super) fn read(root: &std::path::Path) -> Result<KeyTree, crate::model::UiError> {
    let directory = root.join(mneme_store::keytree::KEYTREE_DIRECTORY);
    let metadata = match std::fs::symlink_metadata(&directory) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(KeyTree::Absent),
        Err(error) => return Err(io_error("the key tree could not be read", &error)),
    };
    if !metadata.file_type().is_dir() {
        return Err(refused("the key tree is not a plain directory"));
    }
    let files = manifest(&directory)?;
    debug_assert!(fits(files.len()));
    debug_assert!(
        files
            .windows(2)
            .all(|pair| pair.first().map(|file| &file.name) < pair.last().map(|file| &file.name))
    );
    Ok(KeyTree::Present {
        directory: identity(&metadata),
        files,
    })
}

/// Every regular file directly under `directory`, ordered by name.
fn manifest(directory: &std::path::Path) -> Result<Vec<KeyFile>, crate::model::UiError> {
    let entries = std::fs::read_dir(directory)
        .map_err(|error| io_error("the key tree could not be listed", &error))?;
    let mut files = Vec::with_capacity(EXPECTED_FILES);
    for entry in entries.take(MAX_FILES.saturating_add(1)) {
        let entry =
            entry.map_err(|error| io_error("a key-tree entry could not be read", &error))?;
        if files.len() >= MAX_FILES {
            return Err(refused(
                "the key tree holds more files than a custody check lists",
            ));
        }
        files.push(key_file(&entry)?);
    }
    files.sort_by(|left, right| left.name.cmp(&right.name));
    debug_assert!(fits(files.len()));
    Ok(files)
}

fn key_file(entry: &std::fs::DirEntry) -> Result<KeyFile, crate::model::UiError> {
    let metadata = std::fs::symlink_metadata(entry.path())
        .map_err(|error| io_error("a key-tree file could not be read", &error))?;
    if !metadata.file_type().is_file() {
        return Err(refused(
            "the key tree holds a symlink, directory or special file",
        ));
    }
    debug_assert!(!metadata.file_type().is_symlink());
    debug_assert!(!entry.file_name().is_empty());
    Ok(KeyFile {
        name: entry.file_name(),
        identity: identity(&metadata),
        length_bytes: metadata.len(),
        modified: (
            std::os::unix::fs::MetadataExt::mtime(&metadata),
            std::os::unix::fs::MetadataExt::mtime_nsec(&metadata),
        ),
        changed: (
            std::os::unix::fs::MetadataExt::ctime(&metadata),
            std::os::unix::fs::MetadataExt::ctime_nsec(&metadata),
        ),
    })
}

fn identity(metadata: &std::fs::Metadata) -> Identity {
    Identity {
        device: std::os::unix::fs::MetadataExt::dev(metadata),
        inode: std::os::unix::fs::MetadataExt::ino(metadata),
    }
}

/// Whether `count` files fit under [`MAX_FILES`].
fn fits(count: usize) -> bool {
    count <= MAX_FILES
}

fn refused(reason: &str) -> crate::model::UiError {
    crate::model::UiError::State(format!("time-travel custody: {reason}"))
}

fn io_error(context: &str, error: &std::io::Error) -> crate::model::UiError {
    crate::model::UiError::Io(format!("time-travel custody: {context}: {}", error.kind()))
}
