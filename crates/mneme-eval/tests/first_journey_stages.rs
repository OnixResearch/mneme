//! First-journey stage profiler: deterministic seeding and its binding,
//! measured calls and diagnostics, exact nearest-rank percentiles, raw-call
//! validation, and the one combined #169 gate over three tiers.

use mneme_eval::scaling_stages;

type Result<T = (), E = Box<dyn std::error::Error>> = std::result::Result<T, E>;

fn require(condition: bool, message: &str) -> Result {
    if condition {
        Ok(())
    } else {
        Err(message.into())
    }
}

fn executable() -> Result<std::path::PathBuf> {
    Ok(std::env::current_exe()?)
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
fn seeding_is_deterministic_and_binds_the_vault() -> Result {
    let temp = tempfile::tempdir()?;
    let options = |name: &str, seed| -> Result<scaling_stages::SeedOptions> {
        Ok(scaling_stages::SeedOptions {
            vault: temp.path().join(name),
            notes: 20,
            seed,
            executable: executable()?,
        })
    };
    let first = scaling_stages::seed_vault(&options("first", 7)?)?;
    let second = scaling_stages::seed_vault(&options("second", 7)?)?;
    let other = scaling_stages::seed_vault(&options("other", 8)?)?;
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
        first.binding.note_count == 20 && first.binding.history_notes == 20,
        "every note of a small vault carries history",
    )?;
    require(
        other.binding.vault_starting_revision != first.binding.vault_starting_revision,
        "seeds commit distinct revisions",
    )?;

    let path = scaling_stages::seed_binding_path(&temp.path().join("first"))?;
    require(
        path == temp.path().join("first.first-journey-seed.json"),
        "the binding sits beside the vault",
    )?;
    let bytes = std::fs::read(&path)?;
    let binding: scaling_stages::SeedBinding = serde_json::from_slice(&bytes)?;
    require(
        binding == first.binding
            && binding.canonical_bytes()? == bytes
            && first.binding_sha256 == binding.sha256()?,
        "the receipt's binding is the canonical file beside the vault",
    )?;
    require(
        binding.generator_seed == 7
            && binding.schema_version == scaling_stages::SEED_SCHEMA_VERSION
            && binding.vault_starting_revision
                == scaling_stages::committed_revision(&temp.path().join("first"))?,
        "the binding names the generator and the vault's committed revision",
    )?;
    require(
        second.binding.generator_seed == first.binding.generator_seed,
        "the same seed binds the same generator",
    )?;

    let source = scaling_stages::note_source(7, 3, 20, scaling_stages::HISTORY_REVISIONS);
    require(
        source.starts_with("---\ntags: [")
            && source.contains("\n# ")
            && source.contains("\n## Revision 3\n")
            && source.contains("[[note-"),
        "a note has front matter, headings, history sections and wiki-links",
    )?;
    let committed = first_files
        .get(&scaling_stages::note_path(3))
        .ok_or("note 3 exists")?;
    require(
        committed == source.as_bytes(),
        "history edits leave the last revision on disk",
    )?;
    let refused = scaling_stages::seed_vault(&options("first", 7)?);
    require(refused.is_err(), "seeding refuses an already seeded folder")
}

