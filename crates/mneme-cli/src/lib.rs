//! Reusable Mneme CLI library surfaces.
//!
//! Exposes the opt-in Global-Workspace retrieval and provisional consolidation
//! contract (`#83`) for direct Rust callers and benchmarks alongside the `mneme`
//! binary.

#![forbid(unsafe_code)]
#![cfg_attr(dylint_lib = "octet", feature(register_tool), register_tool(octet))]

pub mod branches;
pub mod dsl;
pub mod epistemic_diff;
pub mod explorecmd;
pub mod globalworkspace;
#[path = "agentcmd/trace.rs"]
pub mod mcptrace;
pub mod mcputil;
pub mod ontology;
pub mod playbooks;
pub mod provenance;
pub mod recallopts;
pub mod rsicmd;
pub mod scopepolicy;
pub mod watches;
