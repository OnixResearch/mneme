//! Reusable Mneme CLI library surfaces.
//!
//! Exposes the opt-in Global-Workspace retrieval and provisional consolidation
//! contract (`#83`) for direct Rust callers and benchmarks alongside the `mneme`
//! binary.

#![forbid(unsafe_code)]

pub mod dsl;
pub mod globalworkspace;
