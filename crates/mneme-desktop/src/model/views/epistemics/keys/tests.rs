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
