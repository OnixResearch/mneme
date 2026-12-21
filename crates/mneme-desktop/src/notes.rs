//! Desktop vault facade: re-exports the headless vault layer from `mneme-app`
//! alongside desktop-only Iced graph/cluster canvases and system clipboard intake.
#![forbid(unsafe_code)]

pub(crate) mod cluster;
pub(crate) mod graph;
pub mod intake;

pub use mneme_app::notes::{
    IndexRefresh, Vault, catalog, creation, daily, default_workspace_path, exchange, folder, p2p,
    pins, prefs, query, replace, revisions, validate_title, workers,
};
