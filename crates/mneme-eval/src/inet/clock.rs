//! Host clock reads for the measurement and for process deadlines.
//!
//! The clock is read here and nowhere else in this module tree, so every arm,
//! control and probe is timed the same way.

/// Read the host monotonic clock at a measurement or deadline boundary.
#[allow(unknown_lints, ambient_clock)] // measurement and process-deadline boundary
pub(super) fn start() -> std::time::Instant {
    std::time::Instant::now()
}

/// Whether `deadline` has passed.
#[allow(unknown_lints, ambient_clock)] // process-deadline boundary
pub(super) fn has_passed(deadline: std::time::Instant) -> bool {
    std::time::Instant::now() >= deadline
}

/// Whole microseconds since `started`. A measurement past the `u64` counter,
/// about 584,000 years, is reported at the counter maximum.
#[allow(unknown_lints, ambient_clock, unchecked_narrowing)] // measurement boundary; the cast is guarded by the `u64::MAX` comparison
pub(super) fn micros_since(started: std::time::Instant) -> u64 {
    let micros = started.elapsed().as_micros();
    if micros >= u128::from(u64::MAX) {
        u64::MAX
    } else {
        micros as u64
    }
}
