//! Report assembly, its BLAKE3 binding and its verification.
//!
//! [`run`] checks the requested tiers, executes the five integrity
//! dimensions and the tiers, and seals the report: `spec_digest` is the
//! BLAKE3 digest of the canonical JSON of the suite specification, and
//! `report_digest` the BLAKE3 digest of the canonical JSON of the whole
//! report with `report_digest` empty.
//!
//! [`verify`] checks a report against the versioned [`super::roster`]:
//! every dimension, check, operation, control and sample the specification
//! requires must be present exactly once with its required count, and every
//! total and verdict must follow from its parts. Values that cannot follow
//! from the reported run are refused: percentiles that differ where the
//! nearest ranks of the operation's sample count coincide, a rate (or a
//! missing rate) that no whole-nanosecond total of samples with those
//! percentiles at those ranks could give (exactly the rate their sum gives
//! where the ranks fix every sample, and no rate where every sample may be
//! zero), missed exact-set
//! probes the dimension does not count as violations, a harness version
//! that is not exact SemVer, a harness digest that is not BLAKE3, an engine
//! revision that is not a full commit, and unexecuted axes that disagree
//! with the comparator statuses. It also
//! recomputes both digests. The embedded `report_digest` detects accidental change relative
//! to itself; it cannot authenticate a report, because whoever edits a
//! report can recompute it. [`verify_against`] adds the authenticity check:
//! the report digest must equal a trusted digest obtained independently of
//! the report file, for example the one published with the run.
//!
//! Both render every defect straight into the caller's bounded
//! [`super::shape::Diagnostics`] sink, the one the shape check filled, so a
//! report with many defects or long labels costs at most that sink's budget.

/// What this suite is, and what it does not claim.
pub const SUITE: &str = "self-contained epistemic microbenchmark and fast-tier scaling harness; \
     not the full #181 external comparison";

/// Axes of the #181 benchmark this suite never executes.
const UNEXECUTED_AXES: [&str; 4] = [
    "Datalog incremental view maintenance (IVM) cost curve",
    "external question-answering and reader datasets (LoCoMo, LongMemEval)",
    "reader token-budget controls",
    "unknown-fact abstention evaluation",
];

/// The axis naming the comparators that did not execute.
const UNEXECUTED_COMPARATORS: &str = "external comparator runs not executed";

/// What one run measures.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunOptions {
    /// Notes per scaling tier, in run order.
    pub tiers: Vec<u64>,
    /// The scaling corpus seed.
    pub seed: u64,
}

/// The standard tiers the run did not request, the axes it never runs, and
/// the comparators whose status is not `Executed`, named one by one.
fn unexecuted_axes(tiers: &[u64], comparators: &[super::comparators::Comparator]) -> Vec<String> {
    let unexecuted: Vec<&str> = comparators
        .iter()
        .filter(|comparator| {
            !matches!(
                comparator.status,
                super::comparators::ComparatorStatus::Executed { .. }
            )
        })
        .map(|comparator| comparator.name.as_str())
        .collect();
    let named = (!unexecuted.is_empty())
        .then(|| format!("{UNEXECUTED_COMPARATORS}: {}", unexecuted.join(", ")));
    debug_assert!(
        unexecuted.len() <= comparators.len(),
        "only listed comparators are named"
    );
    debug_assert_eq!(
        named.is_some(),
        !unexecuted.is_empty(),
        "the comparator axis exists exactly when one did not execute"
    );
    super::scaling::PRESET_TIERS
        .iter()
        .chain(&super::scaling::LARGER_TIERS)
        .filter(|notes| !tiers.contains(notes))
        .map(|notes| format!("scaling tier of {notes} notes"))
        .chain(UNEXECUTED_AXES.iter().map(|axis| (*axis).to_owned()))
        .chain(named)
        .collect()
}

/// This build's harness identity.
fn harness() -> super::specification::HarnessIdentity {
    super::specification::HarnessIdentity {
        crate_version: env!("CARGO_PKG_VERSION").to_owned(),
        source_digest: concat!("blake3:", env!("MNEME_BUILD_EPISTEMICBENCH_BLAKE3")).to_owned(),
        lock_digest: concat!("blake3:", env!("MNEME_BUILD_LOCK_BLAKE3")).to_owned(),
    }
}

