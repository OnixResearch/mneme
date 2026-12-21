//! Headless Mneme application model, vault services, and document preview core.
//!
//! This crate owns the pure application domain layer shared by the CLI,
//! evaluation harness, and native desktop/mobile shells — with zero GUI,
//! Iced, Rats, or window-system dependencies.
#![forbid(unsafe_code)]
#![cfg_attr(dylint_lib = "octet", feature(register_tool), register_tool(octet))]
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used))]
#![allow(unknown_lints, module_file_count)] // one module per workspace capability, vault service, and preview parser; Octet reads this lint only at the crate root

pub mod model;
pub mod notes;
pub mod preview;
