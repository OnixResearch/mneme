//! Build-time lockfile, engine, and source provenance compiled into Mneme.
//!
//! Every accessor is deliberately a non-`const`, non-`#[inline]` function so
//! this crate's `.rmeta` signature stays byte-identical whenever `build.rs`
//! reruns. In local dev builds without explicit source revision overrides,
//! `build.rs` watches only `Cargo.lock`, `flake.nix`, and the revision
//! override env vars while source provenance is resolved lazily once at
//! runtime, so edits across `crates/` never recompile `mneme-build-info` or
//! downstream crates (`mneme-eval`, `mneme-cli`).

#![forbid(unsafe_code)]
#![cfg_attr(dylint_lib = "octet", feature(register_tool), register_tool(octet))]
#![allow(unknown_lints, missing_const_fn)] // non-const functions keep .rmeta stable so edits do not recompile downstream crates

#[path = "../build/provenance.rs"]
mod provenance;

const UNKNOWN: &str = "unknown";
/// The app's `vendor/` directory, which its `.gitignore` excludes and whose
/// `vendor/rats` tree has its own reading.
const APP_EXCLUDED: &str = "vendor";

struct RuntimeProvenance {
    origin: &'static str,
    source_rev: Option<String>,
    source_dirty: &'static str,
    rats_rev: Option<String>,
    rats_dirty: &'static str,
}

fn is_baked() -> bool {
    env!("MNEME_BUILD_SOURCE_MODE") == "baked"
}

fn tree_dirty(tree: &provenance::Tree) -> &'static str {
    match tree.dirty {
        Some(true) => "true",
        Some(false) => "false",
        None => UNKNOWN,
    }
}

fn rev_or_unknown(rev: Option<&'static str>) -> &'static str {
    match rev {
        Some(value) => value,
        None => UNKNOWN,
    }
}

fn runtime_provenance() -> &'static RuntimeProvenance {
    static CACHE: std::sync::OnceLock<RuntimeProvenance> = std::sync::OnceLock::new();
    CACHE.get_or_init(|| {
        let workspace = std::path::Path::new(env!("MNEME_BUILD_WORKSPACE_ROOT"));
        let rats = workspace.join("vendor/rats");
        let app = provenance::git_tree(workspace, &[APP_EXCLUDED]);
        let rats_tree = provenance::git_tree(&rats, &[]);
        let has_git = app.rev.is_some() || rats_tree.rev.is_some();
        let origin = if has_git { "git" } else { UNKNOWN };
        let source_dirty = tree_dirty(&app);
        let rats_dirty = tree_dirty(&rats_tree);
        RuntimeProvenance {
            origin,
            source_rev: app.rev,
            source_dirty,
            rats_rev: rats_tree.rev,
            rats_dirty,
        }
    })
}

/// BLAKE3 digest of the workspace `Cargo.lock` compiled against.
pub fn lock_blake3() -> &'static str {
    env!("MNEME_BUILD_LOCK_BLAKE3")
}

/// The `mneme-core` revision pinned by the compiled `Cargo.lock`, or `"unknown"`.
pub fn engine_rev() -> &'static str {
    env!("MNEME_BUILD_ENGINE_REV")
}

/// Where source revisions were read (`"git"`, `"build_input"`,
/// `"unverified_build_input"`, or `"unknown"`).
pub fn source_origin() -> &'static str {
    if is_baked() {
        env!("MNEME_BUILD_SOURCE_ORIGIN")
    } else {
        runtime_provenance().origin
    }
}

/// The app repository's git HEAD revision, or `"unknown"`.
pub fn source_rev() -> &'static str {
    if is_baked() {
        env!("MNEME_BUILD_SOURCE_REV")
    } else {
        rev_or_unknown(runtime_provenance().source_rev.as_deref())
    }
}

/// Whether the app working tree differed from [`source_rev`] (`"true"`,
/// `"false"`, or `"unknown"`).
pub fn source_dirty() -> &'static str {
    if is_baked() {
        env!("MNEME_BUILD_SOURCE_DIRTY")
    } else {
        runtime_provenance().source_dirty
    }
}

/// The `vendor/rats` repository's git HEAD revision, or `"unknown"`.
pub fn rats_rev() -> &'static str {
    if is_baked() {
        env!("MNEME_BUILD_RATS_REV")
    } else {
        rev_or_unknown(runtime_provenance().rats_rev.as_deref())
    }
}

/// Whether the `vendor/rats` working tree differed from [`rats_rev`] (`"true"`,
/// `"false"`, or `"unknown"`).
pub fn rats_dirty() -> &'static str {
    if is_baked() {
        env!("MNEME_BUILD_RATS_DIRTY")
    } else {
        runtime_provenance().rats_dirty
    }
}

/// The `vendor/rats` revision pinned in `flake.nix`, or `"unknown"`.
pub fn rats_pin() -> &'static str {
    env!("MNEME_BUILD_RATS_PIN")
}

#[cfg(test)]
mod tests {
    use super::*;

    const BLAKE3_HEX_LENGTH: usize = 64;

    fn is_lowercase_hex(text: &str) -> bool {
        text.bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    }

    #[test]
    fn lock_digest_engine_rev_and_rats_pin_are_valid() {
        let lock = lock_blake3();
        assert_eq!(lock.len(), BLAKE3_HEX_LENGTH);
        assert!(is_lowercase_hex(lock));
        assert!(provenance::is_revision(engine_rev()));
        assert!(provenance::is_revision(rats_pin()));
    }

    #[test]
    fn source_provenance_is_valid_in_dev_mode() {
        let origin = source_origin();
        assert!(matches!(
            origin,
            "git" | "build_input" | "unverified_build_input"
        ));
        if !is_baked() {
            assert_eq!(origin, "git");
        }
        assert!(provenance::is_revision(source_rev()));
        let dirty = source_dirty();
        assert!(matches!(dirty, "true" | "false" | "unknown"));
        if !is_baked() {
            assert!(matches!(dirty, "true" | "false"));
        }
        let rats = rats_rev();
        if rats != UNKNOWN {
            assert!(provenance::is_revision(rats));
        }
        assert!(matches!(rats_dirty(), "true" | "false" | "unknown"));
    }

    #[test]
    fn runtime_provenance_is_cached_across_calls() {
        assert!(std::ptr::eq(source_origin(), source_origin()));
        assert!(std::ptr::eq(source_rev(), source_rev()));
        assert!(std::ptr::eq(source_dirty(), source_dirty()));
        assert!(std::ptr::eq(rats_rev(), rats_rev()));
        assert!(std::ptr::eq(rats_dirty(), rats_dirty()));
    }
}
