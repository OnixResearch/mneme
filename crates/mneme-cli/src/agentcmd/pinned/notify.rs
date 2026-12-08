//! The Linux inotify change witness binding a pinned result to the
//! `keytree/` directory entry and to the scope's key file throughout the
//! read (#175).
//!
//! Two matching key-tree manifests, one read at the pin and one at the
//! fence, do not prove that the same key material was available between
//! them: a tree swapped out and restored, or created and removed again,
//! leaves both observations equal. The witness is armed before the pin opens
//! the workspace and drained under the publication fence, and every event
//! that could have changed the key material the read saw refuses
//! publication:
//!
//! - the workspace root is watched for the creation, deletion and either
//!   half of a rename of its `keytree` entry, and for its own deletion, move
//!   and unmount; its `(device, inode)` identity, read before the watch is
//!   added, must still be what the root path names at the fence;
//! - a `keytree/` present at the pin is watched for the same entry changes,
//!   and for content and metadata changes, on both the scope's key file and
//!   that key file's SQLite write-ahead log (`-wal`). The pinned engine
//!   (`mneme-core@0819287`) reads a key tree only through
//!   `PuncturableTree::open_existing_read_only`, which never writes it: with
//!   no `-wal`, or an empty one, it opens the key file `immutable=1` and
//!   touches no sidecar at all, and with a non-empty `-wal` it opens
//!   read-only, which never creates, writes or unlinks `-wal`. An ordinary
//!   key read therefore emits no `-wal` event, so the witness holds no
//!   connection of its own and opens no key file before its watches are
//!   added, and every entry, content or metadata event on `-wal` (`CREATE`,
//!   `DELETE`, `MODIFY`, `ATTRIB` and either half of a rename, including a
//!   populated WAL hard-linked in and unlinked again) revokes publication.
//!   Other entries (other scopes' keys, the shared-memory index) are not key
//!   material of this scope;
//! - a key file (and its `-wal`, when present at the pin) is watched by inode
//!   for content and metadata changes, so a write through another link is
//!   seen too.
//!
//! `IN_CLOSE_WRITE` is deliberately not watched: closing a key file opened
//! read-write reports it whether or not anything changed, while every
//! content change reports `IN_MODIFY`.
//!
//! A failed setup, a queue overflow, a removed watch, an event for a watch
//! the witness did not add, a read error, more than `MAX_WITNESS_EVENTS`
//! queued events and a moved root all refuse: the witness never assumes a
//! continuity it did not observe.

/// A live inotify witness over one scope's key material under one root.
pub(super) struct Witness {
    inotify: std::os::fd::OwnedFd,
    root: (u64, u64),
    root_watch: i32,
    directory_watch: Option<i32>,
    key_name: std::ffi::OsString,
    log_name: std::ffi::OsString,
}

/// Most queued events one drain reads before refusing rather than reading
/// further: the kernel's default `max_queued_events`.
const MAX_WITNESS_EVENTS: u32 = 16_384;
/// One read of the inotify descriptor; it holds at least one event with
/// the longest file name.
const WITNESS_BUFFER_BYTES: usize = 4_096;

/// Entry changes on the workspace root, and the root's own move or removal.
const ROOT_EVENTS: rustix::fs::inotify::WatchFlags = rustix::fs::inotify::WatchFlags::CREATE
    .union(rustix::fs::inotify::WatchFlags::DELETE)
    .union(rustix::fs::inotify::WatchFlags::MOVED_FROM)
    .union(rustix::fs::inotify::WatchFlags::MOVED_TO)
    .union(rustix::fs::inotify::WatchFlags::DELETE_SELF)
    .union(rustix::fs::inotify::WatchFlags::MOVE_SELF)
    .union(rustix::fs::inotify::WatchFlags::ONLYDIR);

/// Entry, content and metadata changes inside `keytree/`, and its own move
/// or removal; a symlinked `keytree` is refused rather than followed.
const DIRECTORY_EVENTS: rustix::fs::inotify::WatchFlags = ROOT_EVENTS
    .union(rustix::fs::inotify::WatchFlags::MODIFY)
    .union(rustix::fs::inotify::WatchFlags::ATTRIB)
    .union(rustix::fs::inotify::WatchFlags::DONT_FOLLOW);

