//! The manifest walk's per-entry limit and budget, its refusal of a changed
//! path, and the record an absent tree leaves under the workspace sentinel.

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

/// Subdirectories created under the wide directory: far more than the limit.
const SUBDIRECTORIES: u32 = 64;

/// The limit the walk is held to in these tests.
const LIMIT: u32 = 8;

/// A limit no test tree reaches.
const ROOMY: u32 = 1024;

/// A workspace root whose `blobs/` holds [`SUBDIRECTORIES`] empty
/// subdirectories and no file.
fn wide_root() -> TestResult<tempfile::TempDir> {
    let temp = tempfile::tempdir()?;
    let blobs = temp.path().join(mneme_store::payload::BLOB_DIRECTORY);
    for index in 0..SUBDIRECTORIES {
        std::fs::create_dir_all(blobs.join(format!("d{index}")))?;
    }
    Ok(temp)
}

/// A walk that has charged nothing yet, held to `maximum` and `deadline`.
fn walker(deadline: &super::super::wire::Deadline, maximum: u32) -> super::Walk<'_> {
    super::Walk {
        entries: Vec::new(),
        seen: 0,
        maximum,
        deadline,
    }
}

/// `blobs/`, relative to a workspace root.
fn blobs() -> std::path::PathBuf {
    std::path::PathBuf::from(mneme_store::payload::BLOB_DIRECTORY)
}

/// Walk `blobs/` under `root` with [`LIMIT`] and `deadline`; whether it was
/// captured and how many entries were charged.
fn walk(root: &std::path::Path, deadline: &super::super::wire::Deadline) -> (bool, u32) {
    let mut walk = walker(deadline, LIMIT);
    let is_captured = walk.charge().is_some() && walk.tree(root, blobs()).is_some();
    (is_captured, walk.seen)
}

#[test]
fn a_wide_directory_of_subdirectories_stops_at_the_limit() -> TestResult {
    let temp = wide_root()?;
    let (is_captured, seen) = walk(temp.path(), &super::super::wire::Deadline::default());
    assert!(!is_captured, "a directory past the limit was captured");
    // The root and the first `LIMIT - 1` children fit; the next one is the
    // first charge refused, so no further subdirectory was even queued.
    assert_eq!(seen, LIMIT + 1);
    Ok(())
}

#[test]
fn an_expired_budget_stops_the_walk_at_its_first_entry() -> TestResult {
    let temp = wide_root()?;
    let deadline = super::super::wire::Deadline::default();
    deadline.expire();
    let (is_captured, seen) = walk(temp.path(), &deadline);
    assert!(!is_captured, "a walk past its deadline was captured");
    assert_eq!(seen, 1);
    Ok(())
}

#[test]
fn a_directory_within_the_limit_is_captured_with_every_entry() -> TestResult {
    let temp = tempfile::tempdir()?;
    let blobs = temp.path().join(mneme_store::payload::BLOB_DIRECTORY);
    std::fs::create_dir_all(blobs.join("nested"))?;
    std::fs::write(blobs.join("nested").join("payload"), b"x")?;
    let (is_captured, seen) = walk(temp.path(), &super::super::wire::Deadline::default());
    assert!(is_captured, "a small tree was refused");
    assert_eq!(seen, 3);
    Ok(())
}

#[test]
fn a_deadline_passing_while_queued_directories_drain_stops_the_walk() -> TestResult {
    let temp = wide_root()?;
    let deadline = super::super::wire::Deadline::default();
    let mut walk = walker(&deadline, ROOMY);
    walk.charge().ok_or("the root was refused")?;
    let mut pending = Vec::new();
    walk.visit(temp.path(), blobs(), &mut pending)
        .ok_or("the root was not visited")?;
    assert_eq!(u32::try_from(pending.len())?, SUBDIRECTORIES);
    let charged = walk.seen;
    deadline.expire();
    let drained = walk.drain(temp.path(), &mut pending);
    assert!(
        drained.is_none(),
        "a walk past its deadline drained its queue"
    );
    // Only the one popped directory left the queue, and it was neither
    // opened nor charged a second time.
    assert_eq!(
        u32::try_from(pending.len())?.saturating_add(1),
        SUBDIRECTORIES
    );
    assert_eq!(walk.seen, charged);
    assert_eq!(
        walk.entries.len(),
        1,
        "a directory was recorded after expiry"
    );
    Ok(())
}

#[test]
fn a_queued_directory_replaced_by_a_file_refuses_the_capture() -> TestResult {
    let temp = tempfile::tempdir()?;
    let directory = temp.path().join(blobs());
    std::fs::create_dir_all(&directory)?;
    std::fs::write(directory.join("was-a-directory"), b"x")?;
    let deadline = super::super::wire::Deadline::default();
    let mut walk = walker(&deadline, ROOMY);
    let mut pending = vec![blobs().join("was-a-directory")];
    let drained = walk.drain(temp.path(), &mut pending);
    assert!(
        drained.is_none(),
        "a queued path that became a file was walked"
    );
    assert!(walk.entries.is_empty(), "the changed path was recorded");
    Ok(())
}

#[test]
fn a_key_tree_created_and_removed_between_captures_changes_the_manifest() -> TestResult {
    let temp = tempfile::tempdir()?;
    let keytree = temp.path().join(mneme_store::keytree::KEYTREE_DIRECTORY);
    let sentinel = super::Sentinel::watch(temp.path());
    let deadline = super::super::wire::Deadline::default();
    let before = super::Manifest::capture(&sentinel, &deadline).ok_or("not captured")?;
    std::fs::create_dir(&keytree)?;
    std::fs::remove_dir(&keytree)?;
    let after = super::Manifest::capture(&sentinel, &deadline).ok_or("not captured")?;
    assert!(!keytree.exists(), "the key tree is absent at both captures");
    assert_ne!(before, after, "a key tree's brief existence left no trace");
    Ok(())
}

#[test]
fn ledger_files_coming_and_going_leave_an_absent_tree_unchanged() -> TestResult {
    let temp = tempfile::tempdir()?;
    let sentinel = super::Sentinel::watch(temp.path());
    let deadline = super::super::wire::Deadline::default();
    let before = super::Manifest::capture(&sentinel, &deadline).ok_or("not captured")?;
    // What the engine's SQLite ledger does in the workspace directory on
    // every request.
    let wal = temp.path().join("ledger.sqlite3-wal");
    std::fs::write(&wal, b"x")?;
    std::fs::remove_file(&wal)?;
    let after = super::Manifest::capture(&sentinel, &deadline).ok_or("not captured")?;
    assert_eq!(before, after, "unrelated churn defeated warm reuse");
    Ok(())
}

#[test]
fn a_replaced_workspace_directory_refuses_an_absent_tree() -> TestResult {
    let temp = tempfile::tempdir()?;
    let root = temp.path().join("workspace");
    std::fs::create_dir(&root)?;
    let sentinel = super::Sentinel::watch(&root);
    let deadline = super::super::wire::Deadline::default();
    let watched = super::Manifest::capture(&sentinel, &deadline);
    assert!(watched.is_some(), "the watched workspace was refused");
    std::fs::rename(&root, temp.path().join("moved"))?;
    std::fs::create_dir(&root)?;
    let replaced = super::Manifest::capture(&sentinel, &deadline);
    assert!(replaced.is_none(), "an unwatched workspace was captured");
    Ok(())
}