#[test]
fn measure_times_real_calls_and_refuses_a_measured_vault() -> Result {
    let temp = tempfile::tempdir()?;
    let vault = temp.path().join("vault");
    let seed = scaling_stages::seed_vault(&scaling_stages::SeedOptions {
        vault: vault.clone(),
        notes: 50,
        seed: 169,
        executable: executable()?,
    })?;
    let options = |warmup, samples| -> Result<scaling_stages::MeasureOptions> {
        Ok(scaling_stages::MeasureOptions {
            vault: vault.clone(),
            warmup,
            samples,
            executable: executable()?,
        })
    };

    let error = scaling_stages::measure_vault(&options(1, 50)?)
        .err()
        .ok_or("51 calls over 50 history notes are refused")?;
    require(
        error.to_string().contains("51 target notes"),
        "the call count is checked against the history set",
    )?;
    require(
        scaling_stages::committed_revision(&vault)? == seed.binding.vault_starting_revision,
        "a refused call count edits nothing",
    )?;

    let report = scaling_stages::measure_vault(&options(1, 3)?)?;
    require(
        report.notes == 50 && report.samples == 3 && report.warmup == 1,
        "report names its tier and protocol",
    )?;
    require(
        report.seed == seed.binding && report.seed_binding_sha256 == seed.binding_sha256,
        "the report records the verified seed binding and its digest",
    )?;
    let build = &report.host.build;
    require(
        build.compiled_engine_rev.len() == 40
            && build.executable_sha256.len() == 64
            && !build.build_source_rev.is_empty(),
        "the build identity is recorded",
    )?;
    let names: Vec<&str> = report
        .operations
        .iter()
        .map(|operation| operation.operation.as_str())
        .collect();
    require(
        names == scaling_stages::OPERATIONS,
        "all five operations, in order",
    )?;
    for operation in &report.operations {
        require(operation.calls.len() == 4, "one warmup and three samples")?;
        let measured: Vec<u64> = operation
            .calls
            .iter()
            .filter(|call| !call.warmup)
            .map(|call| call.elapsed_ns)
            .collect();
        require(
            Some(operation.p50_ns) == scaling_stages::nearest_rank(&measured, 500)
                && Some(operation.p95_ns) == scaling_stages::nearest_rank(&measured, 950),
            "percentiles are nearest-rank over measured calls",
        )?;
        require(
            operation.calls.iter().all(|call| {
                call.snapshot_builds == scaling_stages::SnapshotCount::UnknownPendingEngineHook
            }),
            "snapshot builds inside timed calls are unknown, never zero",
        )?;
        let diagnostic = operation.diagnostic.as_ref().ok_or("a diagnostic")?;
        require(
            diagnostic.sample == operation.median_sample
                && !diagnostic.stages.is_empty()
                && !diagnostic.omissions.is_empty(),
            "the median call has a labelled stage diagnostic",
        )?;
    }
    let reads = |name: &str| {
        report
            .operation(name)
            .and_then(|operation| operation.diagnostic.as_ref())
            .map(|diagnostic| diagnostic.replayed_snapshot_reads)
    };
    require(
        reads("startup_recovery") == Some(Some(1)),
        "startup recovery of a nonempty vault reads a full snapshot",
    )?;
    for name in ["open_note", "refresh", "history_page"] {
        require(reads(name) == Some(Some(1)), name)?;
    }
    require(
        reads("save") == Some(None),
        "the save diagnostic does not count snapshots",
    )?;
    let save = report
        .operation("save")
        .and_then(|operation| operation.diagnostic.as_ref())
        .ok_or("save diagnostic")?;
    require(
        save.method == scaling_stages::DiagnosticMethod::HookedSave,
        "the save diagnostic is a hooked save",
    )?;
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
            save.stages.iter().any(|stage| {
                stage.stage == expected && stage.source == scaling_stages::StageSource::Hook
            }),
            expected,
        )?;
    }
    let hook_total: u64 = save.stages.iter().map(|stage| stage.elapsed_ns).sum();
    require(
        hook_total == save.elapsed_ns,
        "hook stages partition the hooked save exactly",
    )?;

    let text = serde_json::to_string(&report)?;
    let parsed: scaling_stages::MeasureReport = serde_json::from_str(&text)?;
    require(parsed == report, "the report round-trips through JSON")?;
    require(
        scaling_stages::FROZEN_RULE.validate(&report, 50).is_ok(),
        "a measured report validates against its own calls",
    )?;

    let again = scaling_stages::measure_vault(&options(1, 3)?)
        .err()
        .ok_or("a measured vault is refused")?;
    require(
        again.to_string().contains("changed after seeding"),
        "the refusal names the changed revision",
    )
}

