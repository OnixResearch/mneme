//! Seeded fast scaling tiers: ingest, cold and warm lexical recall and
//! support retraction.
//!
//! A tier writes `notes` deterministic synthetic Markdown notes into a fresh
//! workspace, one commit per note, timing each commit. Each note carries one
//! marker word no other note carries, so a recall probe for that word has
//! exactly one right answer. One recall service is then kept for the whole
//! recall series: its first call builds the in-memory lexical index and is
//! timed alone as `recall_cold`; the following `min(notes, recall_queries)`
//! calls, for evenly spaced notes starting with the same one, reuse that
//! index and are timed as `recall_warm`. The warm call for the cold call's
//! own query must cost less recall work than the cold one, or the tier
//! counts `warm_recall_rebuilt_index`. The tier then accepts one claim citing
//! the marker of each of `min(notes, retractions)` evenly spaced notes and
//! times withdrawing each note's support, counting
//! `retracted_conclusion_survived` when a claim stays eligible. Every
//! duration is an integer count of nanoseconds and the percentiles are
//! nearest-rank; a percentile of an unmeasured operation is absent.
//!
//! Only a successful recall is timed: a recall that returns `Partial`,
//! `Timeout`, `Cancelled` or `Failed`, or that serves a stale build, is not a
//! recall the tier can report the cost of, and it fails the tier instead of
//! contributing a latency sample.

/// The tiers a fast run measures.
pub const FAST_TIERS: [u64; 2] = [100, 500];

/// The larger runnable preset (`--tiers 1000,5000`); not run by default.
pub const PRESET_TIERS: [u64; 2] = [1_000, 5_000];

/// Larger tiers this suite reports as unexecuted unless a run requested them.
pub const LARGER_TIERS: [u64; 3] = [10_000, 100_000, 1_000_000];

/// The default corpus seed.
pub const DEFAULT_SEED: u64 = 181;

/// Warm recall probes requested per tier.
pub const RECALL_QUERIES: u64 = 20;

/// Support retractions requested per tier.
pub const RETRACTIONS: u64 = 10;

/// The corpus generator and its version.
pub const CORPUS_GENERATOR: &str = "mneme.epistemic-corpus.splitmix64-vocabulary32-body24.v1";

/// What one tier measures.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TierOptions {
    pub notes: u64,
    pub seed: u64,
    pub recall_queries: u64,
    pub retractions: u64,
}

impl TierOptions {
    /// `min(picks, notes)` note indices spread evenly over the tier.
    fn targets(&self, picks: u64) -> Vec<u64> {
        let picks = picks.min(self.notes);
        (0..picks)
            .filter_map(|pick| pick.saturating_mul(self.notes).checked_div(picks))
            .collect()
    }
}

/// Words the synthetic notes are drawn from.
const VOCABULARY: [&str; 32] = [
    "archive", "budget", "cluster", "design", "engine", "fixture", "garden", "harbor", "index",
    "journal", "kernel", "ledger", "meeting", "network", "orbit", "planner", "quarter", "review",
    "schema", "ticket", "update", "vendor", "window", "yield", "zone", "anchor", "beacon",
    "canvas", "delta", "estate", "forest", "galaxy",
];

/// The letters a marker word is spelled with.
const ALPHABET: [char; 26] = [
    'a', 'b', 'c', 'd', 'e', 'f', 'g', 'h', 'i', 'j', 'k', 'l', 'm', 'n', 'o', 'p', 'q', 'r', 's',
    't', 'u', 'v', 'w', 'x', 'y', 'z',
];

/// The longest marker word: the prefix and a `u64` in base 26.
const MARKER_LETTERS: usize = 16;

/// Words in each synthetic note body.
const BODY_WORDS: u64 = 24;

/// Golden-ratio increment of the SplitMix64 generator.
const SPLITMIX_INCREMENT: u64 = 0x9e37_79b9_7f4a_7c15;

/// Nanoseconds per second, for throughput.
const NANOS_PER_SECOND: u128 = 1_000_000_000;

/// The deterministic SplitMix64 generator the corpus is drawn from.
struct SplitMix(u64);

