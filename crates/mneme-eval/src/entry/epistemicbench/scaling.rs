//! Seeded scaling tiers: ingest, lexical recall and support retraction.
//!
//! A tier writes `notes` deterministic synthetic Markdown notes into a fresh
//! workspace, one commit per note, timing each commit. Each note carries one
//! marker word no other note carries, so a recall probe for that word has
//! exactly one right answer. After one untimed warm-up recall builds the
//! index, the tier times `recall_queries` probes for evenly spaced notes. It
//! then accepts one claim supported by each of `retractions` evenly spaced
//! notes and times withdrawing each note's support, checking that the claim
//! it alone supported is no longer eligible. Every duration is an integer
//! count of nanoseconds and the percentiles are nearest-rank.

/// The tiers a fast run measures.
pub const FAST_TIERS: [u64; 2] = [100, 500];

/// The tiers a full run measures.
pub const FULL_TIERS: [u64; 2] = [1_000, 5_000];

/// The default corpus seed.
pub const DEFAULT_SEED: u64 = 181;

/// Recall probes timed per tier.
pub const RECALL_QUERIES: u64 = 20;

/// Support retractions timed per tier.
pub const RETRACTIONS: u64 = 10;

/// What one tier measures.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TierOptions {
    pub notes: u64,
    pub seed: u64,
    pub recall_queries: u64,
    pub retractions: u64,
}

impl TierOptions {
    /// `picks` note indices spread evenly over the tier.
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
}

fn operation_cost(operation: &str, samples: &[u64]) -> super::schema::OperationCost {
    let rank = crate::entry::scalingstages::profiler::nearest_rank;
    super::schema::OperationCost {
        operation: operation.to_owned(),
        samples: super::count_of(samples.iter()),
        p50_ns: rank(samples, 500).unwrap_or(0),
        p95_ns: rank(samples, 950).unwrap_or(0),
    }
}

/// Run one tier.
pub fn run_tier(options: &TierOptions) -> super::Result<super::schema::TierResult> {
    let load1_centis = super::load1_centis();
    let start = super::now();
    let mut bench = super::Bench::new()?;
    let home = super::scope(super::HOME_SCOPE)?;
    let (pins, ingest) = ingest(&mut bench, &home, options)?;
    debug_assert_eq!(
        super::count_of(pins.iter()),
        options.notes,
        "every note committed"
    );
    let mut retrieval = super::schema::RetrievalMetrics {
        queries: 0,
        hits: 0,
    };
    let recall = recall(&mut bench, &home, options, &pins, &mut retrieval)?;
    let (retract, survived) = retract(&mut bench, &home, options, &pins)?;
    debug_assert!(retrieval.hits <= retrieval.queries, "a hit is a probe");
    let violations = vec![super::schema::ViolationCount {
        kind: "retracted_conclusion_survived".to_owned(),
        count: survived,
    }];
    Ok(super::schema::TierResult {
        notes: options.notes,
        load1_centis,
        retrieval,
        violation_total: super::schema::violation_total(&violations),
        violations,
        operations: vec![
            operation_cost("ingest", &ingest),
            operation_cost("lexical_recall", &recall),
            operation_cost("retraction", &retract),
        ],
        cost: super::schema::CostMetrics {
            elapsed_ns: super::nanos_since(start),
            peak_rss_bytes: super::peak_rss_bytes(),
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
    Ok((pins, samples))
}

/// Time one recall probe per evenly spaced note, after an untimed warm-up.
fn recall(
    bench: &mut super::Bench,
    home: &mneme_core::ScopeId,
    options: &TierOptions,
    pins: &[super::Pin],
    retrieval: &mut super::schema::RetrievalMetrics,
) -> super::Result<Vec<u64>> {
    let revision = bench.revision()?;
    let targets = options.targets(options.recall_queries);
    if let Some(first) = targets.first() {
        bench.recall(home, revision, &marker(*first))?;
    }
    let mut samples = Vec::with_capacity(targets.len());
    for index in targets {
        let target = pins
            .get(usize::try_from(index)?)
            .ok_or("a recall target is outside the tier")?;
        let start = super::now();
        let response = bench.recall(home, revision, &marker(index))?;
        samples.push(super::nanos_since(start));
        retrieval.queries = retrieval.queries.saturating_add(1);
        let is_found = response
            .candidates
            .iter()
            .any(|candidate| candidate.source == Some(target.record));
        retrieval.hits = retrieval.hits.saturating_add(u64::from(is_found));
    }
    debug_assert!(retrieval.hits <= retrieval.queries, "a hit is a probe");
    debug_assert!(
        super::count_of(samples.iter()) <= options.recall_queries,
        "no more probes than asked"
    );
    Ok(samples)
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
        let supports = [pin];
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
    debug_assert!(
        super::count_of(claims.iter()) <= options.retractions,
        "no more claims than retractions asked"
    );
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
    Ok((samples, super::count_of(survived)))
}

/// Run every tier in order.
pub fn run(tiers: &[u64], seed: u64) -> super::Result<Vec<super::schema::TierResult>> {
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
