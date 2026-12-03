//! Git repository inspection helpers for `mneme code index`.
//!
//! All operations are read-only against the target repository (`git rev-parse`,
//! `git ls-tree`, `git cat-file`, `git diff`).

/// File-level change status returned by `git diff --name-status`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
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
    rev: &str,
) -> Result<Vec<String>, String> {
    let output = run(repo_root, &["ls-tree", "-r", "-z", rev])?;
    let mut paths = Vec::with_capacity(output.iter().filter(|byte| **byte == 0).count());
    for entry in output.split(|byte| *byte == 0) {
        if entry.is_empty() {
            continue;
        }
        let text = std::str::from_utf8(entry)
            .map_err(|error| format!("git ls-tree returned non-UTF-8 path: {error}"))?;
        let Some((meta, path)) = text.split_once('\t') else {
            continue;
        };
        let mut meta_parts = meta.split_whitespace();
        let mode = meta_parts.next().unwrap_or("");
        let obj_type = meta_parts.next().unwrap_or("");
        if obj_type == "blob" && mode != "120000" && !path.is_empty() {
            paths.push(path.to_owned());
        }
    }
    paths.sort();
    paths.dedup();
    Ok(paths)
}

/// Read exact blob bytes for `rel_path` at `rev`.
pub(crate) fn read_blob_at_rev(
    repo_root: &std::path::Path,
    rev: &str,
    rel_path: &str,
) -> Result<Vec<u8>, String> {
    let spec = format!("{rev}:{rel_path}");
    run(repo_root, &["cat-file", "blob", &spec])
}

/// Compute file changes between `prev_rev` and `new_rev`.
pub(crate) fn diff_revisions(
    repo_root: &std::path::Path,
    prev_rev: &str,
    new_rev: &str,
) -> Result<Vec<DiffEntry>, String> {
    let range = format!("{prev_rev}..{new_rev}");
    let output = run(repo_root, &["diff", "--name-status", "-M", "-z", &range])?;
    let tokens: Vec<&str> = output
        .split(|byte| *byte == 0)
        .filter(|slice| !slice.is_empty())
        .map(std::str::from_utf8)
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| format!("git diff returned non-UTF-8 path: {error}"))?;

    let mut entries = Vec::with_capacity(tokens.len());
    let mut idx = 0_usize;
    while idx < tokens.len() {
        let status = tokens[idx];
        idx = idx.saturating_add(1);
        if status.starts_with('R') {
            if idx.saturating_add(1) >= tokens.len() {
                return Err("malformed git diff rename entry".to_owned());
            }
            let old_path = tokens[idx].to_owned();
            let new_path = tokens[idx.saturating_add(1)].to_owned();
            idx = idx.saturating_add(2);
            entries.push(DiffEntry {
                kind: DiffKind::Deleted,
                path: old_path,
            });
            entries.push(DiffEntry {
                kind: DiffKind::Added,
                path: new_path,
            });
        } else if status.starts_with('C') {
            if idx.saturating_add(1) >= tokens.len() {
                return Err("malformed git diff copy entry".to_owned());
            }
            let new_path = tokens[idx.saturating_add(1)].to_owned();
            idx = idx.saturating_add(2);
            entries.push(DiffEntry {
                kind: DiffKind::Added,
                path: new_path,
            });
        } else {
            if idx >= tokens.len() {
                return Err("malformed git diff entry".to_owned());
            }
            let path = tokens[idx].to_owned();
            idx = idx.saturating_add(1);
            let Some(code) = status.chars().next() else {
                return Err("malformed git diff entry".to_owned());
            };
            let kind = match code {
                'A' => DiffKind::Added,
                'D' => DiffKind::Deleted,
                'M' | 'T' => DiffKind::Modified,
                _ => DiffKind::Modified,
            };
            entries.push(DiffEntry { kind, path });
        }
    }
    Ok(entries)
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
