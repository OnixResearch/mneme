//! The relay's on-disk store, initialized once explicitly and afterwards
//! reached only through directory handles.
//!
//! ```text
//! <store>/.aspen-relay/lock          exclusive lock held for the relay's lifetime
//! <store>/.aspen-relay/state.json    barriers, committed manifests, curator cursors
//! <store>/.aspen-relay/objects/<sha256>   immutable artifact bytes, by digest
//! ```
//!
//! [`Store::initialize`] (`mneme exchange aspen-init-store`) is the only way a
//! store comes into being: it requires an absent or empty store root, builds
//! `.aspen-relay` privately, renames it into place, and syncs the root and its
//! parent so the initialized store survives power loss. [`Store::open`]
//! (`aspen-serve`) never initializes: a missing `.aspen-relay` or state
//! document is lost state and is refused, never mistaken for an empty store
//! whose barriers could be skipped. A root holding anything else (such as the
//! phase-1 `<store>/<device>/…` layout) is refused with a migration procedure.
//!
//! The root itself is reached one component at a time from `/` (or the
//! working directory) through held directory handles with `O_NOFOLLOW |
//! O_DIRECTORY`, and nothing is re-resolved by name afterwards. A symlinked
//! component is refused unless only root could have placed it: a root-owned
//! link inside a root-owned directory that no group or other user may write
//! (as systemd's `/var/lib/<name> -> private/<name>` for `DynamicUser=`
//! units). Any link a non-root user could create or replace is refused.
//! Every path below it is opened with `openat` relative to a held handle,
//! `O_NOFOLLOW` and `O_NONBLOCK`, so a symlink is refused and a FIFO or device
//! is rejected by type without ever blocking the relay. Replacements go
//! through a uniquely named temporary file that is synced, renamed into place,
//! and followed by a sync of its directory, so an acknowledged barrier or
//! commit survives power loss. Artifact bytes are staged under their digest
//! only after the state naming them has been validated and encoded, and
//! before that state is committed; opening the store removes, within a fixed
//! bound, any object or temporary no committed record names (left by a crash
//! between those steps). A second relay on the same store is refused while
//! the first holds the lock.

use std::io::{Read as _, Write as _};

const RELAY_DIRECTORY: &str = ".aspen-relay";
const STATE_FILE: &str = "state.json";
const LOCK_FILE: &str = "lock";
const OBJECTS_DIRECTORY: &str = "objects";
const INIT_PREFIX: &str = ".aspen-relay-init";
/// Most store-root entries inspected when classifying a root.
const MAX_ROOT_ENTRIES: usize = 1_024;
/// Most directory entries one open sweeps for orphans.
const MAX_SWEEP_ENTRIES: usize =
    super::state::MAX_TRACKED_BUNDLES + super::state::MAX_TRACKED_CHUNKS + 4_096;

static TEMPORARY_COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

fn directory_flags() -> rustix::fs::OFlags {
    rustix::fs::OFlags::RDONLY
        | rustix::fs::OFlags::DIRECTORY
        | rustix::fs::OFlags::NOFOLLOW
        | rustix::fs::OFlags::CLOEXEC
}

fn private_mode() -> rustix::fs::Mode {
    rustix::fs::Mode::from_raw_mode(0o700)
}

fn file_mode() -> rustix::fs::Mode {
    rustix::fs::Mode::from_raw_mode(0o600)
}

fn failure(action: &str, error: impl std::fmt::Display) -> String {
    format!("relay store: {action}: {error}")
}

/// What one open removed as crash leftovers.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Swept {
    pub(super) orphans: u64,
}

/// An open relay store.
pub(super) struct Store {
    path: std::path::PathBuf,
    relay: std::os::fd::OwnedFd,
    objects: std::os::fd::OwnedFd,
    swept: Swept,
    /// Held for the relay's lifetime; dropping it releases the store.
    _lock: std::fs::File,
}