#[test]
fn nearest_rank_percentiles_are_exact() -> Result {
    require(
        scaling_stages::nearest_rank(&[], 500).is_none(),
        "no samples, no rank",
    )?;
    require(
        scaling_stages::nearest_rank(&[7], 950) == Some(7),
        "one sample",
    )?;
    let unordered = [5, 1, 4, 2, 3];
    require(
        scaling_stages::nearest_rank(&unordered, 500) == Some(3),
        "p50 of 5",
    )?;
    require(
        scaling_stages::nearest_rank(&unordered, 950) == Some(5),
        "p95 of 5",
    )?;
    require(
        scaling_stages::nearest_rank(&[4, 1, 3, 2], 500) == Some(2),
        "p50 of 4 is rank 2",
    )?;
    let twenty: Vec<u64> = (1..=20).rev().collect();
    require(
        scaling_stages::nearest_rank(&twenty, 500) == Some(10),
        "p50 of 20",
    )?;
    require(
        scaling_stages::nearest_rank(&twenty, 950) == Some(19),
        "p95 of 20",
    )?;
    require(
        scaling_stages::nearest_rank(&twenty, 1_000) == Some(20),
        "p100 of 20",
    )
}

#[test]
fn targets_use_a_coprime_stride() -> Result {
    // 794 history notes share the factor 397 with the default stride.
    require(
        scaling_stages::history_notes(794) == 794,
        "794 notes, 794 members",
    )?;
    require(
        scaling_stages::target_stride(794) == 399,
        "the stride skips 397 and 398",
    )?;
    let targets = scaling_stages::target_indices(794, 794)?;
    let distinct: std::collections::BTreeSet<u64> = targets.iter().copied().collect();
    require(distinct.len() == 794, "every member is targeted once")?;
    require(
        scaling_stages::target_indices(794, 795).is_err(),
        "more targets than members is refused",
    )?;
    require(
        scaling_stages::parse_load_centis("3.999") == Some(399)
            && scaling_stages::parse_load_centis("4.00") == Some(400)
            && scaling_stages::parse_load_centis("12") == Some(1_200)
            && scaling_stages::parse_load_centis("-1").is_none(),
        "loads parse to hundredths, rounded down",
    )
}

const MS: u64 = 1_000_000;
const ZFS: &str = "zfs";

/// A valid report of one tier: two measured calls per operation, the first
/// at `p50` and the second at `p95` (the save at `save_p95`).
fn tier(notes: u64, p50: u64, save_p95: u64, load: u64) -> Result<scaling_stages::MeasureReport> {
    let seed = scaling_stages::SeedBinding {
        format: scaling_stages::SEED_BINDING_FORMAT.to_owned(),
        schema_version: scaling_stages::SEED_SCHEMA_VERSION,
        generator_seed: 169,
        note_count: notes,
        history_notes: scaling_stages::history_notes(notes),
        history_revisions: scaling_stages::HISTORY_REVISIONS,
        vault_starting_revision: format!("{notes:032x}"),
    };
    let mut operations = Vec::with_capacity(5);
    for name in scaling_stages::OPERATIONS {
        let p95 = if name == "save" { save_p95 } else { p50 };
        let calls = [p50, p95]
            .into_iter()
            .zip(0..)
            .map(|(elapsed_ns, sample)| scaling_stages::CallRecord {
                sample,
                warmup: false,
                elapsed_ns,
                load1_centis: Some(load),
                target: (name != "startup_recovery").then(|| scaling_stages::note_path(sample)),
                snapshot_builds: scaling_stages::SnapshotCount::UnknownPendingEngineHook,
            })
            .collect();
        operations.push(scaling_stages::OperationReport::from_calls(
            name, calls, None,
        )?);
    }
    Ok(scaling_stages::MeasureReport {
        format: scaling_stages::REPORT_FORMAT.to_owned(),
        version: scaling_stages::REPORT_VERSION,
        notes,
        warmup: 0,
        samples: 2,
        admission_load1_centis: 400,
        seed_binding_sha256: seed.sha256()?,
        seed,
        host: scaling_stages::HostMetadata {
            timestamp_unix_s: 0,
            load1_centis: Some(load),
            filesystem: Some(ZFS.to_owned()),
            platform: "x86_64-linux".to_owned(),
            build: scaling_stages::BuildIdentity {
                executable_sha256: "e".repeat(64),
                compiled_engine_rev: "c".repeat(40),
                build_source_rev: "b".repeat(40),
                build_source_dirty: Some(false),
                cargo_lock_blake3: "l".repeat(64),
            },
        },
        load1_end_centis: Some(load),
        admitted: load < 400,
        operations,
        unmeasured: Vec::new(),
    })
}

