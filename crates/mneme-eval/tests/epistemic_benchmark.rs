//! The epistemic benchmark (#181): the five integrity dimensions against real
//! workspaces, small scaling tiers, the roster the verifier enforces, the
//! JSON shape checked before typing, the digest's integrity-versus-
//! authenticity contract, honest comparator availability, tier admission,
//! safe output publication, and the separation of retrieval metrics,
//! controls, epistemic violations and costs.

type Result<T = (), E = Box<dyn std::error::Error>> = std::result::Result<T, E>;
type Report = mneme_eval::entry::epistemicbench::schema::Report;
type Command = mneme_eval::entry::epistemicbench::cli::Command;
type Outcome = mneme_eval::entry::epistemicbench::cli::Outcome;
type Status = mneme_eval::entry::epistemicbench::comparators::ComparatorStatus;
type Diagnostics = mneme_eval::entry::epistemicbench::shape::Diagnostics;

/// The small tiers the tests measure.
const TEST_TIERS: [u64; 2] = [25, 50];

/// One report over [`TEST_TIERS`], produced once and shared by every test.
fn report() -> Result<Report> {
    static REPORT: std::sync::OnceLock<std::result::Result<Report, String>> =
        std::sync::OnceLock::new();
    let produced = REPORT.get_or_init(|| {
        mneme_eval::entry::epistemicbench::runner::run(
            &mneme_eval::entry::epistemicbench::runner::RunOptions {
                tiers: TEST_TIERS.to_vec(),
                seed: mneme_eval::entry::epistemicbench::scaling::DEFAULT_SEED,
            },
        )
        .map_err(|error| error.to_string())
    });
    Ok(produced.clone()?)
}

fn verify(report: &Report) -> Vec<String> {
    let mut diagnostics = Diagnostics::new();
    mneme_eval::entry::epistemicbench::runner::verify(report, &mut diagnostics);
    diagnostics.into_defects()
}

/// Recompute the report digest after an edit, as a forger would.
fn reseal(report: &mut Report) -> Result {
    report.report_digest = mneme_eval::entry::epistemicbench::runner::report_digest(report)?;
    Ok(())
}

/// Verify `report` after resealing it: it must still be refused.
fn refused_after_reseal(mut report: Report) -> Result<Vec<String>> {
    reseal(&mut report)?;
    Ok(verify(&report))
}

fn command(arguments: &[&str]) -> std::result::Result<Command, clap::Error> {
    clap::Parser::try_parse_from(
        std::iter::once("epistemic-benchmark").chain(arguments.iter().copied()),
    )
}

/// Run the `verify` command on report bytes written to a temporary file.
fn verify_execution(
    bytes: &[u8],
    extra: &[&str],
) -> Result<mneme_eval::entry::epistemicbench::cli::Execution> {
    let directory = tempfile::tempdir()?;
    let path = directory.path().join("report.json");
    std::fs::write(&path, bytes)?;
    let path = path.to_str().ok_or("a temporary path is UTF-8")?;
    let mut arguments = vec!["verify", "--report", path];
    arguments.extend_from_slice(extra);
    mneme_eval::entry::epistemicbench::cli::execute(command(&arguments)?)
}

/// The outcome of the `verify` command on report bytes.
fn verify_bytes(bytes: &[u8], extra: &[&str]) -> Result<Outcome> {
    Ok(verify_execution(bytes, extra)?.outcome)
}

/// Recompute the specification digest and then the report digest after an
/// edit to the specification, as a forger would.
fn reseal_spec(report: &mut Report) -> Result {
    report.spec_digest = mneme_eval::entry::epistemicbench::runner::digest_of(&report.spec)?;
    reseal(report)
}

/// Whether any defect mentions `needle`.
fn mentions(defects: &[String], needle: &str) -> bool {
    defects.iter().any(|defect| defect.contains(needle))
}

#[test]
fn every_dimension_meets_its_roster_with_zero_violations() -> Result {
    let report = report()?;
    let rosters = mneme_eval::entry::epistemicbench::roster::DIMENSIONS;
    assert_eq!(report.mneme.integrity.len(), rosters.len());
    for (dimension, roster) in report.mneme.integrity.iter().zip(rosters) {
        assert_eq!(dimension.dimension, roster.name);
        assert_eq!(
            dimension.violation_total, 0,
            "{}: {:?}",
            dimension.dimension, dimension.violations
        );
        assert_eq!(dimension.retrieval.queries, roster.queries);
        assert_eq!(
            dimension.retrieval.hits, roster.queries,
            "{} finds what it should",
            roster.name
        );
        assert_eq!(dimension.controls.checked, roster.controls);
        assert_eq!(
            dimension.controls.passed, roster.controls,
            "{} controls pass",
            roster.name
        );
    }
    assert!(report.passed, "the report passed");
    assert_eq!(verify(&report), Vec::<String>::new());
    Ok(())
}

#[test]
fn the_roster_requires_a_probe_and_a_control_in_every_dimension() {
    for roster in mneme_eval::entry::epistemicbench::roster::DIMENSIONS {
        assert!(roster.queries > 0, "{} probes retrieval", roster.name);
        assert!(roster.controls > 0, "{} has a control", roster.name);
    }
}

