//! Report assembly, its BLAKE3 binding, verification and the Markdown summary.
//!
//! [`run`] executes the five integrity dimensions and the requested scaling
//! tiers and seals the report: `spec_digest` is the BLAKE3 digest of the
//! canonical JSON of the suite specification, and `report_digest` the BLAKE3
//! digest of the canonical JSON of the whole report with `report_digest`
//! empty. [`verify`] recomputes both and re-derives every total and verdict
//! from its parts, so a report whose score, violation count, verdict or digest
//! was edited after the run is refused.

/// The digest prefix naming the hash.
const DIGEST_PREFIX: &str = "blake3:";

/// What one run measures.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunOptions {
    /// Notes per scaling tier, in run order.
    pub tiers: Vec<u64>,
    /// The scaling corpus seed.
    pub seed: u64,
}

/// The deterministic specification of a run.
pub fn spec(options: &RunOptions) -> super::schema::SuiteSpec {
    super::schema::SuiteSpec {
        dimensions: super::integrity::DIMENSIONS
            .iter()
            .map(|dimension| (*dimension).to_owned())
            .collect(),
        tiers: options.tiers.clone(),
        seed: options.seed,
        recall_queries: super::scaling::RECALL_QUERIES,
        retractions: super::scaling::RETRACTIONS,
        engine: env!("MNEME_BUILD_ENGINE_REV").to_owned(),
    }
}