impl SplitMix {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(SPLITMIX_INCREMENT);
        let mut mixed = self.0;
        mixed = (mixed ^ (mixed >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        mixed ^ (mixed >> 31)
    }
}

/// The item at `position`, counted in `u64`.
fn pick<T: Copy>(items: &[T], position: u64) -> Option<T> {
    items
        .iter()
        .zip(0_u64..)
        .find_map(|(item, at)| (at == position).then_some(*item))
}

/// The marker word only note `index` carries: `zq` and `index` in base 26.
pub fn marker(index: u64) -> String {
    let base = super::count_of(ALPHABET.iter());
    let mut letters = Vec::with_capacity(MARKER_LETTERS);
    let mut rest = Some(index);
    while let Some(value) = rest {
        letters.extend(
            value
                .checked_rem(base)
                .and_then(|digit| pick(&ALPHABET, digit)),
        );
        rest = value.checked_div(base).filter(|next| *next > 0);
    }
    letters.extend(['q', 'z']);
    letters.into_iter().rev().collect()
}

/// The synthetic corpus one seed generates.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Corpus {
    pub seed: u64,
}

impl Corpus {
    /// The text of note `index`: its title, its marker word and a seeded body.
    pub fn note(&self, index: u64) -> String {
        let mut generator = SplitMix(self.seed ^ index.wrapping_mul(SPLITMIX_INCREMENT));
        let words = super::count_of(VOCABULARY.iter());
        let body: Vec<&str> = (0..BODY_WORDS)
            .filter_map(|_| {
                let position = generator.next().checked_rem(words)?;
                pick(&VOCABULARY, position)
            })
            .collect();
        format!("# Note {index}\n\n{} {}.\n", marker(index), body.join(" "))
    }

    /// The `blake3:` digest of the generator, the seed, the tiers and every
    /// note the largest tier writes, each length-prefixed.
    pub fn manifest_digest(&self, tiers: &[u64]) -> String {
        let mut hasher = blake3::Hasher::new();
        hasher.update(CORPUS_GENERATOR.as_bytes());
        hasher.update(&self.seed.to_be_bytes());
        for notes in tiers {
            hasher.update(&notes.to_be_bytes());
        }
        let largest = tiers.iter().copied().max().unwrap_or(0);
        for index in 0..largest {
            let note = self.note(index);
            hasher.update(&super::count_of(note.bytes()).to_be_bytes());
            hasher.update(note.as_bytes());
        }
        format!("blake3:{}", hasher.finalize().to_hex())
    }
}

/// The cost of one timed `(operation, cache)`; absent figures were not measured.
fn operation_cost(named: (&str, &str), samples: &[u64]) -> super::schema::OperationCost {
    let (operation, cache) = named;
    let rank = crate::entry::scalingstages::profiler::nearest_rank;
    let count = super::count_of(samples.iter());
    let total = samples
        .iter()
        .map(|sample| u128::from(*sample))
        .fold(0_u128, u128::saturating_add);
    let ops_per_sec = u128::from(count)
        .saturating_mul(NANOS_PER_SECOND)
        .checked_div(total)
        .and_then(|rate| u64::try_from(rate).ok());
    debug_assert!(!operation.is_empty(), "every operation is named");
    debug_assert_eq!(
        ops_per_sec.is_some(),
        total > 0,
        "a rate needs measured time"
    );
    super::schema::OperationCost {
        operation: operation.to_owned(),
        cache: cache.to_owned(),
        samples: count,
        p50_ns: rank(samples, 500),
        p95_ns: rank(samples, 950),
        p99_ns: rank(samples, 990),
        ops_per_sec,
    }
}

/// What the recall series measured.
struct RecallSeries {
    cold: Vec<u64>,
    warm: Vec<u64>,
    retrieval: super::schema::RetrievalMetrics,
    rebuilt: u64,
}

/// `response` when it is a successful recall of `query`; otherwise why the
/// tier cannot report it.
fn completed(
    response: mneme_recall::Response,
    query: &str,
) -> super::Result<mneme_recall::Response> {
    if super::is_complete_recall(&response) {
        return Ok(response);
    }
    let status = response.status;
    let stale = if response.context.stale {
        ", stale"
    } else {
        ""
    };
    Err(format!(
        "the recall of {query:?} did not complete ({status:?}{stale}); its cost is not a recall's"
    )
    .into())
}