#[test]
fn scaling_tiers_time_cold_and_warm_recall_separately() -> Result {
    let report = report()?;
    let notes: Vec<u64> = report.mneme.scaling.iter().map(|tier| tier.notes).collect();
    assert_eq!(notes, TEST_TIERS, "each requested tier ran once, in order");
    for tier in &report.mneme.scaling {
        let operations: Vec<(&str, &str)> = tier
            .operations
            .iter()
            .map(|operation| (operation.operation.as_str(), operation.cache.as_str()))
            .collect();
        assert_eq!(
            operations,
            [
                ("ingest", "none"),
                ("recall_cold", "cold"),
                ("recall_warm", "warm"),
                ("retraction", "none")
            ]
        );
        let samples: Vec<u64> = tier
            .operations
            .iter()
            .map(|operation| operation.samples)
            .collect();
        assert_eq!(samples, [tier.notes, 1, 20, 10]);
        for operation in &tier.operations {
            assert!(
                operation.p99_ns.is_some(),
                "{} has a p99",
                operation.operation
            );
            assert!(
                operation.ops_per_sec.is_some(),
                "{} has a rate",
                operation.operation
            );
        }
        assert_eq!(
            tier.retrieval.hits, tier.retrieval.queries,
            "tier {}",
            tier.notes
        );
        assert!(
            tier.storage_bytes > 0,
            "tier {} measured its storage",
            tier.notes
        );
        assert_eq!(
            tier.violation_total, 0,
            "tier {}: {:?}",
            tier.notes, tier.violations
        );
    }
    Ok(())
}

#[test]
fn a_tier_smaller_than_the_requested_samples_times_every_note() -> Result {
    let tier = mneme_eval::entry::epistemicbench::scaling::run_tier(
        &mneme_eval::entry::epistemicbench::scaling::TierOptions {
            notes: 2,
            seed: 181,
            recall_queries: 20,
            retractions: 10,
        },
    )?;
    let samples: Vec<u64> = tier
        .operations
        .iter()
        .map(|operation| operation.samples)
        .collect();
    assert_eq!(samples, [2, 1, 2, 2], "min(notes, requested) samples");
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
    assert_ne!(
        corpus.manifest_digest(&[25]),
        other.manifest_digest(&[25]),
        "the corpus digest binds the seed"
    );
}

#[test]
fn the_specification_binds_the_harness_and_the_corpus() -> Result {
    let options = mneme_eval::entry::epistemicbench::runner::RunOptions {
        tiers: TEST_TIERS.to_vec(),
        seed: 181,
    };
    let spec = mneme_eval::entry::epistemicbench::runner::spec(&options);
    let is_digest = mneme_eval::entry::epistemicbench::comparators::is_digest;
    assert!(
        is_digest(&spec.harness.source_digest),
        "{}",
        spec.harness.source_digest
    );
    assert!(
        is_digest(&spec.harness.lock_digest),
        "{}",
        spec.harness.lock_digest
    );
    let digest = mneme_eval::entry::epistemicbench::runner::digest_of;
    let mut moved = spec.clone();
    moved.harness.source_digest = format!("blake3:{}", "0".repeat(64));
    assert_ne!(
        digest(&spec)?,
        digest(&moved)?,
        "another harness, another specification"
    );
    assert!(
        spec.unexecuted_axes
            .iter()
            .any(|axis| axis.contains("1000000")),
        "the 1M tier is listed as unexecuted"
    );
    Ok(())
}

#[test]
fn removing_a_dimensions_checks_fails_verification_even_resealed() -> Result {
    let report = report()?;
    let mut emptied = report.clone();
    let dimension = emptied
        .mneme
        .integrity
        .get_mut(1)
        .ok_or("no forgetting dimension")?;
    dimension.violations.clear();
    dimension.operations.clear();
    dimension.violation_total = 0;
    assert!(
        !refused_after_reseal(emptied)?.is_empty(),
        "removed checks are refused"
    );
    let mut dropped = report.clone();
    let dimension = dropped
        .mneme
        .integrity
        .get_mut(2)
        .ok_or("no retraction dimension")?;
    dimension.violations.pop();
    assert!(
        !refused_after_reseal(dropped)?.is_empty(),
        "one removed kind is refused"
    );
    let mut doubled = report.clone();
    let dimension = doubled
        .mneme
        .integrity
        .get_mut(3)
        .ok_or("no bitemporal dimension")?;
    let repeated = dimension.violations.first().cloned().ok_or("no kind")?;
    dimension.violations.push(repeated);
    assert!(
        !refused_after_reseal(doubled)?.is_empty(),
        "a repeated kind is refused"
    );
    let mut missing = report;
    missing.mneme.integrity.pop();
    assert!(
        !refused_after_reseal(missing)?.is_empty(),
        "a removed dimension is refused"
    );
    Ok(())
}

#[test]
fn zeroed_probes_or_controls_fail_verification_even_resealed() -> Result {
    let report = report()?;
    let mut unprobed = report.clone();
    let dimension = unprobed.mneme.integrity.get_mut(0).ok_or("no dimension")?;
    dimension.retrieval.queries = 0;
    dimension.retrieval.hits = 0;
    assert!(
        !refused_after_reseal(unprobed)?.is_empty(),
        "0/0 probes are refused"
    );
    let mut uncontrolled = report;
    let dimension = uncontrolled
        .mneme
        .integrity
        .get_mut(1)
        .ok_or("no dimension")?;
    dimension.controls.checked = 0;
    dimension.controls.passed = 0;
    assert!(
        !refused_after_reseal(uncontrolled)?.is_empty(),
        "0/0 controls are refused"
    );
    Ok(())
}