impl Store {
    /// Initialize a new store at `path`, which must be absent or empty.
    pub(super) fn initialize(path: &std::path::Path) -> Result<(), String> {
        let root = open_root(path, true)?;
        match rustix::fs::openat(
            &root,
            RELAY_DIRECTORY,
            directory_flags(),
            rustix::fs::Mode::empty(),
        ) {
            Ok(_) => {
                return Err(format!(
                    "relay store {} is already initialized",
                    path.display()
                ));
            }
            Err(rustix::io::Errno::NOENT) => {}
            Err(error) => return Err(failure("inspect .aspen-relay", error)),
        }
        if let Some(name) = foreign_entry(&root)? {
            return Err(format!(
                "relay store {} is not empty (it holds {name:?}); initialize an empty or absent directory",
                path.display()
            ));
        }
        initialize(&root)
    }

    /// Open and lock the initialized store at `path`, removing crash orphans.
    pub(super) fn open(path: &std::path::Path) -> Result<Self, String> {
        let root = open_root(path, false)?;
        let relay = match rustix::fs::openat(
            &root,
            RELAY_DIRECTORY,
            directory_flags(),
            rustix::fs::Mode::empty(),
        ) {
            Ok(relay) => relay,
            Err(rustix::io::Errno::NOENT) => {
                if let Some(name) = foreign_entry(&root)? {
                    return Err(legacy_layout(path, &name));
                }
                return Err(format!(
                    "relay store {} is not initialized (no .aspen-relay): if it was never initialized run `mneme exchange aspen-init-store --store {}` once; if its state was lost, the relay refuses to serve without its barriers",
                    path.display(),
                    path.display()
                ));
            }
            Err(error) => {
                return Err(failure(
                    "open .aspen-relay (it must be a real directory)",
                    error,
                ));
            }
        };
        if let Some(name) = foreign_entry(&root)? {
            return Err(legacy_layout(path, &name));
        }
        let lock = lock_store(&relay)?;
        let objects = rustix::fs::openat(
            &relay,
            OBJECTS_DIRECTORY,
            directory_flags(),
            rustix::fs::Mode::empty(),
        )
        .map_err(|error| failure("open objects directory (lost or replaced store)", error))?;
        let mut store = Self {
            path: path.to_path_buf(),
            relay,
            objects,
            swept: Swept::default(),
            _lock: lock,
        };
        let state = store.load_state()?;
        store.swept = store.sweep(&state)?;
        Ok(store)
    }

    pub(super) fn path(&self) -> &std::path::Path {
        &self.path
    }

    pub(super) fn swept(&self) -> Swept {
        self.swept
    }

    /// Read the relay state; a missing document is lost state, not empty state.
    pub(super) fn load_state(&self) -> Result<super::state::RelayState, String> {
        let bytes = match read_regular(&self.relay, STATE_FILE, super::state::MAX_STATE_BYTES) {
            Ok(bytes) => bytes,
            Err(ReadFailure::Missing) => {
                return Err(
                    "relay state is lost: the initialized store has no state.json; refusing to serve without its barriers"
                        .to_owned(),
                );
            }
            Err(ReadFailure::Other(detail)) => return Err(format!("relay state: {detail}")),
        };
        super::state::RelayState::decode(&bytes)
    }

    /// Durably replace the relay state, refusing one it could not read back.
    pub(super) fn save_state(&self, state: &super::state::RelayState) -> Result<(), String> {
        self.save_encoded(&state.encode(super::state::MAX_STATE_BYTES)?)
    }

    /// Durably replace the relay state with an already encoded document.
    pub(super) fn save_encoded(&self, encoded: &[u8]) -> Result<(), String> {
        replace_durably(&self.relay, STATE_FILE, encoded)
    }

    /// Stage immutable bytes under their SHA-256 digest.
    pub(super) fn put_object(&self, sha256: &str, bytes: &[u8]) -> Result<(), String> {
        if !super::manifest::is_digest_hex(sha256) {
            return Err("object name must be a sha256 digest".to_owned());
        }
        // Bytes already staged under this digest are kept; anything else there
        // (partial, corrupt, or a link) is replaced, never followed.
        if let Ok(existing) = read_regular(&self.objects, sha256, bytes.len())
            && super::sha256_hex(&existing) == sha256
        {
            return Ok(());
        }
        replace_durably(&self.objects, sha256, bytes)
    }

