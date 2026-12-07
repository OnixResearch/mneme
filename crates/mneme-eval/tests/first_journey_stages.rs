//! First-journey stage profiler: deterministic seeding and its binding,
//! measured calls and diagnostics, a read-only freshness preflight, exact
//! nearest-rank percentiles, raw-call and exact-target validation, identity
//! syntax and provenance, one benchmark environment, and the one combined
//! #169 gate over three tiers.

use mneme_eval::scalingstages;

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

/// The modification time and bytes of every file directly in `folder`: the
/// ledger, its WAL and shared-memory files and the workspace lock.
type FileStates = std::collections::BTreeMap<std::path::PathBuf, (std::time::SystemTime, Vec<u8>)>;

fn file_states(folder: &std::path::Path) -> Result<FileStates> {
    std::fs::read_dir(folder)?
        .filter_map(|entry| match entry {
            Ok(entry) if entry.path().is_dir() => None,
            Ok(entry) => Some((|| {
                let path = entry.path();
                let modified = entry.metadata()?.modified()?;
                let bytes = std::fs::read(&path)?;
                Ok((path, (modified, bytes)))
            })()),
            Err(error) => Some(Err(error.into())),
        })
        .collect()
}

#[test]
fn seeding_is_deterministic_and_binds_the_vault() -> Result {
    let temp = tempfile::tempdir()?;
    let options = |name: &str, seed| -> Result<scalingstages::SeedOptions> {
        Ok(scalingstages::SeedOptions {
            vault: temp.path().join(name),
            notes: 20,
            seed,
            executable: executable()?,
        })
    };
    let first = scalingstages::seed_vault(&options("first", 7)?)?;
    let second = scalingstages::seed_vault(&options("second", 7)?)?;
    let other = scalingstages::seed_vault(&options("other", 8)?)?;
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

    let path = scalingstages::seed_binding_path(&temp.path().join("first"))?;
    require(
        path == temp.path().join("first.first-journey-seed.json"),
        "the binding sits beside the vault",
    )?;
    let bytes = std::fs::read(&path)?;
    let binding: scalingstages::SeedBinding = serde_json::from_slice(&bytes)?;
    require(
        binding == first.binding
            && binding.canonical_bytes()? == bytes
            && first.binding_sha256 == binding.sha256()?,
        "the receipt's binding is the canonical file beside the vault",
    )?;
    require(
        binding.generator_seed == 7
            && binding.schema_version == scalingstages::SEED_SCHEMA_VERSION
            && binding.vault_starting_revision
                == scalingstages::committed_revision(&temp.path().join("first"))?,
        "the binding names the generator and the vault's committed revision",
    )?;
    require(
        second.binding.generator_seed == first.binding.generator_seed,
        "the same seed binds the same generator",
    )?;

    let source = scalingstages::note_source(scalingstages::NoteSpec {
        seed: 7,
        index: 3,
        notes: 20,
        revision: scalingstages::HISTORY_REVISIONS,
    });
    require(
        source.starts_with("---\ntags: [")
            && source.contains("\n# ")
            && source.contains("\n## Revision 3\n")
            && source.contains("[[note-"),
        "a note has front matter, headings, history sections and wiki-links",
    )?;
    let committed = first_files
        .get(&scalingstages::note_path(3))
        .ok_or("note 3 exists")?;
    require(
        committed == source.as_bytes(),
        "history edits leave the last revision on disk",
    )?;
    let refused = scalingstages::seed_vault(&options("first", 7)?);
    require(refused.is_err(), "seeding refuses an already seeded folder")
}

