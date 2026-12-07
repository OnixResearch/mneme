//! Build-time identity compiled into `mneme-eval`.
//!
//! `MNEME_BUILD_LOCK_BLAKE3` is the digest of the workspace lockfile the crate
//! was compiled against, and `MNEME_BUILD_ENGINE_REV` the mneme-core revision
//! that lockfile pins (`unknown` when it pins none). The script also records
//! the source revisions the build compiled, for the app and for the
//! `vendor/rats` path dependencies:
//!
//! - `MNEME_BUILD_SOURCE_REV` and `MNEME_BUILD_SOURCE_DIRTY`: the app's git
//!   HEAD and whether its working tree differed from it: a modified tracked
//!   file, an untracked file, or an ignored file that is not build or tool
//!   output, outside `vendor/` (which the rats reading covers).
//! - `MNEME_BUILD_RATS_REV` and `MNEME_BUILD_RATS_DIRTY`: the same for the
//!   whole `vendor/rats` working tree: every tracked file, so sources a rats
//!   crate compiles from outside its own directory (such as `themes/` and
//!   `meteorite/`) are covered, and every untracked file, ignored or not, so
//!   a source Cargo would compile but the revision does not hold (such as a
//!   new `ratcore/build.rs`, even one `.git/info/exclude` lists) reads as
//!   dirty. Only ignored build and tool output is exempt: a directory named
//!   in [`ARTIFACT_DIRECTORIES`] or a `nix build` result link, outside every
//!   directory Cargo discovers targets in and holding no `Cargo.toml`.
//! - `MNEME_BUILD_RATS_PIN`: the rats revision `flake.nix` pins.
//! - `MNEME_BUILD_SOURCE_ORIGIN`: `git` when the revisions were read from the
//!   checkouts' own repositories, `build_input` when a builder supplied them
//!   and each repository's clean HEAD confirmed them,
//!   `unverified_build_input` when a builder supplied them and git could not
//!   confirm at least one, `unknown` when neither applies.
//!
//! A builder that compiles immutable inputs without git (a Nix sandbox build)
//! sets `MNEME_APP_REV` and `MNEME_RATS_REV` to the full revisions those
//! inputs were fixed by; both must be set together. Where git is also
//! available, each must equal that repository's clean HEAD, or the build
//! fails. Where it is not, the script cannot check the source bytes against
//! the supplied revision, so it records that tree's cleanliness as `unknown`
//! and the origin as `unverified_build_input`. Without either override and
//! without git, every revision and cleanliness reading is `unknown`.
//!
//! The script reruns whenever anything under `crates/`, the workspace
//! manifest, the lockfile, `flake.nix`, anything under a top-level
//! `vendor/rats` entry that is not ignored, tracked or untracked (the whole
//! tree where it has no repository of its own), either repository's HEAD,
//! branch ref, index or `info/exclude`, or either override changes, so the
//! recorded state describes the sources this build compiled. A new top-level
//! rats entry is not watched until something else reruns the script; Cargo
//! compiles none without a watched change to the manifests that name its
//! packages.

const UNKNOWN: &str = "unknown";
const APP_REV_INPUT: &str = "MNEME_APP_REV";
const RATS_REV_INPUT: &str = "MNEME_RATS_REV";
const RATS_PIN_BLOCK: &str = "ratsSrc = builtins.fetchTree {";
const REV_FIELD: &str = "rev = \"";
const ENGINE_SOURCE: &str = "git+https://github.com/OnixResearch/mneme-core.git?rev=";
/// The app's pathspec for `vendor/`, which its `.gitignore` excludes and
/// whose `vendor/rats` tree has its own reading.
const APP_STATUS_EXCLUDE: &str = ":(exclude)vendor";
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

type Result<T, E = Box<dyn std::error::Error>> = std::result::Result<T, E>;

/// The revision and working-tree cleanliness of one source tree; `dirty` is
/// `None` when nothing confirmed the tree's bytes against `rev`.
struct Tree {
    rev: Option<String>,
    dirty: Option<bool>,
}

/// Where the revisions came from, and the two trees.
struct Sources {
    origin: &'static str,
    app: Tree,
    rats: Tree,
}

