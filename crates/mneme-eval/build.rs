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
//!   in `provenance::ARTIFACT_DIRECTORIES` or a `nix build` result link,
//!   outside every directory Cargo discovers targets in and holding no
//!   `Cargo.toml`.
//!
//!   For both trees a modified tracked file is found from its bytes, not from
//!   the index: every file HEAD's tree records is hashed on disk as a git
//!   blob and must carry the object name the tree gives it, so a file marked
//!   `assume-unchanged` or `skip-worktree`, which `git status` passes over,
//!   still reads as dirty (see `build/provenance.rs`).
//! - `MNEME_BUILD_RATS_PIN`: the rats revision `flake.nix` pins.
//! - `MNEME_BUILD_EPISTEMICBENCH_BLAKE3`: the digest of the epistemic
//!   benchmark's own sources (`src/entry/epistemicbench/` and its command),
//!   each file's crate-relative path and bytes in path order, so a change to
//!   a probe, a fixture or the corpus vocabulary changes the benchmark's
//!   specification digest.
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

#[path = "build/provenance.rs"]
mod provenance;

const UNKNOWN: &str = "unknown";
const APP_REV_INPUT: &str = "MNEME_APP_REV";
const RATS_REV_INPUT: &str = "MNEME_RATS_REV";
const RATS_PIN_BLOCK: &str = "ratsSrc = builtins.fetchTree {";
const REV_FIELD: &str = "rev = \"";
const ENGINE_SOURCE: &str = "git+https://github.com/OnixResearch/mneme-core.git?rev=";
/// The app's `vendor/` directory, which its `.gitignore` excludes and whose
/// `vendor/rats` tree has its own reading.
const APP_EXCLUDED: &str = "vendor";
type Result<T, E = Box<dyn std::error::Error>> = std::result::Result<T, E>;

/// Where the revisions came from, and the two trees.
struct Sources {
    origin: &'static str,
    app: provenance::Tree,
    rats: provenance::Tree,
}

/// The revision a builder supplied in `name`, if it supplied one.
#[allow(unknown_lints, ambient_env)] // a build script's inputs are its environment
fn build_input(name: &str) -> Result<Option<String>> {
    println!("cargo::rerun-if-env-changed={name}");
    match std::env::var(name) {
        Ok(value) if provenance::is_revision(&value) => Ok(Some(value)),
        Ok(value) => Err(format!("{name}={value:?} is not a full lowercase git revision").into()),
        Err(std::env::VarError::NotPresent) => Ok(None),
        Err(error) => Err(format!("{name}: {error}").into()),
    }
}

/// The crate manifest directory supplied by Cargo at build-script runtime,
/// falling back to the compile-time path only when absent.
#[allow(unknown_lints, ambient_env)] // a build script's inputs are its environment
fn crate_manifest_dir() -> std::path::PathBuf {
    std::env::var_os("CARGO_MANIFEST_DIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")))
}

