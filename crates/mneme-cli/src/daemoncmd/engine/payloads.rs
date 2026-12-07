//! The files a warm answer's content and its decryption depend on.
//!
//! The stamp a warm result is keyed by is read from the ledger, which never
//! sees a payload file or a key-tree database removed, replaced or rewritten
//! behind the engine's back. Every warm result is therefore also bound to a
//! complete manifest of the workspace's payload directory (`blobs/`) and its
//! key-tree directory (`keytree/`, where an encrypted payload's decryption
//! keys live): whether each directory exists and, sorted by relative path,
//! the identity (device, inode), modification and change times of every
//! directory below it (so an entry added to or removed from a directory moves
//! its times) and the identity, length, modification and change times of
//! every regular file. A tree that does not exist is recorded with the count
//! of times either tree's name was created, removed or moved in the workspace
//! directory, which a [`Sentinel`] watches (by inotify) for as long as the
//! daemon runs, so a tree created and removed again between two captures
//! moves that record. The workspace directory's own times are no witness:
//! the engine's ledger creates and removes its SQLite `-wal` and `-shm` files
//! there on every request. A workspace directory that is no longer the one
//! watched, or a watch that could not be set up, broke or lost events
//! without a count, refuses the capture of an absent tree.
//!
//! A manifest is complete or it is not taken: a symlink, a FIFO, a socket or a
//! device anywhere in either tree, an entry that vanishes or cannot be read
//! mid-walk, a queued directory that is no longer a directory, a path
//! enumerated twice, more than [`MAX_ENTRIES`] entries, or an expired request
//! budget all refuse it, and a workspace that cannot be captured is never
//! served warm. Every entry is charged against the limit and the budget once,
//! as it is enumerated and before its path is built or queued, so a wide
//! directory (of files or of subdirectories) stops the walk at the limit or
//! the deadline; the budget is checked again before every queued directory is
//! opened and before a finished capture is returned, so a walk draining
//! already-queued directories also stops at the deadline. A cold answer is
//! cached only when the manifest captured before it was computed equals the
//! one captured after, and a warm hit captures the manifest again,
//! completely, and serves only when it is identical to the one the answer was
//! computed against, so an added, removed, replaced or rewritten file, a new
//! symlink, growth past the limit, or a deleted key tree each send the read to
//! the engine, which meets the missing key with its own refusal.

use std::os::unix::fs::MetadataExt as _;

/// Most entries (files and directories) one manifest records.
const MAX_ENTRIES: u32 = 16 * 1024;

/// The directories whose contents a warm answer depends on.
const TREES: [&str; 2] = [
    mneme_store::payload::BLOB_DIRECTORY,
    mneme_store::keytree::KEYTREE_DIRECTORY,
];

/// One recorded path.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Node {
    /// A tree root that does not exist, by how many times either tree's name
    /// had been created, removed or moved in the workspace directory.
    Absent { moved: u64 },
    /// A directory, by identity and by the times its entries move.
    Directory {
        device: u64,
        inode: u64,
        modified: (i64, i64),
        changed: (i64, i64),
    },
    /// A regular file, by what identifies its contents without reading them.
    File {
        device: u64,
        inode: u64,
        length_bytes: u64,
        modified: (i64, i64),
        changed: (i64, i64),
    },
}

/// A complete manifest of both trees at one moment.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Manifest {
    entries: Vec<(std::path::PathBuf, Node)>,
}

impl Manifest {
    /// Capture both trees under the workspace `sentinel` watches; `None` when
    /// either cannot be captured completely, holds an entry that is neither a
    /// directory nor a regular file, exceeds [`MAX_ENTRIES`], or `deadline`
    /// passes first.
    pub(super) fn capture(sentinel: &Sentinel, deadline: &super::wire::Deadline) -> Option<Self> {
        let root = sentinel.root.as_path();
        let mut walk = Walk {
            entries: Vec::new(),
            seen: 0,
            maximum: MAX_ENTRIES,
            deadline,
        };
        for tree in TREES {
            walk.charge()?;
            let relative = std::path::PathBuf::from(tree);
            match std::fs::symlink_metadata(root.join(tree)) {
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                    walk.entries.push((relative, sentinel.absent()?));
                }
                Ok(metadata) if metadata.file_type().is_dir() => walk.tree(root, relative)?,
                Ok(_) | Err(_) => return None,
            }
        }
        walk.entries.sort_by(|left, right| left.0.cmp(&right.0));
        debug_assert!(walk.seen <= MAX_ENTRIES, "the walk stops at its limit");
        // An externally changing directory may enumerate one path twice.
        if !walk.entries.is_sorted_by(|left, right| left.0 < right.0) {
            return None;
        }
        if deadline.passed() {
            return None;
        }
        debug_assert!(
            walk.entries.len() >= TREES.len(),
            "every tree is recorded, present or absent"
        );
        Some(Self {
            entries: walk.entries,
        })
    }
}

