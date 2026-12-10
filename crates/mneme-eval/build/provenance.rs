//! The revision and cleanliness of a source tree `build.rs` compiles from.
//!
//! A tree is clean only when `git status` lists nothing but ignored build or
//! tool output and every file the HEAD tree records holds, on disk, the exact
//! bytes HEAD records for it. The second reading hashes each file's bytes (or
//! each symlink's target) as a git blob and compares the object name with the
//! one `git ls-tree` gives, so it does not consult the index: a tracked file
//! marked `assume-unchanged` or `skip-worktree`, which `git status` passes
//! over, or one whose cached stat data races its edit, still reads as dirty.

/// Ignored directories that hold build or tool output rather than sources.
const ARTIFACT_DIRECTORIES: [&str; 6] = [
    "target",
    "node_modules",
    ".direnv",
    ".lake",
    ".mneme-loop",
    ".pi",
];
/// The name of the link `nix build` leaves; further outputs add a `-` suffix.
const NIX_RESULT_LINK: &str = "result";
/// Directories Cargo discovers targets in: an ignored entry beneath one of
/// them may be compiled whatever its name.
const TARGET_SOURCE_DIRECTORIES: [&str; 4] = ["src", "examples", "tests", "benches"];
/// The `git ls-tree` modes of a regular file, an executable one and a symlink.
const REGULAR_MODES: [&str; 2] = ["100644", "100755"];
const SYMLINK_MODE: &str = "120000";
/// The length of a SHA-1 object name in hexadecimal.
const SHA1_HEX_LENGTH: usize = 40;

/// The revision and working-tree cleanliness of one source tree; `dirty` is
/// `None` when nothing confirmed the tree's bytes against `rev`.
pub struct Tree {
    pub rev: Option<String>,
    pub dirty: Option<bool>,
}

pub fn git(repository: &std::path::Path, arguments: &[&str]) -> Option<String> {
    let output = std::process::Command::new("git")
        .arg("-C")
        .arg(repository)
        .args(arguments)
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    String::from_utf8(output.stdout)
        .ok()
        .map(|text| text.trim().to_owned())
}