#[test]
fn removing_a_tiers_operations_or_samples_fails_verification_even_resealed() -> Result {
    let report = report()?;
    let mut untimed = report.clone();
    untimed
        .mneme
        .scaling
        .first_mut()
        .ok_or("no tier")?
        .operations
        .clear();
    assert!(
        !refused_after_reseal(untimed)?.is_empty(),
        "a tier without operations is refused"
    );
    let mut undersampled = report.clone();
    let tier = undersampled.mneme.scaling.first_mut().ok_or("no tier")?;
    let warm = tier.operations.get_mut(2).ok_or("no warm recall")?;
    warm.samples = 1;
    assert!(
        !refused_after_reseal(undersampled)?.is_empty(),
        "too few samples are refused"
    );
    let mut unmeasured = report;
    let tier = unmeasured.mneme.scaling.first_mut().ok_or("no tier")?;
    tier.operations.get_mut(0).ok_or("no ingest")?.p99_ns = None;
    assert!(
        !refused_after_reseal(unmeasured)?.is_empty(),
        "a missing p99 is refused"
    );
    Ok(())
}

#[test]
fn the_cli_refuses_a_resealed_report_missing_checks() -> Result {
    let report = report()?;
    assert_eq!(
        verify_bytes(&serde_json::to_vec(&report)?, &[])?,
        Outcome::Passed
    );
    let mut forged = report;
    let dimension = forged
        .mneme
        .integrity
        .get_mut(4)
        .ok_or("no isolation dimension")?;
    dimension.violations.clear();
    dimension.retrieval.queries = 0;
    dimension.retrieval.hits = 0;
    dimension.violation_total = 0;
    forged
        .mneme
        .scaling
        .last_mut()
        .ok_or("no tier")?
        .operations
        .clear();
    reseal(&mut forged)?;
    assert_eq!(
        verify_bytes(&serde_json::to_vec(&forged)?, &[])?,
        Outcome::Failed
    );
    Ok(())
}