/// The three tiers of a flat curve that passes every check.
fn flat() -> Result<[scaling_stages::MeasureReport; 3]> {
    Ok([
        tier(1_000, 20 * MS, 30 * MS, 100)?,
        tier(10_000, 25 * MS, 40 * MS, 100)?,
        tier(100_000, 39 * MS, 49 * MS, 100)?,
    ])
}

fn gate(tiers: &[scaling_stages::MeasureReport; 3]) -> scaling_stages::GateVerdict {
    let [baseline, middle, scaled] = tiers;
    scaling_stages::FROZEN_RULE.evaluate([
        scaling_stages::TierInput::Report(baseline),
        scaling_stages::TierInput::Report(middle),
        scaling_stages::TierInput::Report(scaled),
    ])
}

fn failed(verdict: &scaling_stages::GateVerdict) -> Vec<(String, Option<String>, Option<u64>)> {
    verdict
        .outcomes
        .iter()
        .filter(|outcome| outcome.status != scaling_stages::RuleStatus::Pass)
        .map(|outcome| {
            (
                outcome.rule.clone(),
                outcome.operation.clone(),
                outcome.notes,
            )
        })
        .collect()
}

fn operation<'a>(
    report: &'a mut scaling_stages::MeasureReport,
    name: &str,
) -> Result<&'a mut scaling_stages::OperationReport> {
    Ok(report
        .operations
        .iter_mut()
        .find(|operation| operation.operation == name)
        .ok_or(name.to_owned())?)
}

/// Replace one operation's calls and rederive its summary.
fn set_calls(report: &mut scaling_stages::MeasureReport, name: &str, elapsed: [u64; 2]) -> Result {
    let target = operation(report, name)?;
    for (call, elapsed_ns) in target.calls.iter_mut().zip(elapsed) {
        call.elapsed_ns = elapsed_ns;
    }
    *target = scaling_stages::OperationReport::from_calls(name, target.calls.clone(), None)?;
    Ok(())
}

fn single_failure(
    rule: &str,
    operation: Option<&str>,
    notes: Option<u64>,
) -> Vec<(String, Option<String>, Option<u64>)> {
    vec![(rule.to_owned(), operation.map(str::to_owned), notes)]
}

#[test]
fn the_gate_passes_a_flat_curve() -> Result {
    let verdict = gate(&flat()?);
    require(
        verdict.passed && failed(&verdict).is_empty(),
        "a flat curve passes",
    )?;
    let ratios = verdict
        .outcomes
        .iter()
        .filter(|outcome| {
            outcome.rule == "p50_ratio" && outcome.status == scaling_stages::RuleStatus::Pass
        })
        .count();
    require(ratios == 5, "every operation's p50 ratio is checked")?;
    let tails: Vec<Option<u64>> = verdict
        .outcomes
        .iter()
        .filter(|outcome| outcome.rule == "save_p95")
        .map(|outcome| outcome.notes)
        .collect();
    require(
        tails == vec![Some(10_000), Some(100_000)],
        "the save tail is checked at 10,000 and 100,000 notes",
    )
}