/// Whether `text` is a full git object name: SHA-1 or SHA-256, lowercase.
pub fn is_revision(text: &str) -> bool {
    matches!(text.len(), 40 | 64)
        && text
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

/// Whether `root` is the top level of its own git repository. A copy without
/// its own `.git`, as Nix vendors `vendor/rats`, would otherwise be read as
/// part of an enclosing repository.
pub fn is_own_repository(root: &std::path::Path) -> bool {
    let top = git(root, &["rev-parse", "--show-toplevel"])
        .and_then(|top| std::path::Path::new(&top).canonicalize().ok());
    top.is_some() && top == root.canonicalize().ok()
}

/// The HEAD of the repository at `root` and whether its working tree, apart
/// from the top-level `excluded` directories, differs from it.
pub fn git_tree(root: &std::path::Path, excluded: &[&str]) -> Tree {
    if !is_own_repository(root) {
        return Tree {
            rev: None,
            dirty: None,
        };
    }
    let rev = git(root, &["rev-parse", "HEAD"]).filter(|rev| is_revision(rev));
    let dirty = rev.as_ref().and_then(|rev| {
        match (
            is_dirty(root, excluded),
            differs_from_head(root, rev, excluded),
        ) {
            (Some(true), _) | (_, Some(true)) => Some(true),
            (Some(false), Some(false)) => Some(false),
            _ => None,
        }
    });
    Tree { rev, dirty }
}

/// Whether `path`, relative to the repository root, lies in one of the
/// top-level `excluded` directories.
fn is_excluded(path: &str, excluded: &[&str]) -> bool {
    excluded.iter().any(|directory| {
        path.strip_prefix(directory)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
    })
}

/// Whether `git status` lists anything outside the `excluded` directories
/// other than ignored build or tool output. Ignored files count: Cargo
/// compiles a file whatever git's ignore rules say, so an ignored
/// `ratcore/build.rs` (listed in `.git/info/exclude`, say) is a source the
/// revision does not hold.
fn is_dirty(root: &std::path::Path, excluded: &[&str]) -> Option<bool> {
    let pathspecs: Vec<String> = excluded
        .iter()
        .map(|directory| format!(":(exclude){directory}"))
        .collect();
    let mut status = vec!["status", "--porcelain", "-z", "--untracked-files=normal"];
    status.extend(["--ignored=matching", "--", "."]);
    status.extend(pathspecs.iter().map(String::as_str));
    let status = git(root, &status)?;
    let is_dirty = status
        .split('\0')
        .filter(|entry| !entry.is_empty())
        .any(|entry| {
            entry
                .strip_prefix("!! ")
                .is_none_or(|path| !is_excluded(path, excluded) && !is_artifact(root, path))
        });
    Some(is_dirty)
}

/// Whether any file the tree of commit `rev` records outside the `excluded`
/// directories holds other bytes on disk: a changed or missing file, a file
/// replaced by a symlink or a directory, or a symlink with another target.
/// `None` when the tree cannot be read or holds an entry this reading cannot
/// hash: a submodule, or any object in a SHA-256 repository. Replace refs are
/// ignored, so the tree read is the one `rev` names.
fn differs_from_head(root: &std::path::Path, rev: &str, excluded: &[&str]) -> Option<bool> {
    if rev.len() != SHA1_HEX_LENGTH {
        return None;
    }
    let listing = ["--no-replace-objects", "ls-tree", "-r", "-z", "--full-tree"];
    let listing = git(root, &[&listing[..], &[rev]].concat())?;
    for entry in listing.split('\0').filter(|entry| !entry.is_empty()) {
        let (header, path) = entry.split_once('\t')?;
        let mut fields = header.split(' ');
        let (mode, kind, object) = (fields.next()?, fields.next()?, fields.next()?);
        if is_excluded(path, excluded) {
            continue;
        }
        if kind != "blob" || object.len() != SHA1_HEX_LENGTH {
            return None;
        }
        if disk_blob(&root.join(path), mode)?.as_deref() != Some(object) {
            return Some(true);
        }
    }
    Some(false)
}

/// The git object name of what sits at `path` read as a blob of `mode`: the
/// bytes of a regular file, the target of a symlink. `Some(None)` when what
/// sits there is missing, unreadable or of another kind; `None` for a mode
/// this reading does not know.
fn disk_blob(path: &std::path::Path, mode: &str) -> Option<Option<String>> {
    use std::os::unix::ffi::OsStrExt as _;

    let Ok(metadata) = std::fs::symlink_metadata(path) else {
        return Some(None);
    };
    let bytes = if REGULAR_MODES.contains(&mode) {
        if !metadata.file_type().is_file() {
            return Some(None);
        }
        std::fs::read(path).ok()
    } else if mode == SYMLINK_MODE {
        if !metadata.file_type().is_symlink() {
            return Some(None);
        }
        std::fs::read_link(path)
            .ok()
            .map(|target| target.as_os_str().as_bytes().to_vec())
    } else {
        return None;
    };
    Some(bytes.and_then(|bytes| blob_object_name(&bytes)))
}

/// The SHA-1 git object name of a blob holding `bytes`: the digest of
/// `blob <length>\0` followed by the bytes. `None` for a blob too long for
/// SHA-1's 64-bit message length.
fn blob_object_name(bytes: &[u8]) -> Option<String> {
    let mut message = format!("blob {}\0", bytes.len()).into_bytes();
    message.extend_from_slice(bytes);
    sha1_hex(message)
}

/// The SHA-1 digest (FIPS 180-4) of `message`, in lowercase hexadecimal;
/// `None` when its length in bits does not fit in 64 bits.
fn sha1_hex(mut message: Vec<u8>) -> Option<String> {
    let bit_length = u64::try_from(message.len()).ok()?.checked_mul(8)?;
    message.push(0x80);
    while message.len() % 64 != 56 {
        message.push(0);
    }
    message.extend_from_slice(&bit_length.to_be_bytes());
    let mut state: [u32; 5] = [
        0x6745_2301,
        0xEFCD_AB89,
        0x98BA_DCFE,
        0x1032_5476,
        0xC3D2_E1F0,
    ];
    let (blocks, _) = message.as_chunks::<64>();
    debug_assert!(
        message.len().is_multiple_of(64),
        "padding fills the last block"
    );
    for block in blocks {
        let mut schedule = [0_u32; 80];
        for (word, bytes) in schedule.iter_mut().zip(block.as_chunks::<4>().0) {
            *word = u32::from_be_bytes(*bytes);
        }
        for index in 16..80 {
            let mixed = [3, 8, 14, 16]
                .iter()
                .filter_map(|back| schedule.get(index - back))
                .fold(0, |mixed, word| mixed ^ word);
            if let Some(word) = schedule.get_mut(index) {
                *word = mixed.rotate_left(1);
            }
        }
        let [mut a, mut b, mut c, mut d, mut e] = state;
        for (round, word) in schedule.iter().enumerate() {
            let (choice, constant) = match round / 20 {
                0 => ((b & c) | (!b & d), 0x5A82_7999),
                1 => (b ^ c ^ d, 0x6ED9_EBA1),
                2 => ((b & c) | (b & d) | (c & d), 0x8F1B_BCDC),
                _ => (b ^ c ^ d, 0xCA62_C1D6),
            };
            let next = a
                .rotate_left(5)
                .wrapping_add(choice)
                .wrapping_add(e)
                .wrapping_add(constant)
                .wrapping_add(*word);
            (e, d, c, b, a) = (d, c, b.rotate_left(30), a, next);
        }
        for (word, round_word) in state.iter_mut().zip([a, b, c, d, e]) {
            *word = word.wrapping_add(round_word);
        }
    }
    Some(state.iter().map(|word| format!("{word:08x}")).collect())
}

/// Whether the ignored `path` git reports is build or tool output: a
/// directory named in [`ARTIFACT_DIRECTORIES`] or a `nix build` result link,
/// beneath no directory Cargo discovers targets in, and holding no
/// `Cargo.toml` a workspace member glob could pick up.
fn is_artifact(root: &std::path::Path, path: &str) -> bool {
    let (entry, is_directory) = match path.strip_suffix('/') {
        Some(directory) => (directory, true),
        None => (path, false),
    };
    let mut components = entry.split('/').rev();
    let name = components.next().unwrap_or_default();
    let is_in_target_sources = components.any(|parent| TARGET_SOURCE_DIRECTORIES.contains(&parent));
    let on_disk = root.join(entry);
    let is_output = if is_directory {
        ARTIFACT_DIRECTORIES.contains(&name)
    } else {
        let is_result_name = name == NIX_RESULT_LINK
            || name
                .strip_prefix(NIX_RESULT_LINK)
                .is_some_and(|suffix| suffix.starts_with('-'));
        is_result_name
            && std::fs::symlink_metadata(&on_disk)
                .is_ok_and(|metadata| metadata.file_type().is_symlink())
    };
    is_output && !is_in_target_sources && !on_disk.join("Cargo.toml").exists()
}