/// One capture in progress.
struct Walk<'a> {
    entries: Vec<(std::path::PathBuf, Node)>,
    seen: u32,
    maximum: u32,
    deadline: &'a super::wire::Deadline,
}

impl Walk<'_> {
    /// Charge one enumerated entry; `None` once the limit or the budget is
    /// spent. Called before the entry's path is built or queued.
    fn charge(&mut self) -> Option<()> {
        self.seen = self.seen.saturating_add(1);
        if self.seen > self.maximum {
            return None;
        }
        if self.deadline.passed() {
            return None;
        }
        Some(())
    }

    /// Record the directory `relative` under `root` and everything below it;
    /// `relative` itself was charged by the caller.
    fn tree(&mut self, root: &std::path::Path, relative: std::path::PathBuf) -> Option<()> {
        let mut pending = vec![relative];
        self.drain(root, &mut pending)?;
        debug_assert!(self.seen <= self.maximum, "every entry was charged");
        Some(())
    }

    /// Visit every directory in `pending` (and those visiting queues),
    /// checking the budget before each is opened; a queued directory was
    /// charged when it was enumerated and is not charged again.
    fn drain(
        &mut self,
        root: &std::path::Path,
        pending: &mut Vec<std::path::PathBuf>,
    ) -> Option<()> {
        while let Some(directory) = pending.pop() {
            if self.deadline.passed() {
                return None;
            }
            self.visit(root, directory, pending)?;
        }
        Some(())
    }

    /// Record the queued directory `directory` and its files, queueing its
    /// subdirectories; `None` when it is no longer a directory.
    fn visit(
        &mut self,
        root: &std::path::Path,
        directory: std::path::PathBuf,
        pending: &mut Vec<std::path::PathBuf>,
    ) -> Option<()> {
        let absolute = root.join(&directory);
        debug_assert!(
            absolute.starts_with(root),
            "a queued directory lies under the root"
        );
        let found = node(&std::fs::symlink_metadata(&absolute).ok()?)?;
        // Replaced by a regular file since it was queued: refuse the capture.
        if !matches!(found, Node::Directory { .. }) {
            return None;
        }
        for entry in std::fs::read_dir(&absolute).ok()? {
            self.charge()?;
            let entry = entry.ok()?;
            let metadata = entry.metadata().ok()?;
            let path = directory.join(entry.file_name());
            if metadata.file_type().is_dir() {
                pending.push(path);
            } else {
                self.entries.push((path, node(&metadata)?));
            }
        }
        self.entries.push((directory, found));
        debug_assert!(self.seen <= self.maximum, "every entry was charged");
        Some(())
    }
}

/// Bytes read from the watch at once: room for many events with the longest
/// name.
const EVENT_BUFFER_BYTES: usize = 4096;

/// Watches one workspace directory, from before its first capture, for
/// either tree's name being created, removed or moved in or out.
pub(super) struct Sentinel {
    root: std::path::PathBuf,
    /// The watched directory's (device, inode).
    identity: (u64, u64),
    /// The inotify instance; `None` when the watch could not be set up.
    watch: Option<std::os::fd::OwnedFd>,
    /// Events naming a tree (or lost to an overflow) so far; `None` once
    /// the watch broke.
    moved: std::sync::Mutex<Option<u64>>,
}

impl Sentinel {
    /// Start watching `root`; a watch that cannot be set up is reported and
    /// leaves every absent tree uncapturable.
    pub(super) fn watch(root: &std::path::Path) -> Self {
        let armed = arm(root);
        if let Err(error) = &armed {
            eprintln!(
                "mnemed: cannot watch {}: {error}; a workspace missing a payload or key \
                 tree is never answered warm",
                root.display()
            );
        }
        let (watch, identity) = armed.ok().unzip();
        Self {
            root: root.to_path_buf(),
            identity: identity.unwrap_or_default(),
            moved: std::sync::Mutex::new(watch.as_ref().map(|_| 0)),
            watch,
        }
    }