/// The deterministic specification of a run.
pub fn spec(options: &RunOptions) -> super::specification::SuiteSpec {
    super::specification::SuiteSpec {
        suite: SUITE.to_owned(),
        roster_version: super::roster::ROSTER_VERSION.to_owned(),
        dimensions: super::roster::DIMENSIONS
            .iter()
            .map(|dimension| dimension.name.to_owned())
            .collect(),
        tiers: options.tiers.clone(),
        seed: options.seed,
        recall_queries: super::scaling::RECALL_QUERIES,
        retractions: super::scaling::RETRACTIONS,
        engine: env!("MNEME_BUILD_ENGINE_REV").to_owned(),
        harness: harness(),
        corpus: corpus_identity(options),
        unexecuted_axes: unexecuted_axes(&options.tiers, &super::comparators::registry()),
    }
}

/// The corpus the run's seed and tiers generate.
fn corpus_identity(options: &RunOptions) -> super::specification::CorpusIdentity {
    let corpus = super::scaling::Corpus { seed: options.seed };
    super::specification::CorpusIdentity {
        generator: super::scaling::CORPUS_GENERATOR.to_owned(),
        manifest_digest: corpus.manifest_digest(&options.tiers),
    }
}

/// The BLAKE3 digest of a value's canonical JSON.
pub fn digest_of(value: &impl serde::Serialize) -> super::Result<String> {
    let bytes = serde_json::to_vec(value)?;
    Ok(format!("blake3:{}", blake3::hash(&bytes).to_hex()))
}

/// The digest a report must carry: its canonical JSON with `report_digest`
/// empty.
pub fn report_digest(report: &super::schema::Report) -> super::Result<String> {
    let mut unsealed = report.clone();
    unsealed.report_digest = String::new();
    digest_of(&unsealed)
}

/// The sum of every dimension's and tier's violation total.
fn overall_violations(runs: &super::schema::ExecutedRuns) -> u64 {
    runs.integrity
        .iter()
        .map(|dimension| dimension.violation_total)
        .chain(runs.scaling.iter().map(|tier| tier.violation_total))
        .fold(0_u64, u64::saturating_add)
}

/// Check the tiers, run every dimension and tier, and seal the report.
/// A tier list [`super::roster::tier_defects`] refuses is refused before
/// anything runs.
pub fn run(options: &RunOptions) -> super::Result<super::schema::Report> {
    super::admit_tiers(&options.tiers)?;
    let spec = spec(options);
    let mneme = super::schema::ExecutedRuns {
        integrity: super::integrity::run()?,
        scaling: super::scaling::run(&options.tiers, options.seed)?,
    };
    let violation_total = overall_violations(&mneme);
    let mut report = super::schema::Report {
        format: super::schema::REPORT_FORMAT.to_owned(),
        spec_digest: digest_of(&spec)?,
        spec,
        mneme,
        comparators: super::comparators::registry(),
        violation_total,
        passed: violation_total == 0,
        report_digest: String::new(),
    };
    report.report_digest = report_digest(&report)?;
    debug_assert_eq!(report.mneme.scaling.len(), options.tiers.len());
    debug_assert_eq!(
        report.mneme.integrity.len(),
        super::roster::DIMENSIONS.len()
    );
    Ok(report)
}

/// The bounded sink every check reports into.
type Sink = super::shape::Diagnostics;