    /// Read the bytes staged under `sha256`, verifying them against it.
    pub(super) fn read_object(&self, sha256: &str, max_bytes: usize) -> Result<Vec<u8>, String> {
        if !super::manifest::is_digest_hex(sha256) {
            return Err("object name must be a sha256 digest".to_owned());
        }
        let bytes =
            read_regular(&self.objects, sha256, max_bytes).map_err(|failure| match failure {
                ReadFailure::Missing => format!("stored object {sha256} is missing"),
                ReadFailure::Other(detail) => format!("stored object {sha256}: {detail}"),
            })?;
        if super::sha256_hex(&bytes) != sha256 {
            return Err(format!("stored object {sha256} does not match its digest"));
        }
        Ok(bytes)
    }

    /// Remove every object no committed record names, and every abandoned
    /// temporary, inspecting at most [`MAX_SWEEP_ENTRIES`] entries. The store
    /// lock is held, so nothing in flight can be mistaken for an orphan.
    fn sweep(&self, state: &super::state::RelayState) -> Result<Swept, String> {
        let referenced = state.referenced_objects();
        let mut orphans = 0_u64;
        for (directory, holds_objects) in [(&self.objects, true), (&self.relay, false)] {
            let names = entry_names(directory, MAX_SWEEP_ENTRIES)?;
            for name in names {
                let is_temporary = name.starts_with('.') && name.ends_with(".tmp");
                let is_orphan_object = holds_objects && !referenced.contains(name.as_str());
                if !(is_temporary || is_orphan_object) {
                    continue;
                }
                match rustix::fs::unlinkat(directory, name.as_str(), rustix::fs::AtFlags::empty()) {
                    Ok(()) | Err(rustix::io::Errno::NOENT) => {
                        orphans = orphans.saturating_add(1);
                    }
                    Err(error) => return Err(failure(&format!("remove orphan {name}"), error)),
                }
            }
        }
        if orphans > 0 {
            rustix::fs::fsync(&self.objects).map_err(|error| failure("sync objects", error))?;
        }
        Ok(Swept { orphans })
    }
}

fn legacy_layout(path: &std::path::Path, name: &str) -> String {
    format!(
        "relay store {} holds {name:?}, which is not part of a relay store: this is the phase-1 `<store>/<device>/…` layout (or foreign files), whose bundles were never verified. Move it aside, run `mneme exchange aspen-init-store --store {}`, and re-push from every device with `mneme exchange aspen-push`",
        path.display(),
        path.display()
    )
}

/// Flags for a handle used only to look names up beneath it.
#[cfg(any(target_os = "linux", target_os = "android"))]
fn lookup_flags() -> rustix::fs::OFlags {
    rustix::fs::OFlags::PATH
        | rustix::fs::OFlags::DIRECTORY
        | rustix::fs::OFlags::NOFOLLOW
        | rustix::fs::OFlags::CLOEXEC
}

#[cfg(not(any(target_os = "linux", target_os = "android")))]
fn lookup_flags() -> rustix::fs::OFlags {
    directory_flags()
}

/// A readable handle on the directory a lookup handle names.
fn readable(directory: &std::os::fd::OwnedFd) -> Result<std::os::fd::OwnedFd, String> {
    rustix::fs::openat(directory, ".", directory_flags(), rustix::fs::Mode::empty())
        .map_err(|error| failure("open store directory", error))
}

/// Whether `name` in `directory` is a link only root could have placed: the
/// link and the directory are root-owned and the directory is not writable
/// by group or others.
fn root_placed_link(directory: &std::os::fd::OwnedFd, name: &std::ffi::OsStr) -> bool {
    let Ok(link) = rustix::fs::statat(directory, name, rustix::fs::AtFlags::SYMLINK_NOFOLLOW)
    else {
        return false;
    };
    let Ok(holder) = rustix::fs::fstat(directory) else {
        return false;
    };
    rustix::fs::FileType::from_raw_mode(link.st_mode) == rustix::fs::FileType::Symlink
        && link.st_uid == 0
        && holder.st_uid == 0
        && holder.st_mode & 0o022 == 0
}

/// Most root-placed links one store path resolution follows.
const MAX_FOLLOWED_LINKS: usize = 32;

/// The lookup handle a walk of `path` starts from: `/` or the working directory.
fn walk_start(path: &std::path::Path) -> Result<std::os::fd::OwnedFd, String> {
    let start = if path.is_absolute() { "/" } else { "." };
    rustix::fs::open(start, lookup_flags(), rustix::fs::Mode::empty())
        .map_err(|error| failure("open starting directory", error))
}

