//! Inotify continuity witness covering `keytree/` entries during one
//! time-travel collection.
//!
//! Endpoint manifests detect a persistent change to `keytree/`, and the
//! workspace-root witness detects swaps of the top-level `keytree/` entry,
//! but neither observes a file inside `keytree/` that is temporarily created,
//! replaced or moved in during collection and restored before `recheck`. This
//! witness arms a nonblocking Linux `inotify` watch on the workspace root and
//! on `keytree/` (when present) before collection starts, then drains queued
//! events before the view is returned.

/// Non-blocking event read buffer size in bytes.
const EVENT_BUFFER_BYTES: usize = 4096;
/// Maximum inotify events drained before failing closed.
const MAX_DRAINED_EVENTS: u32 = 16_384;
/// Events that always end or invalidate a watch.
const ENDING_EVENTS: rustix::fs::inotify::ReadFlags = rustix::fs::inotify::ReadFlags::IGNORED
    .union(rustix::fs::inotify::ReadFlags::DELETE_SELF)
    .union(rustix::fs::inotify::ReadFlags::MOVE_SELF)
    .union(rustix::fs::inotify::ReadFlags::UNMOUNT)
    .union(rustix::fs::inotify::ReadFlags::QUEUE_OVERFLOW);
/// Events watched on the workspace root directory for `keytree`.
const ROOT_WATCH_FLAGS: rustix::fs::inotify::WatchFlags = rustix::fs::inotify::WatchFlags::CREATE
    .union(rustix::fs::inotify::WatchFlags::DELETE)
    .union(rustix::fs::inotify::WatchFlags::MOVE)
    .union(rustix::fs::inotify::WatchFlags::DELETE_SELF)
    .union(rustix::fs::inotify::WatchFlags::MOVE_SELF)
    .union(rustix::fs::inotify::WatchFlags::ONLYDIR);
/// Events watched inside `keytree/` when it exists before collection.
const TREE_WATCH_FLAGS: rustix::fs::inotify::WatchFlags = rustix::fs::inotify::WatchFlags::CREATE
    .union(rustix::fs::inotify::WatchFlags::DELETE)
    .union(rustix::fs::inotify::WatchFlags::MOVE)
    .union(rustix::fs::inotify::WatchFlags::MODIFY)
    .union(rustix::fs::inotify::WatchFlags::ATTRIB)
    .union(rustix::fs::inotify::WatchFlags::DELETE_SELF)
    .union(rustix::fs::inotify::WatchFlags::MOVE_SELF)
    .union(rustix::fs::inotify::WatchFlags::ONLYDIR);
/// WAL events that indicate written or renamed WAL content rather than an
/// ordinary SQLite read-only empty-WAL lifecycle.
const REVOKING_WAL_EVENTS: rustix::fs::inotify::ReadFlags = rustix::fs::inotify::ReadFlags::MODIFY
    .union(rustix::fs::inotify::ReadFlags::MOVED_FROM)
    .union(rustix::fs::inotify::ReadFlags::MOVED_TO);

/// Live inotify continuity guard held across one `explore` assembly.
pub(in crate::model::views::epistemics) struct Continuity {
    inotify: std::os::fd::OwnedFd,
    root_watch: i32,
    tree_watch: Option<i32>,
    root_identity: super::Identity,
    tree_identity: Option<super::Identity>,
}

impl Continuity {
    /// Arm watches on `root` and `root/keytree` (when present) before reading.
    pub(in crate::model::views::epistemics) fn arm(
        root: &std::path::Path,
    ) -> Result<Self, crate::model::UiError> {
        let inotify = rustix::fs::inotify::init(
            rustix::fs::inotify::CreateFlags::NONBLOCK | rustix::fs::inotify::CreateFlags::CLOEXEC,
        )
        .map_err(|_| unavailable())?;
        let root_watch = rustix::fs::inotify::add_watch(&inotify, root, ROOT_WATCH_FLAGS)
            .map_err(|_| unavailable())?;
        let root_identity = dir_identity(root)?;
        let tree_path = root.join(mneme_store::keytree::KEYTREE_DIRECTORY);
        let (tree_watch, tree_identity) = arm_tree(&inotify, &tree_path, root_watch)?;
        debug_assert!(root_watch >= 0);
        debug_assert_ne!(Some(root_watch), tree_watch);
        Ok(Self {
            inotify,
            root_watch,
            tree_watch,
            root_identity,
            tree_identity,
        })
    }

