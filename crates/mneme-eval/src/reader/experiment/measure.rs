//! Wall-clock reads and counter conversions at the experiment report boundary.
//!
//! Experiment reports record latency and byte counts as `u64`. Host clock reads
//! are confined to this module so every other experiment function stays a
//! deterministic function of its inputs. Conversions saturate only where a
//! measured value cannot be represented by the report counter.

/// Read the host monotonic clock at an experiment latency boundary.
#[allow(unknown_lints, ambient_clock)] // experiment latency measurement boundary
pub(crate) fn start() -> std::time::Instant {
    std::time::Instant::now()
}

/// Host time elapsed since `started`, read at an experiment latency boundary.
#[allow(unknown_lints, ambient_clock)] // experiment latency measurement boundary
pub(crate) fn since(started: std::time::Instant) -> std::time::Duration {
    started.elapsed()
}

/// Saturate a measured quantity at the report's `u64` limit.
pub(crate) fn saturate(value: u128) -> u64 {
    let Ok(narrow) = u64::try_from(value) else {
        return u64::MAX;
    };
    narrow
}

/// Widen a host count to the report's `u64` counter type.
pub(crate) fn count(value: usize) -> u64 {
    let Ok(narrow) = u64::try_from(value) else {
        return u64::MAX;
    };
    narrow
}

/// Whole microseconds in `duration`, saturated at the report limit.
pub(crate) fn micros(duration: std::time::Duration) -> u64 {
    saturate(duration.as_micros())
}

/// Whole nanoseconds in `duration`, saturated at the report limit.
pub(crate) fn nanos(duration: std::time::Duration) -> u64 {
    saturate(duration.as_nanos())
}

#[cfg(test)]
mod tests {
    #[test]
    fn saturate_keeps_representable_values_and_caps_larger_ones() {
        assert_eq!(super::saturate(0), 0);
        assert_eq!(super::saturate(u128::from(u64::MAX)), u64::MAX);
        assert_eq!(super::saturate(u128::from(u64::MAX) + 1), u64::MAX);
        assert_eq!(super::saturate(u128::MAX), u64::MAX);
    }

    #[test]
    fn duration_units_saturate_instead_of_wrapping() {
        let duration = std::time::Duration::from_micros(1_500);
        assert_eq!(super::micros(duration), 1_500);
        assert_eq!(super::nanos(duration), 1_500_000);
        assert_eq!(super::nanos(std::time::Duration::MAX), u64::MAX);
    }
}