/// The names `path` walks through, refusing `..` (and prefixes) so every
/// step stays beneath a handle the walk already checked.
fn walk_names(
    path: &std::path::Path,
    shown: &std::path::Path,
) -> Result<std::collections::VecDeque<std::ffi::OsString>, String> {
    let mut names = std::collections::VecDeque::new();
    for component in path.components() {
        match component {
            std::path::Component::RootDir | std::path::Component::CurDir => {}
            std::path::Component::Normal(name) => names.push_back(name.to_os_string()),
            std::path::Component::ParentDir | std::path::Component::Prefix(_) => {
                return Err(format!(
                    "relay store path {} must not contain `..`, including in a link target ({})",
                    shown.display(),
                    path.display()
                ));
            }
        }
    }
    Ok(names)
}

/// Open the store root by walking `path` one component at a time through
/// held `O_NOFOLLOW` handles, never following a link a non-root user could
/// have placed. A link root placed in a root-owned, non-shared directory
/// (systemd `DynamicUser=`'s `/var/lib/<name>` → `private/<name>`) is not
/// followed by the kernel: its target is read and walked under exactly the
/// same per-component policy, so a further link in a less trusted directory
/// is refused. With `create`, missing components are created privately and
/// their parents synced.
fn open_root(path: &std::path::Path, create: bool) -> Result<std::os::fd::OwnedFd, String> {
    let mut current = walk_start(path)?;
    let mut pending = walk_names(path, path)?;
    let mut followed = 0_usize;
    while let Some(name) = pending.pop_front() {
        let name = name.as_os_str();
        let next = match rustix::fs::openat(
            &current,
            name,
            lookup_flags(),
            rustix::fs::Mode::empty(),
        ) {
            Ok(next) => next,
            Err(rustix::io::Errno::NOENT) if create => {
                rustix::fs::mkdirat(&current, name, private_mode())
                    .map_err(|error| failure("create store directory", error))?;
                rustix::fs::fsync(readable(&current)?)
                    .map_err(|error| failure("sync created directory's parent", error))?;
                rustix::fs::openat(&current, name, lookup_flags(), rustix::fs::Mode::empty())
                    .map_err(|error| failure("open created store directory", error))?
            }
            Err(rustix::io::Errno::NOENT) => {
                return Err(format!(
                    "relay store {} does not exist; initialize it with `mneme exchange aspen-init-store --store {}`",
                    path.display(),
                    path.display()
                ));
            }
            Err(rustix::io::Errno::LOOP | rustix::io::Errno::NOTDIR)
                if root_placed_link(&current, name) =>
            {
                followed = followed.saturating_add(1);
                if followed > MAX_FOLLOWED_LINKS {
                    return Err(format!(
                        "relay store path {} follows more than {MAX_FOLLOWED_LINKS} links",
                        path.display()
                    ));
                }
                let target = rustix::fs::readlinkat(&current, name, Vec::new())
                    .map_err(|error| failure("read root-placed store path link", error))?;
                let target = std::path::PathBuf::from(
                    <std::ffi::OsString as std::os::unix::ffi::OsStringExt>::from_vec(
                        target.into_bytes(),
                    ),
                );
                let mut resolved = walk_names(&target, path)?;
                resolved.append(&mut pending);
                pending = resolved;
                if target.is_absolute() {
                    current = walk_start(&target)?;
                }
                // A relative target resolves from the link's own directory,
                // which `current` still is.
                continue;
            }
            Err(rustix::io::Errno::LOOP | rustix::io::Errno::NOTDIR) => {
                return Err(format!(
                    "relay store path {}: component {name:?} is a symlink or not a directory; only links root placed in a root-owned, non-shared directory are followed",
                    path.display()
                ));
            }
            Err(error) => return Err(failure("open store path", error)),
        };
        current = next;
    }
    readable(&current)
}

/// The names in `directory`, other than `.` and `..`, refusing more than `max`.
fn entry_names(directory: &std::os::fd::OwnedFd, max: usize) -> Result<Vec<String>, String> {
    let mut reader =
        rustix::fs::Dir::read_from(directory).map_err(|error| failure("list directory", error))?;
    let mut names = Vec::new();
    while let Some(entry) = reader.read() {
        let entry = entry.map_err(|error| failure("list directory", error))?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if name == "." || name == ".." {
            continue;
        }
        if names.len() >= max {
            return Err(format!(
                "relay store: a directory holds more than {max} entries; refusing to scan it"
            ));
        }
        names.push(name);
    }
    Ok(names)
}

