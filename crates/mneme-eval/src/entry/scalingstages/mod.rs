//! First-journey stage profiler and the frozen flat-curve scaling gate (#169).
//!
//! [`corpus::seed_vault`] writes a deterministic synthetic Markdown folder,
//! imports it through the desktop's own folder sync, and binds the result in a
//! seed receipt written beside the vault. [`profiler::measure_vault`] refuses
//! a vault whose committed revision differs from that receipt, then times the
//! five first-journey operations through the desktop's `Vault` and the
//! `WorkspaceController` that `Vault::open_note` returned.
//! [`policy::ScalingRule`] validates one report of each of the three tiers
//! from their raw calls, including the exact deterministic target note of
//! every call, and returns one combined verdict. The command and the frozen
//! thresholds are documented in `docs/benchmarks.md` (section "Flat-curve
//! scaling gate (#169)").
//!
//! Every duration is an integer count of nanoseconds and every load is an
//! integer count of hundredths, so no gate decision rounds. Each timed call
//! records what the engine observed inside it; the pinned engine exposes no
//! hook that counts snapshot materializations, so that count is reported as
//! [`schema::SnapshotCount::UnknownPendingEngineHook`], never as zero. Stage
//! breakdowns are diagnostics taken after every timed call has finished, for
//! the median call of each operation, and say how they were obtained and what
//! they leave out.
//!
//! This module reads no clock of its own: monotonic instants come from the
//! crate's experiment latency boundary and the wall-clock timestamp from the
//! engine's system clock. The executable to identify is passed in by the
//! caller, and the build identity, including the `vendor/rats` path
//! dependency's revision and the `flake.nix` pin it is held to, is compiled
//! in by `build.rs`. Each report names its host and the storage serving the
//! vault root and its `.mneme` ledger by digest, so the gate can require all
//! three tiers on one host and one storage dataset.
//!
//! - [`schema`]: the measurement report and its raw calls.
//! - [`generator`]: the deterministic synthetic notes and call targets.
//! - [`corpus`]: seeding a vault and its binding.
//! - [`profiler`]: timing the five operations against a seeded vault.
//! - [`environment`]: host, storage and build identity.
//! - [`policy`]: the frozen rule and its one combined verdict.

pub mod corpus;
pub mod environment;
pub mod generator;
pub mod policy;
pub mod profiler;
pub mod schema;

mod checks;
mod diagnostics;
mod timing;

/// What `build.rs` and the compiled source identity record when a value is
/// not known.
const UNKNOWN: &str = "unknown";

type Result<T, E = Box<dyn std::error::Error>> = std::result::Result<T, E>;

fn sha256_hex(bytes: &[u8]) -> String {
    format!("{:x}", <sha2::Sha256 as sha2::Digest>::digest(bytes))
}
