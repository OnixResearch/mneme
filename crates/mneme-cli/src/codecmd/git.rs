//! Git repository inspection helpers for `mneme code index`.
//!
//! All operations are read-only against the target repository (`git rev-parse`,
//! `git ls-tree`, `git cat-file`, `git diff`).

/// File-level change status returned by `git diff --name-status`.
///
/// Git's normalized change kinds are a fixed protocol
/// set; an unrecognized status is rejected by the reader instead of being
/// mapped to a default.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
// Each supported Git diff kind declares its indexing effect.
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub(crate) enum DiffKind {
    Added,
    Modified,
    Deleted,
}

/// One changed path between two git revisions.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct DiffEntry {
    pub(crate) kind: DiffKind,
    pub(crate) path: String,
}

/// A git revision expression or resolved commit id passed to git plumbing.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Rev<'a>(pub(crate) &'a str);

/// A repository-relative path whose bytes are read at a pinned revision.
#[derive(Clone, Copy, Debug)]
pub(crate) struct RepoPath<'a>(pub(crate) &'a str);

/// Resolve `rev` (for example `"HEAD"`) to its full 40-hex commit SHA.
pub(crate) fn rev_parse(repo_root: &std::path::Path, rev: &str) -> Result<String, String> {
    let spec = format!("{rev}^{{commit}}");
    let output = run(repo_root, &["rev-parse", "--verify", &spec])?;
    let hex = String::from_utf8(output)
        .map_err(|error| format!("git rev-parse returned non-UTF-8 output: {error}"))?
        .trim()
        .to_owned();
    if hex.is_empty() {
        return Err(format!("git rev-parse returned empty revision for {rev}"));
    }
    Ok(hex)
}

/// List all regular git-tracked blob paths at `rev` in deterministic order.
///
/// Using `git ls-tree` at the pinned revision ignores untracked and
/// `.gitignore`d files and skips submodules/symlinks.
pub(crate) fn list_tracked_files(
    repo_root: &std::path::Path,
    rev: Rev<'_>,
) -> Result<Vec<String>, String> {
    let output = run(repo_root, &["ls-tree", "-r", "-z", rev.0])?;
    let mut paths = Vec::with_capacity(output.iter().filter(|byte| **byte == 0).count());
    for entry in output.split(|byte| *byte == 0) {
        paths.extend(tracked_blob_path(entry)?.map(str::to_owned));
    }
    paths.sort();
    paths.dedup();
    Ok(paths)
}

fn tracked_blob_path(entry: &[u8]) -> Result<Option<&str>, String> {
    let text = std::str::from_utf8(entry)
        .map_err(|error| format!("git ls-tree returned non-UTF-8 path: {error}"))?;
    let Some((meta, path)) = text.split_once('\t') else {
        return Ok(None);
    };
    let mut fields = meta.split_whitespace();
    let (Some(mode), Some(object_type)) = (fields.next(), fields.next()) else {
        return Ok(None);
    };
    Ok((object_type == "blob" && mode != "120000" && !path.is_empty()).then_some(path))
}

/// Read exact blob bytes for `rel_path` at `rev`.
pub(crate) fn read_blob_at_rev(
    repo_root: &std::path::Path,
    rev: Rev<'_>,
    rel_path: RepoPath<'_>,
) -> Result<Vec<u8>, String> {
    let spec = format!("{}:{}", rev.0, rel_path.0);
    run(repo_root, &["cat-file", "blob", &spec])
}

/// Compute file changes between `prev_rev` and `new_rev`.
pub(crate) fn diff_revisions(
    repo_root: &std::path::Path,
    prev_rev: Rev<'_>,
    new_rev: Rev<'_>,
) -> Result<Vec<DiffEntry>, String> {
    let range = format!("{}..{}", prev_rev.0, new_rev.0);
    let output = run(repo_root, &["diff", "--name-status", "-M", "-z", &range])?;
    parse_diff_records(&output)
}

/// Path shape of one `git diff --name-status` record.
///
/// A record is single-path, rename-shaped, or copy-shaped,
/// and each shape consumes a different number of following NUL-terminated
/// fields.
#[derive(Clone, Copy)]
// Each status accounts for exactly the applicable old and new paths.
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
enum PathStatus {
    Single(DiffKind),
    Renamed,
    Copied,
}