    /// The record of a tree absent now: every pending event read first;
    /// `None` when the watch is unavailable or broke, or the workspace
    /// directory is no longer the one watched.
    fn absent(&self) -> Option<Node> {
        let watch = self.watch.as_ref()?;
        let mut moved = self
            .moved
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut buffer = [std::mem::MaybeUninit::<u8>::uninit(); EVENT_BUFFER_BYTES];
        let mut events = rustix::fs::inotify::Reader::new(watch, &mut buffer);
        loop {
            match events.next() {
                Ok(event) => *moved = tally(*moved, &event),
                Err(rustix::io::Errno::AGAIN) => break,
                Err(rustix::io::Errno::INTR) => {}
                Err(_) => *moved = None,
            }
            if moved.is_none() {
                return None;
            }
        }
        debug_assert!(events.is_buffer_empty(), "every pending event was read");
        debug_assert!(moved.is_some(), "a broken watch refused above");
        let metadata = std::fs::metadata(&self.root).ok()?;
        let is_watched = metadata.is_dir() && (metadata.dev(), metadata.ino()) == self.identity;
        let count = (*moved)?;
        is_watched.then_some(Node::Absent { moved: count })
    }
}

/// Watch `root` for names created, removed or moved in it, and its identity.
fn arm(root: &std::path::Path) -> Result<(std::os::fd::OwnedFd, (u64, u64)), String> {
    let watch = rustix::fs::inotify::init(
        rustix::fs::inotify::CreateFlags::NONBLOCK | rustix::fs::inotify::CreateFlags::CLOEXEC,
    )
    .map_err(|error| format!("inotify: {error}"))?;
    let _descriptor = rustix::fs::inotify::add_watch(
        &watch,
        root,
        rustix::fs::inotify::WatchFlags::CREATE
            | rustix::fs::inotify::WatchFlags::DELETE
            | rustix::fs::inotify::WatchFlags::MOVE
            | rustix::fs::inotify::WatchFlags::DELETE_SELF
            | rustix::fs::inotify::WatchFlags::MOVE_SELF
            | rustix::fs::inotify::WatchFlags::ONLYDIR,
    )
    .map_err(|error| format!("watch: {error}"))?;
    // Taken after the watch is in place, so a replacement in between is
    // never mistaken for the watched directory.
    let metadata = std::fs::metadata(root).map_err(|error| format!("inspect: {error}"))?;
    Ok((watch, (metadata.dev(), metadata.ino())))
}

/// `moved` after `event`: one more for an event naming a tree or an
/// overflow that may have lost one; `None` once the watched directory itself
/// was removed, moved or unmounted.
fn tally(moved: Option<u64>, event: &rustix::fs::inotify::Event<'_>) -> Option<u64> {
    let flags = event.events();
    let broken = rustix::fs::inotify::ReadFlags::IGNORED
        | rustix::fs::inotify::ReadFlags::DELETE_SELF
        | rustix::fs::inotify::ReadFlags::MOVE_SELF
        | rustix::fs::inotify::ReadFlags::UNMOUNT;
    if flags.intersects(broken) {
        return None;
    }
    let is_tree_named = event
        .file_name()
        .is_some_and(|name| TREES.iter().any(|tree| name.to_bytes() == tree.as_bytes()));
    if is_tree_named || flags.contains(rustix::fs::inotify::ReadFlags::QUEUE_OVERFLOW) {
        return moved.map(|count| count.saturating_add(1));
    }
    moved
}

/// The node `metadata` describes; `None` for anything but a directory or a
/// regular file (a symlink, FIFO, socket or device).
fn node(metadata: &std::fs::Metadata) -> Option<Node> {
    let kind = metadata.file_type();
    if kind.is_dir() {
        return Some(Node::Directory {
            device: metadata.dev(),
            inode: metadata.ino(),
            modified: (metadata.mtime(), metadata.mtime_nsec()),
            changed: (metadata.ctime(), metadata.ctime_nsec()),
        });
    }
    kind.is_file().then(|| Node::File {
        device: metadata.dev(),
        inode: metadata.ino(),
        length_bytes: metadata.len(),
        modified: (metadata.mtime(), metadata.mtime_nsec()),
        changed: (metadata.ctime(), metadata.ctime_nsec()),
    })
}

#[cfg(test)]
#[path = "payloads/tests.rs"]
mod tests;
