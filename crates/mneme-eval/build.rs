//! Build-time identity compiled into `mneme-eval`.
//!
//! `MNEME_BUILD_LOCK_BLAKE3` is the digest of the workspace lockfile the crate
//! was compiled against. `MNEME_BUILD_SOURCE_REV` and `MNEME_BUILD_SOURCE_DIRTY`
//! record the git HEAD and whether tracked files differed from it when this
//! script last ran. The script reruns whenever anything under `crates/`, the
//! workspace manifest, the lockfile, HEAD, the current branch ref or the index
//! changes, so the recorded state describes the sources this build compiled.
//! Without git (a Nix sandbox build) both are `unknown`.

fn git(workspace: &std::path::Path, arguments: &[&str]) -> Option<String> {
    let output = std::process::Command::new("git")
        .arg("-C")
        .arg(workspace)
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

fn main() -> std::io::Result<()> {
    let manifest = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let workspace = manifest.join("../..");
    let lock = workspace.join("Cargo.lock");
    println!("cargo::rerun-if-changed={}", lock.display());
    let digest = blake3::Hasher::new()
        .update_reader(std::fs::File::open(&lock)?)?
        .finalize();
    println!("cargo::rustc-env=MNEME_BUILD_LOCK_BLAKE3={digest}");

    let revision = git(&workspace, &["rev-parse", "HEAD"]).filter(|rev| !rev.is_empty());
    let dirty = revision.as_ref().and_then(|_| {
        git(
            &workspace,
            &["status", "--porcelain", "--untracked-files=no"],
        )
        .map(|status| !status.is_empty())
    });
    if revision.is_some() {
        println!(
            "cargo::rerun-if-changed={}",
            workspace.join("crates").display()
        );
        println!(
            "cargo::rerun-if-changed={}",
            workspace.join("Cargo.toml").display()
        );
        let mut watched = vec![
            "HEAD".to_owned(),
            "index".to_owned(),
            "packed-refs".to_owned(),
        ];
        if let Some(branch) = git(&workspace, &["symbolic-ref", "-q", "HEAD"]) {
            watched.push(branch);
        }
        for name in watched {
            if let Some(path) = git(&workspace, &["rev-parse", "--git-path", &name]) {
                let path = workspace.join(path);
                if path.exists() {
                    println!("cargo::rerun-if-changed={}", path.display());
                }
            }
        }
    }
    println!(
        "cargo::rustc-env=MNEME_BUILD_SOURCE_REV={}",
        revision.as_deref().unwrap_or("unknown")
    );
    println!(
        "cargo::rustc-env=MNEME_BUILD_SOURCE_DIRTY={}",
        match dirty {
            Some(true) => "true",
            Some(false) => "false",
            None => "unknown",
        }
    );
    Ok(())
}
