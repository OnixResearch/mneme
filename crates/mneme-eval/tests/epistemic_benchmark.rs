//! The epistemic benchmark (#181): the five integrity dimensions against real
//! workspaces, small scaling tiers, the digest binding and its tamper checks,
//! honest comparator availability, and the separation of retrieval metrics,
//! epistemic violations and costs in the JSON report and the Markdown summary.

type Result<T = (), E = Box<dyn std::error::Error>> = std::result::Result<T, E>;
type Report = mneme_eval::entry::epistemicbench::schema::Report;

/// The small tiers the tests measure.
const TEST_TIERS: [u64; 2] = [25, 50];

fn report() -> Result<Report> {
    mneme_eval::entry::epistemicbench::runner::run(
        &mneme_eval::entry::epistemicbench::runner::RunOptions {
            tiers: TEST_TIERS.to_vec(),
            seed: mneme_eval::entry::epistemicbench::scaling::DEFAULT_SEED,
        },
    )
}

fn verify(report: &Report) -> Vec<String> {
    mneme_eval::entry::epistemicbench::runner::verify(report)
}

/// Recompute the report digest after an edit, as a forger would.
fn reseal(report: &mut Report) -> Result {
    report.report_digest = mneme_eval::entry::epistemicbench::runner::report_digest(report)?;
    Ok(())
}

#[test]
fn every_dimension_runs_with_zero_epistemic_violations() -> Result {
    let report = report()?;
    let names: Vec<&str> = report
        .mneme
        .integrity
        .iter()
        .map(|dimension| dimension.dimension.as_str())
        .collect();
    assert_eq!(
        names,
        mneme_eval::entry::epistemicbench::integrity::DIMENSIONS,
        "the five dimensions run in order"
    );
    for dimension in &report.mneme.integrity {
        assert!(
            !dimension.violations.is_empty(),
            "{} lists the violation kinds it checked",
            dimension.dimension
        );
        assert_eq!(
            dimension.violation_total, 0,
            "{}: {:?}",
            dimension.dimension, dimension.violations
        );
        assert!(dimension.passed, "{} passed", dimension.dimension);
        assert!(
            dimension.retrieval.queries > 0,
            "{} probes retrieval",
            dimension.dimension
        );
        assert_eq!(
            dimension.retrieval.hits, dimension.retrieval.queries,
            "{} finds what it should",
            dimension.dimension
        );
    }
    assert_eq!(report.violation_total, 0, "no violation anywhere");
    assert!(report.passed, "the report passed");
    Ok(())
}

#[test]
fn scaling_tiers_time_every_operation_on_real_workspaces() -> Result {
    let report = report()?;
    let notes: Vec<u64> = report.mneme.scaling.iter().map(|tier| tier.notes).collect();
    assert_eq!(notes, TEST_TIERS, "each requested tier ran once, in order");
    for tier in &report.mneme.scaling {
        let operations: Vec<&str> = tier
            .operations
            .iter()
            .map(|operation| operation.operation.as_str())
            .collect();
        assert_eq!(operations, ["ingest", "lexical_recall", "retraction"]);
        let ingest = tier.operations.first().ok_or("no ingest")?;
        assert_eq!(ingest.samples, tier.notes, "one timed commit per note");
        for operation in &tier.operations {
            assert!(operation.samples > 0, "{} was timed", operation.operation);
            assert!(operation.p50_ns > 0, "{} took time", operation.operation);
            assert!(
                operation.p50_ns <= operation.p95_ns,
                "{} percentiles are ordered",
                operation.operation
            );
        }
        assert_eq!(
            tier.retrieval.hits, tier.retrieval.queries,
            "tier {}: every marker probe finds its note",
            tier.notes
        );
        assert_eq!(tier.violation_total, 0, "tier {}", tier.notes);
        assert!(tier.cost.elapsed_ns > 0, "the tier took time");
    }
    Ok(())
}

#[test]
fn the_corpus_is_deterministic_and_markers_are_unique() {
    let corpus = mneme_eval::entry::epistemicbench::scaling::Corpus { seed: 181 };
    let other = mneme_eval::entry::epistemicbench::scaling::Corpus { seed: 182 };
    let marker = mneme_eval::entry::epistemicbench::scaling::marker;
    assert_eq!(corpus.note(7), corpus.note(7), "one seed, one note");
    assert_ne!(corpus.note(7), other.note(7), "another seed, another note");
    let markers: std::collections::BTreeSet<String> = (0..2_000).map(marker).collect();
    assert_eq!(markers.len(), 2_000, "every note has its own marker");
    assert!(
        corpus.note(7).contains(&marker(7)),
        "the note carries its marker"
    );
}

