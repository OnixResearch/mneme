//! Features that reach outside the vault through an operator-configured
//! worker process: the note assistant's model and the web clipper's fetcher.
//! Both run through the engine's bounded, supervised JSON worker seam and do
//! nothing until the operator configures a worker.

pub mod assistant;
pub mod clip;