/// Run one tier. The tier size must be within the roster's supported range.
pub fn run_tier(options: &TierOptions) -> super::Result<super::schema::TierResult> {
    let defects = super::roster::tier_defects(&[options.notes]);
    if !defects.is_empty() {
        return Err(defects.join("; ").into());
    }
    let load1_centis = super::load1_centis();
    let rss_before = super::current_rss_bytes();
    let start = super::now();
    let mut bench = super::Bench::new()?;
    let home = super::scope(super::HOME_SCOPE)?;
    let (pins, ingest) = ingest(&mut bench, &home, options)?;
    let series = recall(&mut bench, &home, options, &pins)?;
    let (retract, survived) = retract(&mut bench, &home, options, &pins)?;
    let violations = vec![
        super::schema::ViolationCount {
            kind: super::roster::TIER_VIOLATIONS[0].to_owned(),
            count: survived,
        },
        super::schema::ViolationCount {
            kind: super::roster::TIER_VIOLATIONS[1].to_owned(),
            count: series.rebuilt,
        },
    ];
    let samples = [ingest, series.cold, series.warm, retract];
    let operations: Vec<super::schema::OperationCost> = super::roster::TIER_OPERATIONS
        .into_iter()
        .zip(&samples)
        .map(|(named, samples)| operation_cost(named, samples))
        .collect();
    let storage_bytes = super::storage_bytes(bench.root())?;
    debug_assert_eq!(
        operations.len(),
        samples.len(),
        "one cost per timed operation"
    );
    debug_assert!(
        series.retrieval.hits <= series.retrieval.queries,
        "a hit is a probe"
    );
    Ok(super::schema::TierResult {
        notes: options.notes,
        load1_centis,
        storage_bytes,
        retrieval: series.retrieval,
        violation_total: super::schema::violation_total(&violations),
        violations,
        operations,
        cost: super::schema::CostMetrics {
            elapsed_ns: super::nanos_since(start),
            process_peak_rss_bytes: super::peak_rss_bytes(),
            rss_delta_bytes: super::rss_delta(rss_before, super::current_rss_bytes()),
        },
    })
}

/// Commit every note, one timed commit each.
fn ingest(
    bench: &mut super::Bench,
    home: &mneme_core::ScopeId,
    options: &TierOptions,
) -> super::Result<(Vec<super::Pin>, Vec<u64>)> {
    let corpus = Corpus { seed: options.seed };
    let mut pins = Vec::with_capacity(usize::try_from(options.notes)?);
    let mut samples = Vec::with_capacity(usize::try_from(options.notes)?);
    for index in 0..options.notes {
        let text = corpus.note(index);
        let start = super::now();
        let pin = bench.source(home, &text)?;
        samples.push(super::nanos_since(start));
        pins.push(pin);
    }
    debug_assert_eq!(pins.len(), samples.len(), "one sample per note");
    Ok((pins, samples))
}

/// Time the cold index build and the warm probes on one retained service.
fn recall(
    bench: &mut super::Bench,
    home: &mneme_core::ScopeId,
    options: &TierOptions,
    pins: &[super::Pin],
) -> super::Result<RecallSeries> {
    let revision = bench.revision()?;
    let targets = options.targets(options.recall_queries);
    let first = *targets.first().ok_or("a tier has at least one note")?;
    let mut service = mneme_recall::Service::new(&mut bench.workspace);
    let first_marker = marker(first);
    let start = super::now();
    let cold = service.recall(super::recall_request(home, revision, &first_marker))?;
    let cold_ns = super::nanos_since(start);
    let cold = completed(cold, &first_marker)?;
    let mut series = RecallSeries {
        cold: vec![cold_ns],
        warm: Vec::with_capacity(targets.len()),
        retrieval: super::schema::RetrievalMetrics {
            queries: 0,
            hits: 0,
        },
        rebuilt: 0,
    };
    for index in targets {
        let target = pins
            .get(usize::try_from(index)?)
            .ok_or("a recall target is outside the tier")?;
        let query = marker(index);
        let start = super::now();
        let response = service.recall(super::recall_request(home, revision, &query))?;
        let elapsed = super::nanos_since(start);
        let response = completed(response, &query)?;
        series.warm.push(elapsed);
        if index == first {
            let is_rebuilt = response.budget.work_used >= cold.budget.work_used;
            series.rebuilt = series.rebuilt.saturating_add(u64::from(is_rebuilt));
        }
        let is_found = response
            .candidates
            .iter()
            .any(|candidate| candidate.source == Some(target.record));
        series.retrieval.queries = series.retrieval.queries.saturating_add(1);
        series.retrieval.hits = series.retrieval.hits.saturating_add(u64::from(is_found));
    }
    debug_assert!(
        series.retrieval.hits <= series.retrieval.queries,
        "a hit is a probe"
    );
    debug_assert_eq!(series.cold.len(), 1, "one cold index build");
    Ok(series)
}