#[test]
fn measure_times_real_calls_and_refuses_a_measured_vault() -> Result {
    let temp = tempfile::tempdir()?;
    let vault = temp.path().join("vault");
    let seed = scalingstages::seed_vault(&scalingstages::SeedOptions {
        vault: vault.clone(),
        notes: 50,
        seed: 169,
        executable: executable()?,
    })?;
    let options = |warmup, samples| -> Result<scalingstages::MeasureOptions> {
        Ok(scalingstages::MeasureOptions {
            vault: vault.clone(),
            warmup,
            samples,
            executable: executable()?,
        })
    };

    let error = scalingstages::measure_vault(&options(1, 50)?)
        .err()
        .ok_or("51 calls over 50 history notes are refused")?;
    require(
        error.to_string().contains("51 target notes"),
        "the call count is checked against the history set",
    )?;
    require(
        scalingstages::committed_revision(&vault)? == seed.binding.vault_starting_revision,
        "a refused call count edits nothing",
    )?;

    let report = scalingstages::measure_vault(&options(1, 3)?)?;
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
        names == scalingstages::OPERATIONS,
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
            Some(operation.p50_ns) == scalingstages::nearest_rank(&measured, 500)
                && Some(operation.p95_ns) == scalingstages::nearest_rank(&measured, 950),
            "percentiles are nearest-rank over measured calls",
        )?;
        require(
            operation.calls.iter().all(|call| {
                call.snapshot_builds == scalingstages::SnapshotCount::UnknownPendingEngineHook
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
        save.method == scalingstages::DiagnosticMethod::HookedSave,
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
                stage.stage == expected && stage.source == scalingstages::StageSource::Hook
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
    let parsed: scalingstages::MeasureReport = serde_json::from_str(&text)?;
    require(parsed == report, "the report round-trips through JSON")?;
    require(
        scalingstages::FROZEN_RULE.validate(&report, 50).is_ok(),
        "a measured report validates against its own calls",
    )?;
    let targets: Vec<String> = scalingstages::target_indices(50, 4)?
        .into_iter()
        .map(scalingstages::note_path)
        .collect();
    for operation in &report.operations {
        let recorded: Vec<Option<String>> = operation
            .calls
            .iter()
            .map(|call| call.target.clone())
            .collect();
        let expected: Vec<Option<String>> = if operation.operation == "startup_recovery" {
            vec![None; 4]
        } else {
            targets.iter().cloned().map(Some).collect()
        };
        require(
            recorded == expected,
            "the driver targets the deterministic sequence the gate derives",
        )?;
    }

    let ledger = vault.join(mneme_store::FOLDER_WORKSPACE_DIRECTORY);
    // Put the measured, checkpointed ledger in rollback-journal mode: bytes 18
    // and 19 of a SQLite header are 2 for WAL and 1 for a rollback journal. A
    // read-write open would switch it back to WAL and rewrite the header; the
    // read-only preflight must refuse the stale vault without touching it.
    let ledger_file = ledger.join(mneme_store::LEDGER_FILE);
    let mut header = std::fs::read(&ledger_file)?;
    require(
        !ledger
            .join(format!("{}-wal", mneme_store::LEDGER_FILE))
            .exists()
            && header.get(18..20) == Some([2, 2].as_slice()),
        "the measured ledger is checkpointed in WAL mode",
    )?;
    header
        .get_mut(18..20)
        .ok_or("a SQLite header")?
        .copy_from_slice(&[1, 1]);
    std::fs::write(&ledger_file, &header)?;
    let before = file_states(&ledger)?;
    require(!before.is_empty(), "the vault has a ledger")?;
    let again = scalingstages::measure_vault(&options(1, 3)?)
        .err()
        .ok_or("a measured vault is refused")?;
    require(
        again.to_string().contains("changed after seeding"),
        "the refusal names the changed revision",
    )?;
    require(
        file_states(&ledger)? == before,
        "refusing a stale vault leaves every ledger file's bytes and mtime unchanged",
    )
}

#[test]
fn nearest_rank_percentiles_are_exact() -> Result {
    require(
        scalingstages::nearest_rank(&[], 500).is_none(),
        "no samples, no rank",
    )?;
    require(
        scalingstages::nearest_rank(&[7], 950) == Some(7),
        "one sample",
    )?;
    let unordered = [5, 1, 4, 2, 3];
    require(
        scalingstages::nearest_rank(&unordered, 500) == Some(3),
        "p50 of 5",
    )?;
    require(
        scalingstages::nearest_rank(&unordered, 950) == Some(5),
        "p95 of 5",
    )?;
    require(
        scalingstages::nearest_rank(&[4, 1, 3, 2], 500) == Some(2),
        "p50 of 4 is rank 2",
    )?;
    let twenty: Vec<u64> = (1..=20).rev().collect();
    require(
        scalingstages::nearest_rank(&twenty, 500) == Some(10),
        "p50 of 20",
    )?;
    require(
        scalingstages::nearest_rank(&twenty, 950) == Some(19),
        "p95 of 20",
    )?;
    require(
        scalingstages::nearest_rank(&twenty, 1_000) == Some(20),
        "p100 of 20",
    )
}

#[test]
fn targets_use_a_coprime_stride() -> Result {
    // 794 history notes share the factor 397 with the default stride.
    require(
        scalingstages::history_notes(794) == 794,
        "794 notes, 794 members",
    )?;
    require(
        scalingstages::target_stride(794) == Some(399),
        "the stride skips 397 and 398",
    )?;
    let targets = scalingstages::target_indices(794, 794)?;
    let distinct: std::collections::BTreeSet<u64> = targets.iter().copied().collect();
    require(distinct.len() == 794, "every member is targeted once")?;
    require(
        scalingstages::target_indices(794, 795).is_err(),
        "more targets than members is refused",
    )?;
    require(
        scalingstages::target_stride(0).is_none(),
        "an empty history set has no stride",
    )?;
    require(
        scalingstages::target_indices(0, 0).is_err(),
        "a vault without notes has no target sequence",
    )?;
    require(
        scalingstages::target_stride(1) == Some(397),
        "a one-member set takes the first stride",
    )?;
    require(
        scalingstages::parse_load_centis("3.999") == Some(399)
            && scalingstages::parse_load_centis("4.00") == Some(400)
            && scalingstages::parse_load_centis("12") == Some(1_200)
            && scalingstages::parse_load_centis("-1").is_none(),
        "loads parse to hundredths, rounded down",
    )
}

const MS: u64 = 1_000_000;
const ZFS: &str = "zfs";
/// A `host_id` of the benchmark host the fixtures share.
const HOST: &str = "a1b2c3d4e5f60718293a4b5c6d7e8f90a1b2c3d4e5f60718293a4b5c6d7e8f90";
/// A well-formed BLAKE3 digest of a lockfile.
const LOCK_BLAKE3: &str = "0f1e2d3c4b5a69788796a5b4c3d2e1f00f1e2d3c4b5a69788796a5b4c3d2e1f0";

/// What one synthetic tier report records.
#[derive(Clone, Copy)]
struct Tier {
    notes: u64,
    /// Every operation's first call, and its p50.
    p50: u64,
    /// The save's second call, and its p95.
    save_p95: u64,
    /// The one-minute load before every call, in hundredths.
    load: u64,
}

/// The deterministic target paths of `calls` calls at `notes` notes.
fn target_paths(notes: u64, calls: usize) -> Result<Vec<String>> {
    Ok(scalingstages::target_indices(notes, u64::try_from(calls)?)?
        .into_iter()
        .map(scalingstages::note_path)
        .collect())
}

/// A valid report of one tier: two measured calls per operation, the first
/// at `p50` and the second at `p95` (the save at `save_p95`), each
/// targeting the note the driver's deterministic sequence names.
fn tier(spec: Tier) -> Result<scalingstages::MeasureReport> {
    let Tier {
        notes,
        p50,
        save_p95,
        load,
    } = spec;
    let seed = scalingstages::SeedBinding {
        format: scalingstages::SEED_BINDING_FORMAT.to_owned(),
        schema_version: scalingstages::SEED_SCHEMA_VERSION,
        generator_seed: 169,
        note_count: notes,
        history_notes: scalingstages::history_notes(notes),
        history_revisions: scalingstages::HISTORY_REVISIONS,
        vault_starting_revision: format!("{notes:032x}"),
    };
    let paths = target_paths(notes, 2)?;
    let mut operations = Vec::with_capacity(5);
    for name in scalingstages::OPERATIONS {
        let p95 = if name == "save" { save_p95 } else { p50 };
        let calls = [p50, p95]
            .into_iter()
            .zip(0..)
            .zip(&paths)
            .map(|((elapsed_ns, sample), path)| scalingstages::CallRecord {
                sample,
                warmup: false,
                elapsed_ns,
                load1_centis: Some(load),
                target: (name != "startup_recovery").then(|| path.clone()),
                snapshot_builds: scalingstages::SnapshotCount::UnknownPendingEngineHook,
            })
            .collect();
        operations.push(scalingstages::OperationReport::from_calls(
            name, calls, None,
        )?);
    }
    Ok(scalingstages::MeasureReport {
        format: scalingstages::REPORT_FORMAT.to_owned(),
        version: scalingstages::REPORT_VERSION,
        notes,
        warmup: 0,
        samples: 2,
        admission_load1_centis: 400,
        seed_binding_sha256: seed.sha256()?,
        seed,
        host: scalingstages::HostMetadata {
            timestamp_unix_s: 0,
            host_id: Some(HOST.to_owned()),
            load1_centis: Some(load),
            filesystem: Some(ZFS.to_owned()),
            platform: "x86_64-linux".to_owned(),
            build: scalingstages::BuildIdentity {
                executable_sha256: "e".repeat(64),
                compiled_engine_rev: "c".repeat(40),
                build_source_rev: "b".repeat(40),
                build_source_dirty: Some(false),
                cargo_lock_blake3: LOCK_BLAKE3.to_owned(),
            },
        },
        load1_end_centis: Some(load),
        admitted: load < 400,
        operations,
        unmeasured: Vec::new(),
    })
}

/// The three tiers of a flat curve that passes every check.
fn flat() -> Result<[scalingstages::MeasureReport; 3]> {
    Ok([
        tier(Tier {
            notes: 1_000,
            p50: 20 * MS,
            save_p95: 30 * MS,
            load: 100,
        })?,
        tier(Tier {
            notes: 10_000,
            p50: 25 * MS,
            save_p95: 40 * MS,
            load: 100,
        })?,
        scaled_tier(100)?,
    ])
}

/// The flat curve's 100,000-note tier, with every call at `load`.
fn scaled_tier(load: u64) -> Result<scalingstages::MeasureReport> {
    tier(Tier {
        notes: 100_000,
        p50: 39 * MS,
        save_p95: 49 * MS,
        load,
    })
}

fn gate(tiers: &[scalingstages::MeasureReport; 3]) -> scalingstages::GateVerdict {
    let [baseline, middle, scaled] = tiers;
    scalingstages::FROZEN_RULE.evaluate([
        scalingstages::TierInput::Report(baseline),
        scalingstages::TierInput::Report(middle),
        scalingstages::TierInput::Report(scaled),
    ])
}

fn failed(verdict: &scalingstages::GateVerdict) -> Vec<(String, Option<String>, Option<u64>)> {
    verdict
        .outcomes
        .iter()
        .filter(|outcome| outcome.status != scalingstages::RuleStatus::Pass)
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
    report: &'a mut scalingstages::MeasureReport,
    name: &str,
) -> Result<&'a mut scalingstages::OperationReport> {
    Ok(report
        .operations
        .iter_mut()
        .find(|operation| operation.operation == name)
        .ok_or(name.to_owned())?)
}

/// Replace one operation's calls and rederive its summary.
fn set_calls(report: &mut scalingstages::MeasureReport, name: &str, elapsed: [u64; 2]) -> Result {
    let target = operation(report, name)?;
    for (call, elapsed_ns) in target.calls.iter_mut().zip(elapsed) {
        call.elapsed_ns = elapsed_ns;
    }
    *target = scalingstages::OperationReport::from_calls(name, target.calls.clone(), None)?;
    Ok(())
}

/// Point every note-targeting call of `name` at the given paths, leaving its
/// durations and summary as they are.
fn set_targets(report: &mut scalingstages::MeasureReport, name: &str, paths: &[String]) -> Result {
    for (call, path) in operation(report, name)?.calls.iter_mut().zip(paths) {
        call.target = Some(path.clone());
    }
    Ok(())
}

/// The validation problems of a 100,000-note report.
fn problems(report: &scalingstages::MeasureReport) -> Vec<String> {
    scalingstages::FROZEN_RULE
        .validate(report, 100_000)
        .err()
        .unwrap_or_default()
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
            outcome.rule == "p50_ratio" && outcome.status == scalingstages::RuleStatus::Pass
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

    let verdict = scalingstages::FROZEN_RULE.evaluate([
        scalingstages::TierInput::Report(&baseline),
        scalingstages::TierInput::Missing,
        scalingstages::TierInput::Report(&scaled),
    ]);
    let failures = failed(&verdict);
    require(
        !verdict.passed
            && failures.contains(&("report_valid".to_owned(), None, Some(10_000)))
            && failures.contains(&("save_p95".to_owned(), Some("save".to_owned()), Some(10_000)))
            && failures.contains(&("comparable".to_owned(), None, None)),
        "a missing 10,000-note report fails the combined gate",
    )?;
    let verdict = scalingstages::FROZEN_RULE.evaluate([
        scalingstages::TierInput::Report(&baseline),
        scalingstages::TierInput::Unreadable("truncated JSON"),
        scalingstages::TierInput::Report(&scaled),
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
        gate(&[baseline.clone(), middle.clone(), scaled_tier(399)?]).passed,
        "a load of 3.99 is admitted",
    )?;
    require(
        failed(&gate(&[baseline, middle, scaled_tier(400)?]))
            == single_failure("admission", None, Some(100_000)),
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
        !verdict.passed && tail.status == scalingstages::RuleStatus::Diagnostic,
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
    let tampered = |change: &dyn Fn(&mut scalingstages::MeasureReport) -> Result| -> Result<bool> {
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
fn the_gate_requires_the_exact_target_sequence() -> Result {
    let [baseline, middle, scaled] = flat()?;
    let [first, second] = [
        scalingstages::note_path(0),
        scalingstages::note_path(39_700),
    ];
    require(
        target_paths(100_000, 2)? == [first.clone(), second.clone()],
        "the 100,000-note sequence starts at note 0 and steps 397 history members",
    )?;
    let rejected = |report: scalingstages::MeasureReport, what: &str| -> Result {
        let found = problems(&report);
        require(
            found.len() == 1
                && found
                    .iter()
                    .all(|problem| problem.contains("deterministic")),
            what,
        )?;
        let verdict = gate(&[baseline.clone(), middle.clone(), report]);
        require(
            !verdict.passed
                && failed(&verdict).contains(&("report_valid".to_owned(), None, Some(100_000))),
            what,
        )
    };

    let hot = vec![first.clone(); 2];
    let mut repeated = scaled.clone();
    for name in ["open_note", "save", "refresh", "history_page"] {
        set_targets(&mut repeated, name, &hot)?;
    }
    require(
        repeated
            .operations
            .iter()
            .zip(&scaled.operations)
            .all(|(hot, distinct)| {
                (
                    hot.p50_ns,
                    hot.p95_ns,
                    hot.median_sample,
                    hot.admitted_calls,
                ) == (
                    distinct.p50_ns,
                    distinct.p95_ns,
                    distinct.median_sample,
                    distinct.admitted_calls,
                )
            }),
        "the hot-note report keeps every summary",
    )?;
    let found = problems(&repeated);
    require(
        found.len() == 4
            && found
                .iter()
                .all(|problem| problem.contains("deterministic")),
        "a repeated hot note is rejected in every note operation",
    )?;
    let verdict = gate(&[baseline.clone(), middle.clone(), repeated]);
    require(
        !verdict.passed
            && failed(&verdict).contains(&("report_valid".to_owned(), None, Some(100_000))),
        "a hot-note scaled tier fails the combined gate",
    )?;

    let mut crossed = scaled.clone();
    set_targets(&mut crossed, "save", &[second, first.clone()])?;
    rejected(
        crossed,
        "a save that targets other history notes than its open is rejected",
    )?;

    let mut old_fixture = scaled.clone();
    let by_sample = vec![scalingstages::note_path(0), scalingstages::note_path(1)];
    set_targets(&mut old_fixture, "history_page", &by_sample)?;
    rejected(
        old_fixture,
        "a history page of a note outside the sequence is rejected",
    )?;

    let mut startup = scaled.clone();
    if let Some(call) = operation(&mut startup, "startup_recovery")?
        .calls
        .first_mut()
    {
        call.target = Some(first);
    }
    rejected(startup, "a startup call names no target")?;

    let [mut oversized, _, _] = flat()?;
    oversized.warmup = 999;
    let found = scalingstages::FROZEN_RULE
        .validate(&oversized, 1_000)
        .err()
        .unwrap_or_default();
    require(
        found
            .iter()
            .any(|problem| problem.contains("asks for 1001 target notes")),
        "a call count beyond the history set is rejected",
    )
}

#[test]
fn identity_fields_must_be_well_formed() -> Result {
    let all = |change: &dyn Fn(&mut scalingstages::MeasureReport)| -> Result<[scalingstages::MeasureReport; 3]> {
        let mut tiers = flat()?;
        tiers.iter_mut().for_each(change);
        Ok(tiers)
    };
    let malformed =
        |tiers: &[scalingstages::MeasureReport; 3], field: &str, what: &str| -> Result {
            let verdict = gate(tiers);
            let failures = failed(&verdict);
            let [_, _, scaled] = tiers;
            require(
                !verdict.passed
                    && [1_000, 10_000, 100_000].iter().all(|notes| {
                        failures.contains(&("report_valid".to_owned(), None, Some(*notes)))
                    })
                    && problems(scaled)
                        .iter()
                        .any(|problem| problem.contains(field)),
                what,
            )
        };
    malformed(
        &all(&|report| report.host.build.cargo_lock_blake3 = "l".repeat(64))?,
        "cargo_lock_blake3",
        "a non-hexadecimal BLAKE3 digest is rejected",
    )?;
    malformed(
        &all(&|report| report.host.build.executable_sha256 = "E".repeat(64))?,
        "executable_sha256",
        "an uppercase SHA-256 digest is rejected",
    )?;
    malformed(
        &all(&|report| report.host.build.executable_sha256 = "e".repeat(63))?,
        "executable_sha256",
        "a short SHA-256 digest is rejected",
    )?;
    malformed(
        &all(&|report| report.host.build.build_source_rev = "b".repeat(39))?,
        "build_source_rev",
        "an abbreviated git revision is rejected",
    )?;
    malformed(
        &all(&|report| report.host.build.compiled_engine_rev = "main".to_owned())?,
        "compiled_engine_rev",
        "a symbolic engine revision is rejected",
    )?;
    malformed(
        &all(&|report| report.host.host_id = Some("host".to_owned()))?,
        "host_id",
        "a malformed host identity is rejected",
    )?;
    malformed(
        &all(&|report| {
            report.host.build.build_source_rev = "unknown".to_owned();
        })?,
        "build_source_dirty",
        "a cleanliness reading without a source revision is rejected",
    )
}

#[test]
fn unknown_or_dirty_provenance_is_diagnostic() -> Result {
    let diagnostic = |change: &dyn Fn(&mut scalingstages::MeasureReport), what: &str| -> Result {
        let mut tiers = flat()?;
        tiers.iter_mut().for_each(change);
        let [_, _, scaled] = &tiers;
        require(problems(scaled).is_empty(), what)?;
        let verdict = gate(&tiers);
        let provenance: Vec<scalingstages::RuleStatus> = verdict
            .outcomes
            .iter()
            .filter(|outcome| outcome.rule == "provenance")
            .map(|outcome| outcome.status)
            .collect();
        require(
            !verdict.passed
                && failed(&verdict)
                    == [1_000, 10_000, 100_000]
                        .into_iter()
                        .map(|notes| ("provenance".to_owned(), None, Some(notes)))
                        .collect::<Vec<_>>()
                && provenance == vec![scalingstages::RuleStatus::Diagnostic; 3],
            what,
        )
    };
    diagnostic(
        &|report| {
            report.host.build.build_source_rev = "unknown".to_owned();
            report.host.build.build_source_dirty = None;
        },
        "an unknown build source is a diagnostic",
    )?;
    diagnostic(
        &|report| report.host.build.build_source_dirty = Some(true),
        "a dirty build source is a diagnostic",
    )?;
    diagnostic(
        &|report| report.host.build.build_source_dirty = None,
        "an unknown cleanliness is a diagnostic",
    )?;
    diagnostic(
        &|report| report.host.build.compiled_engine_rev = "unknown".to_owned(),
        "an unknown engine revision is a diagnostic",
    )
}

#[test]
fn the_p50_ratio_needs_one_host_and_zfs_at_every_tier() -> Result {
    let ratios_only = |tiers: [scalingstages::MeasureReport; 3], what: &str| -> Result {
        let verdict = gate(&tiers);
        let ratios: Vec<scalingstages::RuleStatus> = verdict
            .outcomes
            .iter()
            .filter(|outcome| outcome.rule == "p50_ratio")
            .map(|outcome| outcome.status)
            .collect();
        require(
            !verdict.passed
                && failed(&verdict)
                    == scalingstages::OPERATIONS
                        .iter()
                        .map(|name| {
                            (
                                "p50_ratio".to_owned(),
                                Some((*name).to_owned()),
                                Some(100_000),
                            )
                        })
                        .collect::<Vec<_>>()
                && ratios == vec![scalingstages::RuleStatus::Diagnostic; 5],
            what,
        )
    };
    let [mut baseline, middle, scaled] = flat()?;
    baseline.host.filesystem = Some("ext4".to_owned());
    ratios_only(
        [baseline, middle, scaled],
        "a 1,000-note baseline off ZFS makes every ratio a diagnostic",
    )?;
    let [mut baseline, middle, scaled] = flat()?;
    baseline.host.host_id = Some("f".repeat(64));
    ratios_only(
        [baseline, middle, scaled],
        "a 1,000-note baseline from another host makes every ratio a diagnostic",
    )?;
    let [mut baseline, middle, scaled] = flat()?;
    baseline.host.host_id = None;
    ratios_only(
        [baseline, middle, scaled],
        "an unidentified 1,000-note host makes every ratio a diagnostic",
    )?;
    let [baseline, mut middle, scaled] = flat()?;
    middle.host.host_id = Some("f".repeat(64));
    ratios_only(
        [baseline, middle, scaled],
        "the 10,000-note tier must share the host too",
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
    let mut other = scaled_tier(100)?;
    other.seed.generator_seed = 170;
    other.seed_binding_sha256 = other.seed.sha256()?;
    require(
        failed(&gate(&[baseline.clone(), middle.clone(), other]))
            == single_failure("comparable", None, None),
        "reports of different generator seeds are not compared",
    )?;
    let mut longer = scaled_tier(100)?;
    longer.warmup = 1;
    let paths = target_paths(100_000, 3)?;
    for operation in &mut longer.operations {
        let mut calls = operation.calls.clone();
        calls.insert(
            0,
            scalingstages::CallRecord {
                warmup: true,
                ..calls.first().cloned().ok_or("a call")?
            },
        );
        for ((call, sample), path) in calls.iter_mut().zip(0..).zip(&paths) {
            call.sample = sample;
            if call.target.is_some() {
                call.target = Some(path.clone());
            }
        }
        *operation = scalingstages::OperationReport::from_calls(&operation.operation, calls, None)?;
    }
    require(
        failed(&gate(&[baseline, middle, longer])) == single_failure("comparable", None, None),
        "reports of different sampling protocols are not compared",
    )
}
