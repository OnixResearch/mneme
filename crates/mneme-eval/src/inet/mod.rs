//! Opt-in measurement of Noble's bounded revision-3 I64 interaction net.
//!
//! Issue #5 asks whether Mneme should adopt an interaction-net backend for a
//! small pure scoring function. This module answers it with measurements only:
//! it runs one frozen synthetic score, `7*x + 3*y`, through direct Rust, Noble's
//! packed graph evaluator and Noble's net reducer on identical rows, checks
//! every result against an independent modulo-2^64 oracle, and reports the
//! costs and failures. Noble runs as a separate pinned process. No recall,
//! ranking or memory operation calls this module; the adoption decision is
//! recorded in `docs/benchmarks.md`. [`consumer`] is the consumer side of
//! Lattice's opt-in pure-net worker profile: it binds a request to Mneme's
//! snapshot, schema, authorization and erasure state and refuses a returned
//! result once any of them is superseded.

mod check;
mod clock;
pub mod consumer;
pub mod counterfactual;
pub mod measure;
mod noble;
mod process;
pub mod protocol;
#[cfg(test)]
mod tests;
pub mod versions;

pub use measure::MeasurementReport;
pub use protocol::{Outcome, Request, load_request};

/// The score's weight on its first feature.
const X_WEIGHT: i128 = 7;
/// The score's weight on its second feature.
const Y_WEIGHT: i128 = 3;

/// Independent oracle for the frozen score: exact `7*x + 3*y` within the
/// safe domain, computed in `i128`, refusing features outside it.
pub fn score_oracle(
    features: protocol::ScoreFeatures,
    domain: &protocol::ScoreDomain,
) -> Result<i64, String> {
    let is_inside =
        |feature: i64| (domain.minimum_feature..=domain.maximum_feature).contains(&feature);
    if !(is_inside(features.x) && is_inside(features.y)) {
        return Err(
            "feature is outside the score's safe domain; values are never clamped".to_owned(),
        );
    }
    i64::try_from(i128::from(features.x) * X_WEIGHT + i128::from(features.y) * Y_WEIGHT)
        .map_err(|_| "the score is outside I64".to_owned())
}

/// Independent modulo-2^64 oracle for arbitrary signed I64 operands: the sum,
/// difference and product computed exactly in `i128`, then reduced.
pub fn wrapping_oracle(x: i64, y: i64) -> (i64, i64, i64) {
    (
        low_bits(i128::from(x) + i128::from(y)),
        low_bits(i128::from(x) - i128::from(y)),
        low_bits(i128::from(x) * i128::from(y)),
    )
}

/// The low 64 bits of `value` read as a two's-complement I64, which is
/// `value` modulo 2^64.
fn low_bits(value: i128) -> i64 {
    let bytes = value.to_le_bytes();
    let mut low = [0_u8; std::mem::size_of::<i64>()];
    low.copy_from_slice(&bytes[..std::mem::size_of::<i64>()]);
    i64::from_le_bytes(low)
}

/// Measure first and repeated costs of every arm on identical synthetic rows,
/// with full-width controls and failure probes.
pub fn measure(
    request: &Request,
    request_directory: &std::path::Path,
    noble_binary: &std::path::Path,
    repetitions: u32,
) -> Result<MeasurementReport, String> {
    measure::run(request, request_directory, noble_binary, repetitions)
}