    /// Refuse if any key-tree entry or in-tree key material changed while
    /// collection ran, or if the watch was invalidated or overflowed.
    pub(in crate::model::views::epistemics) fn require_quiet(
        &self,
        root: &std::path::Path,
    ) -> Result<(), crate::model::UiError> {
        let mut buffer = [std::mem::MaybeUninit::<u8>::uninit(); EVENT_BUFFER_BYTES];
        let mut events = rustix::fs::inotify::Reader::new(&self.inotify, &mut buffer);
        let mut drained = 0_u32;
        let mut is_drained = false;
        while drained < MAX_DRAINED_EVENTS {
            match events.next() {
                Ok(event) => {
                    if self.is_revoking(&event) {
                        return Err(changed());
                    }
                    drained = drained.saturating_add(1);
                }
                Err(rustix::io::Errno::AGAIN) => {
                    is_drained = true;
                    break;
                }
                Err(rustix::io::Errno::INTR) => {}
                Err(_) => return Err(changed()),
            }
        }
        if !is_drained {
            return Err(changed());
        }
        if dir_identity(root)? != self.root_identity {
            return Err(changed());
        }
        verify_tree_identity(root, self.tree_identity)?;
        debug_assert!(self.root_watch >= 0);
        debug_assert!(is_drained);
        Ok(())
    }

    fn is_revoking(&self, event: &rustix::fs::inotify::Event<'_>) -> bool {
        debug_assert!(self.root_watch >= 0);
        let flags = event.events();
        if flags.intersects(ENDING_EVENTS) {
            return true;
        }
        let name = event.file_name().map(std::ffi::CStr::to_bytes);
        if event.wd() == self.root_watch {
            return name == Some(mneme_store::keytree::KEYTREE_DIRECTORY.as_bytes());
        }
        if Some(event.wd()) == self.tree_watch {
            return is_revoking_tree_event(name, flags);
        }
        true
    }
}

fn arm_tree(
    inotify: &std::os::fd::OwnedFd,
    tree_path: &std::path::Path,
    root_watch: i32,
) -> Result<(Option<i32>, Option<super::Identity>), crate::model::UiError> {
    let watch = match rustix::fs::inotify::add_watch(inotify, tree_path, TREE_WATCH_FLAGS) {
        Ok(watch) => watch,
        Err(rustix::io::Errno::NOENT | rustix::io::Errno::NOTDIR) => return Ok((None, None)),
        Err(_) => return Err(changed()),
    };
    if watch == root_watch {
        return Err(changed());
    }
    let identity = dir_identity(tree_path)?;
    debug_assert!(watch >= 0);
    debug_assert_ne!(watch, root_watch);
    Ok((Some(watch), Some(identity)))
}

fn verify_tree_identity(
    root: &std::path::Path,
    expected: Option<super::Identity>,
) -> Result<(), crate::model::UiError> {
    let tree_path = root.join(mneme_store::keytree::KEYTREE_DIRECTORY);
    match (expected, std::fs::symlink_metadata(&tree_path)) {
        (None, Err(error)) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        (Some(expected), Ok(metadata)) if metadata.file_type().is_dir() => {
            if super::witness(&metadata).identity == expected {
                Ok(())
            } else {
                Err(changed())
            }
        }
        (None, Ok(_)) | (None, Err(_)) | (Some(_), Ok(_)) | (Some(_), Err(_)) => Err(changed()),
    }
}

fn is_revoking_tree_event(name: Option<&[u8]>, flags: rustix::fs::inotify::ReadFlags) -> bool {
    let Some(bytes) = name else {
        return true;
    };
    if bytes.len() > b"-shm".len() && bytes.ends_with(b"-shm") {
        return false;
    }
    if bytes.len() > b"-wal".len() && bytes.ends_with(b"-wal") {
        return flags.intersects(REVOKING_WAL_EVENTS);
    }
    true
}

fn dir_identity(path: &std::path::Path) -> Result<super::Identity, crate::model::UiError> {
    let metadata = std::fs::symlink_metadata(path).map_err(|_| unavailable())?;
    if !metadata.file_type().is_dir() {
        return Err(changed());
    }
    Ok(super::witness(&metadata).identity)
}

fn unavailable() -> crate::model::UiError {
    crate::model::UiError::Conflict(
        "the encryption key tree continuity watch could not be armed".to_owned(),
    )
}

fn changed() -> crate::model::UiError {
    crate::model::UiError::Conflict(
        "the encryption key tree changed since the time-travel view was read".to_owned(),
    )
}
