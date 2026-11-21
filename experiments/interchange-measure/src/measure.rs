//! In-process timing for one encode or decode of the frozen fixture.
//!
//! These numbers describe this fixture and this build invocation only. They are
//! not a store comparison, a Loom benchmark, or a claim about issue 17.

use serde::Serialize;

pub const WARMUP: usize = 16;

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Stats {
    pub min_ns: u128,
    pub median_ns: u128,
    pub mean_ns: u128,
}

pub fn timed<F>(iterations: usize, mut operation: F) -> Result<Stats, String>
where
    F: FnMut() -> Result<usize, String>,
{
    if iterations == 0 {
        return Err("iterations must be positive".to_owned());
    }
    for _ in 0..WARMUP {
        let value = operation()?;
        std::hint::black_box(value);
    }
    let mut samples = Vec::with_capacity(iterations);
    for _ in 0..iterations {
        let start = std::time::Instant::now();
        let value = operation()?;
        std::hint::black_box(value);
        samples.push(start.elapsed().as_nanos());
    }
    stats(samples)
}

fn stats(mut samples: Vec<u128>) -> Result<Stats, String> {
    if samples.is_empty() {
        return Err("no timing samples were collected".to_owned());
    }
    samples.sort_unstable();
    let minimum = samples.first().copied().unwrap_or(0);
    let middle = samples.len() / 2;
    let median = samples.get(middle).copied().unwrap_or(minimum);
    let total = samples
        .iter()
        .copied()
        .fold(0u128, u128::saturating_add);
    let count = u128::try_from(samples.len()).map_err(|error| error.to_string())?;
    Ok(Stats {
        min_ns: minimum,
        median_ns: median,
        mean_ns: total / count,
    })
}
