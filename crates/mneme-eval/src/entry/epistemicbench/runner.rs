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
//! total and verdict must follow from its parts. It also recomputes both
//! digests. The embedded `report_digest` detects accidental change relative
//! to itself; it cannot authenticate a report, because whoever edits a
//! report can recompute it. [`verify_against`] adds the authenticity check:
//! the report digest must equal a trusted digest obtained independently of
//! the report file, for example the one published with the run.

/// What this suite is, and what it does not claim.
pub const SUITE: &str = "self-contained epistemic microbenchmark and fast-tier scaling harness; \
     not the full #181 external comparison";

/// Axes of the #181 benchmark this suite never executes.
const UNEXECUTED_AXES: [&str; 5] = [
    "Datalog incremental view maintenance (IVM) cost curve",
    "external question-answering and reader datasets (LoCoMo, LongMemEval)",
    "reader token-budget controls",
    "unknown-fact abstention evaluation",
    "external comparator runs (see comparators)",
];

/// What one run measures.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunOptions {
    /// Notes per scaling tier, in run order.
    pub tiers: Vec<u64>,
    /// The scaling corpus seed.
    pub seed: u64,
}

/// The standard tiers the run did not request, then the axes it never runs.
fn unexecuted_axes(tiers: &[u64]) -> Vec<String> {
    super::scaling::PRESET_TIERS
        .iter()
        .chain(&super::scaling::LARGER_TIERS)
        .filter(|notes| !tiers.contains(notes))
        .map(|notes| format!("scaling tier of {notes} notes"))
        .chain(UNEXECUTED_AXES.iter().map(|axis| (*axis).to_owned()))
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
        unexecuted_axes: unexecuted_axes(&options.tiers),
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
    if !super::comparators::is_digest(trusted) {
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
    let is_digest = super::comparators::is_digest;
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
            spec.unexecuted_axes == unexecuted_axes(&spec.tiers),
            "the unexecuted axes",
        ),
        (
            is_digest(&spec.harness.source_digest),
            "a harness source digest",
        ),
        (is_digest(&spec.harness.lock_digest), "a lockfile digest"),
        (!spec.engine.trim().is_empty(), "the engine revision"),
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
        .flat_map(|(comparator, descriptor)| one_comparator_defects(comparator, descriptor))
        .collect();
    if report.comparators.len() != descriptors.len() {
        defects.push("the comparators do not match the registry".to_owned());
    }
    defects
}

/// One comparator must carry its registered name and a status that stands.
fn one_comparator_defects(
    comparator: &super::comparators::Comparator,
    descriptor: &super::comparators::Descriptor,
) -> Vec<String> {
    let misnamed = (comparator.name != descriptor.name).then(|| {
        format!(
            "{}: expected comparator {}",
            comparator.name, descriptor.name
        )
    });
    misnamed
        .into_iter()
        .chain(super::comparators::defect(comparator, descriptor))
        .collect()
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