#[test]
fn a_passing_scaled_tier_cannot_mask_the_middle_tier() -> Result {
    let [baseline, mut middle, scaled] = flat()?;
    set_calls(&mut middle, "save", [25 * MS, 2_779 * MS])?;
    let verdict = gate(&[baseline.clone(), middle, scaled.clone()]);
    require(
        !verdict.passed
            && failed(&verdict) == single_failure("save_p95", Some("save"), Some(10_000)),
        "a failing 10,000-note save tail fails the combined gate",
    )?;

    let verdict = scaling_stages::FROZEN_RULE.evaluate([
        scaling_stages::TierInput::Report(&baseline),
        scaling_stages::TierInput::Missing,
        scaling_stages::TierInput::Report(&scaled),
    ]);
    let failures = failed(&verdict);
    require(
        !verdict.passed
            && failures.contains(&("report_valid".to_owned(), None, Some(10_000)))
            && failures.contains(&("save_p95".to_owned(), Some("save".to_owned()), Some(10_000)))
            && failures.contains(&("comparable".to_owned(), None, None)),
        "a missing 10,000-note report fails the combined gate",
    )?;
    let verdict = scaling_stages::FROZEN_RULE.evaluate([
        scaling_stages::TierInput::Report(&baseline),
        scaling_stages::TierInput::Unreadable("truncated JSON"),
        scaling_stages::TierInput::Report(&scaled),
    ]);
    require(!verdict.passed, "an unreadable 10,000-note report fails")
}

#[test]
fn thresholds_compare_exact_integers() -> Result {
    let [baseline, middle, mut scaled] = flat()?;
    set_calls(&mut scaled, "refresh", [40 * MS, 40 * MS])?;
    require(
        gate(&[baseline.clone(), middle.clone(), scaled.clone()]).passed,
        "p50 exactly twice the baseline passes",
    )?;
    set_calls(&mut scaled, "refresh", [40 * MS + 1, 40 * MS + 1])?;
    require(
        failed(&gate(&[baseline.clone(), middle.clone(), scaled.clone()]))
            == single_failure("p50_ratio", Some("refresh"), Some(100_000)),
        "one nanosecond over twice the baseline fails",
    )?;

    let [baseline, middle, mut scaled] = flat()?;
    set_calls(&mut scaled, "save", [39 * MS, 50 * MS])?;
    require(
        gate(&[baseline.clone(), middle.clone(), scaled.clone()]).passed,
        "a save p95 of exactly 50 ms passes",
    )?;
    set_calls(&mut scaled, "save", [39 * MS, 50 * MS + 1])?;
    require(
        failed(&gate(&[baseline, middle, scaled]))
            == single_failure("save_p95", Some("save"), Some(100_000)),
        "one nanosecond over 50 ms fails",
    )?;

    let [baseline, middle, _] = flat()?;
    require(
        gate(&[
            baseline.clone(),
            middle.clone(),
            tier(100_000, 39 * MS, 49 * MS, 399)?,
        ])
        .passed,
        "a load of 3.99 is admitted",
    )?;
    require(
        failed(&gate(&[
            baseline,
            middle,
            tier(100_000, 39 * MS, 49 * MS, 400)?,
        ])) == single_failure("admission", None, Some(100_000)),
        "a load of 4.00 is not admitted",
    )
}

#[test]
fn the_save_tail_qualifies_only_on_zfs() -> Result {
    let [baseline, mut middle, scaled] = flat()?;
    middle.host.filesystem = Some("ext4".to_owned());
    let verdict = gate(&[baseline.clone(), middle.clone(), scaled.clone()]);
    let tail = verdict
        .outcomes
        .iter()
        .find(|outcome| outcome.rule == "save_p95" && outcome.notes == Some(10_000))
        .ok_or("10,000-note save tail")?;
    require(
        !verdict.passed && tail.status == scaling_stages::RuleStatus::Diagnostic,
        "a save tail within the limit off ZFS is a diagnostic, not a pass",
    )?;
    middle.host.filesystem = None;
    require(
        !gate(&[baseline, middle, scaled]).passed,
        "an unknown file system does not qualify",
    )
}

