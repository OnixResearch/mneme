//! Build-time identity compiled into `mneme-eval`.
//!
//! `MNEME_BUILD_LOCK_BLAKE3` is the digest of the workspace lockfile the crate
//! was compiled against. The script also records the source revisions the
//! build compiled, for the app and for the `vendor/rats` path dependencies:
//!
//! - `MNEME_BUILD_SOURCE_REV` and `MNEME_BUILD_SOURCE_DIRTY`: the app's git
//!   HEAD and whether its tracked files differed from it.
//! - `MNEME_BUILD_RATS_REV` and `MNEME_BUILD_RATS_DIRTY`: the same for the
//!   `vendor/rats` repository, over the paths the workspace compiles from it
//!   (every `vendor/rats/…` path dependency of a workspace crate, and the rats
//!   workspace manifest they inherit from).
//! - `MNEME_BUILD_RATS_PIN`: the rats revision `flake.nix` pins.
//! - `MNEME_BUILD_SOURCE_ORIGIN`: `git` when the revisions were read from the
//!   checkouts' own repositories, `build_input` when a builder supplied them,
//!   `unknown` when neither applies.
//!
//! A builder that compiles immutable inputs without git (a Nix sandbox build)
//! sets `MNEME_APP_REV` and `MNEME_RATS_REV` to the full revisions those
//! inputs were fixed by; both must be set together. Where git is also
//! available, each must equal that repository's clean HEAD. Without either,
//! every revision and cleanliness reading is `unknown`.
//!
//! The script reruns whenever anything under `crates/`, the workspace
//! manifest, the lockfile, `flake.nix`, a compiled rats path, either
//! repository's HEAD, branch ref or index, or either override changes, so the
//! recorded state describes the sources this build compiled.

const UNKNOWN: &str = "unknown";
const APP_REV_INPUT: &str = "MNEME_APP_REV";
const RATS_REV_INPUT: &str = "MNEME_RATS_REV";
const RATS_DEPENDENCY: &str = "vendor/rats/";
const RATS_PIN_BLOCK: &str = "ratsSrc = builtins.fetchTree {";
const REV_FIELD: &str = "rev = \"";

type Result<T, E = Box<dyn std::error::Error>> = std::result::Result<T, E>;

/// The revision and tracked-file cleanliness of one source tree.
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

/// One repository and the paths of it the build compiles; an empty scope is
/// the whole repository.
struct Checkout<'a> {
    root: &'a std::path::Path,
    scope: &'a [String],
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

