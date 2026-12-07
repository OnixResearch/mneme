//! The Markdown summary of a report.
//!
//! The summary states the suite's scope and the axes it did not execute,
//! then the executed Mneme runs with retrieval, controls, violations and cost
//! in separate tables, then the scaling latencies, then the external
//! comparators.

/// A duration in nanoseconds as milliseconds with three decimals.
fn milliseconds(nanos: Option<u64>) -> String {
    nanos.map_or_else(
        || "unmeasured".to_owned(),
        |nanos| {
            let micros = nanos / 1_000;
            format!("{}.{:03}", micros / 1_000, micros % 1_000)
        },
    )
}

fn optional<T: std::fmt::Display>(value: Option<T>) -> String {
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
    heading: "### Retrieval metrics and controls",
    columns: "| Run | Queries | Hits | Controls checked | Controls passed |",
    alignment: "| --- | ---: | ---: | ---: | ---: |",
};

const COST: Table = Table {
    heading: "### Cost",
    columns: "| Run | Elapsed (ms) | Run RSS delta (bytes) | Process peak RSS (bytes) |",
    alignment: "| --- | ---: | ---: | ---: |",
};

const SCALING: Table = Table {
    heading: "### Scaling latency",
    columns: "| Notes | Storage (bytes) | Load (1 min, centis) | Operation | Cache | Samples | p50 (ms) | p95 (ms) | p99 (ms) | Ops/s |",
    alignment: "| ---: | ---: | ---: | --- | --- | ---: | ---: | ---: | ---: | ---: |",
};

const COMPARATORS: Table = Table {
    heading: "## External comparators and baselines",
    columns: "| System | Status | Detail |",
    alignment: "| --- | --- | --- |",
};

/// One executed run's label, retrieval metrics, controls, violations and cost.
struct Run<'a> {
    label: String,
    retrieval: &'a super::schema::RetrievalMetrics,
    controls: Option<&'a super::schema::ControlMetrics>,
    violations: &'a [super::schema::ViolationCount],
    cost: &'a super::schema::CostMetrics,
}

fn runs(report: &super::schema::Report) -> impl Iterator<Item = Run<'_>> {
    let dimensions = report.mneme.integrity.iter().map(|dimension| Run {
        label: dimension.dimension.clone(),
        retrieval: &dimension.retrieval,
        controls: Some(&dimension.controls),
        violations: &dimension.violations,
        cost: &dimension.cost,
    });
    let tiers = report.mneme.scaling.iter().map(|tier| Run {
        label: format!("scaling tier {}", tier.notes),
        retrieval: &tier.retrieval,
        controls: None,
        violations: &tier.violations,
        cost: &tier.cost,
    });
    dimensions.chain(tiers)
}

/// The heading lines: identity, digests with their meaning, verdict, scope.
fn header(report: &super::schema::Report) -> Vec<String> {
    let verdict = if report.passed { "passed" } else { "failed" };
    let spec = &report.spec;
    let mut lines = vec![
        "# Mneme epistemic benchmark".to_owned(),
        String::new(),
        format!("- Scope: {}", spec.suite),
        format!(
            "- Format: `{}`; roster `{}`",
            report.format, spec.roster_version
        ),
        format!("- Engine: `{}`", spec.engine),
        format!(
            "- Harness: `{}`, sources `{}`, lockfile `{}`",
            spec.harness.crate_version, spec.harness.source_digest, spec.harness.lock_digest
        ),
        format!(
            "- Corpus: `{}` `{}`",
            spec.corpus.generator, spec.corpus.manifest_digest
        ),
        format!("- Specification digest: `{}`", report.spec_digest),
        format!(
            "- Report digest: `{}` (self-consistency only; authenticate with `verify --expected-digest` and a published digest)",
            report.report_digest
        ),
        format!(
            "- Verdict: {verdict} ({} epistemic violations)",
            report.violation_total
        ),
        String::new(),
        "## Not executed by this run".to_owned(),
        String::new(),
    ];
    lines.extend(spec.unexecuted_axes.iter().map(|axis| format!("- {axis}")));
    lines.extend([String::new(), "## Executed Mneme runs".to_owned()]);
    debug_assert!(
        lines.len() > spec.unexecuted_axes.len(),
        "every axis has a line"
    );
    debug_assert!(
        lines
            .iter()
            .any(|line| line.contains(&report.report_digest)),
        "the header names the report digest"
    );
    lines
}

/// The Markdown summary.
pub fn markdown(report: &super::schema::Report) -> String {
    let mut lines = header(report);
    lines.extend(VIOLATIONS.render(runs(report).flat_map(|run| {
        let label = run.label;
        run.violations
            .iter()
            .map(move |violation| format!("| {label} | {} | {} |", violation.kind, violation.count))
    })));
    lines.extend(RETRIEVAL.render(runs(report).map(|run| {
        let (checked, passed) = run.controls.map_or_else(
            || ("n/a".to_owned(), "n/a".to_owned()),
            |controls| (controls.checked.to_string(), controls.passed.to_string()),
        );
        format!(
            "| {} | {} | {} | {checked} | {passed} |",
            run.label, run.retrieval.queries, run.retrieval.hits
        )
    })));
    lines.extend(COST.render(runs(report).map(|run| {
        format!(
            "| {} | {} | {} | {} |",
            run.label,
            milliseconds(Some(run.cost.elapsed_ns)),
            optional(run.cost.rss_delta_bytes),
            optional(run.cost.process_peak_rss_bytes)
        )
    })));
    lines.extend(SCALING.render(scaling_rows(report)));
    lines.extend(COMPARATORS.render(report.comparators.iter().map(comparator_row)));
    let mut text = lines.join("\n");
    text.push('\n');
    debug_assert!(
        text.contains(COMPARATORS.heading),
        "comparators have their own section"
    );
    debug_assert!(text.ends_with('\n'), "the summary ends with a newline");
    text
}

fn scaling_rows(report: &super::schema::Report) -> impl Iterator<Item = String> + '_ {
    report.mneme.scaling.iter().flat_map(|tier| {
        tier.operations.iter().map(move |operation| {
            format!(
                "| {} | {} | {} | {} | {} | {} | {} | {} | {} | {} |",
                tier.notes,
                tier.storage_bytes,
                optional(tier.load1_centis),
                operation.operation,
                operation.cache,
                operation.samples,
                milliseconds(operation.p50_ns),
                milliseconds(operation.p95_ns),
                milliseconds(operation.p99_ns),
                optional(operation.ops_per_sec)
            )
        })
    })
}

fn comparator_row(comparator: &super::comparators::Comparator) -> String {
    let status = &comparator.status;
    let (label, detail) = if let super::comparators::ComparatorStatus::Unavailable { reason } =
        status
    {
        ("unavailable", reason.clone())
    } else if let super::comparators::ComparatorStatus::Executed {
        adapter_version,
        runtime_version,
        dataset_digest,
        receipt_digest,
        ..
    } = status
    {
        (
            "executed",
            format!(
                "adapter {adapter_version}, runtime {runtime_version}, dataset {dataset_digest}, receipt {receipt_digest}"
            ),
        )
    } else {
        ("unknown", String::new())
    };
    debug_assert!(!label.is_empty(), "every status has a label");
    debug_assert!(!comparator.name.is_empty(), "every comparator is named");
    format!("| {} | {label} | {detail} |", comparator.name)
}
