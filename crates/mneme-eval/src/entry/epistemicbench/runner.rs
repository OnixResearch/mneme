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
//! nearest ranks of the operation's sample count coincide, a one-sample
//! operation whose rate is not one per that sample's time, missed exact-set
//! probes the dimension does not count as violations, a harness version
//! that is not exact SemVer, a harness digest that is not BLAKE3, an engine
//! revision that is not a full commit, and unexecuted axes that disagree
//! with the comparator statuses. It also
//! recomputes both digests. The embedded `report_digest` detects accidental change relative
//! to itself; it cannot authenticate a report, because whoever edits a
//! report can recompute it. [`verify_against`] adds the authenticity check:
//! the report digest must equal a trusted digest obtained independently of
//! the report file, for example the one published with the run.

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
    let defects = super::roster::tier_defects(&options.tiers);
    if !defects.is_empty() {
        return Err(defects.join("; ").into());
    }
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

/// Every reason the report cannot stand against the roster; empty when it
/// verifies. This checks self-consistency, not authenticity: see
/// [`verify_against`].
pub fn verify(report: &super::schema::Report) -> Vec<String> {
    let mut defects = digest_defects(report);
    defects.extend(spec_defects(&report.spec));
    defects.extend(dimension_defects(report));
    defects.extend(tier_defects(report));
    defects.extend(comparator_defects(report));
    defects.extend(total_defects(report));
    defects
}

/// [`verify`], and the report digest must equal `trusted`, a digest obtained
/// independently of the report file.
pub fn verify_against(report: &super::schema::Report, trusted: &str) -> Vec<String> {
    let mut defects = verify(report);
    if !super::specification::is_blake3_digest(trusted) {
        defects.push(format!(
            "the trusted digest {trusted:?} is not a blake3: digest"
        ));
    } else if report.report_digest != trusted {
        defects.push(format!(
            "report_digest {} is not the trusted digest {trusted}",
            report.report_digest
        ));
    }
    defects
}

fn digest_defects(report: &super::schema::Report) -> Vec<String> {
    let mut defects = Vec::new();
    if report.format != super::schema::REPORT_FORMAT {
        defects.push(format!("unknown report format {:?}", report.format));
    }
    if digest_of(&report.spec).ok().as_ref() != Some(&report.spec_digest) {
        defects.push("spec_digest does not match the specification".to_owned());
    }
    if report_digest(report).ok().as_ref() != Some(&report.report_digest) {
        defects.push("report_digest does not match the report".to_owned());
    }
    defects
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
        super::roster::tier_defects(&spec.tiers).is_empty(),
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
fn spec_defects(spec: &super::specification::SuiteSpec) -> Vec<String> {
    let tiers = super::roster::tier_defects(&spec.tiers);
    if !tiers.is_empty() {
        return tiers
            .into_iter()
            .map(|defect| format!("spec: {defect}"))
            .collect();
    }
    spec_checks(spec)
        .iter()
        .filter(|(is_valid, _what)| !is_valid)
        .map(|(_is_valid, what)| format!("spec: does not name {what}"))
        .collect()
}

/// What is wrong with one result's totals: its violation total must be the
/// sum of its counts and its hits cannot exceed its probes.
fn result_defects(
    label: &str,
    violations: &[super::schema::ViolationCount],
    violation_total: u64,
    retrieval: &super::schema::RetrievalMetrics,
) -> Vec<String> {
    let total = super::schema::violation_total(violations);
    let mut defects = Vec::new();
    if violation_total != total {
        defects.push(format!(
            "{label}: violation_total {violation_total} is not the sum {total}"
        ));
    }
    if retrieval.hits > retrieval.queries {
        defects.push(format!("{label}: more retrieval hits than queries"));
    }
    defects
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
) -> Vec<String> {
    let label = &dimension.dimension;
    let operations: Vec<&str> = dimension.operations.iter().map(String::as_str).collect();
    let controls = &dimension.controls;
    let failed = controls.checked.saturating_sub(controls.passed);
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
            count_of_kind(&dimension.violations, super::roster::CONTROL_FAILED) == Some(failed),
            "does not count its failed controls",
        ),
        (
            dimension.passed == (dimension.violation_total == 0),
            "has a verdict that contradicts its violations",
        ),
    ];
    let mut defects: Vec<String> = checks
        .iter()
        .filter(|(is_valid, _what)| !is_valid)
        .map(|(_is_valid, what)| format!("{label}: {what}"))
        .collect();
    defects.extend(miss_defect(dimension, roster));
    defects.extend(result_defects(
        label,
        &dimension.violations,
        dimension.violation_total,
        &dimension.retrieval,
    ));
    debug_assert!(roster.queries > 0, "the roster requires a probe");
    debug_assert!(roster.controls > 0, "the roster requires a control");
    defects
}