/// The first root entry that is neither `.aspen-relay` nor an abandoned
/// initialization directory.
fn foreign_entry(root: &std::os::fd::OwnedFd) -> Result<Option<String>, String> {
    Ok(entry_names(root, MAX_ROOT_ENTRIES)?
        .into_iter()
        .find(|name| name != RELAY_DIRECTORY && !name.starts_with(INIT_PREFIX)))
}

/// Build `.aspen-relay` privately, then publish it whole.
fn initialize(root: &std::os::fd::OwnedFd) -> Result<(), String> {
    let staging = format!("{INIT_PREFIX}.{}.{}", std::process::id(), next_counter());
    rustix::fs::mkdirat(root, staging.as_str(), private_mode())
        .map_err(|error| failure("create initialization directory", error))?;
    let built = build_initial(root, &staging);
    if let Err(detail) = built {
        discard_initial(root, &staging);
        return Err(detail);
    }
    match rustix::fs::renameat(root, staging.as_str(), root, RELAY_DIRECTORY) {
        Ok(()) => rustix::fs::fsync(root).map_err(|error| failure("sync store directory", error)),
        Err(error) => {
            discard_initial(root, &staging);
            Err(failure("publish initialized store", error))
        }
    }
}

fn build_initial(root: &std::os::fd::OwnedFd, staging: &str) -> Result<(), String> {
    let directory = rustix::fs::openat(root, staging, directory_flags(), rustix::fs::Mode::empty())
        .map_err(|error| failure("open initialization directory", error))?;
    rustix::fs::mkdirat(&directory, OBJECTS_DIRECTORY, private_mode())
        .map_err(|error| failure("create objects directory", error))?;
    let initial = super::state::RelayState::default().encode(super::state::MAX_STATE_BYTES)?;
    replace_durably(&directory, STATE_FILE, &initial)?;
    rustix::fs::fsync(&directory).map_err(|error| failure("sync initialization directory", error))
}

/// Best-effort removal of an abandoned initialization directory.
fn discard_initial(root: &std::os::fd::OwnedFd, staging: &str) {
    if let Ok(directory) =
        rustix::fs::openat(root, staging, directory_flags(), rustix::fs::Mode::empty())
    {
        for name in [STATE_FILE, LOCK_FILE] {
            if let Err(error) = rustix::fs::unlinkat(&directory, name, rustix::fs::AtFlags::empty())
                && error != rustix::io::Errno::NOENT
            {
                eprintln!("aspen relay: discard {staging}/{name}: {error}");
            }
        }
        if let Err(error) = rustix::fs::unlinkat(
            &directory,
            OBJECTS_DIRECTORY,
            rustix::fs::AtFlags::REMOVEDIR,
        ) && error != rustix::io::Errno::NOENT
        {
            eprintln!("aspen relay: discard {staging}/{OBJECTS_DIRECTORY}: {error}");
        }
    }
    if let Err(error) = rustix::fs::unlinkat(root, staging, rustix::fs::AtFlags::REMOVEDIR) {
        eprintln!("aspen relay: discard {staging}: {error}");
    }
}

fn lock_store(relay: &std::os::fd::OwnedFd) -> Result<std::fs::File, String> {
    let fd = rustix::fs::openat(
        relay,
        LOCK_FILE,
        rustix::fs::OFlags::RDWR
            | rustix::fs::OFlags::CREATE
            | rustix::fs::OFlags::NOFOLLOW
            | rustix::fs::OFlags::NONBLOCK
            | rustix::fs::OFlags::CLOEXEC,
        file_mode(),
    )
    .map_err(|error| failure("open store lock", error))?;
    let file = std::fs::File::from(fd);
    let is_file = file
        .metadata()
        .map_err(|error| failure("inspect store lock", error))?
        .file_type()
        .is_file();
    if !is_file {
        return Err("relay store lock is not a regular file".to_owned());
    }
    match file.try_lock() {
        Ok(()) => Ok(file),
        Err(std::fs::TryLockError::WouldBlock) => Err(
            "relay store is locked by another running relay; one store serves one relay".to_owned(),
        ),
        Err(std::fs::TryLockError::Error(error)) => Err(failure("lock store", error)),
    }
}

