//! Build-time epistemic-benchmark digest compiled into `mneme-eval`.
//!
//! `MNEME_BUILD_EPISTEMICBENCH_BLAKE3` is the digest of the epistemic
//! benchmark's own sources (`src/entry/epistemicbench/` and its command),
//! each file's crate-relative path and bytes in path order, so a change to
//! a probe, a fixture or the corpus vocabulary changes the benchmark's
//! specification digest.
//!
//! Workspace lockfile, engine, and git/rats source provenance live in
//! `mneme-build-info` so unrelated edits across `crates/` never recompile
//! `mneme-eval`.

type Result<T, E = Box<dyn std::error::Error>> = std::result::Result<T, E>;

/// The crate manifest directory supplied by Cargo at build-script runtime,
/// falling back to the compile-time path only when absent.
#[allow(unknown_lints, ambient_env)] // a build script's inputs are its environment
fn crate_manifest_dir() -> std::path::PathBuf {
    std::env::var_os("CARGO_MANIFEST_DIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")))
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
    emit_epistemicbench_digest(&crate_root)
}
