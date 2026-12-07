//! What two key-tree samples prove about the reads between them.

use super::*;

/// Move the modification time of the directory at `root` far into the past,
/// so the next entry created in it moves it whatever the file system's
/// timestamp granularity.
fn age(root: &std::path::Path) {
    let directory = std::fs::File::open(root).expect("open the workspace directory");
    directory
        .set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(1))
        .expect("age the workspace directory");
}

#[test]
fn an_undisturbed_absent_key_tree_reads_the_same_twice() {
    let temp = tempfile::tempdir().expect("temp");
    age(temp.path());
    let first = read(temp.path()).expect("first sample");
    assert!(matches!(first, KeyTree::Absent(_)));
    let second = read(temp.path()).expect("second sample");
    assert!(first == second, "nothing changed between the samples");
}

#[test]
fn a_key_tree_available_only_between_two_absent_samples_breaks_continuity() {
    let temp = tempfile::tempdir().expect("temp");
    age(temp.path());
    let before = read(temp.path()).expect("before the collection");
    assert!(matches!(before, KeyTree::Absent(_)));
    let keys = temp.path().join(mneme_store::keytree::KEYTREE_DIRECTORY);
    std::fs::create_dir(&keys).expect("the key tree appears");
    std::fs::write(keys.join("scope.sqlite3"), b"key").expect("a key file");
    let during = read(temp.path()).expect("during the collection");
    assert!(matches!(during, KeyTree::Present { .. }));
    std::fs::remove_dir_all(&keys).expect("the key tree goes again");
    let after = read(temp.path()).expect("after the collection");
    assert!(matches!(after, KeyTree::Absent(_)));
    assert!(
        before != after,
        "two absent samples must not vouch for a key tree that came and went"
    );
}

/// A key tree at `root` holding one key database, named `scope.sqlite3`.
fn keyed(root: &std::path::Path) -> std::path::PathBuf {
    let keys = root.join(mneme_store::keytree::KEYTREE_DIRECTORY);
    std::fs::create_dir(&keys).expect("the key tree");
    std::fs::write(keys.join("scope.sqlite3"), b"key").expect("a key database");
    keys
}

#[test]
fn a_usable_key_tree_swapped_in_only_between_two_present_samples_is_unconfirmed() {
    let temp = tempfile::tempdir().expect("temp");
    let keys = temp.path().join(mneme_store::keytree::KEYTREE_DIRECTORY);
    std::fs::create_dir(&keys).expect("an empty key tree");
    age(temp.path());
    let before = read(temp.path()).expect("before the collection");
    let original = temp.path().join("keytree-original");
    std::fs::rename(&keys, &original).expect("the empty tree steps aside");
    let _usable = keyed(temp.path());
    std::fs::remove_dir_all(&keys).expect("the usable tree goes");
    std::fs::rename(&original, &keys).expect("the original empty tree returns");
    let after = read(temp.path()).expect("after the collection");
    assert!(matches!(before, KeyTree::Present { .. }));
    assert!(
        is_unconfirmed(&before, &after),
        "same directory and manifest, but the workspace witness refuses to vouch for the swap"
    );
}

#[test]
fn a_regular_file_in_place_of_the_key_tree_is_known_invalid() {
    let temp = tempfile::tempdir().expect("temp");
    let keys = keyed(temp.path());
    std::fs::remove_dir_all(&keys).expect("the key tree goes");
    std::fs::write(&keys, b"not a tree").expect("a file takes its place");
    let sample = read(temp.path()).expect("an observed sample");
    assert!(matches!(
        sample,
        KeyTree::Invalid("the key tree is not a plain directory")
    ));
}

/// Write-ahead files of the key database, as an overlapping reader leaves
/// them.
fn overlap(keys: &std::path::Path) {
    std::fs::write(keys.join("scope.sqlite3-wal"), b"").expect("a write-ahead log");
    std::fs::write(keys.join("scope.sqlite3-shm"), b"index").expect("a shared-memory index");
}

fn settle(keys: &std::path::Path) {
    std::fs::remove_file(keys.join("scope.sqlite3-wal")).expect("the log goes");
    std::fs::remove_file(keys.join("scope.sqlite3-shm")).expect("the index goes");
}

#[test]
fn an_overlapping_reader_of_an_unchanged_tree_settles_to_the_custody_sample() {
    let temp = tempfile::tempdir().expect("temp");
    let keys = keyed(temp.path());
    let custody = read(temp.path()).expect("the custody sample");
    overlap(&keys);
    let overlapped = read(temp.path()).expect("a sample during the read");
    assert!(custody != overlapped, "the write-ahead files are listed");
    let mut waits = 0_u32;
    let settled = settled_with(temp.path(), &custody, overlapped, |_| {
        waits = waits.saturating_add(1);
        settle(&keys);
    });
    assert!(settled.expect("a resample") == custody);
    assert_eq!(waits, 1, "one resample once the read settled");
}

#[test]
fn a_write_ahead_file_that_stays_is_a_difference_after_bounded_resamples() {
    let temp = tempfile::tempdir().expect("temp");
    let keys = keyed(temp.path());
    let custody = read(temp.path()).expect("the custody sample");
    overlap(&keys);
    let overlapped = read(temp.path()).expect("a sample during the read");
    let mut waits = 0_u32;
    let settled = settled_with(temp.path(), &custody, overlapped, |_| {
        waits = waits.saturating_add(1);
    });
    assert!(settled.expect("a resample") != custody);
    assert_eq!(waits, SETTLE_ATTEMPTS, "the resample is bounded");
}

#[test]
fn a_changed_key_database_is_never_resampled_away() {
    let temp = tempfile::tempdir().expect("temp");
    let keys = keyed(temp.path());
    let custody = read(temp.path()).expect("the custody sample");
    std::fs::write(keys.join("scope.sqlite3"), b"another key").expect("the key changes");
    overlap(&keys);
    let changed = read(temp.path()).expect("a sample after the change");
    let mut waits = 0_u32;
    let settled = settled_with(temp.path(), &custody, changed, |_| {
        waits = waits.saturating_add(1);
        settle(&keys);
    });
    assert!(settled.expect("a sample") != custody);
    assert_eq!(waits, 0, "a key change is no write-ahead difference");
}

#[test]
fn a_transient_file_inside_key_tree_during_collection_is_refused() {
    let temp = tempfile::tempdir().expect("temp");
    let keys = keyed(temp.path());
    let continuity = watch::Continuity::arm(temp.path()).expect("arm watch");
    let before = read(temp.path()).expect("before");
    let transient = keys.join("transient.sqlite3");
    std::fs::write(&transient, b"temporary key").expect("write transient");
    std::fs::remove_file(&transient).expect("remove transient");
    let after = read(temp.path()).expect("after");
    assert!(
        before == after,
        "endpoint manifests and workspace root witness match"
    );
    assert!(
        matches!(
            continuity.require_quiet(temp.path()),
            Err(crate::model::UiError::Conflict(_))
        ),
        "in-tree transient key file is caught by continuity watch"
    );
}