fn next_counter() -> u64 {
    TEMPORARY_COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

/// Write `bytes` to `name` in `directory` via a synced temporary, rename, and
/// directory sync.
fn replace_durably(
    directory: &std::os::fd::OwnedFd,
    name: &str,
    bytes: &[u8],
) -> Result<(), String> {
    let temporary = format!(".{name}.{}.{}.tmp", std::process::id(), next_counter());
    let fd = rustix::fs::openat(
        directory,
        temporary.as_str(),
        rustix::fs::OFlags::WRONLY
            | rustix::fs::OFlags::CREATE
            | rustix::fs::OFlags::EXCL
            | rustix::fs::OFlags::NOFOLLOW
            | rustix::fs::OFlags::CLOEXEC,
        file_mode(),
    )
    .map_err(|error| failure("create temporary", error))?;
    let mut file = std::fs::File::from(fd);
    let written = file
        .write_all(bytes)
        .and_then(|()| file.sync_all())
        .map_err(|error| failure("write temporary", error))
        .and_then(|()| {
            rustix::fs::renameat(directory, temporary.as_str(), directory, name)
                .map_err(|error| failure("rename into place", error))
        });
    if let Err(detail) = written {
        if let Err(error) =
            rustix::fs::unlinkat(directory, temporary.as_str(), rustix::fs::AtFlags::empty())
        {
            eprintln!("aspen relay: remove {temporary}: {error}");
        }
        return Err(detail);
    }
    rustix::fs::fsync(directory).map_err(|error| failure("sync directory", error))
}

enum ReadFailure {
    Missing,
    Other(String),
}

/// Read a regular file beneath `directory` without following a link, without
/// blocking on a FIFO or device (it is opened non-blocking and refused by
/// type), and without reading more than `max_bytes`.
fn read_regular(
    directory: &std::os::fd::OwnedFd,
    name: &str,
    max_bytes: usize,
) -> Result<Vec<u8>, ReadFailure> {
    let fd = match rustix::fs::openat(
        directory,
        name,
        rustix::fs::OFlags::RDONLY
            | rustix::fs::OFlags::NOFOLLOW
            | rustix::fs::OFlags::NONBLOCK
            | rustix::fs::OFlags::NOCTTY
            | rustix::fs::OFlags::CLOEXEC,
        rustix::fs::Mode::empty(),
    ) {
        Ok(fd) => fd,
        Err(rustix::io::Errno::NOENT) => return Err(ReadFailure::Missing),
        Err(error) => return Err(ReadFailure::Other(format!("open {name}: {error}"))),
    };
    let file = std::fs::File::from(fd);
    let metadata = file
        .metadata()
        .map_err(|error| ReadFailure::Other(format!("inspect {name}: {error}")))?;
    if !metadata.file_type().is_file() {
        return Err(ReadFailure::Other(format!("{name} is not a regular file")));
    }
    let cap = u64::try_from(max_bytes)
        .map_err(|error| ReadFailure::Other(format!("read limit for {name}: {error}")))?;
    if metadata.len() > cap {
        return Err(ReadFailure::Other(format!(
            "{name} exceeds {max_bytes} bytes"
        )));
    }
    let mut bytes = Vec::new();
    file.take(cap.saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(|error| ReadFailure::Other(format!("read {name}: {error}")))?;
    if bytes.len() > max_bytes {
        return Err(ReadFailure::Other(format!(
            "{name} exceeds {max_bytes} bytes"
        )));
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(error: impl std::fmt::Display) -> String {
        error.to_string()
    }

    /// Make a FIFO at `path`: `mknodat` where rustix offers it, the system
    /// `mkfifo` utility on Apple targets, where it does not.
    #[cfg(not(target_vendor = "apple"))]
    fn make_fifo(path: &std::path::Path) -> Result<(), String> {
        rustix::fs::mknodat(
            rustix::fs::CWD,
            path,
            rustix::fs::FileType::Fifo,
            rustix::fs::Mode::from_raw_mode(0o600),
            0,
        )
        .map_err(text)
    }

    #[cfg(target_vendor = "apple")]
    fn make_fifo(path: &std::path::Path) -> Result<(), String> {
        let status = std::process::Command::new("mkfifo")
            .arg("-m")
            .arg("600")
            .arg(path)
            .status()
            .map_err(text)?;
        if status.success() {
            Ok(())
        } else {
            Err(format!("mkfifo {} failed: {status}", path.display()))
        }
    }

    #[test]
    fn a_store_is_initialized_explicitly_locked_durable_and_refuses_lost_state_and_links()
    -> Result<(), String> {
        let dir = tempfile::tempdir().map_err(text)?;
        let path = dir.path().join("store");
        assert!(Store::open(&path).is_err_and(|detail| detail.contains("aspen-init-store")));
        Store::initialize(&path)?;
        assert!(Store::initialize(&path).is_err_and(|detail| detail.contains("already")));
        let store = Store::open(&path)?;
        assert!(Store::open(&path).is_err_and(|detail| detail.contains("locked")));
        let mut state = store.load_state()?;
        state.set_curated("user:shared".to_owned(), "0".repeat(32))?;
        store.save_state(&state)?;
        let bytes = b"artifact";
        let digest = super::super::sha256_hex(bytes);
        store.put_object(&digest, bytes)?;
        assert!(store.read_object(&digest, 4).is_err());
        drop(store);

        // An object no committed record names is a crash orphan: removed.
        let reopened = Store::open(&path)?;
        assert_eq!(reopened.swept().orphans, 1);
        assert!(reopened.read_object(&digest, 64).is_err());
        assert_eq!(
            reopened.load_state()?.curated("user:shared").map(str::len),
            Some(32)
        );
        drop(reopened);

        let objects = path.join(RELAY_DIRECTORY).join(OBJECTS_DIRECTORY);
        let elsewhere = dir.path().join("elsewhere");
        std::fs::write(&elsewhere, b"secret").map_err(text)?;
        let linked = super::super::sha256_hex(b"secret");
        let store = Store::open(&path)?;
        std::os::unix::fs::symlink(&elsewhere, objects.join(&linked)).map_err(text)?;
        assert!(store.read_object(&linked, 64).is_err());
        drop(store);
        assert_eq!(std::fs::read(&elsewhere).map_err(text)?, b"secret");

        // Losing the relay directory, or only its state, is never a reset.
        std::fs::remove_file(path.join(RELAY_DIRECTORY).join(STATE_FILE)).map_err(text)?;
        assert!(Store::open(&path).is_err_and(|detail| detail.contains("lost")));
        std::fs::remove_dir_all(path.join(RELAY_DIRECTORY)).map_err(text)?;
        assert!(Store::open(&path).is_err_and(|detail| detail.contains("not initialized")));
        Ok(())
    }

    #[test]
    fn a_fifo_never_blocks_the_relay_and_a_symlinked_ancestor_is_refused() -> Result<(), String> {
        let dir = tempfile::tempdir().map_err(text)?;
        let path = dir.path().join("store");
        Store::initialize(&path)?;
        let digest = "a".repeat(64);
        let fifo = path
            .join(RELAY_DIRECTORY)
            .join(OBJECTS_DIRECTORY)
            .join(&digest);
        make_fifo(&fifo)?;
        let objects = rustix::fs::open(
            path.join(RELAY_DIRECTORY).join(OBJECTS_DIRECTORY),
            directory_flags(),
            rustix::fs::Mode::empty(),
        )
        .map_err(text)?;
        assert!(matches!(
            read_regular(&objects, &digest, 64),
            Err(ReadFailure::Other(detail)) if detail.contains("not a regular file")
        ));

        let link = dir.path().join("link");
        std::os::unix::fs::symlink(dir.path(), &link).map_err(text)?;
        assert!(
            Store::open(&link.join("store"))
                .is_err_and(|detail| detail.contains("symlink or not a directory"))
        );
        Ok(())
    }

    #[test]
    fn a_phase_one_layout_is_refused_with_a_migration_procedure() -> Result<(), String> {
        let dir = tempfile::tempdir().map_err(text)?;
        let path = dir.path().join("store");
        std::fs::create_dir_all(path.join("node-a")).map_err(text)?;
        std::fs::write(path.join("node-a").join("bundle.json"), b"{}").map_err(text)?;
        assert!(Store::open(&path).is_err_and(|detail| detail.contains("phase-1")));
        assert!(Store::initialize(&path).is_err_and(|detail| detail.contains("not empty")));
        Ok(())
    }
}