fn git_tree(checkout: &Checkout<'_>) -> Tree {
    if !is_own_repository(checkout.root) {
        return Tree {
            rev: None,
            dirty: None,
        };
    }
    let rev = git(checkout.root, &["rev-parse", "HEAD"]).filter(|rev| is_revision(rev));
    let mut status = vec!["status", "--porcelain", "--untracked-files=no", "--"];
    status.extend(checkout.scope.iter().map(String::as_str));
    let dirty = rev
        .as_ref()
        .and_then(|_| git(checkout.root, &status).map(|status| !status.is_empty()));
    Tree { rev, dirty }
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

/// A supplied revision as a clean tree, refused where git shows otherwise.
fn supplied_tree(checkout: &Checkout<'_>, rev: String) -> Result<Tree> {
    let observed = git_tree(checkout);
    let is_contradicted = observed.rev.is_some()
        && (observed.rev.as_ref() != Some(&rev) || observed.dirty != Some(false));
    if is_contradicted {
        return Err(format!(
            "{} is supplied as {rev}, but its repository is at {:?} with dirty {:?}",
            checkout.root.display(),
            observed.rev,
            observed.dirty
        )
        .into());
    }
    Ok(Tree {
        rev: Some(rev),
        dirty: Some(false),
    })
}

fn sources(app: &Checkout<'_>, rats: &Checkout<'_>) -> Result<Sources> {
    match (build_input(APP_REV_INPUT)?, build_input(RATS_REV_INPUT)?) {
        (Some(app_rev), Some(rats_rev)) => Ok(Sources {
            origin: "build_input",
            app: supplied_tree(app, app_rev)?,
            rats: supplied_tree(rats, rats_rev)?,
        }),
        (None, None) => {
            let (app, rats) = (git_tree(app), git_tree(rats));
            let has_git = app.rev.is_some() || rats.rev.is_some();
            let origin = if has_git { "git" } else { UNKNOWN };
            Ok(Sources { origin, app, rats })
        }
        (Some(_), None) | (None, Some(_)) => {
            Err(format!("{APP_REV_INPUT} and {RATS_REV_INPUT} must be set together").into())
        }
    }
}

/// The `vendor/rats` paths the workspace crates depend on, relative to the
/// rats root, with the rats workspace manifest they inherit from.
fn rats_scope(workspace: &std::path::Path) -> Result<Vec<String>> {
    let mut scope = std::collections::BTreeSet::from(["Cargo.toml".to_owned()]);
    for entry in std::fs::read_dir(workspace.join("crates"))? {
        let manifest = entry?.path().join("Cargo.toml");
        let Ok(text) = std::fs::read_to_string(&manifest) else {
            continue;
        };
        scope.extend(rats_dependencies(&text).map(str::to_owned));
    }
    Ok(scope.into_iter().collect())
}

/// The rats-relative path of every `vendor/rats/…` path in a manifest.
fn rats_dependencies(manifest: &str) -> impl Iterator<Item = &str> {
    manifest
        .match_indices(RATS_DEPENDENCY)
        .filter_map(|(start, _)| {
            let rest = manifest.get(start.saturating_add(RATS_DEPENDENCY.len())..)?;
            rest.split('"').next()
        })
}

/// The full rats revision `flake.nix` pins for the Nix build.
fn flake_rats_pin(flake: &str) -> Option<&str> {
    let block = flake.get(flake.find(RATS_PIN_BLOCK)?..)?;
    let block = block.get(..block.find("};")?)?;
    let start = block.find(REV_FIELD)?.checked_add(REV_FIELD.len())?;
    let rev = block.get(start..)?.split('"').next()?;
    is_revision(rev).then_some(rev)
}

/// Rerun when a repository's HEAD, branch ref or index moves.
fn watch_repository(root: &std::path::Path) {
    if !is_own_repository(root) {
        return;
    }
    let mut watched = vec![
        "HEAD".to_owned(),
        "index".to_owned(),
        "packed-refs".to_owned(),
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

fn watch_sources(workspace: &std::path::Path, rats: &Checkout<'_>) {
    for path in ["crates", "Cargo.toml", "flake.nix"] {
        println!("cargo::rerun-if-changed={}", workspace.join(path).display());
    }
    for path in rats.scope {
        let path = rats.root.join(path);
        if path.exists() {
            println!("cargo::rerun-if-changed={}", path.display());
        }
    }
    watch_repository(workspace);
    watch_repository(rats.root);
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

fn emit_lock_digest(workspace: &std::path::Path) -> Result<()> {
    let lock = workspace.join("Cargo.lock");
    println!("cargo::rerun-if-changed={}", lock.display());
    let digest = blake3::Hasher::new()
        .update_reader(std::fs::File::open(&lock)?)?
        .finalize();
    println!("cargo::rustc-env=MNEME_BUILD_LOCK_BLAKE3={digest}");
    Ok(())
}

/// Record the app's and `vendor/rats`'s revisions and the flake's rats pin.
fn emit_sources(workspace: &std::path::Path) -> Result<()> {
    let scope = rats_scope(workspace)?;
    debug_assert!(
        scope.iter().any(|path| path == "Cargo.toml"),
        "the rats workspace manifest is always compiled"
    );
    let rats_root = workspace.join("vendor/rats");
    let rats = Checkout {
        root: &rats_root,
        scope: &scope,
    };
    let app = Checkout {
        root: workspace,
        scope: &[],
    };
    let sources = sources(&app, &rats)?;
    debug_assert!(
        [&sources.app, &sources.rats]
            .iter()
            .all(|tree| tree.dirty.is_none() || tree.rev.is_some()),
        "a cleanliness reading needs its revision"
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
