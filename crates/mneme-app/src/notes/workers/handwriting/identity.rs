//! Bounded actual artifact identities, including symlink targets and runtime
//! directories. A pathname/version string is not a model identity.

pub(super) fn file(path: &std::path::Path) -> Result<String, String> {
    crate::model::media::pages::process::file_digest(path)
}

pub(super) fn tree(path: &std::path::Path) -> Result<String, String> {
    artifacts(&[path.to_owned()])
}

pub(super) fn artifacts(roots: &[std::path::PathBuf]) -> Result<String, String> {
    use sha2::Digest as _;
    let mut hasher = sha2::Sha256::new();
    hasher.update(b"mneme.handwriting.artifact-tree/1\0");
    let mut state = Inventory {
        entries: 0,
        bytes: 0,
        visited: std::collections::BTreeSet::new(),
    };
    for root in roots {
        walk(root, &mut hasher, &mut state)?;
    }
    Ok(hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect())
}

struct Inventory {
    entries: u32,
    bytes: u64,
    visited: std::collections::BTreeSet<std::path::PathBuf>,
}

/// Hash a tree depth first, each directory's entries in sorted order.
fn walk(
    root: &std::path::Path,
    hasher: &mut sha2::Sha256,
    state: &mut Inventory,
) -> Result<(), String> {
    let mut pending = vec![(root.to_owned(), 0_u32)];
    while let Some((path, depth)) = pending.pop() {
        let children = visit(&path, hasher, state, depth)?;
        pending
            .try_reserve(children.len())
            .map_err(|error| error.to_string())?;
        // Reversed, so the stack yields them in sorted order.
        for child in children.into_iter().rev() {
            pending.push((child, depth + 1));
        }
    }
    Ok(())
}

/// Hash one entry; a directory returns its entries, sorted, to visit next.
fn visit(
    path: &std::path::Path,
    hasher: &mut sha2::Sha256,
    state: &mut Inventory,
    depth: u32,
) -> Result<Vec<std::path::PathBuf>, String> {
    use sha2::Digest as _;
    state.entries += 1;
    if state.entries > 65_536 || depth > 32 {
        return Err("runtime artifact tree exceeds its entry/depth bounds".to_owned());
    }
    let canonical = path
        .canonicalize()
        .map_err(|error| format!("cannot resolve {}: {error}", path.display()))?;
    let path_text = path
        .to_str()
        .ok_or("runtime artifact paths must be UTF-8")?;
    hasher.update((path_text.len() as u64).to_le_bytes());
    hasher.update(path_text.as_bytes());
    if !state.visited.insert(canonical.clone()) {
        hasher.update(b"already-visited\0");
        return Ok(Vec::new());
    }
    let metadata = std::fs::metadata(&canonical).map_err(|error| error.to_string())?;
    if metadata.is_dir() {
        hasher.update(b"directory\0");
        let mut entries = Vec::new();
        for entry in std::fs::read_dir(&canonical).map_err(|error| error.to_string())? {
            if entries.len() >= 65_536 {
                return Err("runtime directory exceeds its entry bound".to_owned());
            }
            entries.push(entry.map_err(|error| error.to_string())?.path());
        }
        entries.sort();
        return Ok(entries);
    }
    if metadata.is_file() {
        state.bytes = state
            .bytes
            .checked_add(metadata.len())
            .ok_or("runtime artifact size overflow")?;
        if state.bytes > 32 * 1024 * 1024 * 1024 {
            return Err("runtime artifacts exceed 32 GiB".to_owned());
        }
        hasher.update(b"file\0");
        hasher.update(file(&canonical)?.as_bytes());
    } else {
        return Err("runtime artifacts must be regular files or directories".to_owned());
    }
    Ok(Vec::new())
}