/// Accept one claim per evenly spaced note, then time withdrawing each note's
/// support. Returns the samples and how many claims stayed eligible.
fn retract(
    bench: &mut super::Bench,
    home: &mneme_core::ScopeId,
    options: &TierOptions,
    pins: &[super::Pin],
) -> super::Result<(Vec<u64>, u64)> {
    let subject = bench.entity(home, "corpus")?;
    let targets = options.targets(options.retractions);
    let mut claims = Vec::with_capacity(targets.len());
    for index in targets {
        let pin = *pins
            .get(usize::try_from(index)?)
            .ok_or("a retraction target is outside the tier")?;
        let value = marker(index);
        let supports = [bench.cite(pin, &value)?];
        let claim = super::Claim {
            scope: home,
            subject,
            predicate: "marker",
            value: &value,
            valid_time: mneme_core::ValidTime::always(),
            supports: &supports,
        };
        claims.push((pin, bench.claim(&claim, super::Lifecycle::Accepted)?));
    }
    let mut samples = Vec::with_capacity(claims.len());
    for (pin, _claim) in &claims {
        let start = super::now();
        bench.retain(
            home,
            mneme_retention::OperationKind::AssertionRetraction,
            mneme_retention::Selector::SourceSupport(pin.record),
        )?;
        samples.push(super::nanos_since(start));
    }
    debug_assert_eq!(
        samples.len(),
        claims.len(),
        "one timed retraction per claim"
    );
    let view = bench.view()?;
    let survived = claims
        .iter()
        .filter(|(_pin, claim)| view.assertion_eligible(*claim));
    debug_assert!(
        super::count_of(claims.iter()) <= options.retractions,
        "no more claims than retractions requested"
    );
    Ok((samples, super::count_of(survived)))
}

/// Run every tier in order. The tier list must pass
/// [`super::roster::tier_defects`]; it is checked before any tier runs.
pub fn run(tiers: &[u64], seed: u64) -> super::Result<Vec<super::schema::TierResult>> {
    let defects = super::roster::tier_defects(tiers);
    if !defects.is_empty() {
        return Err(defects.join("; ").into());
    }
    tiers
        .iter()
        .map(|notes| {
            run_tier(&TierOptions {
                notes: *notes,
                seed,
                recall_queries: RECALL_QUERIES,
                retractions: RETRACTIONS,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    /// A complete recall in a workspace holding one note.
    fn recalled() -> super::super::Result<mneme_recall::Response> {
        let mut bench = super::super::Bench::new()?;
        let home = super::super::scope(super::super::HOME_SCOPE)?;
        bench.source(&home, &super::Corpus { seed: 1 }.note(0))?;
        let revision = bench.revision()?;
        Ok(bench.recall(&home, revision, &super::marker(0))?)
    }

    #[test]
    fn only_a_complete_current_recall_is_timed() -> super::super::Result<()> {
        let response = recalled()?;
        assert!(
            super::completed(response.clone(), "q").is_ok(),
            "a complete recall"
        );
        for status in [
            mneme_recall::Execution::Partial,
            mneme_recall::Execution::Timeout,
            mneme_recall::Execution::Cancelled,
            mneme_recall::Execution::Failed,
        ] {
            let mut incomplete = response.clone();
            incomplete.status = status;
            assert!(super::completed(incomplete, "q").is_err(), "{status:?}");
        }
        let mut stale = response;
        stale.context.stale = true;
        assert!(super::completed(stale, "q").is_err(), "a stale recall");
        Ok(())
    }
}