/// Content and metadata changes of the key file itself, through any link.
const KEY_FILE_EVENTS: rustix::fs::inotify::WatchFlags = rustix::fs::inotify::WatchFlags::MODIFY
    .union(rustix::fs::inotify::WatchFlags::ATTRIB)
    .union(rustix::fs::inotify::WatchFlags::DELETE_SELF)
    .union(rustix::fs::inotify::WatchFlags::MOVE_SELF)
    .union(rustix::fs::inotify::WatchFlags::DONT_FOLLOW);

/// Events that end a watch's continuity, whichever watch reports them.
const ENDING_EVENTS: rustix::fs::inotify::ReadFlags =
    rustix::fs::inotify::ReadFlags::QUEUE_OVERFLOW
        .union(rustix::fs::inotify::ReadFlags::IGNORED)
        .union(rustix::fs::inotify::ReadFlags::UNMOUNT)
        .union(rustix::fs::inotify::ReadFlags::DELETE_SELF)
        .union(rustix::fs::inotify::ReadFlags::MOVE_SELF);

impl Witness {
    /// Arm the witness over the key material of `scope` under `root`. Any
    /// setup failure refuses, as an unavailable witness proves nothing.
    pub(super) fn arm(
        root: &std::path::Path,
        scope: &mneme_core::ScopeId,
    ) -> Result<Self, mneme_api::ApiError> {
        let directory = root.join(mneme_store::keytree::KEYTREE_DIRECTORY);
        let key_path = mneme_store::keytree::db_path(root, scope);
        let flags =
            rustix::fs::inotify::CreateFlags::NONBLOCK | rustix::fs::inotify::CreateFlags::CLOEXEC;
        let inotify = rustix::fs::inotify::init(flags).map_err(|_| super::keys_withheld())?;
        // Read before the watch is added: a root replaced in between leaves
        // the watch on a directory this identity no longer names at the
        // fence, which refuses.
        let root_identity = identity_of(root)?;
        let root_watch = rustix::fs::inotify::add_watch(&inotify, root, ROOT_EVENTS)
            .map_err(|_| super::keys_withheld())?;
        // From here on a replaced `keytree` entry, or a key file replaced
        // inside a watched tree, is reported, so the watches below need no
        // identity of their own.
        let directory_watch = optional_watch(&inotify, &directory, DIRECTORY_EVENTS)?;
        let key_name = key_path
            .file_name()
            .ok_or_else(super::keys_withheld)?
            .to_owned();
        let mut log_name = key_name.clone();
        log_name.push("-wal");
        let log_path = directory.join(&log_name);
        let (key_watch, log_watch) = match directory_watch {
            Some(_) => (
                optional_watch(&inotify, &key_path, KEY_FILE_EVENTS)?,
                optional_watch(&inotify, &log_path, KEY_FILE_EVENTS)?,
            ),
            None => (None, None),
        };
        // Distinct inodes get distinct watches; a shared one could not tell
        // which object an event is about.
        let watches = [Some(root_watch), directory_watch, key_watch, log_watch];
        if has_shared_watch(&watches) {
            return Err(super::keys_withheld());
        }
        debug_assert!(root_watch >= 0);
        debug_assert_ne!(key_name, log_name);
        Ok(Witness {
            inotify,
            root: root_identity,
            root_watch,
            directory_watch,
            key_name,
            log_name,
        })
    }

    /// Refuse unless every event queued since arming leaves the scope's key
    /// material as it was, and `root` still names the watched directory.
    /// Drained under the publication fence, right before publication.
    pub(super) fn require_quiet(&self, root: &std::path::Path) -> Result<(), mneme_api::ApiError> {
        let mut buffer = [std::mem::MaybeUninit::<u8>::uninit(); WITNESS_BUFFER_BYTES];
        let mut events = rustix::fs::inotify::Reader::new(&self.inotify, &mut buffer);
        let mut is_drained = false;
        for _ in 0..MAX_WITNESS_EVENTS {
            match events.next() {
                Ok(event) if self.is_revoking(&event) => return Err(super::keys_withheld()),
                Ok(_) | Err(rustix::io::Errno::INTR) => {}
                Err(rustix::io::Errno::AGAIN) => {
                    is_drained = true;
                    break;
                }
                Err(_) => return Err(super::keys_withheld()),
            }
        }
        // Undrained past the bound: the queue cannot be shown quiet.
        if !is_drained {
            return Err(super::keys_withheld());
        }
        if identity_of(root)? != self.root {
            return Err(super::keys_withheld());
        }
        debug_assert!(self.root_watch >= 0);
        debug_assert!(is_drained);
        Ok(())
    }

