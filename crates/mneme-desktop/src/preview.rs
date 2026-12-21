//! Desktop preview facade: re-exports the headless preview parser, query
//! evaluator, rich renderers, and HTML/PDF exporters from `mneme-app` alongside
//! the Iced reading-view widgets ([`pointer`], [`view`]).
#![forbid(unsafe_code)]

pub mod pointer;
pub mod view;

pub use mneme_app::preview::*;
