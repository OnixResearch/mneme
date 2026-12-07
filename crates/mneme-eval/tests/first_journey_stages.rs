//! First-journey stage profiler: deterministic seeding, measured stages,
//! nearest-rank percentiles, report round trip, and the frozen #169 rule.

use mneme_eval::scaling_stages as stages;

type Result<T = (), E = Box<dyn std::error::Error>> = std::result::Result<T, E>;

fn require(condition: bool, message: &str) -> Result {
    if condition {
        Ok(())
    } else {
        Err(message.into())
    }
}

/// Every note file under `folder`, keyed by its relative path.
fn note_files(folder: &std::path::Path) -> Result<std::collections::BTreeMap<String, Vec<u8>>> {
    let mut files = std::collections::BTreeMap::new();
    let mut pending = vec![folder.to_path_buf()];
    while let Some(directory) = pending.pop() {
        for entry in std::fs::read_dir(&directory)? {
            let entry = entry?;
            let path = entry.path();
            if entry.file_name().to_string_lossy().starts_with('.') {
                continue;
            }
            if entry.file_type()?.is_dir() {
                pending.push(path);
            } else {
                let relative = path.strip_prefix(folder)?.to_string_lossy().into_owned();
                files.insert(relative, std::fs::read(&path)?);
            }
        }
    }
    Ok(files)
}

#[test]
fn seeding_is_deterministic_and_realistic() -> Result {
    let temp = tempfile::tempdir()?;
    let options = |name: &str, seed| stages::SeedOptions {
        vault: temp.path().join(name),
        notes: 20,
        seed,
    };
    let first = stages::seed_vault(&options("first", 7))?;
    let second = stages::seed_vault(&options("second", 7))?;
    let other = stages::seed_vault(&options("other", 8))?;
    let first_files = note_files(&temp.path().join("first"))?;
    require(first_files.len() == 20, "seed wrote 20 note files")?;
    require(
        first_files == note_files(&temp.path().join("second"))?,
        "the same seed writes identical bytes",
    )?;
    require(
        first_files != note_files(&temp.path().join("other"))?,
        "another seed writes other bytes",
    )?;
    require(
        first.notes == 20 && first.history_notes == 20 && second.history_notes == 20,
        "every note of a small vault carries history",
    )?;
    require(
        other.revision != first.revision,
        "seeds commit distinct revisions",
    )?;

    let source = stages::note_source(7, 3, 20, stages::HISTORY_REVISIONS);
    require(
        source.starts_with("---\ntags: [")
            && source.contains("\n# ")
            && source.contains("\n## Revision 3\n")
            && source.contains("[[note-"),
        "a note has front matter, headings, history sections and wiki-links",
    )?;
    let committed = first_files
        .get(&stages::note_path(3))
        .ok_or("note 3 exists")?;
    require(
        committed == source.as_bytes(),
        "history edits leave the last revision on disk",
    )?;
    let refused = stages::seed_vault(&options("first", 7));
    require(refused.is_err(), "seeding refuses a non-empty folder")
}

