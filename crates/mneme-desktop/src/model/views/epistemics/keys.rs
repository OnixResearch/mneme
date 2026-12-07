//! The key-tree state a view's custody binds.
//!
//! An encrypted scope is readable only while its key tree under
//! [`mneme_store::keytree::KEYTREE_DIRECTORY`] is present, and the ledger does
//! not record that: removing or replacing the key tree changes no barrier,
//! generation or suppression, yet a cold read now refuses the content
//! (`mneme_store::payload::decrypt_enc_frame`). Custody therefore binds the
//! directory itself, and every sample of it carries a witness of what could
//! have changed it unseen: the workspace directory that holds it (device,
//! inode, modification and change times), read after the key tree. Creating,
//! removing or renaming any entry there moves that witness, so a key tree
//! swapped in after one sample and swapped back out before the next (one
//! that was available only while a view was collected) leaves the two
//! samples unequal, whether the key tree was absent or present around it.
//! Any other entry created or removed there (the ledger's write-ahead files
//! come and go with its last connection) does too, so two samples that
//! differ only in that witness say the key custody could not be confirmed
//! ([`is_unconfirmed`]), not that a key tree changed.
//!
//! A present key tree also binds the directory's identity and a complete
//! manifest of the regular files directly under it (name, device, inode,
//! length, modification and change times), listed only while the
//! directory's own identity and change state hold still: a directory that
//! changed while it was listed is listed again, up to [`LISTING_ATTEMPTS`]
//! times, then refused. The directory's change times bind the listing, not
//! the custody: reading an encrypted record opens the scope's key database,
//! whose write-ahead files come and go in that directory, so every read
//! moves them while no key changes. Two manifests that differ only in those
//! write-ahead files are sampled again ([`settled`]) before the difference
//! counts: they can carry real key changes, so they are never ignored.
//!
//! A key-tree path that is not a plain directory, or a key tree holding a
//! symlink, nested directory or special file, is a known-invalid tree
//! ([`KeyTree::Invalid`]), observed rather than guessed at. An unreadable
//! entry is refused, as is a directory holding more files than
//! [`MAX_FILES`]. Change times are only as fine as the file system's
//! timestamps.

/// Most key-tree files one manifest lists; a larger directory is refused.
const MAX_FILES: usize = 4096;
/// Files a manifest reserves room for up front: a scope's database and its
/// write-ahead files, for a few scopes.
const EXPECTED_FILES: usize = 16;
/// Listings of a key tree that changed while it was listed, before the read
/// is refused.
const LISTING_ATTEMPTS: u32 = 3;
/// Samples taken again while a present key tree differs from the one in
/// custody only in its databases' write-ahead files.
const SETTLE_ATTEMPTS: u32 = 4;
// The longest wait doubles the first `SETTLE_ATTEMPTS - 1` times.
const _: () = assert!(SETTLE_ATTEMPTS < u32::BITS);
/// Wait before the first resample; each later one waits twice as long.
const SETTLE_BACKOFF: std::time::Duration = std::time::Duration::from_millis(5);
/// Name suffixes of a SQLite database's write-ahead log and shared-memory
/// index.
const SIDECAR_SUFFIXES: [&[u8]; 2] = [b"-wal", b"-shm"];

/// The key-tree directory as one custody read saw it, with the workspace
/// directory's state read after it.
#[derive(Clone, PartialEq, Eq)]
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub(super) enum KeyTree {
    /// No key-tree directory: no scope of the workspace is encrypted.
    Absent(Witness),
    /// The directory's identity and every regular file directly in it, as
    /// one listing saw them while the directory held still.
    Present {
        workspace: Witness,
        directory: Identity,
        files: Vec<KeyFile>,
    },
    /// Something other than a plain directory of regular files holds the
    /// key-tree path; why, in fixed words.
    Invalid(&'static str),
}

impl KeyTree {
    /// The refusal of a read that found this key tree invalid, if it is.
    pub(super) fn invalid(&self) -> Option<crate::model::UiError> {
        match self {
            KeyTree::Invalid(reason) => Some(refused(reason)),
            KeyTree::Absent(_) | KeyTree::Present { .. } => None,
        }
    }
}

/// A file-system object's device and inode.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Identity {
    device: u64,
    inode: u64,
}

