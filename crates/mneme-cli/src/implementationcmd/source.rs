use std::io::Read;

use serde::{Deserialize, Serialize};
use sha2::Digest as _;

pub(crate) const FINGERPRINT_ALGORITHM: &str = "sha256-source-v1";
const MAX_REPO_FILE_BYTES: u64 = 32 * 1024 * 1024;
const MAX_SOURCE_ENTRIES: usize = 16_384;
const MAX_SCANNED_ENTRIES: usize = MAX_SOURCE_ENTRIES * 8;
const MAX_SOURCE_DEPTH: usize = 256;
const MAX_SOURCE_TOTAL_BYTES: u64 = 512 * 1024 * 1024;

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CandidateInventory {
    pub(crate) schema: String,
    pub(crate) version: u32,
    pub(crate) repository: String,
    pub(crate) base_commit: String,
    pub(crate) candidate_commit: String,
    pub(crate) candidate_tree: String,
    pub(crate) capture_reference: String,
    pub(crate) fingerprint_algorithm: String,
    pub(crate) source_fingerprint: String,
    pub(crate) entries: Vec<InventoryEntry>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "lowercase", deny_unknown_fields)]
pub(crate) enum InventoryEntry {
    File {
        path: String,
        executable_bits: u32,
        length: u64,
        sha256: String,
    },
    Symlink {
        path: String,
        target: String,
    },
}

impl CandidateInventory {
    pub(crate) fn validate(&self) -> Result<(), String> {
        validate_inventory_header(self)?;
        if self.entries.is_empty() || self.entries.len() > MAX_SOURCE_ENTRIES {
            return Err(format!(
                "candidate inventory entry count must be between 1 and {MAX_SOURCE_ENTRIES}"
            ));
        }
        let mut previous: Option<&str> = None;
        for entry in &self.entries {
            validate_inventory_entry(entry, &mut previous)?;
        }
        Ok(())
    }
}

fn validate_inventory_header(inventory: &CandidateInventory) -> Result<(), String> {
    if inventory.schema != "mneme.candidate-source-inventory" || inventory.version != 1 {
        return Err("candidate inventory schema/version is unsupported".to_owned());
    }
    if inventory.repository != "OnixResearch/mneme" {
        return Err("candidate inventory is not for OnixResearch/mneme".to_owned());
    }
    for (name, value) in [
        ("baseCommit", inventory.base_commit.as_str()),
        ("candidateCommit", inventory.candidate_commit.as_str()),
        ("candidateTree", inventory.candidate_tree.as_str()),
    ] {
        if !is_hex_digest(value, 40) {
            return Err(format!(
                "candidate inventory {name} must be a 40-digit lowercase Git id"
            ));
        }
    }
    if inventory.capture_reference.trim().is_empty() || inventory.capture_reference.len() > 1024 {
        return Err(
            "candidate inventory captureReference must be nonempty and at most 1024 bytes"
                .to_owned(),
        );
    }
    if inventory.fingerprint_algorithm != FINGERPRINT_ALGORITHM
        || !is_hex_digest(&inventory.source_fingerprint, 64)
    {
        return Err(
            "candidate inventory fingerprint algorithm or digest is unsupported".to_owned(),
        );
    }
    Ok(())
}

impl InventoryEntry {
    fn path(&self) -> &str {
        match self {
            Self::File { path, .. } | Self::Symlink { path, .. } => path,
        }
    }
}

pub(crate) fn inventory_bytes(bytes: &[u8], path: &str) -> Result<String, String> {
    let length = u64::try_from(bytes.len()).map_err(|_| format!("{path} length is unsupported"))?;
    if length > MAX_REPO_FILE_BYTES {
        return Err(format!(
            "{path} exceeds the {MAX_REPO_FILE_BYTES}-byte source limit"
        ));
    }
    Ok(hex(&sha2::Sha256::digest(bytes)))
}