/// Where a dimension's probes are integrity checks, each missed probe is
/// one violation of the roster's miss kinds: the misses and those counts
/// must agree, so `0/9` hits with no violations cannot pass.
fn miss_defect(
    dimension: &super::schema::DimensionResult,
    roster: &super::roster::Dimension,
) -> Option<String> {
    if roster.misses_counted_by.is_empty() {
        return None;
    }
    let retrieval = &dimension.retrieval;
    let misses = retrieval.queries.saturating_sub(retrieval.hits);
    let counted = roster
        .misses_counted_by
        .iter()
        .map(|kind| count_of_kind(&dimension.violations, kind).unwrap_or(0))
        .fold(0_u64, u64::saturating_add);
    (misses != counted).then(|| {
        format!(
            "{}: missed {misses} exact-set probes but counts {counted} wrong sets",
            dimension.dimension
        )
    })
}

fn dimension_defects(report: &super::schema::Report) -> Vec<String> {
    let integrity = &report.mneme.integrity;
    let rosters = &super::roster::DIMENSIONS;
    let mut defects: Vec<String> = integrity
        .iter()
        .zip(rosters)
        .flat_map(|(dimension, roster)| one_dimension_defects(dimension, roster))
        .collect();
    if integrity.len() != rosters.len() {
        defects.push("the integrity results do not cover the five dimensions".to_owned());
    }
    defects
}

/// One timed operation must carry its roster name, cache state and sample
/// count, and a measured operation every percentile and its rate.
fn operation_defects(
    label: &str,
    operation: &super::schema::OperationCost,
    required: ((&str, &str), u64),
) -> Vec<String> {
    let ((name, cache), samples) = required;
    let figures = [
        operation.p50_ns,
        operation.p95_ns,
        operation.p99_ns,
        operation.ops_per_sec,
    ];
    let is_ordered = operation.p50_ns <= operation.p95_ns && operation.p95_ns <= operation.p99_ns;
    let is_derivable = operation.samples != 1 || is_single_sample_rate(operation);
    let checks = [
        (operation.operation == name, "is not the roster's operation"),
        (
            operation.cache == cache,
            "does not run on the roster's cache state",
        ),
        (
            operation.samples == samples,
            "does not have the roster's sample count",
        ),
        (samples > 0, "has no sample"),
        (
            figures.iter().all(Option::is_some),
            "lacks a percentile or rate",
        ),
        (is_ordered, "has percentiles out of order"),
        (
            is_rank_consistent(operation),
            "has unequal percentiles where its sample count's nearest ranks coincide",
        ),
        (
            is_derivable,
            "has one sample, yet its rate is not one per that sample's time",
        ),
    ];
    let defects: Vec<String> = checks
        .iter()
        .filter(|(is_valid, _what)| !is_valid)
        .map(|(_is_valid, what)| format!("{label} {name}: {what}"))
        .collect();
    debug_assert!(defects.len() <= checks.len(), "one defect per failed check");
    debug_assert!(!name.is_empty(), "the roster names every operation");
    defects
}

/// Whether a one-sample operation reports the rate one sample determines:
/// one operation per its time.
fn is_single_sample_rate(operation: &super::schema::OperationCost) -> bool {
    let rate = operation
        .p50_ns
        .and_then(|nanos| NANOS_PER_SECOND.checked_div(nanos));
    operation.ops_per_sec == rate
}

/// The 1-based nearest rank of the `per_mille` quantile among `count`
/// samples: `max(1, ceil(count * per_mille / 1000))`, the rank
/// [`crate::entry::scalingstages::profiler::nearest_rank`] selects.
fn nearest_rank((count, per_mille): (u64, u64)) -> Option<u64> {
    count
        .checked_mul(per_mille)
        .map(|scaled| scaled.div_ceil(1_000).max(1))
}