    /// Whether `event` could have changed the key material of the scope.
    fn is_revoking(&self, event: &rustix::fs::inotify::Event<'_>) -> bool {
        debug_assert!(self.root_watch >= 0);
        debug_assert_ne!(self.key_name, self.log_name);
        let flags = event.events();
        if flags.intersects(ENDING_EVENTS) {
            return true;
        }
        let name = event.file_name().map(|name| {
            <std::ffi::OsStr as std::os::unix::ffi::OsStrExt>::from_bytes(name.to_bytes())
        });
        if event.wd() == self.root_watch {
            return name
                == Some(std::ffi::OsStr::new(
                    mneme_store::keytree::KEYTREE_DIRECTORY,
                ));
        }
        if Some(event.wd()) == self.directory_watch {
            return name == Some(self.key_name.as_os_str())
                || name == Some(self.log_name.as_os_str());
        }
        // The key file's own watch reports only changes to it, and a watch
        // this witness did not add is never assumed harmless.
        true
    }
}

/// A watch on `path`, or `None` when nothing is there to watch; any other
/// failure refuses.
fn optional_watch(
    inotify: &std::os::fd::OwnedFd,
    path: &std::path::Path,
    flags: rustix::fs::inotify::WatchFlags,
) -> Result<Option<i32>, mneme_api::ApiError> {
    match rustix::fs::inotify::add_watch(inotify, path, flags) {
        Ok(watch) => Ok(Some(watch)),
        Err(rustix::io::Errno::NOENT) => Ok(None),
        Err(_) => Err(super::keys_withheld()),
    }
}

/// Whether two of the present `watches` are the same watch.
fn has_shared_watch(watches: &[Option<i32>]) -> bool {
    let present = watches.iter().flatten().collect::<Vec<_>>();
    let distinct = present.iter().collect::<std::collections::BTreeSet<_>>();
    distinct.len() != present.len()
}

/// The `(device, inode)` identity of the directory `root` names.
fn identity_of(root: &std::path::Path) -> Result<(u64, u64), mneme_api::ApiError> {
    let metadata = std::fs::metadata(root).map_err(|_| super::keys_withheld())?;
    Ok((
        std::os::unix::fs::MetadataExt::dev(&metadata),
        std::os::unix::fs::MetadataExt::ino(&metadata),
    ))
}

#[cfg(test)]
mod tests {
    type TestResult = Result<(), Box<dyn std::error::Error>>;
    type Armed = (mneme_core::ScopeId, super::Witness, super::super::Custody);