#[test]
fn the_digest_verifies_and_survives_a_json_round_trip() -> Result {
    let report = report()?;
    assert_eq!(verify(&report), Vec::<String>::new());
    let json = serde_json::to_string_pretty(&report)?;
    let read: Report = serde_json::from_str(&json)?;
    assert_eq!(verify(&read), Vec::<String>::new());
    assert_eq!(read.report_digest, report.report_digest);
    let again = mneme_eval::entry::epistemicbench::runner::spec(
        &mneme_eval::entry::epistemicbench::runner::RunOptions {
            tiers: TEST_TIERS.to_vec(),
            seed: mneme_eval::entry::epistemicbench::scaling::DEFAULT_SEED,
        },
    );
    assert_eq!(
        mneme_eval::entry::epistemicbench::runner::digest_of(&again)?,
        report.spec_digest,
        "the specification digest is deterministic"
    );
    Ok(())
}

#[test]
fn a_single_tampered_metric_or_violation_count_fails_verification() -> Result {
    let report = report()?;
    let mut violation = report.clone();
    let dimension = violation
        .mneme
        .integrity
        .get_mut(1)
        .ok_or("no forgetting dimension")?;
    let count = dimension
        .violations
        .first_mut()
        .ok_or("no violation kind")?;
    count.count = 1;
    assert!(!verify(&violation).is_empty(), "a raised count is refused");
    reseal(&mut violation)?;
    assert!(
        !verify(&violation).is_empty(),
        "a raised count is refused even with a recomputed digest"
    );
    let mut retrieval = report.clone();
    let dimension = retrieval
        .mneme
        .integrity
        .first_mut()
        .ok_or("no dimension")?;
    dimension.retrieval.hits = dimension.retrieval.hits.saturating_sub(1);
    assert!(
        !verify(&retrieval).is_empty(),
        "a lowered hit count is refused"
    );
    let mut latency = report.clone();
    let tier = latency.mneme.scaling.first_mut().ok_or("no tier")?;
    let operation = tier.operations.first_mut().ok_or("no operation")?;
    operation.p50_ns = operation.p50_ns.saturating_add(1);
    assert!(!verify(&latency).is_empty(), "an edited latency is refused");
    let mut digest = report;
    digest.report_digest = digest.spec_digest.clone();
    assert!(
        !verify(&digest).is_empty(),
        "a substituted digest is refused"
    );
    Ok(())
}

#[test]
fn external_comparators_are_reported_unavailable_never_executed() -> Result {
    let report = report()?;
    let names: Vec<&str> = report
        .comparators
        .iter()
        .map(|comparator| comparator.name.as_str())
        .collect();
    assert_eq!(
        names,
        ["Mem0", "Zep/Graphiti", "Letta", "HippoRAG", "PageIndex"]
    );
    for comparator in &report.comparators {
        match &comparator.status {
            mneme_eval::entry::epistemicbench::comparators::ComparatorStatus::Unavailable {
                reason,
            } => assert!(!reason.is_empty(), "{} says why", comparator.name),
            mneme_eval::entry::epistemicbench::comparators::ComparatorStatus::Executed {
                ..
            } => return Err(format!("{} was reported executed", comparator.name).into()),
        }
    }
    let mut fabricated = report;
    let entry = fabricated.comparators.first_mut().ok_or("no comparator")?;
    entry.status = mneme_eval::entry::epistemicbench::comparators::ComparatorStatus::Executed {
        adapter_version: String::new(),
        dataset_digest: String::new(),
        metrics: Vec::new(),
    };
    reseal(&mut fabricated)?;
    assert!(
        !verify(&fabricated).is_empty(),
        "an executed comparator without an adapter, dataset and metrics is refused"
    );
    Ok(())
}

#[test]
fn retrieval_violations_and_costs_are_separate_in_json_and_markdown() -> Result {
    let report = report()?;
    let json = serde_json::to_value(&report)?;
    let dimension = json
        .pointer("/mneme/integrity/0")
        .and_then(serde_json::Value::as_object)
        .ok_or("no dimension object")?;
    for section in ["retrieval", "violations", "cost"] {
        assert!(dimension.contains_key(section), "dimension has {section}");
    }
    let retrieval = dimension
        .get("retrieval")
        .and_then(serde_json::Value::as_object)
        .ok_or("no retrieval object")?;
    let keys: Vec<&str> = retrieval.keys().map(String::as_str).collect();
    assert_eq!(
        keys,
        ["hits", "queries"],
        "retrieval holds no violation or cost"
    );
    assert!(
        json.pointer("/mneme/scaling/0/operations/0/p95_ns")
            .is_some()
    );
    let markdown = mneme_eval::entry::epistemicbench::runner::markdown(&report);
    let headings = [
        "## Executed Mneme runs",
        "### Epistemic violations",
        "### Retrieval metrics",
        "### Cost",
        "### Scaling latency",
        "## External comparators",
    ];
    let mut cursor = 0_usize;
    for heading in headings {
        let found = markdown
            .get(cursor..)
            .and_then(|rest| rest.find(heading))
            .ok_or_else(|| format!("missing or misordered {heading}"))?;
        cursor = cursor.saturating_add(found).saturating_add(heading.len());
    }
    assert!(
        markdown.contains("| Mem0 | unavailable |"),
        "the summary marks the comparator unavailable"
    );
    assert!(
        markdown.contains(&report.report_digest),
        "the summary names the digest"
    );
    Ok(())
}