#[test]
fn a_tampered_count_or_latency_fails_verification() -> Result {
    let report = report()?;
    let mut violation = report.clone();
    let dimension = violation
        .mneme
        .integrity
        .get_mut(1)
        .ok_or("no forgetting dimension")?;
    dimension
        .violations
        .first_mut()
        .ok_or("no violation kind")?
        .count = 1;
    assert!(
        !refused_after_reseal(violation)?.is_empty(),
        "a raised count is refused"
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
    let mut latency = report;
    let tier = latency.mneme.scaling.first_mut().ok_or("no tier")?;
    let operation = tier.operations.first_mut().ok_or("no operation")?;
    operation.p95_ns = operation.p95_ns.map(|nanos| nanos.saturating_add(1));
    assert!(!verify(&latency).is_empty(), "an edited latency is refused");
    Ok(())
}

#[test]
fn only_a_trusted_digest_authenticates_a_report() -> Result {
    let report = report()?;
    let trusted = report.report_digest.clone();
    let bytes = serde_json::to_vec(&report)?;
    assert_eq!(
        verify_bytes(&bytes, &["--expected-digest", &trusted])?,
        Outcome::Passed
    );
    let mut resealed = report;
    let tier = resealed.mneme.scaling.first_mut().ok_or("no tier")?;
    let operation = tier.operations.first_mut().ok_or("no operation")?;
    operation.p95_ns = operation.p95_ns.map(|nanos| nanos.saturating_add(1));
    operation.p99_ns = operation.p99_ns.max(operation.p95_ns);
    reseal(&mut resealed)?;
    let forged = serde_json::to_vec(&resealed)?;
    assert_eq!(
        verify_bytes(&forged, &[])?,
        Outcome::Passed,
        "a reseal is self-consistent"
    );
    assert_eq!(
        verify_bytes(&forged, &["--expected-digest", &trusted])?,
        Outcome::Failed,
        "a reseal does not match the published digest"
    );
    Ok(())
}

#[test]
fn json_shape_is_checked_before_typing() -> Result {
    let report = report()?;
    let value = serde_json::to_value(&report)?;
    let mut positional = value.clone();
    let cost = positional
        .pointer_mut("/mneme/scaling/0/cost")
        .ok_or("no tier cost")?;
    let values: Vec<serde_json::Value> = cost
        .as_object()
        .ok_or("cost is an object")?
        .values()
        .cloned()
        .collect();
    *cost = serde_json::Value::Array(values);
    assert_eq!(
        verify_bytes(&serde_json::to_vec(&positional)?, &[])?,
        Outcome::Failed
    );
    let mut absent = value.clone();
    let tier = absent
        .pointer_mut("/mneme/scaling/0")
        .and_then(serde_json::Value::as_object_mut)
        .ok_or("no tier")?;
    tier.insert("load1_centis".to_owned(), serde_json::Value::Null);
    let explicit_null = serde_json::to_vec(&absent)?;
    let read = mneme_eval::entry::epistemicbench::shape::read_report(&explicit_null);
    assert!(read.is_ok(), "an explicit null is a present nullable field");
    let tier = absent
        .pointer_mut("/mneme/scaling/0")
        .and_then(serde_json::Value::as_object_mut)
        .ok_or("no tier")?;
    tier.remove("load1_centis");
    let read = mneme_eval::entry::epistemicbench::shape::read_report(&serde_json::to_vec(&absent)?);
    assert!(read.is_err(), "an absent nullable field is refused");
    Ok(())
}

#[test]
fn key_order_and_whitespace_do_not_change_verification() -> Result {
    let report = report()?;
    let pretty = serde_json::to_vec_pretty(&report)?;
    assert_eq!(verify_bytes(&pretty, &[])?, Outcome::Passed);
    let mut value = serde_json::to_value(&report)?;
    let object = value.as_object_mut().ok_or("a report is an object")?;
    let digest = object.remove("report_digest").ok_or("no digest")?;
    let mut reordered = serde_json::Map::new();
    reordered.insert("report_digest".to_owned(), digest);
    reordered.extend(std::mem::take(object));
    let bytes = serde_json::to_vec(&serde_json::Value::Object(reordered))?;
    assert_eq!(verify_bytes(&bytes, &[])?, Outcome::Passed);
    Ok(())
}

#[test]
fn a_wide_or_defect_heavy_report_is_refused_within_the_diagnostic_budget() -> Result {
    let value = serde_json::to_value(report()?)?;
    let mut wide = value.clone();
    let comparators = wide
        .pointer_mut("/comparators")
        .and_then(serde_json::Value::as_array_mut)
        .ok_or("no comparators")?;
    let first = comparators.first().cloned().ok_or("no comparator")?;
    comparators.resize(1_000, first);
    let refused = verify_execution(&serde_json::to_vec(&wide)?, &[])?;
    assert_eq!(refused.outcome, Outcome::Failed);
    assert_eq!(refused.stderr.lines().count(), 1, "{}", refused.stderr);
    assert!(
        refused
            .stderr
            .contains("$.comparators holds more than 64 items")
    );
    let mut noisy = value;
    let root = noisy.as_object_mut().ok_or("a report is an object")?;
    for field in 0..40 {
        // Each name decodes to at most 4,096 bytes, so the raw scan admits
        // it and the shape check reports it; its escaped rendering is cut.
        root.insert(
            format!("{field}{}", "\n".repeat(4_000)),
            serde_json::Value::Null,
        );
    }
    let refused = verify_execution(&serde_json::to_vec(&noisy)?, &[])?;
    let lines: Vec<&str> = refused.stderr.lines().collect();
    assert_eq!(
        lines.len(),
        33,
        "32 defects and the line saying more were found"
    );
    let longest = lines.iter().map(|line| line.len()).max().unwrap_or(0);
    assert!(longest < 1_024, "a defect line holds {longest} bytes");
    assert!(
        refused.stderr.len() < 32 * 1_024,
        "{} bytes",
        refused.stderr.len()
    );
    Ok(())
}

/// A shape-valid report holding more typed defects than the diagnostic
/// budget, its dimensions each labelled with 4,096 bytes.
fn defect_heavy_report() -> Result<serde_json::Value> {
    let mut value = serde_json::to_value(report()?)?;
    let label = serde_json::Value::String("d".repeat(4_096));
    let integrity = value
        .pointer_mut("/mneme/integrity")
        .and_then(serde_json::Value::as_array_mut)
        .ok_or("no dimensions")?;
    for dimension in integrity {
        *dimension.pointer_mut("/dimension").ok_or("no label")? = label.clone();
    }
    let scaling = value
        .pointer_mut("/mneme/scaling")
        .and_then(serde_json::Value::as_array_mut)
        .ok_or("no tiers")?;
    let mut tier = scaling.first().cloned().ok_or("no tier")?;
    *tier.pointer_mut("/storage_bytes").ok_or("no storage")? = serde_json::Value::from(0);
    scaling.resize(64, tier);
    Ok(value)
}

#[test]
fn typed_defects_and_their_path_prefix_stay_within_the_line_budget() -> Result {
    let value = defect_heavy_report()?;
    let typed: Report = serde_json::from_value(value.clone())?;
    let mut diagnostics = Diagnostics::new();
    mneme_eval::entry::epistemicbench::runner::verify(&typed, &mut diagnostics);
    assert!(diagnostics.reported() > 64, "{}", diagnostics.reported());
    let defects = diagnostics.into_defects();
    assert_eq!(defects.len(), 33, "32 defects and the overflow line");
    assert!(defects.iter().all(|defect| defect.len() <= 512));
    let directory = tempfile::tempdir()?;
    let nested = directory.path().join("p".repeat(200)).join("q".repeat(200));
    std::fs::create_dir_all(&nested)?;
    let path = nested.join("report\n.json");
    std::fs::write(&path, serde_json::to_vec(&value)?)?;
    let path = path.to_str().ok_or("a temporary path is UTF-8")?;
    let execution =
        mneme_eval::entry::epistemicbench::cli::execute(command(&["verify", "--report", path])?)?;
    assert_eq!(execution.outcome, Outcome::Failed);
    let lines: Vec<&str> = execution.stderr.lines().collect();
    assert_eq!(lines.len(), 33, "{}", execution.stderr);
    for line in &lines {
        assert!(line.len() <= 512, "a line of {} bytes", line.len());
        assert!(line.starts_with("epistemic-benchmark: "), "{line}");
    }
    let last = lines.last().copied().unwrap_or_default();
    assert!(
        last.contains("the check stopped after reporting 32 defects"),
        "{last}"
    );
    Ok(())
}

#[test]
fn comparators_are_unavailable_and_an_unpinned_execution_is_refused() -> Result {
    let report = report()?;
    let names: Vec<&str> = report
        .comparators
        .iter()
        .map(|comparator| comparator.name.as_str())
        .collect();
    assert_eq!(
        names,
        [
            "Mem0",
            "Zep/Graphiti",
            "Letta",
            "HippoRAG",
            "PageIndex",
            "BM25+vector baseline"
        ]
    );
    for comparator in &report.comparators {
        let is_unavailable =
            matches!(&comparator.status, Status::Unavailable { reason } if !reason.is_empty());
        assert!(
            is_unavailable,
            "{} is unavailable with a reason",
            comparator.name
        );
    }
    let descriptor = mneme_eval::entry::epistemicbench::comparators::DESCRIPTORS[0];
    let mut entry = report.comparators.first().cloned().ok_or("no comparator")?;
    entry.status = executed(|_status| ())?;
    let mut diagnostics = Diagnostics::new();
    let is_refused = mneme_eval::entry::epistemicbench::comparators::defect(
        &entry,
        &descriptor,
        &mut diagnostics,
    );
    assert!(!is_refused, "{:?}", diagnostics.into_defects());
    let mut placeholder = report;
    let first = placeholder.comparators.first_mut().ok_or("no comparator")?;
    first.status = Status::Executed {
        adapter_version: "?".to_owned(),
        runtime_version: "?".to_owned(),
        dataset_digest: "?".to_owned(),
        metrics: vec![
            mneme_eval::entry::epistemicbench::comparators::ComparatorMetric {
                name: String::new(),
                unit: String::new(),
                value: 1,
            },
        ],
        receipt_digest: "?".to_owned(),
    };
    assert!(
        !refused_after_reseal(placeholder)?.is_empty(),
        "placeholders are refused"
    );
    Ok(())
}

#[test]
fn tier_admission_refuses_zero_overflow_empty_and_duplicates() -> Result {
    assert!(
        command(&["run", "--tiers", "0"]).is_err(),
        "tier 0 is refused"
    );
    assert!(
        command(&["run", "--tiers", "18446744073709551616"]).is_err(),
        "an overflowing tier is refused"
    );
    assert!(
        command(&["run", "--tiers", "100001"]).is_err(),
        "a tier above the ceiling is refused"
    );
    let duplicated = command(&["run", "--tiers", "5,5"])?;
    assert!(
        mneme_eval::entry::epistemicbench::cli::execute(duplicated).is_err(),
        "duplicates are refused"
    );
    for tiers in [vec![], vec![0], vec![u64::MAX]] {
        let options = mneme_eval::entry::epistemicbench::runner::RunOptions { tiers, seed: 181 };
        assert!(mneme_eval::entry::epistemicbench::runner::run(&options).is_err());
    }
    Ok(())
}

#[test]
fn colliding_outputs_are_refused_before_running() -> Result {
    let directory = tempfile::tempdir()?;
    let same = directory.path().join("out.json");
    let same = same.to_str().ok_or("UTF-8 path")?;
    let aliased = format!("{}/./out.json", directory.path().display());
    let parsed = command(&[
        "run",
        "--tiers",
        "1",
        "--json",
        same,
        "--markdown",
        &aliased,
    ])?;
    assert!(mneme_eval::entry::epistemicbench::cli::execute(parsed).is_err());
    assert!(!std::path::Path::new(same).exists(), "nothing was written");
    Ok(())
}

#[test]
fn a_symlinked_output_is_refused_and_overwrite_replaces_the_link_only() -> Result {
    let directory = tempfile::tempdir()?;
    let target = directory.path().join("target.txt");
    std::fs::write(&target, "keep")?;
    let link = directory.path().join("report.json");
    std::os::unix::fs::symlink(&target, &link)?;
    let link_text = link.to_str().ok_or("UTF-8 path")?;
    let markdown = directory.path().join("report.md");
    let markdown = markdown.to_str().ok_or("UTF-8 path")?;
    let refused = command(&[
        "run",
        "--tiers",
        "1",
        "--json",
        link_text,
        "--markdown",
        markdown,
    ])?;
    assert!(mneme_eval::entry::epistemicbench::cli::execute(refused).is_err());
    let replaced = command(&[
        "run",
        "--tiers",
        "1",
        "--json",
        link_text,
        "--markdown",
        markdown,
        "--overwrite",
    ])?;
    let execution = mneme_eval::entry::epistemicbench::cli::execute(replaced)?;
    assert_eq!(execution.outcome, Outcome::Passed);
    assert_eq!(
        std::fs::read_to_string(&target)?,
        "keep",
        "the link target is untouched"
    );
    assert!(
        !std::fs::symlink_metadata(&link)?.file_type().is_symlink(),
        "the link was replaced"
    );
    let read = mneme_eval::entry::epistemicbench::shape::read_report(&std::fs::read(&link)?);
    assert!(read.is_ok(), "the JSON report is at its destination");
    Ok(())
}

#[test]
fn retrieval_controls_violations_and_costs_are_separate() -> Result {
    let report = report()?;
    let json = serde_json::to_value(&report)?;
    let dimension = json
        .pointer("/mneme/integrity/0")
        .and_then(serde_json::Value::as_object)
        .ok_or("no dimension object")?;
    for section in ["retrieval", "controls", "violations", "cost"] {
        assert!(dimension.contains_key(section), "dimension has {section}");
    }
    let markdown = mneme_eval::entry::epistemicbench::summary::markdown(&report);
    let headings = [
        "## Not executed by this run",
        "## Executed Mneme runs",
        "### Epistemic violations",
        "### Retrieval metrics and controls",
        "### Cost",
        "### Scaling latency",
        "## External comparators and baselines",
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
        "the summary marks Mem0 unavailable"
    );
    assert!(
        markdown.contains(&report.report_digest),
        "the summary names the digest"
    );
    Ok(())
}

/// One registered comparator metric.
fn recall_at_10() -> mneme_eval::entry::epistemicbench::comparators::ComparatorMetric {
    mneme_eval::entry::epistemicbench::comparators::ComparatorMetric {
        name: "recall_at_10".to_owned(),
        unit: "per_mille".to_owned(),
        value: 700,
    }
}

/// A Mem0 execution with exact pins, a dataset digest, one registered metric
/// and the receipt digest that binds them, after `edit`. The receipt is
/// recomputed after the edit, so only the edited field can be at fault.
fn executed(edit: impl FnOnce(&mut Status)) -> Result<Status> {
    let mut status = Status::Executed {
        adapter_version: "mem0-adapter@1.2.3".to_owned(),
        runtime_version: "mem0@0.1.29".to_owned(),
        dataset_digest: format!("sha256:{}", "a".repeat(64)),
        metrics: vec![recall_at_10()],
        receipt_digest: String::new(),
    };
    edit(&mut status);
    let bound = mneme_eval::entry::epistemicbench::comparators::receipt_digest("Mem0", &status)
        .ok_or("an executed status has a receipt")?;
    if let Status::Executed { receipt_digest, .. } = &mut status {
        *receipt_digest = bound;
    }
    Ok(status)
}

/// The report with Mem0 executed as `status`, Mem0 dropped from the
/// unexecuted-comparator axis, and both digests recomputed.
fn with_mem0_executed(status: Status) -> Result<Report> {
    let mut report = report()?;
    report
        .comparators
        .first_mut()
        .ok_or("no comparator")?
        .status = status;
    for axis in &mut report.spec.unexecuted_axes {
        *axis = axis.replace(": Mem0, ", ": ");
    }
    reseal_spec(&mut report)?;
    Ok(report)
}

#[test]
fn a_bound_executed_comparator_verifies() -> Result {
    let report = with_mem0_executed(executed(|_status| ())?)?;
    assert_eq!(verify(&report), Vec::<String>::new());
    Ok(())
}

#[test]
fn version_ranges_and_moving_labels_are_not_executed_pins() -> Result {
    for (adapter, runtime) in [
        ("mem0-adapter@^1.2.3", "mem0@0.1.29"),
        ("mem0-adapter@>=1.2", "mem0@0.1.29"),
        ("mem0-adapter@~1.2.3", "mem0@0.1.29"),
        ("mem0-adapter@1.2.3", "mem0@latest"),
        ("mem0-adapter@1.2.3", "mem0@main"),
    ] {
        let status = executed(|status| {
            if let Status::Executed {
                adapter_version,
                runtime_version,
                ..
            } = status
            {
                *adapter_version = adapter.to_owned();
                *runtime_version = runtime.to_owned();
            }
        })?;
        let defects = verify(&with_mem0_executed(status)?);
        assert!(
            mentions(&defects, "immutable"),
            "{adapter} {runtime}: {defects:?}"
        );
    }
    Ok(())
}

#[test]
fn whitespace_or_unregistered_metric_names_and_units_are_refused() -> Result {
    for (name, unit) in [
        (" ", "per_mille"),
        ("recall_at_10", " "),
        ("recall_at_10", "furlongs"),
    ] {
        let status = executed(|status| {
            if let Status::Executed { metrics, .. } = status {
                for metric in metrics.iter_mut() {
                    metric.name = name.to_owned();
                    metric.unit = unit.to_owned();
                }
            }
        })?;
        let defects = verify(&with_mem0_executed(status)?);
        assert!(
            mentions(&defects, "metric"),
            "{name:?} {unit:?}: {defects:?}"
        );
    }
    Ok(())
}

#[test]
fn a_receipt_that_does_not_bind_the_run_is_refused() -> Result {
    let mut report = with_mem0_executed(executed(|_status| ())?)?;
    let digest = report.report_digest.clone();
    if let Some(Status::Executed { receipt_digest, .. }) = report
        .comparators
        .first_mut()
        .map(|comparator| &mut comparator.status)
    {
        *receipt_digest = digest;
    }
    let defects = refused_after_reseal(report)?;
    assert!(mentions(&defects, "receipt"), "{defects:?}");
    Ok(())
}

#[test]
fn an_executed_comparator_listed_as_unexecuted_is_refused() -> Result {
    let mut report = report()?;
    report
        .comparators
        .first_mut()
        .ok_or("no comparator")?
        .status = executed(|_status| ())?;
    let defects = refused_after_reseal(report)?;
    assert!(
        mentions(&defects, "listed among the unexecuted axes"),
        "{defects:?}"
    );
    Ok(())
}

#[test]
fn an_empty_crate_version_or_unknown_engine_revision_is_refused() -> Result {
    let mut versionless = report()?;
    versionless.spec.harness.crate_version = String::new();
    reseal_spec(&mut versionless)?;
    assert!(
        mentions(&verify(&versionless), "SemVer"),
        "an empty crate version"
    );
    let mut unknown = report()?;
    unknown.spec.engine = "?".to_owned();
    reseal_spec(&mut unknown)?;
    assert!(
        mentions(&verify(&unknown), "engine commit"),
        "an unknown engine"
    );
    Ok(())
}

#[test]
fn a_single_sample_with_unequal_percentiles_or_rate_is_refused() -> Result {
    let mut spread = report()?;
    let tier = spread.mneme.scaling.first_mut().ok_or("no tier")?;
    let cold = tier.operations.get_mut(1).ok_or("no cold recall")?;
    assert_eq!(cold.samples, 1, "cold recall is timed once");
    cold.p99_ns = cold.p95_ns.map(|nanos| nanos.saturating_add(1));
    assert!(
        mentions(&refused_after_reseal(spread)?, "nearest ranks coincide"),
        "p99 above p95"
    );
    let mut rated = report()?;
    let tier = rated.mneme.scaling.first_mut().ok_or("no tier")?;
    let cold = tier.operations.get_mut(1).ok_or("no cold recall")?;
    cold.ops_per_sec = cold.ops_per_sec.map(|rate| rate.saturating_add(1));
    assert!(
        mentions(
            &refused_after_reseal(rated)?,
            "has a rate (or none) no samples"
        ),
        "a rate one sample cannot give"
    );
    Ok(())
}

#[test]
fn missed_exact_set_probes_without_violations_are_refused() -> Result {
    let mut report = report()?;
    let bitemporal = report
        .mneme
        .integrity
        .get_mut(3)
        .ok_or("no bitemporal dimension")?;
    assert_eq!(bitemporal.dimension, "bitemporal_revision");
    bitemporal.retrieval.hits = 0;
    let defects = refused_after_reseal(report)?;
    assert!(mentions(&defects, "exact-set probes"), "{defects:?}");
    Ok(())
}

#[test]
fn coinciding_nearest_ranks_with_unequal_percentiles_are_refused() -> Result {
    let mut report = report()?;
    let tier = report.mneme.scaling.first_mut().ok_or("no tier")?;
    let retraction = tier.operations.get_mut(3).ok_or("no retraction")?;
    assert_eq!(
        retraction.samples, 10,
        "p95 and p99 both select the tenth sample"
    );
    retraction.p99_ns = retraction.p95_ns.map(|nanos| nanos.saturating_add(1));
    let defects = refused_after_reseal(report)?;
    assert!(mentions(&defects, "nearest ranks coincide"), "{defects:?}");
    Ok(())
}

#[test]
fn a_leading_zero_numeric_pre_release_crate_version_is_refused() -> Result {
    let mut report = report()?;
    report.spec.harness.crate_version = "1.2.3-01".to_owned();
    reseal_spec(&mut report)?;
    let defects = verify(&report);
    assert!(mentions(&defects, "SemVer"), "{defects:?}");
    Ok(())
}

#[test]
fn an_empty_identifier_in_a_comparator_pin_is_refused() -> Result {
    let status = executed(|status| {
        if let Status::Executed {
            adapter_version, ..
        } = status
        {
            *adapter_version = "mem0-adapter@1.2.3-alpha..1".to_owned();
        }
    })?;
    let defects = verify(&with_mem0_executed(status)?);
    assert!(mentions(&defects, "immutable"), "{defects:?}");
    Ok(())
}

#[test]
fn a_sha256_harness_lock_digest_is_refused() -> Result {
    let mut report = report()?;
    report.spec.harness.lock_digest = format!("sha256:{}", "a".repeat(64));
    reseal_spec(&mut report)?;
    let defects = verify(&report);
    assert!(mentions(&defects, "blake3: lockfile digest"), "{defects:?}");
    Ok(())
}

#[test]
fn an_executed_comparator_with_an_empty_name_is_refused_without_panicking() -> Result {
    let mut report = with_mem0_executed(executed(|_status| ())?)?;
    report.comparators.first_mut().ok_or("no comparator")?.name = String::new();
    let defects = refused_after_reseal(report)?;
    assert!(
        mentions(&defects, "expected comparator Mem0"),
        "{defects:?}"
    );
    Ok(())
}

#[test]
fn a_report_larger_than_the_input_limit_is_refused_unread() -> Result {
    let oversized = vec![b' '; 16 * 1024 * 1024 + 1];
    let execution = verify_execution(&oversized, &[])?;
    assert_eq!(execution.outcome, Outcome::Failed);
    assert!(
        execution.stderr.contains("larger than"),
        "{}",
        execution.stderr
    );
    Ok(())
}

/// Report bytes holding a forged `format` member before the genuine one.
fn with_leading_format(report: &Report) -> Result<Vec<u8>> {
    let json = serde_json::to_string(report)?;
    let rest = json.strip_prefix('{').ok_or("a report is an object")?;
    Ok(format!("{{\"format\":\"mneme.forged-report\",{rest}").into_bytes())
}

#[test]
fn a_repeated_member_is_refused_before_the_trusted_digest_is_checked() -> Result {
    let report = report()?;
    let trusted = report.report_digest.clone();
    let forged = with_leading_format(&report)?;
    let read = mneme_eval::entry::epistemicbench::shape::read_report(&forged);
    assert!(read.is_err(), "a repeated member is refused");
    assert_eq!(
        verify_bytes(&forged, &["--expected-digest", &trusted])?,
        Outcome::Failed
    );
    Ok(())
}

#[test]
fn an_unknown_key_with_a_newline_is_one_escaped_defect_line() -> Result {
    let mut value = serde_json::to_value(report()?)?;
    let object = value.as_object_mut().ok_or("a report is an object")?;
    object.insert("injected\nline".to_owned(), serde_json::Value::Null);
    let execution = verify_execution(&serde_json::to_vec(&value)?, &[])?;
    assert_eq!(execution.outcome, Outcome::Failed);
    assert!(
        execution
            .stderr
            .lines()
            .all(|line| line.starts_with("epistemic-benchmark: ")),
        "{}",
        execution.stderr
    );
    assert!(
        execution.stderr.contains("injected\\nline"),
        "{}",
        execution.stderr
    );
    Ok(())
}

#[test]
fn an_output_under_the_other_outputs_directory_link_is_refused() -> Result {
    let directory = tempfile::tempdir()?;
    let real = directory.path().join("real");
    std::fs::create_dir(&real)?;
    let link = directory.path().join("link");
    std::os::unix::fs::symlink(&real, &link)?;
    let under = link.join("report.md");
    let parsed = command(&[
        "run",
        "--tiers",
        "1",
        "--json",
        link.to_str().ok_or("UTF-8 path")?,
        "--markdown",
        under.to_str().ok_or("UTF-8 path")?,
        "--overwrite",
    ])?;
    assert!(mneme_eval::entry::epistemicbench::cli::execute(parsed).is_err());
    assert!(
        std::fs::symlink_metadata(&link)?.file_type().is_symlink(),
        "the link was not replaced"
    );
    assert!(!real.join("report.md").exists(), "nothing was written");
    Ok(())
}

#[test]
fn pageindex_treenav_comparator_adapter_produces_verified_receipt_and_verifies_in_report() -> Result
{
    let docs = vec![
        mneme_eval::entry::epistemicbench::comparators::TreeNavDocument {
            title: "Architecture".to_owned(),
            source: concat!(
                "# Storage Engine\n\nOverview.\n\n",
                "## History Tree\n\nRFC 6962 append-only consistency proofs.\n\n",
                "## Recall\n\nBM25F and catalytic reranking.\n"
            )
            .to_owned(),
            format: mneme_recall::treenav::OutlineFormat::Markdown,
        },
    ];
    let probes = vec![
        mneme_eval::entry::epistemicbench::comparators::TreeNavProbe {
            query: "append only consistency proofs".to_owned(),
            expected_section_title: "History Tree".to_owned(),
        },
        mneme_eval::entry::epistemicbench::comparators::TreeNavProbe {
            query: "catalytic reranking".to_owned(),
            expected_section_title: "Recall".to_owned(),
        },
    ];

    let adapter =
        mneme_eval::entry::epistemicbench::comparators::PageIndexTreeNavAdapter::with_defaults();
    let executed = adapter.evaluate(&docs, &probes)?;
    assert_eq!(executed.name, "PageIndex");
    let Status::Executed {
        adapter_version,
        runtime_version,
        dataset_digest,
        metrics,
        receipt_digest,
    } = &executed.status
    else {
        return Err("expected PageIndexTreeNavAdapter to emit Executed status".into());
    };
    assert!(adapter_version.starts_with("mneme-pageindex-treenav@"));
    assert!(runtime_version.starts_with("mneme-recall-treenav@"));
    assert!(mneme_eval::entry::epistemicbench::comparators::is_digest(
        dataset_digest
    ));
    assert!(mneme_eval::entry::epistemicbench::comparators::is_digest(
        receipt_digest
    ));
    assert!(
        metrics
            .iter()
            .any(|metric| metric.name == "recall_at_k" && metric.value == 1_000),
        "expected 100% recall across probes: {metrics:?}"
    );

    let descriptor =
        mneme_eval::entry::epistemicbench::comparators::PageIndexTreeNavAdapter::descriptor();
    let mut diagnostics = Diagnostics::new();
    let is_refused = mneme_eval::entry::epistemicbench::comparators::defect(
        &executed,
        &descriptor,
        &mut diagnostics,
    );
    assert!(!is_refused, "{:?}", diagnostics.into_defects());

    // Plug into a full report and verify zero defects under runner::verify.
    let mut full = report()?;
    let slot = full
        .comparators
        .get_mut(mneme_eval::entry::epistemicbench::comparators::PAGEINDEX_DESCRIPTOR_INDEX)
        .ok_or("missing PageIndex slot")?;
    *slot = executed;
    for axis in &mut full.spec.unexecuted_axes {
        *axis = axis.replace(", PageIndex,", ",");
    }
    reseal_spec(&mut full)?;
    assert_eq!(verify(&full), Vec::<String>::new());
    Ok(())
}