fn path_status(text: &str) -> Result<PathStatus, String> {
    match text.as_bytes().first() {
        Some(b'A') => Ok(PathStatus::Single(DiffKind::Added)),
        Some(b'D') => Ok(PathStatus::Single(DiffKind::Deleted)),
        Some(b'M' | b'T') => Ok(PathStatus::Single(DiffKind::Modified)),
        Some(b'R') => Ok(PathStatus::Renamed),
        Some(b'C') => Ok(PathStatus::Copied),
        Some(_) | None => Err(format!("unsupported git diff status {text:?}")),
    }
}

fn parse_diff_records(output: &[u8]) -> Result<Vec<DiffEntry>, String> {
    let text = std::str::from_utf8(output).map_err(|error| diff_utf8_error(output, error))?;
    let mut fields = text.split('\0').filter(|field| !field.is_empty());
    let mut entries = Vec::with_capacity(fields.clone().count());
    while let Some(status) = fields.next() {
        read_diff_paths(path_status(status)?, &mut fields, &mut entries)?;
    }
    Ok(entries)
}

fn diff_utf8_error(output: &[u8], error: std::str::Utf8Error) -> String {
    // The existing diagnostic measures from the start of the offending field.
    let field_error = output
        .split(|byte| *byte == 0)
        .find_map(|field| std::str::from_utf8(field).err())
        .unwrap_or(error);
    format!("git diff returned non-UTF-8 path: {field_error}")
}

fn read_diff_paths<'a>(
    status: PathStatus,
    fields: &mut impl Iterator<Item = &'a str>,
    entries: &mut Vec<DiffEntry>,
) -> Result<(), String> {
    match status {
        PathStatus::Single(kind) => {
            entries.push(diff_path(kind, fields, "malformed git diff entry")?)
        }
        PathStatus::Renamed => {
            let message = "malformed git diff rename entry";
            entries.push(diff_path(DiffKind::Deleted, fields, message)?);
            entries.push(diff_path(DiffKind::Added, fields, message)?);
        }
        PathStatus::Copied => {
            let message = "malformed git diff copy entry";
            fields.next().ok_or_else(|| message.to_owned())?;
            entries.push(diff_path(DiffKind::Added, fields, message)?);
        }
    }
    Ok(())
}

fn diff_path<'a>(
    kind: DiffKind,
    fields: &mut impl Iterator<Item = &'a str>,
    error: &str,
) -> Result<DiffEntry, String> {
    let path = fields.next().ok_or_else(|| error.to_owned())?;
    Ok(DiffEntry {
        kind,
        path: path.to_owned(),
    })
}

fn run(repo_root: &std::path::Path, args: &[&str]) -> Result<Vec<u8>, String> {
    let output = std::process::Command::new("git")
        .arg("-C")
        .arg(repo_root)
        .args(args)
        .output()
        .map_err(|error| format!("cannot run git {}: {error}", args.join(" ")))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!(
            "git {} failed ({}): {}",
            args.join(" "),
            output.status,
            stderr.trim()
        ));
    }
    Ok(output.stdout)
}

#[cfg(test)]
mod tests {
    #[test]
    fn diff_reader_preserves_path_order_for_renames_and_copies() -> Result<(), String> {
        let changes =
            super::parse_diff_records(b"R100\0old.rs\0new.rs\0C100\0one.rs\0two.rs\0T\0link.rs\0")?;
        let decoded = changes
            .iter()
            .map(|change| (change.kind, change.path.as_str()))
            .collect::<Vec<_>>();
        assert_eq!(
            decoded,
            [
                (super::DiffKind::Deleted, "old.rs"),
                (super::DiffKind::Added, "new.rs"),
                (super::DiffKind::Added, "two.rs"),
                (super::DiffKind::Modified, "link.rs"),
            ]
        );
        Ok(())
    }

    #[test]
    fn diff_reader_refuses_unclassified_changes() {
        assert_eq!(
            super::parse_diff_records(b"X\0unknown.rs\0"),
            Err("unsupported git diff status \"X\"".to_owned())
        );
    }
}