pub(crate) fn read_repo_text(
    root: &std::path::Path,
    relative: &str,
    max_bytes: u64,
) -> Result<(String, Vec<u8>), String> {
    let path = safe_repo_path(root, relative)?;
    let metadata =
        std::fs::symlink_metadata(&path).map_err(|error| format!("{relative}: {error}"))?;
    if !metadata.is_file() || metadata.file_type().is_symlink() {
        return Err(format!("{relative} must be a regular file"));
    }
    if metadata.len() > max_bytes {
        return Err(format!("{relative} exceeds its {max_bytes}-byte limit"));
    }
    let bytes = std::fs::read(&path).map_err(|error| format!("{relative}: {error}"))?;
    if bytes.len() as u64 != metadata.len() || bytes.len() as u64 > max_bytes {
        return Err(format!("{relative} changed or exceeded its read bound"));
    }
    let text = String::from_utf8(bytes.clone()).map_err(|_| format!("{relative} is not UTF-8"))?;
    Ok((text, bytes))
}

pub(crate) fn safe_repo_path(
    root: &std::path::Path,
    relative: &str,
) -> Result<std::path::PathBuf, String> {
    validate_relative_path(relative)?;
    let canonical_root = root
        .canonicalize()
        .map_err(|error| format!("repository root: {error}"))?;
    let mut current = canonical_root.clone();
    for component in std::path::Path::new(relative).components() {
        let std::path::Component::Normal(part) = component else {
            return Err(format!("unsafe repository path {relative:?}"));
        };
        current.push(part);
        let metadata =
            std::fs::symlink_metadata(&current).map_err(|error| format!("{relative}: {error}"))?;
        if metadata.file_type().is_symlink() {
            return Err(format!(
                "repository path {relative} traverses a symbolic link"
            ));
        }
    }
    let canonical = current
        .canonicalize()
        .map_err(|error| format!("{relative}: {error}"))?;
    if !canonical.starts_with(&canonical_root) {
        return Err(format!(
            "repository path {relative} escapes the repository root"
        ));
    }
    Ok(canonical)
}

pub(crate) fn scan_candidate_root(
    root: &std::path::Path,
) -> Result<(String, Vec<InventoryEntry>), String> {
    let canonical_root = root
        .canonicalize()
        .map_err(|error| format!("candidate root: {error}"))?;
    if !canonical_root.is_dir() {
        return Err("candidate root must be a directory".to_owned());
    }
    let mut state = ScanState::new();
    state.fingerprint.update(FINGERPRINT_ALGORITHM.as_bytes());
    state.fingerprint.update([0]);
    walk_tree(&canonical_root, &mut state)?;
    if state.entries.is_empty() || state.entries.len() > MAX_SOURCE_ENTRIES {
        return Err(format!(
            "candidate source entry count must be between 1 and {MAX_SOURCE_ENTRIES}"
        ));
    }

    Ok((hex(&state.fingerprint.finalize()), state.entries))
}

struct ScanState {
    entries: Vec<InventoryEntry>,
    fingerprint: sha2::Sha256,
    visited_entries: usize,
    source_bytes: u64,
}

impl ScanState {
    fn new() -> Self {
        Self {
            entries: Vec::with_capacity(MAX_SOURCE_ENTRIES),
            fingerprint: sha2::Sha256::new(),
            visited_entries: 0,
            source_bytes: 0,
        }
    }
}

enum ScanItem {
    Directory(std::path::PathBuf, usize),
    Entry(std::fs::DirEntry, usize),
}