/// A directory's identity and change state: creating, removing or renaming
/// an entry in it moves its modification time.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Witness {
    identity: Identity,
    /// Modification time, seconds and nanoseconds.
    modified: (i64, i64),
    /// Status-change time, seconds and nanoseconds.
    changed: (i64, i64),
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

impl KeyFile {
    /// Whether this is a database's write-ahead log or shared-memory index.
    fn is_sidecar(&self) -> bool {
        let name = self.name.as_encoded_bytes();
        SIDECAR_SUFFIXES
            .iter()
            .any(|suffix| name.len() > suffix.len() && name.ends_with(suffix))
    }
}

/// Why a sample failed: the key tree was seen to be invalid, or it could
/// not be read.
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
enum Failure {
    Invalid(&'static str),
    Unreadable(crate::model::UiError),
}

/// Read the key-tree state of the workspace at `root`.
pub(super) fn read(root: &std::path::Path) -> Result<KeyTree, crate::model::UiError> {
    match sampled(root) {
        Ok(tree) => Ok(tree),
        Err(Failure::Invalid(reason)) => Ok(KeyTree::Invalid(reason)),
        Err(Failure::Unreadable(error)) => Err(error),
    }
}

fn sampled(root: &std::path::Path) -> Result<KeyTree, Failure> {
    let directory = root.join(mneme_store::keytree::KEYTREE_DIRECTORY);
    let metadata = match std::fs::symlink_metadata(&directory) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok(KeyTree::Absent(witness_of(root)?));
        }
        Err(error) => return Err(io_error("the key tree could not be read", &error)),
    };
    if !metadata.file_type().is_dir() {
        return Err(Failure::Invalid("the key tree is not a plain directory"));
    }
    let (listed, files) = stable_listing(&directory, witness(&metadata))?;
    debug_assert!(fits(files.len()));
    debug_assert!(
        files
            .windows(2)
            .all(|pair| pair.first().map(|file| &file.name) < pair.last().map(|file| &file.name))
    );
    Ok(KeyTree::Present {
        workspace: witness_of(root)?,
        directory: listed.identity,
        files,
    })
}

/// Whether `earlier` and `later` differ only in the workspace directory's
/// witness: it changed between them, so a key tree may have come and gone,
/// but no key tree was seen to change.
pub(super) fn is_unconfirmed(earlier: &KeyTree, later: &KeyTree) -> bool {
    match (earlier, later) {
        (KeyTree::Absent(before), KeyTree::Absent(after)) => before != after,
        (
            KeyTree::Present {
                workspace: before,
                directory,
                files,
            },
            KeyTree::Present {
                workspace: after,
                directory: now,
                files: listed,
            },
        ) => before != after && directory == now && files == listed,
        (KeyTree::Absent(_) | KeyTree::Present { .. } | KeyTree::Invalid(_), _) => false,
    }
}

/// `later`, or a newer sample of the key tree at `root`: while `later`
/// differs from `earlier` only in its databases' write-ahead files (a read
/// overlapping the sample had a key database open), the tree is sampled
/// again after a short wait, at most [`SETTLE_ATTEMPTS`] times. The last
/// sample is returned whatever it shows, so a write-ahead file that stays is
/// still a difference.
pub(super) fn settled(
    root: &std::path::Path,
    earlier: &KeyTree,
    later: KeyTree,
) -> Result<KeyTree, crate::model::UiError> {
    settled_with(root, earlier, later, |attempt| {
        std::thread::sleep(SETTLE_BACKOFF.saturating_mul(1_u32 << attempt));
    })
}

/// [`settled`], waiting through `wait` before each resample.
fn settled_with(
    root: &std::path::Path,
    earlier: &KeyTree,
    later: KeyTree,
    mut wait: impl FnMut(u32),
) -> Result<KeyTree, crate::model::UiError> {
    let mut current = later;
    for attempt in 0..SETTLE_ATTEMPTS {
        if !differs_only_in_sidecars(earlier, &current) {
            return Ok(current);
        }
        wait(attempt);
        current = read(root)?;
    }
    Ok(current)
}