/// Report each failed check of `checks` into `diagnostics` as `label`
/// followed by what the check requires.
fn failed(checks: &[(bool, &str)], (label, diagnostics): (std::fmt::Arguments<'_>, &mut Sink)) {
    for (_is_valid, what) in checks.iter().filter(|(is_valid, _what)| !is_valid) {
        diagnostics.push(format_args!("{label}{what}"));
    }
}

/// Report every reason the report cannot stand against the roster into
/// `diagnostics`; nothing is reported when it verifies. This checks
/// self-consistency, not authenticity: see [`verify_against`].
pub fn verify(report: &super::schema::Report, diagnostics: &mut Sink) {
    digest_defects(report, diagnostics);
    spec_defects(&report.spec, diagnostics);
    dimension_defects(report, diagnostics);
    tier_defects(report, diagnostics);
    comparator_defects(report, diagnostics);
    total_defects(report, diagnostics);
}

/// [`verify`], and the report digest must equal `trusted`, a digest obtained
/// independently of the report file.
pub fn verify_against(report: &super::schema::Report, trusted: &str, diagnostics: &mut Sink) {
    verify(report, diagnostics);
    if !super::specification::is_blake3_digest(trusted) {
        diagnostics.push(format_args!(
            "the trusted digest {trusted:?} is not a blake3: digest"
        ));
    } else if report.report_digest != trusted {
        diagnostics.push(format_args!(
            "report_digest {} is not the trusted digest {trusted}",
            report.report_digest
        ));
    }
}

fn digest_defects(report: &super::schema::Report, diagnostics: &mut Sink) {
    if report.format != super::schema::REPORT_FORMAT {
        diagnostics.push(format_args!("unknown report format {:?}", report.format));
    }
    if digest_of(&report.spec).ok().as_ref() != Some(&report.spec_digest) {
        diagnostics.push(format_args!("spec_digest does not match the specification"));
    }
    if report_digest(report).ok().as_ref() != Some(&report.report_digest) {
        diagnostics.push(format_args!("report_digest does not match the report"));
    }
}

/// What a specification must name, each with whether it does.
fn spec_checks(spec: &super::specification::SuiteSpec) -> [(bool, &'static str); 11] {
    let names: Vec<&str> = super::roster::DIMENSIONS
        .iter()
        .map(|dimension| dimension.name)
        .collect();
    let corpus = super::scaling::Corpus { seed: spec.seed };
    let is_blake3 = super::specification::is_blake3_digest;
    debug_assert_eq!(
        names.len(),
        super::roster::DIMENSIONS.len(),
        "one name per dimension"
    );
    debug_assert!(
        super::admit_tiers(&spec.tiers).is_ok(),
        "the tier list was checked before its corpus is regenerated"
    );
    [
        (spec.suite == SUITE, "the suite label"),
        (
            spec.roster_version == super::roster::ROSTER_VERSION,
            "the roster version",
        ),
        (spec.dimensions == names, "the five dimensions in order"),
        (
            spec.recall_queries == super::scaling::RECALL_QUERIES,
            "the recall probe count",
        ),
        (
            spec.retractions == super::scaling::RETRACTIONS,
            "the retraction count",
        ),
        (
            spec.corpus.generator == super::scaling::CORPUS_GENERATOR,
            "the corpus generator",
        ),
        (
            spec.corpus.manifest_digest == corpus.manifest_digest(&spec.tiers),
            "the corpus manifest digest",
        ),
        (
            super::specification::is_release(&spec.harness.crate_version),
            "an exact SemVer harness crate version",
        ),
        (
            is_blake3(&spec.harness.source_digest),
            "a blake3: harness source digest",
        ),
        (
            is_blake3(&spec.harness.lock_digest),
            "a blake3: lockfile digest",
        ),
        (
            super::specification::is_commit(&spec.engine),
            "a full engine commit revision",
        ),
    ]
}

/// The specification must name this roster, suite and corpus, and a tier
/// list the roster supports. The tier list is checked first, so an
/// unsupported list is refused before its corpus digest is recomputed.
fn spec_defects(spec: &super::specification::SuiteSpec, diagnostics: &mut Sink) {
    if !super::roster::tier_defects(&spec.tiers, ("spec: ", diagnostics)) {
        return;
    }
    failed(
        &spec_checks(spec),
        (format_args!("spec: does not name "), diagnostics),
    );
}

/// What is wrong with one result's totals: its violation total must be the
/// sum of its counts and its hits cannot exceed its probes.
fn result_defects(
    label: &dyn std::fmt::Display,
    (violations, violation_total): (&[super::schema::ViolationCount], u64),
    retrieval: &super::schema::RetrievalMetrics,
    diagnostics: &mut Sink,
) {
    let total = super::schema::violation_total(violations);
    if violation_total != total {
        diagnostics.push(format_args!(
            "{label}: violation_total {violation_total} is not the sum {total}"
        ));
    }
    if retrieval.hits > retrieval.queries {
        diagnostics.push(format_args!("{label}: more retrieval hits than queries"));
    }
}

fn count_of_kind(violations: &[super::schema::ViolationCount], kind: &str) -> Option<u64> {
    violations
        .iter()
        .find(|violation| violation.kind == kind)
        .map(|violation| violation.count)
}

fn kinds(violations: &[super::schema::ViolationCount]) -> Vec<&str> {
    violations
        .iter()
        .map(|violation| violation.kind.as_str())
        .collect()
}

/// Everything one dimension result must match in its roster entry.
fn one_dimension_defects(
    dimension: &super::schema::DimensionResult,
    roster: &super::roster::Dimension,
    diagnostics: &mut Sink,
) {
    let label = &dimension.dimension;
    let operations: Vec<&str> = dimension.operations.iter().map(String::as_str).collect();
    let controls = &dimension.controls;
    let failures = controls.checked.saturating_sub(controls.passed);
    let is_overcounted = controls.passed > controls.checked;
    let checks = [
        (label == roster.name, "is not the roster's dimension"),
        (
            operations == roster.operations,
            "does not name exactly the roster's operations",
        ),
        (
            kinds(&dimension.violations) == roster.violations,
            "does not count exactly the roster's violation kinds",
        ),
        (
            dimension.retrieval.queries == roster.queries,
            "did not issue the roster's retrieval probes",
        ),
        (
            controls.checked == roster.controls,
            "did not check the roster's controls",
        ),
        (!is_overcounted, "passed more controls than it checked"),
        (
            count_of_kind(&dimension.violations, super::roster::CONTROL_FAILED) == Some(failures),
            "does not count its failed controls",
        ),
        (
            dimension.passed == (dimension.violation_total == 0),
            "has a verdict that contradicts its violations",
        ),
    ];
    failed(&checks, (format_args!("{label}: "), diagnostics));
    miss_defect(dimension, roster, diagnostics);
    result_defects(
        label,
        (&dimension.violations, dimension.violation_total),
        &dimension.retrieval,
        diagnostics,
    );
    debug_assert!(roster.queries > 0, "the roster requires a probe");
    debug_assert!(roster.controls > 0, "the roster requires a control");
}

/// Where a dimension's probes are integrity checks, each missed probe is
/// one violation of the roster's miss kinds: the misses and those counts
/// must agree, so `0/9` hits with no violations cannot pass.
fn miss_defect(
    dimension: &super::schema::DimensionResult,
    roster: &super::roster::Dimension,
    diagnostics: &mut Sink,
) {
    if roster.misses_counted_by.is_empty() {
        return;
    }
    let retrieval = &dimension.retrieval;
    let misses = retrieval.queries.saturating_sub(retrieval.hits);
    let counted = roster
        .misses_counted_by
        .iter()
        .map(|kind| count_of_kind(&dimension.violations, kind).unwrap_or(0))
        .fold(0_u64, u64::saturating_add);
    if misses != counted {
        diagnostics.push(format_args!(
            "{}: missed {misses} exact-set probes but counts {counted} wrong sets",
            dimension.dimension
        ));
    }
}

fn dimension_defects(report: &super::schema::Report, diagnostics: &mut Sink) {
    let integrity = &report.mneme.integrity;
    let rosters = &super::roster::DIMENSIONS;
    for (dimension, roster) in integrity.iter().zip(rosters) {
        one_dimension_defects(dimension, roster, diagnostics);
    }
    if integrity.len() != rosters.len() {
        diagnostics.push(format_args!(
            "the integrity results do not cover the five dimensions"
        ));
    }
}

/// One timed operation must carry its roster name, cache state and sample
/// count, every percentile, and a rate (or none) that its samples could give.
fn operation_defects(
    label: &dyn std::fmt::Display,
    operation: &super::schema::OperationCost,
    (required, diagnostics): (((&str, &str), u64), &mut Sink),
) {
    let ((name, cache), samples) = required;
    let figures = [operation.p50_ns, operation.p95_ns, operation.p99_ns];
    let is_ordered = operation.p50_ns <= operation.p95_ns && operation.p95_ns <= operation.p99_ns;
    // The rank checks trust the sample count only once it is the roster's.
    let is_counted = operation.samples == samples;
    let checks = [
        (operation.operation == name, "is not the roster's operation"),
        (
            operation.cache == cache,
            "does not run on the roster's cache state",
        ),
        (is_counted, "does not have the roster's sample count"),
        (samples > 0, "has no sample"),
        (figures.iter().all(Option::is_some), "lacks a percentile"),
        (is_ordered, "has percentiles out of order"),
        (
            !is_counted || is_rank_consistent(operation),
            "has unequal percentiles where its sample count's nearest ranks coincide",
        ),
        (
            !is_counted || is_rate_possible(operation),
            "has a rate (or none) no samples with its percentiles at their nearest ranks could give",
        ),
    ];
    failed(&checks, (format_args!("{label} {name}: "), diagnostics));
    debug_assert!(!name.is_empty(), "the roster names every operation");
    debug_assert!(!cache.is_empty(), "the roster names every cache state");
}

/// The 1-based nearest rank of the `per_mille` quantile among `count`
/// samples: `max(1, ceil(count * per_mille / 1000))`, the rank
/// [`crate::entry::scalingstages::profiler::nearest_rank`] selects. It is
/// computed in `u128`, where the product cannot overflow for any `u64`
/// count, so a higher quantile never gets a lower rank.
fn nearest_rank((count, per_mille): (u64, u64)) -> u128 {
    u128::from(count)
        .saturating_mul(u128::from(per_mille))
        .div_ceil(1_000)
        .max(1)
}

/// The nearest ranks of p50, p95 and p99 among `count` samples.
fn percentile_ranks(count: u64) -> [u128; 3] {
    [500, 950, 990].map(|per_mille| nearest_rank((count, per_mille)))
}

/// Whether the percentiles agree wherever the nearest ranks the sample
/// count gives them select the same sample: p50 and p95, and p95 and p99,
/// must then be equal (with one sample, all three are that sample).
fn is_rank_consistent(operation: &super::schema::OperationCost) -> bool {
    let ranks = percentile_ranks(operation.samples);
    let figures = [operation.p50_ns, operation.p95_ns, operation.p99_ns];
    debug_assert!(
        ranks.is_sorted(),
        "a higher quantile never has a lower rank"
    );
    debug_assert_eq!(ranks.len(), figures.len(), "one rank per percentile");
    ranks
        .windows(2)
        .zip(figures.windows(2))
        .all(|(ranks, figures)| ranks.first() != ranks.last() || figures.first() == figures.last())
}

/// The least and the greatest sum of `count` sorted samples that hold each
/// `(rank, value)` of `anchors` (1-based ranks, ascending) at its rank:
/// samples below the first rank lie in `[0, first value]`, samples between
/// two ranks between their values, and samples above the last rank at or
/// above its value, so the greatest sum is unbounded (`None`) unless the
/// last rank is the last sample. Anchors sharing a rank count once.
fn total_bounds(count: u64, anchors: [(u128, u128); 3]) -> (u128, Option<u128>) {
    let [(first_rank, first), rest @ ..] = anchors;
    let mut least = first;
    let mut most = first_rank.saturating_mul(first);
    let mut previous = (first_rank, first);
    for (rank, value) in rest {
        if rank == previous.0 {
            continue;
        }
        let between = rank.saturating_sub(previous.0).saturating_sub(1);
        least = least
            .saturating_add(between.saturating_mul(previous.1))
            .saturating_add(value);
        most = most.saturating_add(between.saturating_add(1).saturating_mul(value));
        previous = (rank, value);
    }
    let above = u128::from(count).saturating_sub(previous.0);
    debug_assert!(previous.0 >= first_rank, "the ranks ascend");
    debug_assert!(above <= u128::from(count), "no more samples than the count");
    (
        least.saturating_add(above.saturating_mul(previous.1)),
        (above == 0).then_some(most),
    )
}

/// Whether some samples with the reported percentiles at their nearest
/// ranks give the reported rate. Sample totals are whole nanoseconds, and
/// the producer reports `floor(n / total)` with `n = samples * 1e9` for a
/// positive total and no rate for a zero one. The percentiles bound the
/// total to `[least, most]` (`most` unbounded unless the p99 rank is the
/// last sample); the rate `r` needs one whole total in that interval that
/// gives it: a positive `r` exactly the totals in `[n / (r + 1) + 1, n / r]`,
/// a zero rate a total above `n`, and no rate a zero total. So a rate
/// between two adjacent totals' rates, or any rate where every sample is
/// zero, is refused. An operation lacking a percentile is refused by
/// another check.
fn is_rate_possible(operation: &super::schema::OperationCost) -> bool {
    let (Some(p50), Some(p95), Some(p99)) = (operation.p50_ns, operation.p95_ns, operation.p99_ns)
    else {
        return true;
    };
    let [r50, r95, r99] = percentile_ranks(operation.samples);
    debug_assert!(r50 <= r95, "the p95 rank is not below the p50 rank");
    debug_assert!(r95 <= r99, "the p99 rank is not below the p95 rank");
    let anchors =
        [(r50, p50), (r95, p95), (r99, p99)].map(|(rank, nanos)| (rank, u128::from(nanos)));
    let (least, most) = total_bounds(operation.samples, anchors);
    let scaled = u128::from(operation.samples).saturating_mul(u128::from(NANOS_PER_SECOND));
    let Some(rate) = operation.ops_per_sec.map(u128::from) else {
        return least == 0;
    };
    // The whole totals that give `rate` run from `fewest` up to
    // `scaled / rate`, without end for a zero rate; the least of them the
    // percentiles allow must not pass either upper bound.
    let fewest = scaled
        .checked_div(rate.saturating_add(1))
        .unwrap_or_default()
        .saturating_add(1);
    let lowest = least.max(1).max(fewest);
    let is_within_rate = scaled
        .checked_div(rate)
        .is_none_or(|greatest| lowest <= greatest);
    let is_within_percentiles = most.is_none_or(|most| lowest <= most);
    debug_assert!(fewest > 0, "a rate needs a positive total");
    debug_assert!(lowest >= least, "the lowest total holds the percentiles");
    is_within_rate && is_within_percentiles
}

/// Nanoseconds in one second.
const NANOS_PER_SECOND: u64 = 1_000_000_000;

/// Everything one tier result must match.
fn one_tier_defects(
    tier: &super::schema::TierResult,
    spec: &super::specification::SuiteSpec,
    diagnostics: &mut Sink,
) {
    // A `u64` label: at most 25 bytes.
    let label = format!("tier {}", tier.notes);
    let samples = super::roster::tier_samples(tier.notes, spec);
    let required = super::roster::TIER_OPERATIONS.into_iter().zip(samples);
    for (operation, required) in tier.operations.iter().zip(required) {
        operation_defects(&label, operation, (required, diagnostics));
    }
    let warm = samples.get(2).copied().unwrap_or(0);
    let checks = [
        (
            kinds(&tier.violations) == super::roster::TIER_VIOLATIONS,
            "does not count exactly the roster's violation kinds",
        ),
        (
            tier.operations.len() == super::roster::TIER_OPERATIONS.len(),
            "does not time exactly the roster's operations",
        ),
        (
            tier.retrieval.queries == warm,
            "did not issue the roster's recall probes",
        ),
        (tier.storage_bytes > 0, "measured no storage"),
    ];
    failed(&checks, (format_args!("{label}: "), diagnostics));
    result_defects(
        &label,
        (&tier.violations, tier.violation_total),
        &tier.retrieval,
        diagnostics,
    );
    debug_assert_eq!(samples.len(), super::roster::TIER_OPERATIONS.len());
    debug_assert!(warm <= spec.recall_queries, "warm probes are bounded");
}

fn tier_defects(report: &super::schema::Report, diagnostics: &mut Sink) {
    let spec = &report.spec;
    let scaling = &report.mneme.scaling;
    for tier in scaling {
        one_tier_defects(tier, spec, diagnostics);
    }
    if !scaling
        .iter()
        .map(|tier| tier.notes)
        .eq(spec.tiers.iter().copied())
    {
        diagnostics.push(format_args!(
            "the scaling results do not cover the specified tiers in order"
        ));
    }
}

fn comparator_defects(report: &super::schema::Report, diagnostics: &mut Sink) {
    let descriptors = &super::comparators::DESCRIPTORS;
    for (comparator, descriptor) in report.comparators.iter().zip(descriptors) {
        one_comparator_defects(report, (comparator, descriptor), diagnostics);
    }
    if report.comparators.len() != descriptors.len() {
        diagnostics.push(format_args!("the comparators do not match the registry"));
    }
    let spec = &report.spec;
    let derived = unexecuted_axes(&spec.tiers, &report.comparators);
    if spec.unexecuted_axes != derived {
        diagnostics.push(format_args!(
            "spec: the unexecuted axes do not follow from the tiers and the comparator statuses"
        ));
    }
    debug_assert!(!descriptors.is_empty(), "the registry names comparators");
    debug_assert!(
        derived.len() >= UNEXECUTED_AXES.len(),
        "the fixed axes are always unexecuted"
    );
}

/// One comparator must carry its registered name and a status that stands.
fn one_comparator_defects(
    report: &super::schema::Report,
    (comparator, descriptor): (
        &super::comparators::Comparator,
        &super::comparators::Descriptor,
    ),
    diagnostics: &mut Sink,
) {
    // `defect` refuses a comparator that is not the registered one by name
    // alone; nothing else about it is then checked.
    super::comparators::defect(comparator, descriptor, diagnostics);
    if comparator.name != descriptor.name {
        return;
    }
    debug_assert!(
        !descriptor.name.is_empty(),
        "a registered comparator is named"
    );
    debug_assert_eq!(
        comparator.name, descriptor.name,
        "the entry is the registered one"
    );
    execution_defects(report, comparator, diagnostics);
}

/// An executed comparator must not carry a report digest as its receipt,
/// nor be named among the unexecuted axes.
fn execution_defects(
    report: &super::schema::Report,
    comparator: &super::comparators::Comparator,
    diagnostics: &mut Sink,
) {
    let super::comparators::ComparatorStatus::Executed { receipt_digest, .. } = &comparator.status
    else {
        return;
    };
    let name = &comparator.name;
    debug_assert!(
        !name.is_empty(),
        "only a registered comparator's execution is checked"
    );
    debug_assert!(
        matches!(
            comparator.status,
            super::comparators::ComparatorStatus::Executed { .. }
        ),
        "only an execution is checked"
    );
    let is_reused =
        *receipt_digest == report.report_digest || *receipt_digest == report.spec_digest;
    let is_listed = report.spec.unexecuted_axes.iter().any(|axis| {
        axis.strip_prefix(UNEXECUTED_COMPARATORS)
            .and_then(|rest| rest.strip_prefix(": "))
            .is_some_and(|names| names.split(", ").any(|listed| listed == name))
    });
    if is_reused {
        diagnostics.push(format_args!(
            "{name}: a report digest is not an execution receipt"
        ));
    }
    if is_listed {
        diagnostics.push(format_args!(
            "{name}: executed, yet listed among the unexecuted axes"
        ));
    }
}

fn total_defects(report: &super::schema::Report, diagnostics: &mut Sink) {
    let total = overall_violations(&report.mneme);
    if report.violation_total != total {
        diagnostics.push(format_args!(
            "violation_total {} is not the sum {total}",
            report.violation_total
        ));
    }
    if report.passed != (total == 0) {
        diagnostics.push(format_args!(
            "the overall verdict contradicts the violations"
        ));
    }
}

#[cfg(test)]
mod tests {
    /// A measured operation of `samples` samples with the given percentiles.
    fn operation(
        samples: u64,
        (p50, p95, p99): (u64, u64, u64),
    ) -> super::super::schema::OperationCost {
        super::super::schema::OperationCost {
            operation: "retraction".to_owned(),
            cache: "none".to_owned(),
            samples,
            p50_ns: Some(p50),
            p95_ns: Some(p95),
            p99_ns: Some(p99),
            ops_per_sec: Some(1),
        }
    }

    /// The defects of `operation` labelled `label` where the roster requires
    /// `required` samples.
    fn operation_defects(
        label: &str,
        operation: &super::super::schema::OperationCost,
        required: u64,
    ) -> Vec<String> {
        let mut diagnostics = super::Sink::new();
        super::operation_defects(
            &label,
            operation,
            ((("retraction", "none"), required), &mut diagnostics),
        );
        diagnostics.into_defects()
    }

    #[test]
    fn nearest_ranks_follow_the_profiler() -> Result<(), std::num::TryFromIntError> {
        let samples: Vec<u64> = (1..=101).collect();
        for count in 1..=101_u64 {
            let first = samples.get(..usize::try_from(count)?).unwrap_or_default();
            for per_mille in [500, 950, 990] {
                let profiled =
                    crate::entry::scalingstages::profiler::nearest_rank(first, per_mille);
                assert_eq!(
                    Some(super::nearest_rank((count, per_mille))),
                    profiled.map(u128::from),
                    "{count} {per_mille}"
                );
            }
        }
        Ok(())
    }

    #[test]
    fn equal_p95_and_p99_on_five_samples_are_consistent() {
        assert!(super::is_rank_consistent(&operation(5, (3, 5, 5))));
    }

    #[test]
    fn a_p99_one_above_p95_on_five_samples_is_refused() {
        let defects = operation_defects("tier 5", &operation(5, (3, 5, 6)), 5);
        assert!(
            defects
                .iter()
                .any(|defect| defect.contains("nearest ranks")),
            "{defects:?}"
        );
    }

    #[test]
    fn percentiles_of_distinct_ranks_may_differ() {
        assert!(super::is_rank_consistent(&operation(100, (50, 95, 99))));
    }

    /// The defects of a `samples`-sample operation reporting `rate` where
    /// the roster requires `samples` samples.
    fn rated(samples: u64, (percentiles, rate): ((u64, u64, u64), Option<u64>)) -> Vec<String> {
        let mut rated = operation(samples, percentiles);
        rated.ops_per_sec = rate;
        operation_defects("tier", &rated, samples)
    }

    #[test]
    fn a_huge_untrusted_sample_count_is_refused_the_same_in_every_build() {
        let huge = operation(u64::MAX, (1, 2, 3));
        let defects = operation_defects("tier 5", &huge, 5);
        assert_eq!(
            defects,
            ["tier 5 retraction: does not have the roster's sample count"]
        );
        assert!(super::is_rank_consistent(&huge), "distinct ranks, no panic");
        assert!(
            super::is_rate_possible(&huge),
            "samples above the p99 rank are unbounded, so a slow rate is possible"
        );
    }

    #[test]
    fn two_samples_fix_the_rate_exactly() {
        assert_eq!(
            rated(2, ((10, 20, 20), Some(66_666_666))),
            Vec::<String>::new()
        );
        assert_eq!(
            rated(2, ((10, 20, 20), Some(1))),
            [
                "tier retraction: has a rate (or none) no samples with its percentiles at their nearest ranks could give"
            ]
        );
        assert_eq!(
            rated(1, ((10, 10, 10), Some(100_000_000))),
            Vec::<String>::new()
        );
        assert_eq!(rated(1, ((10, 10, 10), Some(100_000_001))).len(), 1);
    }

    #[test]
    fn a_five_sample_rate_must_lie_within_its_percentile_bounds() {
        // Ranks 3, 5 and 5: totals lie in [3 + 3 + 5, 3 * 3 + 5 + 5] = [11, 19].
        for rate in [263_157_894, 333_333_333, 454_545_454] {
            assert_eq!(
                rated(5, ((3, 5, 5), Some(rate))),
                Vec::<String>::new(),
                "{rate}"
            );
        }
        for rate in [1, 263_157_893, 454_545_455] {
            assert_eq!(rated(5, ((3, 5, 5), Some(rate))).len(), 1, "{rate}");
        }
    }

    #[test]
    fn a_rate_between_two_whole_totals_is_refused() {
        // 5e9 / 12 and 5e9 / 13; no whole total lies between 12 and 13.
        for rate in [416_666_666, 384_615_384] {
            assert_eq!(
                rated(5, ((3, 5, 5), Some(rate))),
                Vec::<String>::new(),
                "{rate}"
            );
        }
        assert_eq!(rated(5, ((3, 5, 5), Some(400_000_000))).len(), 1);
    }

    #[test]
    fn only_samples_that_may_total_zero_may_report_no_rate() {
        for rate in [0, 1, u64::MAX] {
            assert_eq!(rated(1, ((0, 0, 0), Some(rate))).len(), 1, "{rate}");
        }
        assert_eq!(rated(1, ((0, 0, 0), None)), Vec::<String>::new());
        assert_eq!(rated(5, ((0, 0, 0), None)), Vec::<String>::new());
        assert_eq!(rated(1, ((10, 10, 10), None)).len(), 1);
        assert_eq!(rated(5, ((0, 5, 5), None)).len(), 1);
    }

    #[test]
    fn samples_above_the_p99_rank_leave_the_rate_unbounded_below() {
        // With 101 samples the p99 rank is 100, so the last sample is unbounded.
        for rate in [0, 1] {
            assert_eq!(
                rated(101, ((50, 95, 99), Some(rate))),
                Vec::<String>::new(),
                "{rate}"
            );
        }
        assert_eq!(rated(101, ((50, 95, 99), Some(u64::MAX))).len(), 1);
        assert_eq!(rated(1, ((10, 10, 10), Some(0))).len(), 1);
    }
}