fn git(repository: &std::path::Path, arguments: &[&str]) -> Option<String> {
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
fn is_revision(text: &str) -> bool {
    matches!(text.len(), 40 | 64)
        && text
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

/// Whether `root` is the top level of its own git repository. A copy without
/// its own `.git`, as Nix vendors `vendor/rats`, would otherwise be read as
/// part of an enclosing repository.
fn is_own_repository(root: &std::path::Path) -> bool {
    let top = git(root, &["rev-parse", "--show-toplevel"])
        .and_then(|top| std::path::Path::new(&top).canonicalize().ok());
    top.is_some() && top == root.canonicalize().ok()
}

/// The HEAD of the repository at `root` and whether its working tree, apart
/// from the `excluded` pathspecs, differs from it.
fn git_tree(root: &std::path::Path, excluded: &[&str]) -> Tree {
    if !is_own_repository(root) {
        return Tree {
            rev: None,
            dirty: None,
        };
    }
    let rev = git(root, &["rev-parse", "HEAD"]).filter(|rev| is_revision(rev));
    let dirty = rev.as_ref().and_then(|_| is_dirty(root, excluded));
    Tree { rev, dirty }
}

/// Whether `git status` lists anything outside the `excluded` pathspecs other
/// than ignored build or tool output. Ignored files count: Cargo compiles a
/// file whatever git's ignore rules say, so an ignored `ratcore/build.rs`
/// (listed in `.git/info/exclude`, say) is a source the revision does not hold.
fn is_dirty(root: &std::path::Path, excluded: &[&str]) -> Option<bool> {
    let mut status = vec!["status", "--porcelain", "-z", "--untracked-files=normal"];
    status.extend(["--ignored=matching", "--", "."]);
    status.extend_from_slice(excluded);
    let status = git(root, &status)?;
    let is_dirty = status
        .split('\0')
        .filter(|entry| !entry.is_empty())
        .any(|entry| {
            entry
                .strip_prefix("!! ")
                .is_none_or(|path| !is_artifact(root, path))
        });
    Some(is_dirty)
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

/// The revision a builder supplied in `name`, if it supplied one.
#[allow(unknown_lints, ambient_env)] // a build script's inputs are its environment
fn build_input(name: &str) -> Result<Option<String>> {
    println!("cargo::rerun-if-env-changed={name}");
    match std::env::var(name) {
        Ok(value) if is_revision(&value) => Ok(Some(value)),
        Ok(value) => Err(format!("{name}={value:?} is not a full lowercase git revision").into()),
        Err(std::env::VarError::NotPresent) => Ok(None),
        Err(error) => Err(format!("{name}: {error}").into()),
    }
}

/// A supplied revision as a tree: clean where git confirms it, refused where
/// git contradicts it, and of unknown cleanliness where there is no git to
/// check the source bytes against it.
fn supplied_tree(root: &std::path::Path, excluded: &[&str], rev: String) -> Result<Tree> {
    debug_assert!(is_revision(&rev), "only full revisions are supplied");
    let observed = git_tree(root, excluded);
    let Some(observed_rev) = observed.rev else {
        return Ok(Tree {
            rev: Some(rev),
            dirty: None,
        });
    };
    if observed_rev != rev || observed.dirty != Some(false) {
        return Err(format!(
            "{} is supplied as {rev}, but its repository is at {observed_rev} with dirty {:?}",
            root.display(),
            observed.dirty
        )
        .into());
    }
    debug_assert_eq!(observed.dirty, Some(false), "git confirmed a clean tree");
    Ok(Tree {
        rev: Some(rev),
        dirty: Some(false),
    })
}

fn sources(app: &std::path::Path, rats: &std::path::Path) -> Result<Sources> {
    match (build_input(APP_REV_INPUT)?, build_input(RATS_REV_INPUT)?) {
        (Some(app_rev), Some(rats_rev)) => {
            let app = supplied_tree(app, &[APP_STATUS_EXCLUDE], app_rev)?;
            let rats = supplied_tree(rats, &[], rats_rev)?;
            let is_confirmed = app.dirty.is_some() && rats.dirty.is_some();
            let origin = if is_confirmed {
                "build_input"
            } else {
                "unverified_build_input"
            };
            Ok(Sources { origin, app, rats })
        }
        (None, None) => {
            let (app, rats) = (git_tree(app, &[APP_STATUS_EXCLUDE]), git_tree(rats, &[]));
            let has_git = app.rev.is_some() || rats.rev.is_some();
            let origin = if has_git { "git" } else { UNKNOWN };
            Ok(Sources { origin, app, rats })
        }
        (Some(_), None) | (None, Some(_)) => {
            Err(format!("{APP_REV_INPUT} and {RATS_REV_INPUT} must be set together").into())
        }
    }
}

/// The full rats revision `flake.nix` pins for the Nix build.
fn flake_rats_pin(flake: &str) -> Option<&str> {
    let block = flake.get(flake.find(RATS_PIN_BLOCK)?..)?;
    let block = block.get(..block.find("};")?)?;
    let start = block.find(REV_FIELD)?.checked_add(REV_FIELD.len())?;
    let rev = block.get(start..)?.split('"').next()?;
    is_revision(rev).then_some(rev)
}

/// The mneme-core revision the lockfile pins.
fn engine_revision(lock: &str) -> Option<&str> {
    lock.lines().find_map(|line| {
        let start = line.find(ENGINE_SOURCE)?.checked_add(ENGINE_SOURCE.len())?;
        let rest = line.get(start..)?;
        let hash = rest.get(rest.find('#')?.checked_add(1)?..)?;
        hash.split('"').next().filter(|rev| is_revision(rev))
    })
}

/// Rerun when a repository's HEAD, branch ref, index or `info/exclude` moves.
fn watch_repository(root: &std::path::Path) {
    if !is_own_repository(root) {
        return;
    }
    let mut watched = vec![
        "HEAD".to_owned(),
        "index".to_owned(),
        "packed-refs".to_owned(),
        "info/exclude".to_owned(),
    ];
    watched.extend(git(root, &["symbolic-ref", "-q", "HEAD"]));
    for name in watched {
        if let Some(path) = git(root, &["rev-parse", "--git-path", &name]) {
            let path = root.join(path);
            if path.exists() {
                println!("cargo::rerun-if-changed={}", path.display());
            }
        }
    }
}

/// Rerun when anything under a top-level `vendor/rats` entry that is not
/// ignored changes, tracked or untracked, so a new untracked file such as
/// `ratcore/build.rs` refreshes the dirty reading; or, for a copy without its
/// own repository (as Nix vendors it), anything under it. Watching the
/// entries rather than the root keeps a rats checkout's ignored build output
/// out of Cargo's recursive scan, and a symlinked entry is skipped because the
/// scan would follow it (its presence is what the status reads).
fn watch_rats(rats: &std::path::Path) {
    if !is_own_repository(rats) {
        println!("cargo::rerun-if-changed={}", rats.display());
        return;
    }
    for entry in top_level_entries(rats) {
        let path = rats.join(entry);
        let is_watchable = std::fs::symlink_metadata(&path)
            .is_ok_and(|metadata| !metadata.file_type().is_symlink());
        if is_watchable {
            println!("cargo::rerun-if-changed={}", path.display());
        }
    }
    watch_repository(rats);
}

/// The top-level entries of the repository at `root` holding a tracked file
/// or an untracked one its ignore rules do not exclude.
fn top_level_entries(root: &std::path::Path) -> std::collections::BTreeSet<String> {
    let tracked = git(root, &["ls-files", "-z"]).unwrap_or_default();
    let untracked = [
        "ls-files",
        "-z",
        "--others",
        "--exclude-standard",
        "--directory",
    ];
    let untracked = git(root, &untracked).unwrap_or_default();
    tracked
        .split('\0')
        .chain(untracked.split('\0'))
        .filter_map(|path| path.split('/').next())
        .filter(|entry| !entry.is_empty())
        .map(str::to_owned)
        .collect()
}

fn watch_sources(workspace: &std::path::Path, rats: &std::path::Path) {
    for path in ["crates", "Cargo.toml", "flake.nix"] {
        println!("cargo::rerun-if-changed={}", workspace.join(path).display());
    }
    watch_repository(workspace);
    watch_rats(rats);
}

fn emit_tree(prefix: &str, tree: &Tree) {
    let dirty = match tree.dirty {
        Some(true) => "true",
        Some(false) => "false",
        None => UNKNOWN,
    };
    let rev = tree.rev.as_deref().unwrap_or(UNKNOWN);
    println!("cargo::rustc-env={prefix}_REV={rev}");
    println!("cargo::rustc-env={prefix}_DIRTY={dirty}");
}

/// Record the lockfile's digest and the engine revision it pins.
fn emit_lock_digest(workspace: &std::path::Path) -> Result<()> {
    let lock = workspace.join("Cargo.lock");
    println!("cargo::rerun-if-changed={}", lock.display());
    let lock = std::fs::read_to_string(&lock)?;
    let digest = blake3::hash(lock.as_bytes());
    println!("cargo::rustc-env=MNEME_BUILD_LOCK_BLAKE3={digest}");
    println!(
        "cargo::rustc-env=MNEME_BUILD_ENGINE_REV={}",
        engine_revision(&lock).unwrap_or(UNKNOWN)
    );
    Ok(())
}

/// Record the app's and `vendor/rats`'s revisions and the flake's rats pin.
fn emit_sources(workspace: &std::path::Path) -> Result<()> {
    let rats = workspace.join("vendor/rats");
    let sources = sources(workspace, &rats)?;
    debug_assert!(
        [&sources.app, &sources.rats]
            .iter()
            .all(|tree| tree.dirty.is_none() || tree.rev.is_some()),
        "a cleanliness reading needs its revision"
    );
    debug_assert!(
        sources.origin != "build_input"
            || [&sources.app, &sources.rats]
                .iter()
                .all(|tree| tree.dirty == Some(false)),
        "a confirmed build input is clean"
    );
    watch_sources(workspace, &rats);
    println!(
        "cargo::rustc-env=MNEME_BUILD_SOURCE_ORIGIN={}",
        sources.origin
    );
    emit_tree("MNEME_BUILD_SOURCE", &sources.app);
    emit_tree("MNEME_BUILD_RATS", &sources.rats);
    let pin = std::fs::read_to_string(workspace.join("flake.nix"))
        .ok()
        .and_then(|flake| flake_rats_pin(&flake).map(str::to_owned));
    println!(
        "cargo::rustc-env=MNEME_BUILD_RATS_PIN={}",
        pin.as_deref().unwrap_or(UNKNOWN)
    );
    Ok(())
}

fn main() -> Result<()> {
    let workspace = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    emit_lock_digest(&workspace)?;
    emit_sources(&workspace)
}
