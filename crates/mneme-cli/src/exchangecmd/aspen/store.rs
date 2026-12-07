//! The relay's on-disk store, opened once and reached only through directory
//! handles.
//!
//! ```text
//! <store>/.aspen-relay/lock          exclusive lock held for the relay's lifetime
//! <store>/.aspen-relay/state.json    barriers, committed manifests, curator cursors
//! <store>/.aspen-relay/objects/<sha256>   immutable artifact bytes, by digest
//! ```
//!
//! Every path below the store root is opened with `openat` relative to a held
//! directory handle and `O_NOFOLLOW`, so a symlink at any component is refused
//! rather than followed, and final files must be regular. Replacements go
//! through a uniquely named temporary file that is synced, renamed into place,
//! and followed by a sync of its directory, so an acknowledged barrier or
//! commit survives power loss. Artifact bytes are staged under their digest
//! before the state naming them is committed, so a crash leaves at most
//! unreferenced bytes, never a name pointing at partial ones.
//!
//! The store is initialized in a private directory that is renamed into place
//! only when complete; afterwards a missing state document is reported as lost
//! state, never mistaken for an empty one. A second relay on the same store is
//! refused while the first holds the lock.

use std::io::{Read as _, Write as _};

const RELAY_DIRECTORY: &str = ".aspen-relay";
const STATE_FILE: &str = "state.json";
const LOCK_FILE: &str = "lock";
const OBJECTS_DIRECTORY: &str = "objects";
const INIT_PREFIX: &str = ".aspen-relay-init";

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

/// An open relay store.
pub(super) struct Store {
    path: std::path::PathBuf,
    relay: std::os::fd::OwnedFd,
    objects: std::os::fd::OwnedFd,
    /// Held for the relay's lifetime; dropping it releases the store.
    _lock: std::fs::File,
}

impl Store {
    /// Open (initializing on first use) and lock the store at `path`.
    pub(super) fn open(path: &std::path::Path) -> Result<Self, String> {
        std::fs::create_dir_all(path).map_err(|error| failure("create store", error))?;
        let path = std::fs::canonicalize(path).map_err(|error| failure("resolve store", error))?;
        let root = rustix::fs::open(&path, directory_flags(), rustix::fs::Mode::empty())
            .map_err(|error| failure("open store directory", error))?;
        let relay = match rustix::fs::openat(
            &root,
            RELAY_DIRECTORY,
            directory_flags(),
            rustix::fs::Mode::empty(),
        ) {
            Ok(relay) => relay,
            Err(rustix::io::Errno::NOENT) => initialize(&root)?,
            Err(error) => {
                return Err(failure(
                    "open .aspen-relay (it must be a real directory)",
                    error,
                ));
            }
        };
        let lock = lock_store(&relay)?;
        let objects = rustix::fs::openat(
            &relay,
            OBJECTS_DIRECTORY,
            directory_flags(),
            rustix::fs::Mode::empty(),
        )
        .map_err(|error| failure("open objects directory (lost or replaced store)", error))?;
        let store = Self {
            path,
            relay,
            objects,
            _lock: lock,
        };
        store.load_state()?;
        Ok(store)
    }

    pub(super) fn path(&self) -> &std::path::Path {
        &self.path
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
        let encoded = state.encode(super::state::MAX_STATE_BYTES)?;
        replace_durably(&self.relay, STATE_FILE, &encoded)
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
}

/// Build `.aspen-relay` privately, then publish it whole.
fn initialize(root: &std::os::fd::OwnedFd) -> Result<std::os::fd::OwnedFd, String> {
    let staging = format!("{INIT_PREFIX}.{}.{}", std::process::id(), next_counter());
    rustix::fs::mkdirat(root, staging.as_str(), private_mode())
        .map_err(|error| failure("create initialization directory", error))?;
    let built = build_initial(root, &staging);
    if let Err(detail) = built {
        discard_initial(root, &staging);
        return Err(detail);
    }
    match rustix::fs::renameat(root, staging.as_str(), root, RELAY_DIRECTORY) {
        Ok(()) => {
            rustix::fs::fsync(root).map_err(|error| failure("sync store directory", error))?;
        }
        Err(rustix::io::Errno::EXIST | rustix::io::Errno::NOTEMPTY) => {
            // Another relay initialized the store first; use its directory.
            discard_initial(root, &staging);
        }
        Err(error) => {
            discard_initial(root, &staging);
            return Err(failure("publish initialized store", error));
        }
    }
    rustix::fs::openat(
        root,
        RELAY_DIRECTORY,
        directory_flags(),
        rustix::fs::Mode::empty(),
    )
    .map_err(|error| failure("open .aspen-relay", error))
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
            | rustix::fs::OFlags::CLOEXEC,
        file_mode(),
    )
    .map_err(|error| failure("open store lock", error))?;
    let file = std::fs::File::from(fd);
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

/// Read a regular file beneath `directory` without following a link, and
/// without reading more than `max_bytes`.
fn read_regular(
    directory: &std::os::fd::OwnedFd,
    name: &str,
    max_bytes: usize,
) -> Result<Vec<u8>, ReadFailure> {
    let fd = match rustix::fs::openat(
        directory,
        name,
        rustix::fs::OFlags::RDONLY | rustix::fs::OFlags::NOFOLLOW | rustix::fs::OFlags::CLOEXEC,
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
    let cap = u64::try_from(max_bytes).unwrap_or(u64::MAX);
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

    #[test]
    fn a_store_is_locked_durable_and_refuses_lost_state_and_links() -> Result<(), String> {
        let dir = tempfile::tempdir().map_err(|error| error.to_string())?;
        let path = dir.path().join("store");
        let store = Store::open(&path)?;
        assert!(Store::open(&path).is_err_and(|detail| detail.contains("locked")));
        let mut state = store.load_state()?;
        state.set_curated("user:shared".to_owned(), "0".repeat(32))?;
        store.save_state(&state)?;
        let bytes = b"artifact";
        let digest = super::super::sha256_hex(bytes);
        store.put_object(&digest, bytes)?;
        assert_eq!(store.read_object(&digest, 64)?, bytes.to_vec());
        assert!(store.read_object(&digest, 4).is_err());
        drop(store);

        let reopened = Store::open(&path)?;
        assert_eq!(
            reopened.load_state()?.curated("user:shared").map(str::len),
            Some(32)
        );
        drop(reopened);

        let objects = path.join(RELAY_DIRECTORY).join(OBJECTS_DIRECTORY);
        let elsewhere = dir.path().join("elsewhere");
        std::fs::write(&elsewhere, b"secret").map_err(|error| error.to_string())?;
        let linked = super::super::sha256_hex(b"secret");
        std::os::unix::fs::symlink(&elsewhere, objects.join(&linked))
            .map_err(|error| error.to_string())?;
        let store = Store::open(&path)?;
        assert!(store.read_object(&linked, 64).is_err());
        drop(store);

        std::fs::remove_file(path.join(RELAY_DIRECTORY).join(STATE_FILE))
            .map_err(|error| error.to_string())?;
        assert!(Store::open(&path).is_err_and(|detail| detail.contains("lost")));
        Ok(())
    }
}