    /// A created workspace prepared by `prepare`, then armed and pinned for
    /// the project scope `name`, in the order a pin takes.
    fn armed(
        root: &std::path::Path,
        name: &str,
        prepare: impl FnOnce(&mneme_core::ScopeId) -> TestResult,
    ) -> Result<Armed, Box<dyn std::error::Error>> {
        drop(mneme_store::Workspace::create(
            root,
            crate::workspace_config(),
        )?);
        let scope = mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, name)?;
        prepare(&scope)?;
        let witness = super::Witness::arm(root, &scope)?;
        let reader = mneme_store::Workspace::open_read_only(root, crate::workspace_config())?;
        let custody = super::super::Custody::read(&reader, &scope)?;
        Ok((scope, witness, custody))
    }

    /// A key read through the engine, as a pinned decryption performs it
    /// (`mneme_store::payload::decrypt_enc_frame`).
    fn read_key(root: &std::path::Path, scope: &mneme_core::ScopeId) -> TestResult {
        let tree = mneme_store::keytree::PuncturableTree::open_existing_read_only(root, scope)?;
        let count = tree.map(|tree| tree.subtree_key_count()).transpose()?;
        assert!(count.is_some(), "the key file was read");
        Ok(())
    }

    fn refusal(
        witness: &super::Witness,
        root: &std::path::Path,
    ) -> Option<mneme_api::ApiErrorCode> {
        witness.require_quiet(root).err().map(|error| error.code)
    }

    fn keytree(root: &std::path::Path) -> std::path::PathBuf {
        root.join(mneme_store::keytree::KEYTREE_DIRECTORY)
    }

    /// The entry names of `directory`, sorted.
    fn entries(directory: &std::path::Path) -> Result<Vec<std::ffi::OsString>, std::io::Error> {
        let mut names = std::fs::read_dir(directory)?
            .map(|entry| entry.map(|entry| entry.file_name()))
            .collect::<Result<Vec<_>, _>>()?;
        names.sort();
        Ok(names)
    }

    /// Set the Unix permission bits of `path` to `mode`.
    fn chmod(path: &std::path::Path, mode: u32) -> std::io::Result<()> {
        std::fs::set_permissions(
            path,
            <std::fs::Permissions as std::os::unix::fs::PermissionsExt>::from_mode(mode),
        )
    }

    /// Positive control: an unencrypted scope whose key tree stays absent
    /// throughout the read is served.
    #[test]
    fn an_unchanged_absent_key_tree_keeps_the_witness_quiet() -> TestResult {
        let temp = tempfile::tempdir()?;
        let root = temp.path().join("workspace");
        let (scope, witness, custody) = armed(&root, "cedar", |_| Ok(()))?;
        assert!(matches!(custody.keys, super::super::KeyTree::Absent));
        super::super::require_custody(&root, &scope, &custody)?;
        witness.require_quiet(&root)?;
        Ok(())
    }

    /// Positive control: an encrypted scope whose key file is read, and
    /// otherwise left as it was, during the read is served, and the reads
    /// leave no SQLite sidecar behind in a writable key tree (M1).
    #[test]
    fn an_unchanged_encrypted_key_read_keeps_the_witness_quiet() -> TestResult {
        let temp = tempfile::tempdir()?;
        let root = temp.path().join("workspace");
        let (scope, witness, custody) = armed(&root, "confidential", |scope| {
            drop(mneme_store::keytree::PuncturableTree::open_or_init(
                &root, scope,
            )?);
            Ok(())
        })?;
        assert!(custody.encrypted);
        let before = entries(&keytree(&root))?;
        read_key(&root, &scope)?;
        read_key(&root, &scope)?;
        assert_eq!(
            entries(&keytree(&root))?,
            before,
            "a key read added a sidecar"
        );
        super::super::require_custody(&root, &scope, &custody)?;
        witness.require_quiet(&root)?;
        Ok(())
    }

    /// M1: a read-only key tree (`0555` directory, `0444` key file) is armed,
    /// read and served without creating any sidecar, and the witness stays
    /// quiet. No key file is opened before the watches are added (M2).
    #[test]
    fn a_read_only_encrypted_key_tree_is_served_without_sidecars() -> TestResult {
        let temp = tempfile::tempdir()?;
        let root = temp.path().join("workspace");
        let scope = mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "confidential")?;
        drop(mneme_store::Workspace::create(
            &root,
            crate::workspace_config(),
        )?);
        drop(mneme_store::keytree::PuncturableTree::open_or_init(
            &root, &scope,
        )?);
        let key_path = mneme_store::keytree::db_path(&root, &scope);
        chmod(&key_path, 0o444)?;
        chmod(&keytree(&root), 0o555)?;
        let served = (|| -> TestResult {
            let before = entries(&keytree(&root))?;
            let witness = super::Witness::arm(&root, &scope)?;
            let reader = mneme_store::Workspace::open_read_only(&root, crate::workspace_config())?;
            let custody = super::super::Custody::read(&reader, &scope)?;
            assert!(custody.encrypted);
            read_key(&root, &scope)?;
            read_key(&root, &scope)?;
            super::super::require_custody(&root, &scope, &custody)?;
            witness.require_quiet(&root)?;
            assert_eq!(
                entries(&keytree(&root))?,
                before,
                "a key read added a sidecar"
            );
            Ok(())
        })();
        chmod(&keytree(&root), 0o755)?;
        chmod(&key_path, 0o644)?;
        served
    }

    /// B1: an empty key tree present at the pin, swapped for a tree holding
    /// the scope's key during the read and restored before the fence, is
    /// refused, although both endpoint manifests match.
    #[test]
    fn a_present_key_tree_swapped_and_restored_during_the_read_is_refused() -> TestResult {
        let temp = tempfile::tempdir()?;
        let root = temp.path().join("workspace");
        let (scope, witness, custody) =
            armed(&root, "cedar", |_| Ok(std::fs::create_dir(keytree(&root))?))?;
        assert!(matches!(
            custody.keys,
            super::super::KeyTree::Present { .. }
        ));
        let original = root.join("keytree-original");
        std::fs::rename(keytree(&root), &original)?;
        drop(mneme_store::keytree::PuncturableTree::open_or_init(
            &root, &scope,
        )?);
        read_key(&root, &scope)?;
        std::fs::remove_dir_all(keytree(&root))?;
        std::fs::rename(&original, keytree(&root))?;
        // The endpoint manifests alone cannot tell this read apart.
        super::super::require_custody(&root, &scope, &custody)?;
        assert_eq!(
            refusal(&witness, &root),
            Some(mneme_api::ApiErrorCode::Denied)
        );
        Ok(())
    }

    /// B1: a key file created inside the pinned empty key tree, read and
    /// removed again before the fence is refused.
    #[test]
    fn a_key_created_and_removed_inside_the_present_tree_is_refused() -> TestResult {
        let temp = tempfile::tempdir()?;
        let root = temp.path().join("workspace");
        let (scope, witness, custody) =
            armed(&root, "cedar", |_| Ok(std::fs::create_dir(keytree(&root))?))?;
        drop(mneme_store::keytree::PuncturableTree::open_or_init(
            &root, &scope,
        )?);
        read_key(&root, &scope)?;
        for entry in std::fs::read_dir(keytree(&root))? {
            std::fs::remove_file(entry?.path())?;
        }
        super::super::require_custody(&root, &scope, &custody)?;
        assert_eq!(
            refusal(&witness, &root),
            Some(mneme_api::ApiErrorCode::Denied)
        );
        Ok(())
    }

    /// B1: a key tree absent at the pin, created with the scope's key during
    /// the read and removed again before the fence is refused, with no wait
    /// for the filesystem's timestamp tick.
    #[test]
    fn a_key_tree_created_and_removed_during_the_read_is_refused() -> TestResult {
        let temp = tempfile::tempdir()?;
        let root = temp.path().join("workspace");
        let (scope, witness, custody) = armed(&root, "cedar", |_| Ok(()))?;
        assert!(matches!(custody.keys, super::super::KeyTree::Absent));
        drop(mneme_store::keytree::PuncturableTree::open_or_init(
            &root, &scope,
        )?);
        read_key(&root, &scope)?;
        std::fs::remove_dir_all(keytree(&root))?;
        super::super::require_custody(&root, &scope, &custody)?;
        assert_eq!(
            refusal(&witness, &root),
            Some(mneme_api::ApiErrorCode::Denied)
        );
        Ok(())
    }

    /// B1: a populated WAL staged outside the key tree and renamed over the
    /// scope's `-wal` entry during the read and removed again is refused by
    /// the witness, although both endpoint manifests match.
    #[test]
    fn a_staged_wal_renamed_into_the_key_tree_during_the_read_is_refused() -> TestResult {
        let temp = tempfile::tempdir()?;
        let root = temp.path().join("workspace");
        let (scope, witness, custody) = armed(&root, "confidential", |scope| {
            drop(mneme_store::keytree::PuncturableTree::open_or_init(
                &root, scope,
            )?);
            Ok(())
        })?;
        let staged = temp.path().join("staged.wal");
        std::fs::write(&staged, b"staged-wal-payload")?;
        let wal = keytree(&root).join(&witness.log_name);
        assert!(!wal.exists(), "a quiescent key tree has no -wal");
        std::fs::rename(&staged, &wal)?;
        std::fs::remove_file(&wal)?;
        // The endpoint manifests alone cannot tell this read apart.
        super::super::require_custody(&root, &scope, &custody)?;
        assert_eq!(
            refusal(&witness, &root),
            Some(mneme_api::ApiErrorCode::Denied)
        );
        Ok(())
    }

    /// B1: a pre-populated WAL hard-linked into the scope's `-wal` entry
    /// (emitting `CREATE` without `MODIFY`/`MOVED_TO`) and unlinked before the
    /// fence is refused even though both endpoint manifests match.
    #[test]
    fn a_hard_linked_wal_added_and_removed_during_the_read_is_refused() -> TestResult {
        let temp = tempfile::tempdir()?;
        let root = temp.path().join("workspace");
        let (scope, witness, custody) =
            armed(&root, "cedar", |_| Ok(std::fs::create_dir(keytree(&root))?))?;
        let staged = temp.path().join("staged-hardlink.wal");
        std::fs::write(&staged, b"staged-wal-payload")?;
        let wal = keytree(&root).join(&witness.log_name);
        std::fs::hard_link(&staged, &wal)?;
        std::fs::remove_file(&wal)?;
        super::super::require_custody(&root, &scope, &custody)?;
        assert_eq!(
            refusal(&witness, &root),
            Some(mneme_api::ApiErrorCode::Denied)
        );
        Ok(())
    }

    /// m1, end to end: a real WAL, holding a puncture committed against a
    /// copy of the scope's key file, is hard-linked in as the scope's
    /// `-wal`, a key read through the engine sees the injected puncture, and
    /// the WAL is unlinked again before the fence. The key file and the
    /// directory listing end as they began, so the custody manifests match,
    /// and the witness refuses.
    #[test]
    fn a_real_hard_linked_wal_read_and_unlinked_during_the_read_is_refused() -> TestResult {
        const INJECTED_SLOT: u32 = 5;
        let temp = tempfile::tempdir()?;
        let root = temp.path().join("workspace");
        let (scope, witness, custody) = armed(&root, "confidential", |scope| {
            drop(mneme_store::keytree::PuncturableTree::open_or_init(
                &root, scope,
            )?);
            Ok(())
        })?;
        let key_path = mneme_store::keytree::db_path(&root, &scope);
        let before = entries(&keytree(&root))?;
        // A writer on a copy of the key file leaves its committed puncture
        // in its open WAL.
        let other = temp.path().join("other");
        std::fs::create_dir_all(keytree(&other))?;
        std::fs::copy(&key_path, mneme_store::keytree::db_path(&other, &scope))?;
        let mut writer = mneme_store::keytree::PuncturableTree::open_existing(&other, &scope)?
            .ok_or("the copied key file opens")?;
        writer.puncture_slot(INJECTED_SLOT, 1)?;
        let staged = keytree(&other).join(&witness.log_name);
        assert!(
            std::fs::metadata(&staged)?.len() > 0,
            "the writer's WAL holds the puncture"
        );
        let wal = keytree(&root).join(&witness.log_name);
        std::fs::hard_link(&staged, &wal)?;
        let reader = mneme_store::keytree::PuncturableTree::open_existing_read_only(&root, &scope)?
            .ok_or("the key file opens")?;
        assert!(
            reader.is_punctured(INJECTED_SLOT)?,
            "the key read used the injected WAL"
        );
        drop(reader);
        std::fs::remove_file(&wal)?;
        // A read-only reader may leave its shared-memory index behind; it is
        // not key material, and removing it restores the listing.
        for name in entries(&keytree(&root))? {
            if !before.contains(&name) {
                std::fs::remove_file(keytree(&root).join(name))?;
            }
        }
        drop(writer);
        assert_eq!(entries(&keytree(&root))?, before);
        super::super::require_custody(&root, &scope, &custody)?;
        assert_eq!(
            refusal(&witness, &root),
            Some(mneme_api::ApiErrorCode::Denied)
        );
        Ok(())
    }

    /// B1: modifying the scope's held `-wal` through a second hard link
    /// outside `keytree/` is refused via the inode watch on `-wal`.
    #[test]
    fn a_write_through_a_second_hard_link_to_the_wal_is_refused() -> TestResult {
        let temp = tempfile::tempdir()?;
        let root = temp.path().join("workspace");
        // A writer holding the key file open keeps its `-wal` present at
        // arming, so the witness watches that inode.
        let mut writer = None;
        let (_scope, witness, _custody) = armed(&root, "confidential", |scope| {
            drop(mneme_store::keytree::PuncturableTree::open_or_init(
                &root, scope,
            )?);
            let tree = mneme_store::keytree::PuncturableTree::open_existing(&root, scope)?
                .ok_or("the key file opens")?;
            tree.subtree_key_count()?;
            writer = Some(tree);
            Ok(())
        })?;
        let wal = keytree(&root).join(&witness.log_name);
        assert!(wal.exists(), "the open writer keeps -wal present");
        let alias = temp.path().join("wal-alias");
        std::fs::hard_link(&wal, &alias)?;
        std::fs::write(&alias, b"tampered-wal-bytes")?;
        assert_eq!(
            refusal(&witness, &root),
            Some(mneme_api::ApiErrorCode::Denied)
        );
        drop(writer);
        Ok(())
    }
}
