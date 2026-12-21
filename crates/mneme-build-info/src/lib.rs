//! Build-time lockfile, engine, and source provenance compiled into Mneme.
//!
//! Every accessor is deliberately a non-`const`, non-`#[inline]` function so
//! this crate's `.rmeta` signature stays byte-identical whenever `build.rs`
//! reruns on a workspace edit. Downstream crates (`mneme-eval`, `mneme-cli`)
//! therefore skip recompilation and only re-link against the updated object
//! file.

#![forbid(unsafe_code)]
#![cfg_attr(dylint_lib = "octet", feature(register_tool), register_tool(octet))]
#![allow(unknown_lints, missing_const_fn)] // non-const functions keep .rmeta stable so edits do not recompile downstream crates

/// BLAKE3 digest of the workspace `Cargo.lock` compiled against.
pub fn lock_blake3() -> &'static str {
    env!("MNEME_BUILD_LOCK_BLAKE3")
}

/// The `mneme-core` revision pinned by the compiled `Cargo.lock`, or `"unknown"`.
pub fn engine_rev() -> &'static str {
    env!("MNEME_BUILD_ENGINE_REV")
}

/// Where `build.rs` read the source revisions (`"git"`, `"build_input"`,
/// `"unverified_build_input"`, or `"unknown"`).
pub fn source_origin() -> &'static str {
    env!("MNEME_BUILD_SOURCE_ORIGIN")
}

/// The app repository's git HEAD revision at build time, or `"unknown"`.
pub fn source_rev() -> &'static str {
    env!("MNEME_BUILD_SOURCE_REV")
}

/// Whether the app working tree differed from [`source_rev`] (`"true"`,
/// `"false"`, or `"unknown"`).
pub fn source_dirty() -> &'static str {
    env!("MNEME_BUILD_SOURCE_DIRTY")
}

/// The `vendor/rats` repository's git HEAD revision at build time, or `"unknown"`.
pub fn rats_rev() -> &'static str {
    env!("MNEME_BUILD_RATS_REV")
}

/// Whether the `vendor/rats` working tree differed from [`rats_rev`] (`"true"`,
/// `"false"`, or `"unknown"`).
pub fn rats_dirty() -> &'static str {
    env!("MNEME_BUILD_RATS_DIRTY")
}

/// The `vendor/rats` revision pinned in `flake.nix`, or `"unknown"`.
pub fn rats_pin() -> &'static str {
    env!("MNEME_BUILD_RATS_PIN")
}