/// A supplied revision as a tree: clean where git confirms it, refused where
/// git contradicts it, and of unknown cleanliness where there is no git to
/// check the source bytes against it.
fn supplied_tree(
    root: &std::path::Path,
    excluded: &[&str],
    rev: String,
) -> Result<provenance::Tree> {
    debug_assert!(
        provenance::is_revision(&rev),
        "only full revisions are supplied"
    );
    let observed = provenance::git_tree(root, excluded);
    let Some(observed_rev) = observed.rev else {
        return Ok(provenance::Tree {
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
    Ok(provenance::Tree {
        rev: Some(rev),
        dirty: Some(false),
    })
}

fn sources(app: &std::path::Path, rats: &std::path::Path) -> Result<Sources> {
    match (build_input(APP_REV_INPUT)?, build_input(RATS_REV_INPUT)?) {
        (Some(app_rev), Some(rats_rev)) => {
            let app = supplied_tree(app, &[APP_EXCLUDED], app_rev)?;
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
            let app = provenance::git_tree(app, &[APP_EXCLUDED]);
            let rats = provenance::git_tree(rats, &[]);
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
    provenance::is_revision(rev).then_some(rev)
}

/// The mneme-core revision the lockfile pins.
fn engine_revision(lock: &str) -> Option<&str> {
    lock.lines().find_map(|line| {
        let start = line.find(ENGINE_SOURCE)?.checked_add(ENGINE_SOURCE.len())?;
        let rest = line.get(start..)?;
        let hash = rest.get(rest.find('#')?.checked_add(1)?..)?;
        hash.split('"')
            .next()
            .filter(|rev| provenance::is_revision(rev))
    })
}

/// Rerun when a repository's HEAD, branch ref, index or `info/exclude` moves.
fn watch_repository(root: &std::path::Path) {
    if !provenance::is_own_repository(root) {
        return;
    }
    let mut watched = vec![
        "HEAD".to_owned(),
        "index".to_owned(),
        "packed-refs".to_owned(),
        "info/exclude".to_owned(),
    ];
    debug_assert_eq!(watched.len(), 4, "the fixed git paths come first");
    watched.extend(provenance::git(root, &["symbolic-ref", "-q", "HEAD"]));
    debug_assert!(watched.len() <= 5, "at most the branch ref is added");
    for name in watched {
        if let Some(path) = provenance::git(root, &["rev-parse", "--git-path", &name]) {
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
    if !provenance::is_own_repository(rats) {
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
    let tracked = provenance::git(root, &["ls-files", "-z"]).unwrap_or_default();
    let untracked = [
        "ls-files",
        "-z",
        "--others",
        "--exclude-standard",
        "--directory",
    ];
    let untracked = provenance::git(root, &untracked).unwrap_or_default();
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

fn emit_tree(prefix: &str, tree: &provenance::Tree) {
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
    for tree in [&sources.app, &sources.rats] {
        if tree.dirty.is_some() {
            debug_assert!(
                tree.rev.is_some(),
                "a cleanliness reading needs its revision"
            );
        }
        if sources.origin == "build_input" {
            debug_assert_eq!(tree.dirty, Some(false), "a confirmed build input is clean");
        }
    }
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

/// The benchmark sources the epistemic specification digest binds, relative
/// to the crate root: the benchmark, its command, and the shared measurement
/// helpers it reports through (the clock and its nanosecond saturation, the
/// nearest-rank percentile and the load-average parser), so a change to how
/// any reported number is computed changes the digest.
const EPISTEMICBENCH_SOURCES: [&str; 4] = [
    "src/entry/epistemicbench",
    "examples/epistemic_benchmark.rs",
    "src/entry/scalingstages/profiler.rs",
    "src/reader/experiment/measure.rs",
];

/// Every regular file under each of [`EPISTEMICBENCH_SOURCES`] (or the
/// source itself), crate-relative and sorted.
fn source_files(crate_root: &std::path::Path) -> Result<Vec<std::path::PathBuf>> {
    let mut files = Vec::with_capacity(32);
    let mut pending: Vec<std::path::PathBuf> = Vec::with_capacity(8);
    pending.extend(EPISTEMICBENCH_SOURCES.iter().map(std::path::PathBuf::from));
    while let Some(path) = pending.pop() {
        let metadata = std::fs::symlink_metadata(crate_root.join(&path))?;
        if metadata.is_dir() {
            for entry in std::fs::read_dir(crate_root.join(&path))? {
                pending.push(path.join(entry?.file_name()));
            }
        } else if metadata.is_file() {
            files.push(path);
        }
    }
    files.sort();
    debug_assert!(pending.is_empty(), "every source directory was walked");
    Ok(files)
}

/// Record the digest of the epistemic benchmark's sources.
fn emit_epistemicbench_digest(crate_root: &std::path::Path) -> Result<()> {
    for source in EPISTEMICBENCH_SOURCES {
        println!(
            "cargo::rerun-if-changed={}",
            crate_root.join(source).display()
        );
    }
    let files = source_files(crate_root)?;
    debug_assert!(!files.is_empty(), "the benchmark has sources");
    debug_assert!(files.is_sorted(), "files are hashed in path order");
    let mut hasher = blake3::Hasher::new();
    for file in &files {
        let bytes = std::fs::read(crate_root.join(file))?;
        let name = file.to_string_lossy();
        hasher.update(&u64::try_from(name.len())?.to_be_bytes());
        hasher.update(name.as_bytes());
        hasher.update(&u64::try_from(bytes.len())?.to_be_bytes());
        hasher.update(&bytes);
    }
    println!(
        "cargo::rustc-env=MNEME_BUILD_EPISTEMICBENCH_BLAKE3={}",
        hasher.finalize()
    );
    Ok(())
}

fn main() -> Result<()> {
    let crate_root = crate_manifest_dir();
    let workspace = crate_root.join("../..");
    emit_lock_digest(&workspace)?;
    emit_epistemicbench_digest(&crate_root)?;
    emit_sources(&workspace)
}
