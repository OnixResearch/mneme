//! The functional core of the Mneme notes experience.
//!
//! Everything in this crate is deterministic over its inputs: it parses wiki
//! links, resolves them, builds the per-revision note index that serves the
//! listing, backlinks and search, and computes which rows of a long list are
//! visible; its [`editing`] module holds the editor's undo history, find and
//! replace, highlighting, link completion, checklist toggles and autosave
//! policy. It never reads storage, the clock or the environment. The desktop
//! shell reads one [`ports::Catalog`] through an adapter that implements the
//! [`ports::CatalogSource`] port and hands the value in.
#![forbid(unsafe_code)]
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used))] // tests fail loudly on fixture errors

pub mod editing;
pub mod linking;
pub mod listing;
pub mod ports;
pub mod search;
pub mod vault;
