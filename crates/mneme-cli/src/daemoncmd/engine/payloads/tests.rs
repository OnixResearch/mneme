//! The manifest walk's per-entry limit and budget.

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

/// Subdirectories created under the wide directory: far more than the limit.
const SUBDIRECTORIES: u32 = 64;

/// The limit the walk is held to in these tests.
const LIMIT: u32 = 8;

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

/// Walk `blobs/` under `root` with [`LIMIT`] and `deadline`; whether it was
/// captured and how many entries were charged.
fn walk(root: &std::path::Path, deadline: &super::super::wire::Deadline) -> (bool, u32) {
    let mut walk = super::Walk {
        entries: Vec::new(),
        seen: 0,
        maximum: LIMIT,
        deadline,
    };
    let is_captured = walk.charge().is_some()
        && walk
            .tree(
                root,
                std::path::PathBuf::from(mneme_store::payload::BLOB_DIRECTORY),
            )
            .is_some();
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