#[test]
fn measure_reports_every_operation_with_stages() -> Result {
    let temp = tempfile::tempdir()?;
    let vault = temp.path().join("vault");
    stages::seed_vault(&stages::SeedOptions {
        vault: vault.clone(),
        notes: 50,
        seed: 169,
    })?;
    let report = stages::measure_vault(&stages::MeasureOptions {
        vault,
        warmup: 1,
        samples: 3,
    })?;
    require(
        report.notes == 50 && report.samples == 3,
        "report names its tier",
    )?;
    require(
        report.host.engine_rev.len() == 40 && report.host.engine_rev != "unknown",
        "the engine pin is read from the lockfile",
    )?;
    let names: Vec<&str> = report
        .operations
        .iter()
        .map(|operation| operation.operation.as_str())
        .collect();
    require(names == stages::OPERATIONS, "all five operations, in order")?;
    for operation in &report.operations {
        require(operation.calls.len() == 4, "one warmup and three samples")?;
        require(operation.samples_ms.len() == 3, "warmups are excluded")?;
        require(
            operation.p50_ms == stages::nearest_rank(&operation.samples_ms, 500)
                && operation.p95_ms == stages::nearest_rank(&operation.samples_ms, 950),
            "percentiles are nearest-rank over measured samples",
        )?;
        let median = operation.median_call.as_ref().ok_or("a median call")?;
        require(
            Some(median.ms) == operation.p50_ms && !median.stages.is_empty(),
            "the median call carries its stage breakdown",
        )?;
        require(
            median
                .stages
                .iter()
                .all(|stage| stage.calls >= 1 && stage.ms >= 0.0),
            "stages carry call counts and durations",
        )?;
    }
    let builds = |name: &str| {
        report
            .operation(name)
            .and_then(|operation| operation.median_call.as_ref())
            .map(|median| median.snapshot_builds)
    };
    require(
        builds("open_note") == Some(Some(1)),
        "open builds one snapshot",
    )?;
    require(
        builds("refresh") == Some(Some(1)),
        "refresh builds one snapshot",
    )?;
    require(
        builds("history_page") == Some(Some(1)),
        "history builds one snapshot",
    )?;
    require(
        builds("save") == Some(None),
        "save snapshots are unobserved",
    )?;
    let save = report
        .operation("save")
        .and_then(|operation| operation.median_call.as_ref())
        .ok_or("save median")?;
    for expected in [
        "save.document",
        "commit.prepare",
        "commit.manifest",
        "commit.transaction",
        "publication.prepare",
        "publication.replace",
        "save.finish",
    ] {
        require(
            save.stages
                .iter()
                .any(|stage| stage.stage == expected && stage.source == stages::StageSource::Hook),
            expected,
        )?;
    }
    let hook_total: f64 = save.stages.iter().map(|stage| stage.ms).sum();
    require(
        (hook_total - save.ms).abs() < 0.01,
        "hook stages partition the timed save",
    )?;

    let text = serde_json::to_string(&report)?;
    let parsed: stages::MeasureReport = serde_json::from_str(&text)?;
    require(parsed == report, "the report round-trips through JSON")
}

#[test]
fn nearest_rank_percentiles_are_exact() -> Result {
    require(
        stages::nearest_rank(&[], 500).is_none(),
        "no samples, no rank",
    )?;
    require(stages::nearest_rank(&[7.0], 950) == Some(7.0), "one sample")?;
    let unordered = [5.0, 1.0, 4.0, 2.0, 3.0];
    require(
        stages::nearest_rank(&unordered, 500) == Some(3.0),
        "p50 of 5",
    )?;
    require(
        stages::nearest_rank(&unordered, 950) == Some(5.0),
        "p95 of 5",
    )?;
    let four = [4.0, 1.0, 3.0, 2.0];
    require(
        stages::nearest_rank(&four, 500) == Some(2.0),
        "p50 of 4 is rank 2",
    )?;
    let twenty: Vec<f64> = (1..=20).rev().map(f64::from).collect();
    require(
        stages::nearest_rank(&twenty, 500) == Some(10.0),
        "p50 of 20",
    )?;
    require(
        stages::nearest_rank(&twenty, 950) == Some(19.0),
        "p95 of 20",
    )?;
    require(
        stages::nearest_rank(&twenty, 1_000) == Some(20.0),
        "p100 of 20",
    )
}