fn walk_tree(root: &std::path::Path, state: &mut ScanState) -> Result<(), String> {
    let mut pending = Vec::with_capacity(64);
    pending.push(ScanItem::Directory(root.to_path_buf(), 0));
    while let Some(item) = pending.pop() {
        match item {
            ScanItem::Directory(directory, depth) => {
                let directory_entries = read_directory(&directory, depth, state)?;
                if pending.len().saturating_add(directory_entries.len()) > MAX_SCANNED_ENTRIES {
                    return Err(format!(
                        "candidate contains more than {MAX_SCANNED_ENTRIES} directory entries"
                    ));
                }
                for entry in directory_entries.into_iter().rev() {
                    pending.push(ScanItem::Entry(entry, depth + 1));
                }
            }
            ScanItem::Entry(entry, depth) => {
                process_entry(root, entry, depth, state, &mut pending)?;
            }
        }
    }
    Ok(())
}

fn read_directory(
    directory: &std::path::Path,
    depth: usize,
    state: &mut ScanState,
) -> Result<Vec<std::fs::DirEntry>, String> {
    if depth > MAX_SOURCE_DEPTH {
        return Err(format!(
            "candidate source tree exceeds {MAX_SOURCE_DEPTH} directory levels"
        ));
    }
    let mut entries = Vec::with_capacity(64);
    for item in
        std::fs::read_dir(directory).map_err(|error| format!("{}: {error}", directory.display()))?
    {
        let item = item.map_err(|error| format!("{}: {error}", directory.display()))?;
        if entries.len() >= MAX_SCANNED_ENTRIES {
            return Err(format!(
                "candidate contains more than {MAX_SCANNED_ENTRIES} directory entries"
            ));
        }
        state.visited_entries = state
            .visited_entries
            .checked_add(1)
            .ok_or_else(|| "candidate directory-entry count overflow".to_owned())?;
        if state.visited_entries > MAX_SCANNED_ENTRIES {
            return Err(format!(
                "candidate contains more than {MAX_SCANNED_ENTRIES} directory entries"
            ));
        }
        entries.push(item);
    }
    entries.sort_by_key(std::fs::DirEntry::file_name);
    Ok(entries)
}

fn process_entry(
    root: &std::path::Path,
    entry: std::fs::DirEntry,
    depth: usize,
    state: &mut ScanState,
    pending: &mut Vec<ScanItem>,
) -> Result<(), String> {
    let absolute = entry.path();
    let relative = absolute
        .strip_prefix(root)
        .map_err(|_| "candidate source path escaped the root".to_owned())?;
    let path = relative
        .to_str()
        .ok_or_else(|| "candidate contains a non-UTF-8 path".to_owned())?
        .replace(std::path::MAIN_SEPARATOR, "/");
    validate_relative_path(&path)?;
    let file_type = entry
        .file_type()
        .map_err(|error| format!("{path}: {error}"))?;
    if excluded(&path, file_type.is_symlink()) {
        return Ok(());
    }
    if file_type.is_dir() {
        if pending.len() >= MAX_SCANNED_ENTRIES {
            return Err(format!(
                "candidate contains more than {MAX_SCANNED_ENTRIES} pending directory entries"
            ));
        }
        pending.push(ScanItem::Directory(absolute, depth));
    } else if file_type.is_file() {
        process_file(absolute, path, state)?;
    } else if file_type.is_symlink() {
        process_symlink(root, absolute, path, state)?;
    } else {
        return Err(format!(
            "candidate has an unsupported source entry at {path}"
        ));
    }
    Ok(())
}