/// Whether the percentiles agree wherever the nearest ranks the sample
/// count gives them select the same sample: p50 and p95, and p95 and p99,
/// must then be equal (with one sample, all three are that sample).
fn is_rank_consistent(operation: &super::schema::OperationCost) -> bool {
    let rank = |per_mille| nearest_rank((operation.samples, per_mille));
    let ranks = [rank(500), rank(950), rank(990)];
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

/// Nanoseconds in one second.
const NANOS_PER_SECOND: u64 = 1_000_000_000;

/// Everything one tier result must match.
fn one_tier_defects(
    tier: &super::schema::TierResult,
    spec: &super::specification::SuiteSpec,
) -> Vec<String> {
    let label = format!("tier {}", tier.notes);
    let samples = super::roster::tier_samples(tier.notes, spec);
    let required = super::roster::TIER_OPERATIONS.into_iter().zip(samples);
    let mut defects: Vec<String> = tier
        .operations
        .iter()
        .zip(required)
        .flat_map(|(operation, required)| operation_defects(&label, operation, required))
        .collect();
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
    defects.extend(
        checks
            .iter()
            .filter(|(is_valid, _what)| !is_valid)
            .map(|(_is_valid, what)| format!("{label}: {what}")),
    );
    defects.extend(result_defects(
        &label,
        &tier.violations,
        tier.violation_total,
        &tier.retrieval,
    ));
    debug_assert_eq!(samples.len(), super::roster::TIER_OPERATIONS.len());
    debug_assert!(warm <= spec.recall_queries, "warm probes are bounded");
    defects
}

fn tier_defects(report: &super::schema::Report) -> Vec<String> {
    let spec = &report.spec;
    let scaling = &report.mneme.scaling;
    let notes: Vec<u64> = scaling.iter().map(|tier| tier.notes).collect();
    let mut defects: Vec<String> = scaling
        .iter()
        .flat_map(|tier| one_tier_defects(tier, spec))
        .collect();
    if notes != spec.tiers {
        defects.push("the scaling results do not cover the specified tiers in order".to_owned());
    }
    defects
}

fn comparator_defects(report: &super::schema::Report) -> Vec<String> {
    let descriptors = &super::comparators::DESCRIPTORS;
    let mut defects: Vec<String> = report
        .comparators
        .iter()
        .zip(descriptors)
        .flat_map(|(comparator, descriptor)| one_comparator_defects(report, comparator, descriptor))
        .collect();
    if report.comparators.len() != descriptors.len() {
        defects.push("the comparators do not match the registry".to_owned());
    }
    let spec = &report.spec;
    let derived = unexecuted_axes(&spec.tiers, &report.comparators);
    if spec.unexecuted_axes != derived {
        defects.push(
            "spec: the unexecuted axes do not follow from the tiers and the comparator statuses"
                .to_owned(),
        );
    }
    debug_assert!(!descriptors.is_empty(), "the registry names comparators");
    debug_assert!(
        derived.len() >= UNEXECUTED_AXES.len(),
        "the fixed axes are always unexecuted"
    );
    defects
}

/// One comparator must carry its registered name and a status that stands.
fn one_comparator_defects(
    report: &super::schema::Report,
    comparator: &super::comparators::Comparator,
    descriptor: &super::comparators::Descriptor,
) -> Vec<String> {
    let name = &comparator.name;
    // A comparator that is not the registered one is refused by name alone,
    // before any of its untrusted fields is bound into a receipt.
    if *name != descriptor.name {
        return vec![format!(
            "{}: expected comparator {}",
            name.escape_debug(),
            descriptor.name
        )];
    }
    debug_assert!(!name.is_empty(), "a registered comparator is named");
    debug_assert_eq!(name, descriptor.name, "the entry is the registered one");
    super::comparators::defect(comparator, descriptor)
        .into_iter()
        .chain(execution_defects(report, comparator))
        .collect()
}

/// An executed comparator must not carry a report digest as its receipt,
/// nor be named among the unexecuted axes.
fn execution_defects(
    report: &super::schema::Report,
    comparator: &super::comparators::Comparator,
) -> Vec<String> {
    let super::comparators::ComparatorStatus::Executed { receipt_digest, .. } = &comparator.status
    else {
        return Vec::new();
    };
    let name = &comparator.name;
    let is_reused =
        *receipt_digest == report.report_digest || *receipt_digest == report.spec_digest;
    let prefix = format!("{UNEXECUTED_COMPARATORS}: ");
    let is_listed = report.spec.unexecuted_axes.iter().any(|axis| {
        axis.strip_prefix(prefix.as_str())
            .is_some_and(|names| names.split(", ").any(|listed| listed == name))
    });
    let reused = is_reused.then(|| format!("{name}: a report digest is not an execution receipt"));
    let listed =
        is_listed.then(|| format!("{name}: executed, yet listed among the unexecuted axes"));
    reused.into_iter().chain(listed).collect()
}

fn total_defects(report: &super::schema::Report) -> Vec<String> {
    let total = overall_violations(&report.mneme);
    let mut defects = Vec::new();
    if report.violation_total != total {
        defects.push(format!(
            "violation_total {} is not the sum {total}",
            report.violation_total
        ));
    }
    if report.passed != (total == 0) {
        defects.push("the overall verdict contradicts the violations".to_owned());
    }
    defects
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

    #[test]
    fn nearest_ranks_follow_the_profiler() -> Result<(), std::num::TryFromIntError> {
        let samples: Vec<u64> = (1..=101).collect();
        for count in [1_u64, 2, 5, 10, 19, 20, 21, 100, 101] {
            let first = samples.get(..usize::try_from(count)?).unwrap_or_default();
            for per_mille in [500, 950, 990] {
                let profiled =
                    crate::entry::scalingstages::profiler::nearest_rank(first, per_mille);
                assert_eq!(
                    super::nearest_rank((count, per_mille)),
                    profiled,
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
        let defects = super::operation_defects(
            "tier 5",
            &operation(5, (3, 5, 6)),
            (("retraction", "none"), 5),
        );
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
}