/// A report of one tier whose operations all have these percentiles.
fn tier(notes: u64, p50: f64, save_p95: f64, load: f64) -> stages::MeasureReport {
    let operations = stages::OPERATIONS
        .iter()
        .map(|name| {
            let p95 = if *name == "save" { save_p95 } else { p50 };
            stages::OperationReport {
                operation: (*name).to_owned(),
                endpoint: (*name).to_owned(),
                samples_ms: vec![p50, p95],
                p50_ms: Some(p50),
                p95_ms: Some(p95),
                admitted_calls: u64::from(load < 4.0) * 2,
                median_call: None,
                calls: [p50, p95]
                    .iter()
                    .zip(0..)
                    .map(|(ms, sample)| stages::CallRecord {
                        sample,
                        warmup: false,
                        ms: *ms,
                        load1: Some(load),
                        stages: Vec::new(),
                        snapshot_builds: None,
                    })
                    .collect(),
            }
        })
        .collect();
    stages::MeasureReport {
        format: stages::REPORT_FORMAT.to_owned(),
        version: stages::REPORT_VERSION,
        notes,
        warmup: 0,
        samples: 2,
        admission_load1: 4.0,
        host: stages::HostMetadata {
            timestamp_unix_s: 0,
            load1: Some(load),
            app_rev: "test".to_owned(),
            app_dirty: Some(false),
            engine_rev: "test".to_owned(),
            filesystem: None,
            platform: "test".to_owned(),
            executable_blake3: String::new(),
            cargo_lock_blake3: String::new(),
        },
        load1_end: Some(load),
        admitted: load < 4.0,
        operations,
        unmeasured: Vec::new(),
        scaling: None,
    }
}

fn failed(verdict: &stages::ScalingVerdict) -> Vec<(String, Option<String>, u64)> {
    verdict
        .outcomes
        .iter()
        .filter(|outcome| outcome.status == stages::RuleStatus::Fail)
        .map(|outcome| {
            (
                outcome.rule.clone(),
                outcome.operation.clone(),
                outcome.notes,
            )
        })
        .collect()
}

#[test]
fn frozen_rule_passes_a_flat_curve() -> Result {
    let rule = stages::FROZEN_RULE;
    let verdict = rule.evaluate(
        &tier(1_000, 20.0, 30.0, 1.0),
        &tier(100_000, 39.0, 49.0, 2.0),
    )?;
    require(
        verdict.passed && failed(&verdict).is_empty(),
        "a flat curve passes",
    )?;
    let ratios = verdict
        .outcomes
        .iter()
        .filter(|outcome| outcome.rule == "p50_ratio" && outcome.status == stages::RuleStatus::Pass)
        .count();
    require(ratios == 5, "every operation's p50 ratio is checked")
}

#[test]
fn frozen_rule_fails_steep_curves_slow_saves_and_loaded_hosts() -> Result {
    let rule = stages::FROZEN_RULE;
    let baseline = tier(1_000, 20.0, 30.0, 1.0);

    let mut steep = tier(100_000, 39.0, 49.0, 2.0);
    let refresh = steep
        .operations
        .iter_mut()
        .find(|operation| operation.operation == "refresh")
        .ok_or("refresh")?;
    refresh.p50_ms = Some(50.0);
    let verdict = rule.evaluate(&baseline, &steep)?;
    require(
        !verdict.passed
            && failed(&verdict)
                == vec![("p50_ratio".to_owned(), Some("refresh".to_owned()), 100_000)],
        "a 2.5x refresh p50 fails only its ratio",
    )?;

    let verdict = rule.evaluate(&baseline, &tier(10_000, 25.0, 60.0, 2.0))?;
    require(
        !verdict.passed
            && failed(&verdict)
                == vec![("save_p95_ms".to_owned(), Some("save".to_owned()), 10_000)],
        "a 60 ms save p95 at 10,000 notes fails",
    )?;
    require(
        verdict
            .outcomes
            .iter()
            .filter(|outcome| outcome.rule == "p50_ratio")
            .all(|outcome| outcome.status == stages::RuleStatus::NotApplicable),
        "the p50 ratio applies only at 100,000 notes",
    )?;

    let verdict = rule.evaluate(&baseline, &tier(100_000, 39.0, 49.0, 4.0))?;
    require(
        !verdict.passed && failed(&verdict) == vec![("admission".to_owned(), None, 100_000)],
        "a call at load 4.0 is not admitted",
    )?;

    let verdict = rule.evaluate(&baseline, &tier(1_000, 20.0, 30.0, 1.0))?;
    require(
        !verdict.passed,
        "no applicable tier threshold is not a pass",
    )?;
    require(
        rule.evaluate(&tier(10_000, 20.0, 30.0, 1.0), &baseline)
            .is_err(),
        "the baseline must be the 1,000-note tier",
    )
}