fn process_file(
    absolute: std::path::PathBuf,
    path: String,
    state: &mut ScanState,
) -> Result<(), String> {
    if state.entries.len() >= MAX_SOURCE_ENTRIES {
        return Err(format!(
            "candidate exceeds {MAX_SOURCE_ENTRIES} source entries"
        ));
    }
    let metadata =
        std::fs::symlink_metadata(&absolute).map_err(|error| format!("{path}: {error}"))?;
    if metadata.len() > MAX_REPO_FILE_BYTES {
        return Err(format!(
            "candidate file {path} exceeds the {MAX_REPO_FILE_BYTES}-byte source limit"
        ));
    }
    state.source_bytes = state
        .source_bytes
        .checked_add(metadata.len())
        .ok_or_else(|| "candidate source byte count overflow".to_owned())?;
    if state.source_bytes > MAX_SOURCE_TOTAL_BYTES {
        return Err(format!(
            "candidate source exceeds the {MAX_SOURCE_TOTAL_BYTES}-byte total limit"
        ));
    }
    let executable_bits = executable_bits(&metadata);
    let mut digest = sha2::Sha256::new();
    state.fingerprint.update(b"file\0");
    state.fingerprint.update(path.as_bytes());
    state.fingerprint.update([0]);
    state
        .fingerprint
        .update(executable_bits.to_string().as_bytes());
    state.fingerprint.update([0]);
    state
        .fingerprint
        .update(metadata.len().to_string().as_bytes());
    state.fingerprint.update([0]);
    hash_file_into(
        &absolute,
        metadata.len(),
        &mut digest,
        Some(&mut state.fingerprint),
    )?;
    state.fingerprint.update([0]);
    state.entries.push(InventoryEntry::File {
        path,
        executable_bits,
        length: metadata.len(),
        sha256: hex(&digest.finalize()),
    });
    Ok(())
}

fn process_symlink(
    root: &std::path::Path,
    absolute: std::path::PathBuf,
    path: String,
    state: &mut ScanState,
) -> Result<(), String> {
    if state.entries.len() >= MAX_SOURCE_ENTRIES {
        return Err(format!(
            "candidate exceeds {MAX_SOURCE_ENTRIES} source entries"
        ));
    }
    let link = std::fs::read_link(&absolute).map_err(|error| format!("{path}: {error}"))?;
    let target = link
        .to_str()
        .ok_or_else(|| format!("candidate symlink {path} has a non-UTF-8 target"))?
        .to_owned();
    if target.len() > 4096 {
        return Err(format!(
            "candidate symlink {path} target exceeds 4096 bytes"
        ));
    }
    let resolved = absolute
        .canonicalize()
        .map_err(|error| format!("candidate symlink {path}: {error}"))?;
    if !resolved.starts_with(root) || is_excluded_target(root, &resolved)? {
        return Err(format!(
            "candidate symlink {path} points outside fingerprinted source"
        ));
    }
    state.fingerprint.update(b"symlink\0");
    state.fingerprint.update(path.as_bytes());
    state.fingerprint.update([0]);
    state.fingerprint.update(target.as_bytes());
    state.fingerprint.update([0]);
    state.entries.push(InventoryEntry::Symlink { path, target });
    Ok(())
}

fn validate_inventory_entry<'entry>(
    entry: &'entry InventoryEntry,
    previous: &mut Option<&'entry str>,
) -> Result<(), String> {
    let path = entry.path();
    validate_relative_path(path)?;
    if previous.is_some_and(|value| value >= path) {
        return Err("candidate inventory entries must be unique and sorted by path".to_owned());
    }
    *previous = Some(path);
    match entry {
        InventoryEntry::File {
            executable_bits,
            length,
            sha256,
            ..
        } => {
            if *executable_bits > 0o111 || *length > MAX_REPO_FILE_BYTES {
                return Err(format!(
                    "candidate inventory file {path} exceeds its source bound"
                ));
            }
            if !is_hex_digest(sha256, 64) {
                return Err(format!(
                    "candidate inventory file {path} has an invalid SHA-256"
                ));
            }
        }
        InventoryEntry::Symlink { target, .. } if target.is_empty() || target.len() > 4096 => {
            return Err(format!(
                "candidate inventory symlink {path} has an invalid target"
            ));
        }
        InventoryEntry::Symlink { .. } => {}
    }
    Ok(())
}

