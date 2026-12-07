//! Monotonic timing through the crate's experiment latency boundary.

/// A monotonic instant from the crate's experiment latency boundary.
pub(super) fn now() -> std::time::Instant {
    crate::reader::experiment::measure::start()
}

pub(super) fn nanos_between(start: std::time::Instant, end: std::time::Instant) -> u64 {
    crate::reader::experiment::measure::saturate(end.saturating_duration_since(start).as_nanos())
}

pub(super) fn timed<T>(action: impl FnOnce() -> super::Result<T>) -> super::Result<(T, u64)> {
    let start = now();
    let value = action()?;
    Ok((value, nanos_between(start, now())))
}