/// Whether two present key trees of one directory list different files,
/// but the same files once databases' write-ahead files are left out.
fn differs_only_in_sidecars(earlier: &KeyTree, later: &KeyTree) -> bool {
    let (
        KeyTree::Present {
            directory, files, ..
        },
        KeyTree::Present {
            directory: now,
            files: listed,
            ..
        },
    ) = (earlier, later)
    else {
        return false;
    };
    let keys = |files: &[KeyFile]| -> Vec<KeyFile> {
        files
            .iter()
            .filter(|file| !file.is_sidecar())
            .cloned()
            .collect()
    };
    debug_assert!(fits(files.len()));
    debug_assert!(fits(listed.len()));
    directory == now && files != listed && keys(files) == keys(listed)
}

/// A manifest of `directory` taken while its identity and change state held
/// still, starting from the state `before` read before it, and that state.
fn stable_listing(
    directory: &std::path::Path,
    before: Witness,
) -> Result<(Witness, Vec<KeyFile>), Failure> {
    let mut expected = before;
    for _ in 0..LISTING_ATTEMPTS {
        let files = manifest(directory)?;
        let after = witness_of(directory)?;
        if after == expected {
            return Ok((after, files));
        }
        expected = after;
    }
    Err(Failure::Unreadable(refused(
        "the key tree kept changing while it was listed",
    )))
}

/// The current state of the directory at `path`, never following a symlink.
fn witness_of(path: &std::path::Path) -> Result<Witness, Failure> {
    let metadata = std::fs::symlink_metadata(path)
        .map_err(|error| io_error("a key-tree witness could not be read", &error))?;
    if !metadata.file_type().is_dir() {
        return Err(Failure::Invalid(
            "a key-tree witness is not a plain directory",
        ));
    }
    Ok(witness(&metadata))
}

/// Every regular file directly under `directory`, ordered by name.
fn manifest(directory: &std::path::Path) -> Result<Vec<KeyFile>, Failure> {
    let entries = std::fs::read_dir(directory)
        .map_err(|error| io_error("the key tree could not be listed", &error))?;
    let mut files = Vec::with_capacity(EXPECTED_FILES);
    for entry in entries.take(MAX_FILES.saturating_add(1)) {
        let entry =
            entry.map_err(|error| io_error("a key-tree entry could not be read", &error))?;
        if files.len() >= MAX_FILES {
            return Err(Failure::Unreadable(refused(
                "the key tree holds more files than a custody check lists",
            )));
        }
        files.push(key_file(&entry)?);
    }
    files.sort_by(|left, right| left.name.cmp(&right.name));
    debug_assert!(fits(files.len()));
    Ok(files)
}

fn key_file(entry: &std::fs::DirEntry) -> Result<KeyFile, Failure> {
    let metadata = std::fs::symlink_metadata(entry.path())
        .map_err(|error| io_error("a key-tree file could not be read", &error))?;
    if !metadata.file_type().is_file() {
        return Err(Failure::Invalid(
            "the key tree holds a symlink, directory or special file",
        ));
    }
    debug_assert!(!metadata.file_type().is_symlink());
    debug_assert!(!entry.file_name().is_empty());
    let state = witness(&metadata);
    Ok(KeyFile {
        name: entry.file_name(),
        identity: state.identity,
        length_bytes: metadata.len(),
        modified: state.modified,
        changed: state.changed,
    })
}

fn witness(metadata: &std::fs::Metadata) -> Witness {
    Witness {
        identity: Identity {
            device: std::os::unix::fs::MetadataExt::dev(metadata),
            inode: std::os::unix::fs::MetadataExt::ino(metadata),
        },
        modified: (
            std::os::unix::fs::MetadataExt::mtime(metadata),
            std::os::unix::fs::MetadataExt::mtime_nsec(metadata),
        ),
        changed: (
            std::os::unix::fs::MetadataExt::ctime(metadata),
            std::os::unix::fs::MetadataExt::ctime_nsec(metadata),
        ),
    }
}

/// Whether `count` files fit under [`MAX_FILES`].
fn fits(count: usize) -> bool {
    count <= MAX_FILES
}

fn refused(reason: &str) -> crate::model::UiError {
    crate::model::UiError::State(format!("time-travel custody: {reason}"))
}

fn io_error(context: &str, error: &std::io::Error) -> Failure {
    Failure::Unreadable(crate::model::UiError::Io(format!(
        "time-travel custody: {context}: {}",
        error.kind()
    )))
}

#[cfg(test)]
mod tests;