fn is_excluded_target(root: &std::path::Path, target: &std::path::Path) -> Result<bool, String> {
    let relative = target
        .strip_prefix(root)
        .map_err(|_| "candidate symlink points outside the source root".to_owned())?
        .to_str()
        .ok_or_else(|| "candidate symlink resolves to a non-UTF-8 path".to_owned())?
        .replace(std::path::MAIN_SEPARATOR, "/");
    let metadata = std::fs::symlink_metadata(target)
        .map_err(|error| format!("{}: {error}", target.display()))?;
    Ok(excluded(&relative, metadata.file_type().is_symlink()))
}

fn excluded(relative: &str, is_symlink: bool) -> bool {
    let mut parts = relative.split('/');
    let first = parts.next().unwrap_or("");
    let second = parts.next();
    if [".git", "node_modules", "target", ".direnv", ".lake"].contains(&first)
        || second.is_some_and(|part| {
            [".git", "node_modules", "target", ".direnv", ".lake"].contains(&part)
        })
        || parts.any(|part| [".git", "node_modules", "target", ".direnv", ".lake"].contains(&part))
    {
        return true;
    }
    if first == "vendor" && second == Some("rats") {
        return true;
    }
    if [
        ".mneme-loop",
        ".runtime",
        ".local",
        "coverage",
        "playwright-report",
        "test-results",
        "dist",
    ]
    .contains(&first)
    {
        return true;
    }
    if relative == "docs/implementation-state.json"
        || relative == "docs/implementation-progress.md"
        || relative.starts_with("docs/implementation-state.json.tmp-")
    {
        return true;
    }
    is_symlink && second.is_none() && (relative == "result" || relative.starts_with("result-"))
}

fn validate_relative_path(path: &str) -> Result<(), String> {
    if path.is_empty()
        || path.len() > 4096
        || path.contains('\\')
        || std::path::Path::new(path).is_absolute()
    {
        return Err(format!("invalid relative source path {path:?}"));
    }
    let parsed = std::path::Path::new(path);
    if parsed
        .components()
        .any(|part| !matches!(part, std::path::Component::Normal(_)))
    {
        return Err(format!("source path {path:?} contains an unsafe component"));
    }
    Ok(())
}

fn hash_file_into(
    path: &std::path::Path,
    expected_length: u64,
    digest: &mut sha2::Sha256,
    mut source_fingerprint: Option<&mut sha2::Sha256>,
) -> Result<(), String> {
    let mut file =
        std::fs::File::open(path).map_err(|error| format!("{}: {error}", path.display()))?;
    let mut buffer = [0_u8; 64 * 1024];
    let mut total = 0_u64;
    loop {
        let count = file
            .read(&mut buffer)
            .map_err(|error| format!("{}: {error}", path.display()))?;
        if count == 0 {
            break;
        }
        total = total
            .checked_add(count as u64)
            .ok_or_else(|| format!("{} length overflow", path.display()))?;
        if total > expected_length || total > MAX_REPO_FILE_BYTES {
            return Err(format!(
                "{} changed or exceeded its source limit",
                path.display()
            ));
        }
        digest.update(&buffer[..count]);
        if let Some(source_fingerprint) = source_fingerprint.as_deref_mut() {
            source_fingerprint.update(&buffer[..count]);
        }
    }
    if total != expected_length {
        return Err(format!(
            "{} changed while its source identity was read",
            path.display()
        ));
    }
    Ok(())
}

#[cfg(unix)]
fn executable_bits(metadata: &std::fs::Metadata) -> u32 {
    use std::os::unix::fs::PermissionsExt;
    metadata.permissions().mode() & 0o111
}

#[cfg(not(unix))]
fn executable_bits(_metadata: &std::fs::Metadata) -> u32 {
    0
}

pub(crate) fn is_hex_digest(value: &str, length: usize) -> bool {
    value.len() == length
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

pub(crate) fn hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut output = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        output.push(HEX[usize::from(byte >> 4)] as char);
        output.push(HEX[usize::from(byte & 0x0f)] as char);
    }
    output
}
