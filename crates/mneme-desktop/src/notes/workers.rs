//! Features that run code from outside Mneme. The note assistant's model and
//! the web clipper's fetcher run through the engine's bounded, supervised JSON
//! worker seam and do nothing until the operator configures a worker; plugins
//! run in a sandboxed WebAssembly interpreter and do nothing until the reader
//! grants them capabilities for a vault.

pub mod assistant;
pub mod clip;
pub mod plugins;