/// The BLAKE3 digest of a value's canonical JSON.
pub fn digest_of(value: &impl serde::Serialize) -> super::Result<String> {
    let bytes = serde_json::to_vec(value)?;
    Ok(format!("{DIGEST_PREFIX}{}", blake3::hash(&bytes).to_hex()))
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

/// Run every dimension and tier and seal the report.
pub fn run(options: &RunOptions) -> super::Result<super::schema::Report> {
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
    debug_assert_eq!(
        report.mneme.integrity.len(),
        super::integrity::DIMENSIONS.len()
    );
    debug_assert_eq!(report.mneme.scaling.len(), options.tiers.len());
    Ok(report)
}

/// Every reason the report cannot stand; empty when it verifies.
pub fn verify(report: &super::schema::Report) -> Vec<String> {
    let mut defects = digest_defects(report);
    defects.extend(dimension_defects(report));
    defects.extend(tier_defects(report));
    defects.extend(comparator_defects(report));
    defects.extend(total_defects(report));
    defects
}

fn digest_defects(report: &super::schema::Report) -> Vec<String> {
    let mut defects = Vec::new();
    if report.format != super::schema::REPORT_FORMAT {
        defects.push(format!("unknown report format {:?}", report.format));
    }
    if report.spec.dimensions != super::integrity::DIMENSIONS {
        defects.push("the specification does not name the five dimensions in order".to_owned());
    }
    if digest_of(&report.spec).ok().as_ref() != Some(&report.spec_digest) {
        defects.push("spec_digest does not match the specification".to_owned());
    }
    if report_digest(report).ok().as_ref() != Some(&report.report_digest) {
        defects.push("report_digest does not match the report".to_owned());
    }
    defects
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

fn dimension_defects(report: &super::schema::Report) -> Vec<String> {
    let integrity = &report.mneme.integrity;
    let names: Vec<&str> = integrity
        .iter()
        .map(|dimension| dimension.dimension.as_str())
        .collect();
    debug_assert_eq!(names.len(), integrity.len(), "one name per dimension");
    let mut defects = Vec::with_capacity(integrity.len());
    if names != super::integrity::DIMENSIONS {
        defects.push("the integrity results do not cover the five dimensions in order".to_owned());
    }
    for dimension in integrity {
        let label = &dimension.dimension;
        defects.extend(result_defects(
            label,
            &dimension.violations,
            dimension.violation_total,
            &dimension.retrieval,
        ));
        if dimension.passed != (dimension.violation_total == 0) {
            defects.push(format!("{label}: the verdict contradicts its violations"));
        }
    }
    debug_assert!(
        defects.len() >= usize::from(names != super::integrity::DIMENSIONS),
        "a wrong dimension list is reported"
    );
    defects
}

fn tier_defects(report: &super::schema::Report) -> Vec<String> {
    let scaling = &report.mneme.scaling;
    let notes: Vec<u64> = scaling.iter().map(|tier| tier.notes).collect();
    debug_assert_eq!(notes.len(), scaling.len(), "one size per tier");
    let mut defects = Vec::with_capacity(scaling.len());
    if notes != report.spec.tiers {
        defects.push("the scaling results do not cover the specified tiers in order".to_owned());
    }
    for tier in scaling {
        let label = format!("tier {}", tier.notes);
        defects.extend(result_defects(
            &label,
            &tier.violations,
            tier.violation_total,
            &tier.retrieval,
        ));
        defects.extend(
            tier.operations
                .iter()
                .filter(|operation| operation.p50_ns > operation.p95_ns)
                .map(|operation| format!("{label} {}: p50 exceeds p95", operation.operation)),
        );
    }
    debug_assert!(
        defects.len() >= usize::from(notes != report.spec.tiers),
        "a wrong tier list is reported"
    );
    defects
}

fn comparator_defects(report: &super::schema::Report) -> Vec<String> {
    let names: Vec<&str> = report
        .comparators
        .iter()
        .map(|comparator| comparator.name.as_str())
        .collect();
    let registered: Vec<&str> = super::comparators::DESCRIPTORS
        .iter()
        .map(|descriptor| descriptor.name)
        .collect();
    let mut defects: Vec<String> = report
        .comparators
        .iter()
        .filter_map(super::comparators::defect)
        .collect();
    if names != registered {
        defects.push("the comparators do not match the registry in order".to_owned());
    }
    debug_assert_eq!(
        registered.len(),
        super::comparators::DESCRIPTORS.len(),
        "every descriptor is registered"
    );
    debug_assert!(
        defects.len() <= names.len().saturating_add(1),
        "at most one defect per comparator and one for the order"
    );
    defects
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

/// A duration in nanoseconds as milliseconds with three decimals.
fn milliseconds(nanos: u64) -> String {
    let micros = nanos / 1_000;
    format!("{}.{:03}", micros / 1_000, micros % 1_000)
}

fn optional(value: Option<u64>) -> String {
    value.map_or_else(|| "unknown".to_owned(), |value| value.to_string())
}

/// One Markdown table: its heading, its column header and its alignment row.
struct Table {
    heading: &'static str,
    columns: &'static str,
    alignment: &'static str,
}

impl Table {
    fn render(&self, rows: impl Iterator<Item = String>) -> Vec<String> {
        [
            String::new(),
            self.heading.to_owned(),
            String::new(),
            self.columns.to_owned(),
            self.alignment.to_owned(),
        ]
        .into_iter()
        .chain(rows)
        .collect()
    }
}

const VIOLATIONS: Table = Table {
    heading: "### Epistemic violations",
    columns: "| Run | Violation | Count |",
    alignment: "| --- | --- | ---: |",
};

const RETRIEVAL: Table = Table {
    heading: "### Retrieval metrics",
    columns: "| Run | Queries | Hits |",
    alignment: "| --- | ---: | ---: |",
};

const COST: Table = Table {
    heading: "### Cost",
    columns: "| Run | Elapsed (ms) | Peak RSS (bytes) |",
    alignment: "| --- | ---: | ---: |",
};

const SCALING: Table = Table {
    heading: "### Scaling latency",
    columns: "| Notes | Load (1 min, centis) | Operation | Samples | p50 (ms) | p95 (ms) |",
    alignment: "| ---: | ---: | --- | ---: | ---: | ---: |",
};

const COMPARATORS: Table = Table {
    heading: "## External comparators",
    columns: "| System | Status | Detail |",
    alignment: "| --- | --- | --- |",
};

/// The label, retrieval metrics, violations and cost of every executed run.
fn runs(
    report: &super::schema::Report,
) -> impl Iterator<
    Item = (
        String,
        &super::schema::RetrievalMetrics,
        &[super::schema::ViolationCount],
        &super::schema::CostMetrics,
    ),
> {
    let dimensions = report.mneme.integrity.iter().map(|dimension| {
        (
            dimension.dimension.clone(),
            &dimension.retrieval,
            dimension.violations.as_slice(),
            &dimension.cost,
        )
    });
    let tiers = report.mneme.scaling.iter().map(|tier| {
        (
            format!("scaling tier {}", tier.notes),
            &tier.retrieval,
            tier.violations.as_slice(),
            &tier.cost,
        )
    });
    dimensions.chain(tiers)
}

/// The Markdown summary: executed Mneme runs, with retrieval, violations and
/// cost in separate tables, then the external comparators.
pub fn markdown(report: &super::schema::Report) -> String {
    let verdict = if report.passed { "passed" } else { "failed" };
    let mut lines = vec![
        "# Mneme epistemic benchmark".to_owned(),
        String::new(),
        format!("- Format: `{}`", report.format),
        format!("- Engine: `{}`", report.spec.engine),
        format!("- Specification digest: `{}`", report.spec_digest),
        format!("- Report digest: `{}`", report.report_digest),
        format!(
            "- Verdict: {verdict} ({} epistemic violations)",
            report.violation_total
        ),
        String::new(),
        "## Executed Mneme runs".to_owned(),
    ];
    lines.extend(
        VIOLATIONS.render(runs(report).flat_map(|(label, _, violations, _)| {
            violations.iter().map(move |violation| {
                format!("| {label} | {} | {} |", violation.kind, violation.count)
            })
        })),
    );
    lines.extend(
        RETRIEVAL.render(runs(report).map(|(label, retrieval, _, _)| {
            format!("| {label} | {} | {} |", retrieval.queries, retrieval.hits)
        })),
    );
    lines.extend(COST.render(runs(report).map(|(label, _, _, cost)| {
        let elapsed = milliseconds(cost.elapsed_ns);
        format!(
            "| {label} | {elapsed} | {} |",
            optional(cost.peak_rss_bytes)
        )
    })));
    lines.extend(SCALING.render(scaling_rows(report)));
    lines.extend(COMPARATORS.render(report.comparators.iter().map(comparator_row)));
    let mut text = lines.join("\n");
    text.push('\n');
    debug_assert!(
        text.contains("## Executed Mneme runs"),
        "executed runs come first"
    );
    debug_assert!(
        text.contains(COMPARATORS.heading),
        "comparators have their own section"
    );
    text
}

fn scaling_rows(report: &super::schema::Report) -> impl Iterator<Item = String> + '_ {
    report.mneme.scaling.iter().flat_map(|tier| {
        tier.operations.iter().map(move |operation| {
            format!(
                "| {} | {} | {} | {} | {} | {} |",
                tier.notes,
                optional(tier.load1_centis),
                operation.operation,
                operation.samples,
                milliseconds(operation.p50_ns),
                milliseconds(operation.p95_ns)
            )
        })
    })
}

fn comparator_row(comparator: &super::comparators::Comparator) -> String {
    let status = &comparator.status;
    let (label, detail) = if let super::comparators::ComparatorStatus::Executed {
        adapter_version,
        dataset_digest,
        ..
    } = status
    {
        (
            "executed",
            format!("adapter {adapter_version}, dataset {dataset_digest}"),
        )
    } else if let super::comparators::ComparatorStatus::Unavailable { reason } = status {
        ("unavailable", reason.clone())
    } else {
        ("unknown", String::new())
    };
    format!("| {} | {label} | {detail} |", comparator.name)
}
