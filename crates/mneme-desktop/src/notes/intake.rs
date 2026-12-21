//! Content that enters the vault from outside the window: files dropped on a
//! note or copied to the system clipboard ([`transfer`]), and Logseq graphs or
//! Notion exports read from a folder ([`import`]).

pub use mneme_app::notes::intake::import;
pub mod transfer;