#[test]
fn the_gate_recomputes_summaries_from_raw_calls() -> Result {
    let tampered = |change: &dyn Fn(&mut scaling_stages::MeasureReport) -> Result| -> Result<bool> {
        let [baseline, middle, mut scaled] = flat()?;
        change(&mut scaled)?;
        let verdict = gate(&[baseline, middle, scaled]);
        Ok(!verdict.passed
            && failed(&verdict).contains(&("report_valid".to_owned(), None, Some(100_000))))
    };
    require(
        tampered(&|report| {
            operation(report, "refresh")?.p50_ns = MS;
            Ok(())
        })?,
        "a p50 that contradicts the calls is rejected",
    )?;
    require(
        tampered(&|report| {
            operation(report, "save")?.p95_ns = MS;
            Ok(())
        })?,
        "a p95 that contradicts the calls is rejected",
    )?;
    require(
        tampered(&|report| {
            let open = operation(report, "open_note")?;
            open.calls.pop();
            Ok(())
        })?,
        "a truncated operation is rejected",
    )?;
    require(
        tampered(&|report| {
            let open = operation(report, "open_note")?;
            if let Some(call) = open.calls.get_mut(1) {
                call.load1_centis = Some(900);
            }
            Ok(())
        })?,
        "a high-load call hidden behind an old admitted count is rejected",
    )?;
    require(
        tampered(&|report| {
            if let Some(call) = operation(report, "history_page")?.calls.get_mut(1) {
                call.sample = 5;
            }
            Ok(())
        })?,
        "non-contiguous sample indices are rejected",
    )?;
    require(
        tampered(&|report| {
            operation(report, "save")?
                .calls
                .iter_mut()
                .for_each(|call| call.warmup = true);
            Ok(())
        })?,
        "a warmup partition that differs from the protocol is rejected",
    )?;
    require(
        tampered(&|report| {
            let duplicate = operation(report, "save")?.clone();
            report.operations.push(duplicate);
            Ok(())
        })?,
        "a duplicated operation is rejected",
    )?;
    require(
        tampered(&|report| {
            report
                .operations
                .retain(|operation| operation.operation != "refresh");
            Ok(())
        })?,
        "a missing operation is rejected",
    )?;
    require(
        tampered(&|report| {
            report.seed.generator_seed = 170;
            Ok(())
        })?,
        "a seed binding that differs from its digest is rejected",
    )?;
    require(
        tampered(&|report| {
            report.version = 1;
            Ok(())
        })?,
        "another report version is rejected",
    )?;
    require(
        tampered(&|report| {
            report.notes = 99_999;
            Ok(())
        })?,
        "a report of another tier is rejected",
    )
}

#[test]
fn the_gate_requires_one_build_and_protocol() -> Result {
    let [baseline, middle, mut scaled] = flat()?;
    scaled.host.build.executable_sha256 = "f".repeat(64);
    require(
        failed(&gate(&[baseline.clone(), middle.clone(), scaled]))
            == single_failure("comparable", None, None),
        "reports from different executables are not compared",
    )?;
    let mut other = tier(100_000, 39 * MS, 49 * MS, 100)?;
    other.seed.generator_seed = 170;
    other.seed_binding_sha256 = other.seed.sha256()?;
    require(
        failed(&gate(&[baseline.clone(), middle.clone(), other]))
            == single_failure("comparable", None, None),
        "reports of different generator seeds are not compared",
    )?;
    let mut longer = tier(100_000, 39 * MS, 49 * MS, 100)?;
    longer.warmup = 1;
    for operation in &mut longer.operations {
        let mut calls = operation.calls.clone();
        calls.insert(
            0,
            scaling_stages::CallRecord {
                warmup: true,
                ..calls.first().cloned().ok_or("a call")?
            },
        );
        for (call, sample) in calls.iter_mut().zip(0..) {
            call.sample = sample;
        }
        *operation =
            scaling_stages::OperationReport::from_calls(&operation.operation, calls, None)?;
    }
    require(
        failed(&gate(&[baseline, middle, longer])) == single_failure("comparable", None, None),
        "reports of different sampling protocols are not compared",
    )
}
