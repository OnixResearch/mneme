//! The files a warm answer's content and its decryption depend on.
//!
//! The stamp a warm result is keyed by is read from the ledger, which never
//! sees a payload file or a key-tree database removed, replaced or rewritten
//! behind the engine's back. Every warm result is therefore also bound to a
//! complete manifest of the workspace's payload directory (`blobs/`) and its
//! key-tree directory (`keytree/`, where an encrypted payload's decryption
//! keys live): whether each directory exists and, sorted by relative path,
//! the identity (device, inode) of every directory below it and the identity,
//! length, modification and change times of every regular file.
//!
//! A manifest is complete or it is not taken: a symlink, a FIFO, a socket or a
//! device anywhere in either tree, an entry that vanishes or cannot be read
//! mid-walk, more than [`MAX_ENTRIES`] entries, or an expired request budget
//! all refuse it, and a workspace that cannot be captured is never served
//! warm. A warm hit captures the manifest again, completely, and serves only
//! when it is identical to the one the answer was computed against, so an
//! added, removed, replaced or rewritten file, a new symlink, growth past the
//! limit, or a deleted key tree each send the read to the engine, which meets
//! the missing key with its own refusal.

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
    /// A tree root that does not exist.
    Absent,
    /// A directory, by identity.
    Directory { device: u64, inode: u64 },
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
    /// Capture both trees under `root`; `None` when either cannot be captured
    /// completely, holds an entry that is neither a directory nor a regular
    /// file, exceeds [`MAX_ENTRIES`], or `deadline` passes first.
    pub(super) fn capture(
        root: &std::path::Path,
        deadline: &super::wire::Deadline,
    ) -> Option<Self> {
        let mut walk = Walk {
            entries: Vec::new(),
            seen: 0,
            deadline,
        };
        for tree in TREES {
            let relative = std::path::PathBuf::from(tree);
            match std::fs::symlink_metadata(root.join(tree)) {
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                    walk.entries.push((relative, Node::Absent));
                }
                Ok(metadata) if metadata.file_type().is_dir() => walk.tree(root, relative)?,
                Ok(_) | Err(_) => return None,
            }
        }
        walk.entries.sort_by(|left, right| left.0.cmp(&right.0));
        debug_assert!(walk.seen <= MAX_ENTRIES, "the walk stops at its limit");
        debug_assert!(
            walk.entries.is_sorted_by(|left, right| left.0 < right.0),
            "every recorded path is distinct and in order"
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
    deadline: &'a super::wire::Deadline,
}

impl Walk<'_> {
    /// Record the directory `relative` under `root` and everything below it.
    fn tree(&mut self, root: &std::path::Path, relative: std::path::PathBuf) -> Option<()> {
        let mut pending = vec![relative];
        while let Some(directory) = pending.pop() {
            let metadata = std::fs::symlink_metadata(root.join(&directory)).ok()?;
            self.record(directory.clone(), &metadata)?;
            for entry in std::fs::read_dir(root.join(&directory)).ok()? {
                let entry = entry.ok()?;
                let path = directory.join(entry.file_name());
                let metadata = entry.metadata().ok()?;
                if metadata.file_type().is_dir() {
                    pending.push(path);
                } else {
                    self.record(path, &metadata)?;
                }
            }
        }
        Some(())
    }

    /// Record one entry; `None` once the budget, the limit or its type refuse.
    fn record(&mut self, path: std::path::PathBuf, metadata: &std::fs::Metadata) -> Option<()> {
        self.seen = self.seen.saturating_add(1);
        if self.seen > MAX_ENTRIES || self.deadline.passed() {
            return None;
        }
        self.entries.push((path, node(metadata)?));
        Some(())
    }
}

/// The node `metadata` describes; `None` for anything but a directory or a
/// regular file (a symlink, FIFO, socket or device).
fn node(metadata: &std::fs::Metadata) -> Option<Node> {
    let kind = metadata.file_type();
    if kind.is_dir() {
        return Some(Node::Directory {
            device: metadata.dev(),
            inode: metadata.ino(),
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
