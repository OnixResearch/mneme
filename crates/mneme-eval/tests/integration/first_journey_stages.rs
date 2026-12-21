//! First-journey stage profiler: deterministic seeding and its binding,
//! measured calls and diagnostics, a read-only freshness preflight, exact
//! nearest-rank percentiles, raw-call and exact-target validation, identity
//! syntax and provenance (the `vendor/rats` path dependency included), one
//! benchmark host and storage dataset, the unknown snapshot count, and the
//! one combined #169 gate over three tiers.

type Result<T = (), E = Box<dyn std::error::Error>> = std::result::Result<T, E>;

/// More note files than any test seeds.
const MAX_NOTE_FILES: usize = 1_000;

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
    assert!(folder.is_dir(), "a seeded vault is a folder");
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
                if files.len() >= MAX_NOTE_FILES {
                    return Err("more note files than any test seeds".into());
                }
                let relative = path.strip_prefix(folder)?.to_string_lossy().into_owned();
                files.insert(relative, std::fs::read(&path)?);
            }
        }
    }
    assert!(files.len() <= MAX_NOTE_FILES, "the listing is bounded");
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
    let options =
        |name: &str, seed| -> Result<mneme_eval::entry::scalingstages::corpus::SeedOptions> {
            Ok(mneme_eval::entry::scalingstages::corpus::SeedOptions {
                vault: temp.path().join(name),
                notes: 20,
                seed,
                executable: executable()?,
            })
        };
    let first = mneme_eval::entry::scalingstages::corpus::seed_vault(&options("first", 7)?)?;
    let second = mneme_eval::entry::scalingstages::corpus::seed_vault(&options("second", 7)?)?;
    let other = mneme_eval::entry::scalingstages::corpus::seed_vault(&options("other", 8)?)?;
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

    let path =
        mneme_eval::entry::scalingstages::corpus::seed_binding_path(&temp.path().join("first"))?;
    require(
        path == temp.path().join("first.first-journey-seed.json"),
        "the binding sits beside the vault",
    )?;
    let bytes = std::fs::read(&path)?;
    let binding: mneme_eval::entry::scalingstages::corpus::SeedBinding =
        serde_json::from_slice(&bytes)?;
    require(
        binding == first.binding
            && binding.canonical_bytes()? == bytes
            && first.binding_sha256 == binding.sha256()?,
        "the receipt's binding is the canonical file beside the vault",
    )?;
    require(
        binding.generator_seed == 7
            && binding.schema_version
                == mneme_eval::entry::scalingstages::corpus::SEED_SCHEMA_VERSION
            && binding.vault_starting_revision
                == mneme_eval::entry::scalingstages::corpus::committed_revision(
                    &temp.path().join("first"),
                )?,
        "the binding names the generator and the vault's committed revision",
    )?;
    require(
        second.binding.generator_seed == first.binding.generator_seed,
        "the same seed binds the same generator",
    )?;

    let source = mneme_eval::entry::scalingstages::generator::note_source(
        mneme_eval::entry::scalingstages::generator::NoteSpec {
            seed: 7,
            index: 3,
            notes: 20,
            revision: mneme_eval::entry::scalingstages::generator::HISTORY_REVISIONS,
        },
    );
    require(
        source.starts_with("---\ntags: [")
            && source.contains("\n# ")
            && source.contains("\n## Revision 3\n")
            && source.contains("[[note-"),
        "a note has front matter, headings, history sections and wiki-links",
    )?;
    let committed = first_files
        .get(&mneme_eval::entry::scalingstages::generator::note_path(3))
        .ok_or("note 3 exists")?;
    require(
        committed == source.as_bytes(),
        "history edits leave the last revision on disk",
    )?;
    let refused = mneme_eval::entry::scalingstages::corpus::seed_vault(&options("first", 7)?);
    require(refused.is_err(), "seeding refuses an already seeded folder")
}

#[test]
fn measure_times_real_calls_and_refuses_a_measured_vault() -> Result {
    let temp = tempfile::tempdir()?;
    let vault = temp.path().join("vault");
    let seed = mneme_eval::entry::scalingstages::corpus::seed_vault(
        &mneme_eval::entry::scalingstages::corpus::SeedOptions {
            vault: vault.clone(),
            notes: 50,
            seed: 169,
            executable: executable()?,
        },
    )?;
    let options =
        |warmup, samples| -> Result<mneme_eval::entry::scalingstages::profiler::MeasureOptions> {
            Ok(mneme_eval::entry::scalingstages::profiler::MeasureOptions {
                vault: vault.clone(),
                warmup,
                samples,
                executable: executable()?,
            })
        };

    let error = mneme_eval::entry::scalingstages::profiler::measure_vault(&options(1, 50)?)
        .err()
        .ok_or("51 calls over 50 history notes are refused")?;
    require(
        error.to_string().contains("51 target notes"),
        "the call count is checked against the history set",
    )?;
    require(
        mneme_eval::entry::scalingstages::corpus::committed_revision(&vault)?
            == seed.binding.vault_starting_revision,
        "a refused call count edits nothing",
    )?;

    let report = mneme_eval::entry::scalingstages::profiler::measure_vault(&options(1, 3)?)?;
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
    require(
        !build.rats_rev.is_empty()
            && !build.rats_pinned_rev.is_empty()
            && report.host.storage_id.is_some() == report.host.storage_split.is_some(),
        "the vendor/rats revision, its flake pin and the vault's storage are recorded",
    )?;
    require(
        report.host.storage_split != Some(true)
            && report.host.ledger_filesystem == report.host.filesystem,
        "a vault whose .mneme ledger shares its mount is not recorded as split",
    )?;
    let names: Vec<&str> = report
        .operations
        .iter()
        .map(|operation| operation.operation.as_str())
        .collect();
    require(
        names == mneme_eval::entry::scalingstages::schema::OPERATIONS,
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
            Some(operation.p50_ns)
                == mneme_eval::entry::scalingstages::profiler::nearest_rank(&measured, 500)
                && Some(operation.p95_ns)
                    == mneme_eval::entry::scalingstages::profiler::nearest_rank(&measured, 950),
            "percentiles are nearest-rank over measured calls",
        )?;
        require(
            operation.calls.iter().all(|call| {
                call.snapshot_builds
                    == mneme_eval::entry::scalingstages::schema::SnapshotCount::UnknownPendingEngineHook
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
        reads("startup_recovery") == Some(Some(0)),
        "startup recovery of a nonempty vault runs in O(1) without reading a full snapshot",
    )?;
    for name in ["open_note", "refresh", "history_page"] {
        require(reads(name) == Some(Some(0)), name)?;
        let diagnostic = report
            .operation(name)
            .and_then(|operation| operation.diagnostic.as_ref())
            .ok_or("replayed operation diagnostic")?;
        require(
            !diagnostic
                .stages
                .iter()
                .any(|stage| stage.stage == "snapshot"),
            "Wave 15 point-read replay never runs a full-vault snapshot stage",
        )?;
    }
    for name in ["open_note", "refresh"] {
        let diagnostic = report
            .operation(name)
            .and_then(|operation| operation.diagnostic.as_ref())
            .ok_or("document replay diagnostic")?;
        require(
            diagnostic
                .stages
                .iter()
                .any(|stage| stage.stage == "document_handle"),
            "document replay pins a targeted DocumentHandle",
        )?;
    }
    let history = report
        .operation("history_page")
        .and_then(|operation| operation.diagnostic.as_ref())
        .ok_or("history replay diagnostic")?;
    for expected in ["head_pin", "current_record", "history_lookup", "recheck"] {
        require(
            history.stages.iter().any(|stage| stage.stage == expected),
            expected,
        )?;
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
        save.method == mneme_eval::entry::scalingstages::schema::DiagnosticMethod::HookedSave,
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
                stage.stage == expected
                    && stage.source == mneme_eval::entry::scalingstages::schema::StageSource::Hook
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
    let parsed: mneme_eval::entry::scalingstages::schema::MeasureReport =
        serde_json::from_str(&text)?;
    require(parsed == report, "the report round-trips through JSON")?;
    require(
        mneme_eval::entry::scalingstages::policy::FROZEN_RULE
            .validate(&report, 50)
            .is_ok(),
        "a measured report validates against its own calls",
    )?;
    let targets: Vec<String> = mneme_eval::entry::scalingstages::generator::target_indices(
        mneme_eval::entry::scalingstages::generator::VaultNotes(50),
        mneme_eval::entry::scalingstages::generator::CallCount(4),
    )?
    .into_iter()
    .map(mneme_eval::entry::scalingstages::generator::note_path)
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
    let again = mneme_eval::entry::scalingstages::profiler::measure_vault(&options(1, 3)?)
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
        mneme_eval::entry::scalingstages::profiler::nearest_rank(&[], 500).is_none(),
        "no samples, no rank",
    )?;
    require(
        mneme_eval::entry::scalingstages::profiler::nearest_rank(&[7], 950) == Some(7),
        "one sample",
    )?;
    let unordered = [5, 1, 4, 2, 3];
    require(
        mneme_eval::entry::scalingstages::profiler::nearest_rank(&unordered, 500) == Some(3),
        "p50 of 5",
    )?;
    require(
        mneme_eval::entry::scalingstages::profiler::nearest_rank(&unordered, 950) == Some(5),
        "p95 of 5",
    )?;
    require(
        mneme_eval::entry::scalingstages::profiler::nearest_rank(&[4, 1, 3, 2], 500) == Some(2),
        "p50 of 4 is rank 2",
    )?;
    let twenty: Vec<u64> = (1..=20).rev().collect();
    require(
        mneme_eval::entry::scalingstages::profiler::nearest_rank(&twenty, 500) == Some(10),
        "p50 of 20",
    )?;
    require(
        mneme_eval::entry::scalingstages::profiler::nearest_rank(&twenty, 950) == Some(19),
        "p95 of 20",
    )?;
    require(
        mneme_eval::entry::scalingstages::profiler::nearest_rank(&twenty, 1_000) == Some(20),
        "p100 of 20",
    )
}

#[test]
fn targets_use_a_coprime_stride() -> Result {
    // 794 history notes share the factor 397 with the default stride.
    require(
        mneme_eval::entry::scalingstages::generator::history_notes(794) == 794,
        "794 notes, 794 members",
    )?;
    require(
        mneme_eval::entry::scalingstages::generator::target_stride(794) == Some(399),
        "the stride skips 397 and 398",
    )?;
    let targets = mneme_eval::entry::scalingstages::generator::target_indices(
        mneme_eval::entry::scalingstages::generator::VaultNotes(794),
        mneme_eval::entry::scalingstages::generator::CallCount(794),
    )?;
    let distinct: std::collections::BTreeSet<u64> = targets.iter().copied().collect();
    require(distinct.len() == 794, "every member is targeted once")?;
    require(
        mneme_eval::entry::scalingstages::generator::target_indices(
            mneme_eval::entry::scalingstages::generator::VaultNotes(794),
            mneme_eval::entry::scalingstages::generator::CallCount(795),
        )
        .is_err(),
        "more targets than members is refused",
    )?;
    require(
        mneme_eval::entry::scalingstages::generator::target_stride(0).is_none(),
        "an empty history set has no stride",
    )?;
    require(
        mneme_eval::entry::scalingstages::generator::target_indices(
            mneme_eval::entry::scalingstages::generator::VaultNotes(0),
            mneme_eval::entry::scalingstages::generator::CallCount(0),
        )
        .is_err(),
        "a vault without notes has no target sequence",
    )?;
    require(
        mneme_eval::entry::scalingstages::generator::target_stride(1) == Some(397),
        "a one-member set takes the first stride",
    )?;
    require(
        mneme_eval::entry::scalingstages::profiler::parse_load_centis("3.999") == Some(399)
            && mneme_eval::entry::scalingstages::profiler::parse_load_centis("4.00") == Some(400)
            && mneme_eval::entry::scalingstages::profiler::parse_load_centis("12") == Some(1_200)
            && mneme_eval::entry::scalingstages::profiler::parse_load_centis("-1").is_none(),
        "loads parse to hundredths, rounded down",
    )
}

const MS: u64 = 1_000_000;
const ZFS: &str = "zfs";
/// A `host_id` of the benchmark host the fixtures share.
const HOST: &str = "a1b2c3d4e5f60718293a4b5c6d7e8f90a1b2c3d4e5f60718293a4b5c6d7e8f90";
/// A `storage_id` of the benchmark dataset the fixtures share.
const STORAGE: &str = "5a7e5a7e5a7e5a7e5a7e5a7e5a7e5a7e5a7e5a7e5a7e5a7e5a7e5a7e5a7e5a7e";
/// The `vendor/rats` revision the fixtures compiled, at its flake pin.
const RATS: &str = "d0d0d0d0d0d0d0d0d0d0d0d0d0d0d0d0d0d0d0d0";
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
    let calls = mneme_eval::entry::scalingstages::generator::CallCount(u64::try_from(calls)?);
    Ok(mneme_eval::entry::scalingstages::generator::target_indices(
        mneme_eval::entry::scalingstages::generator::VaultNotes(notes),
        calls,
    )?
    .into_iter()
    .map(mneme_eval::entry::scalingstages::generator::note_path)
    .collect())
}

/// The seed binding of a `notes`-note fixture vault.
fn seed_binding(notes: u64) -> mneme_eval::entry::scalingstages::corpus::SeedBinding {
    mneme_eval::entry::scalingstages::corpus::SeedBinding {
        format: mneme_eval::entry::scalingstages::corpus::SEED_BINDING_FORMAT.to_owned(),
        schema_version: mneme_eval::entry::scalingstages::corpus::SEED_SCHEMA_VERSION,
        generator_seed: 169,
        note_count: notes,
        history_notes: mneme_eval::entry::scalingstages::generator::history_notes(notes),
        history_revisions: mneme_eval::entry::scalingstages::generator::HISTORY_REVISIONS,
        vault_starting_revision: format!("{notes:032x}"),
    }
}

/// The benchmark host, dataset and clean build every fixture tier shares.
fn host(load: u64) -> mneme_eval::entry::scalingstages::environment::HostMetadata {
    mneme_eval::entry::scalingstages::environment::HostMetadata {
        timestamp_unix_s: 0,
        host_id: Some(HOST.to_owned()),
        load1_centis: Some(load),
        filesystem: Some(ZFS.to_owned()),
        ledger_filesystem: Some(ZFS.to_owned()),
        storage_split: Some(false),
        storage_id: Some(STORAGE.to_owned()),
        platform: "x86_64-linux".to_owned(),
        build: mneme_eval::entry::scalingstages::environment::BuildIdentity {
            executable_sha256: "e".repeat(64),
            compiled_engine_rev: "c".repeat(40),
            source_origin: mneme_eval::entry::scalingstages::environment::SourceOrigin::Git,
            build_source_rev: "b".repeat(40),
            build_source_dirty: Some(false),
            rats_rev: RATS.to_owned(),
            rats_dirty: Some(false),
            rats_pinned_rev: RATS.to_owned(),
            cargo_lock_blake3: LOCK_BLAKE3.to_owned(),
        },
    }
}

/// A valid report of one tier: two measured calls per operation, the first
/// at `p50` and the second at `p95` (the save at `save_p95`), each
/// targeting the note the driver's deterministic sequence names.
fn tier(spec: Tier) -> Result<mneme_eval::entry::scalingstages::schema::MeasureReport> {
    let Tier {
        notes,
        p50,
        save_p95,
        load,
    } = spec;
    let seed = seed_binding(notes);
    let paths = target_paths(notes, 2)?;
    let mut operations = Vec::with_capacity(5);
    for name in mneme_eval::entry::scalingstages::schema::OPERATIONS {
        let p95 = if name == "save" { save_p95 } else { p50 };
        let calls = [p50, p95]
            .into_iter()
            .zip(0..)
            .zip(&paths)
            .map(
                |((elapsed_ns, sample), path)| mneme_eval::entry::scalingstages::schema::CallRecord {
                    sample,
                    warmup: false,
                    elapsed_ns,
                    load1_centis: Some(load),
                    target: (name != "startup_recovery").then(|| path.clone()),
                    snapshot_builds:
                        mneme_eval::entry::scalingstages::schema::SnapshotCount::UnknownPendingEngineHook,
                },
            )
            .collect();
        operations.push(
            mneme_eval::entry::scalingstages::schema::OperationReport::from_calls(
                name, calls, None,
            )?,
        );
    }
    assert_eq!(
        operations.len(),
        mneme_eval::entry::scalingstages::schema::OPERATIONS.len(),
        "one report per operation"
    );
    assert_eq!(paths.len(), 2, "two calls per operation");
    Ok(mneme_eval::entry::scalingstages::schema::MeasureReport {
        format: mneme_eval::entry::scalingstages::schema::REPORT_FORMAT.to_owned(),
        version: mneme_eval::entry::scalingstages::schema::REPORT_VERSION,
        notes,
        warmup: 0,
        samples: 2,
        admission_load1_centis: 400,
        seed_binding_sha256: seed.sha256()?,
        seed,
        host: host(load),
        load1_end_centis: Some(load),
        admitted: load < 400,
        operations,
        unmeasured: Vec::new(),
    })
}

/// The three tiers of a flat curve that passes every check.
fn flat() -> Result<[mneme_eval::entry::scalingstages::schema::MeasureReport; 3]> {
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
fn scaled_tier(load: u64) -> Result<mneme_eval::entry::scalingstages::schema::MeasureReport> {
    tier(Tier {
        notes: 100_000,
        p50: 39 * MS,
        save_p95: 49 * MS,
        load,
    })
}

fn gate(
    tiers: &[mneme_eval::entry::scalingstages::schema::MeasureReport; 3],
) -> mneme_eval::entry::scalingstages::policy::GateVerdict {
    let [baseline, middle, scaled] = tiers;
    mneme_eval::entry::scalingstages::policy::FROZEN_RULE.evaluate([
        mneme_eval::entry::scalingstages::policy::TierInput::Report(baseline),
        mneme_eval::entry::scalingstages::policy::TierInput::Report(middle),
        mneme_eval::entry::scalingstages::policy::TierInput::Report(scaled),
    ])
}

fn failed(
    verdict: &mneme_eval::entry::scalingstages::policy::GateVerdict,
) -> Vec<(String, Option<String>, Option<u64>)> {
    verdict
        .outcomes
        .iter()
        .filter(|outcome| {
            outcome.status != mneme_eval::entry::scalingstages::policy::RuleStatus::Pass
        })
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
    report: &'a mut mneme_eval::entry::scalingstages::schema::MeasureReport,
    name: &str,
) -> Result<&'a mut mneme_eval::entry::scalingstages::schema::OperationReport> {
    Ok(report
        .operations
        .iter_mut()
        .find(|operation| operation.operation == name)
        .ok_or(name.to_owned())?)
}

/// Replace one operation's calls and rederive its summary.
fn set_calls(
    report: &mut mneme_eval::entry::scalingstages::schema::MeasureReport,
    name: &str,
    elapsed: [u64; 2],
) -> Result {
    let target = operation(report, name)?;
    for (call, elapsed_ns) in target.calls.iter_mut().zip(elapsed) {
        call.elapsed_ns = elapsed_ns;
    }
    *target = mneme_eval::entry::scalingstages::schema::OperationReport::from_calls(
        name,
        target.calls.clone(),
        None,
    )?;
    Ok(())
}

/// Point every note-targeting call of `name` at the given paths, leaving its
/// durations and summary as they are.
fn set_targets(
    report: &mut mneme_eval::entry::scalingstages::schema::MeasureReport,
    name: &str,
    paths: &[String],
) -> Result {
    for (call, path) in operation(report, name)?.calls.iter_mut().zip(paths) {
        call.target = Some(path.clone());
    }
    Ok(())
}

/// The validation problems of a 100,000-note report.
fn problems(report: &mneme_eval::entry::scalingstages::schema::MeasureReport) -> Vec<String> {
    mneme_eval::entry::scalingstages::policy::FROZEN_RULE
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
            outcome.rule == "p50_ratio"
                && outcome.status == mneme_eval::entry::scalingstages::policy::RuleStatus::Pass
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

    let verdict = mneme_eval::entry::scalingstages::policy::FROZEN_RULE.evaluate([
        mneme_eval::entry::scalingstages::policy::TierInput::Report(&baseline),
        mneme_eval::entry::scalingstages::policy::TierInput::Missing,
        mneme_eval::entry::scalingstages::policy::TierInput::Report(&scaled),
    ]);
    let failures = failed(&verdict);
    require(
        !verdict.passed
            && failures.contains(&("report_valid".to_owned(), None, Some(10_000)))
            && failures.contains(&("save_p95".to_owned(), Some("save".to_owned()), Some(10_000)))
            && failures.contains(&("comparable".to_owned(), None, None)),
        "a missing 10,000-note report fails the combined gate",
    )?;
    let verdict = mneme_eval::entry::scalingstages::policy::FROZEN_RULE.evaluate([
        mneme_eval::entry::scalingstages::policy::TierInput::Report(&baseline),
        mneme_eval::entry::scalingstages::policy::TierInput::Unreadable("truncated JSON"),
        mneme_eval::entry::scalingstages::policy::TierInput::Report(&scaled),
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
        !verdict.passed
            && tail.status == mneme_eval::entry::scalingstages::policy::RuleStatus::Diagnostic,
        "a save tail within the limit off ZFS is a diagnostic, not a pass",
    )?;
    middle.host.filesystem = None;
    require(
        !gate(&[baseline.clone(), middle, scaled.clone()]).passed,
        "an unknown file system does not qualify",
    )?;
    let mut middle = flat()?[1].clone();
    middle.host.ledger_filesystem = Some("ext4".to_owned());
    require(
        !gate(&[baseline, middle, scaled]).passed,
        "a save tail whose .mneme ledger is off ZFS does not qualify",
    )
}

#[test]
fn the_gate_recomputes_summaries_from_raw_calls() -> Result {
    let tampered = |change: &dyn Fn(
        &mut mneme_eval::entry::scalingstages::schema::MeasureReport,
    ) -> Result|
     -> Result<bool> {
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
        mneme_eval::entry::scalingstages::generator::note_path(0),
        mneme_eval::entry::scalingstages::generator::note_path(39_700),
    ];
    require(
        target_paths(100_000, 2)? == [first.clone(), second.clone()],
        "the 100,000-note sequence starts at note 0 and steps 397 history members",
    )?;
    let rejected =
        |report: mneme_eval::entry::scalingstages::schema::MeasureReport, what: &str| -> Result {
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
    let by_sample = vec![
        mneme_eval::entry::scalingstages::generator::note_path(0),
        mneme_eval::entry::scalingstages::generator::note_path(1),
    ];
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
    let found = mneme_eval::entry::scalingstages::policy::FROZEN_RULE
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
    let all = |change: &dyn Fn(&mut mneme_eval::entry::scalingstages::schema::MeasureReport)| -> Result<[mneme_eval::entry::scalingstages::schema::MeasureReport; 3]> {
        let mut tiers = flat()?;
        tiers.iter_mut().for_each(change);
        Ok(tiers)
    };
    let malformed = |tiers: &[mneme_eval::entry::scalingstages::schema::MeasureReport; 3],
                     field: &str,
                     what: &str|
     -> Result {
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
    )?;
    malformed(
        &all(&|report| report.host.build.rats_rev = "d".repeat(39))?,
        "rats_rev",
        "an abbreviated vendor/rats revision is rejected",
    )?;
    malformed(
        &all(&|report| report.host.build.rats_pinned_rev = "main".to_owned())?,
        "rats_pinned_rev",
        "a symbolic rats pin is rejected",
    )?;
    malformed(
        &all(&|report| report.host.build.rats_rev = "unknown".to_owned())?,
        "rats_dirty",
        "a vendor/rats cleanliness reading without its revision is rejected",
    )?;
    malformed(
        &all(&|report| report.host.storage_id = Some("zroot/bench".to_owned()))?,
        "storage_id",
        "a storage identity that is not a digest is rejected",
    )?;
    malformed(
        &all(&|report| {
            report.host.build.source_origin =
                mneme_eval::entry::scalingstages::environment::SourceOrigin::Unknown
        })?,
        "source_origin",
        "revisions recorded without any source are rejected",
    )?;
    malformed(
        &all(&|report| {
            report.host.build.source_origin =
                mneme_eval::entry::scalingstages::environment::SourceOrigin::BuildInput;
            report.host.build.rats_dirty = Some(true);
        })?,
        "source_origin",
        "a build input recorded as dirty is rejected",
    )?;
    malformed(
        &all(&|report| {
            report.host.build.source_origin =
                mneme_eval::entry::scalingstages::environment::SourceOrigin::UnverifiedBuildInput;
        })?,
        "source_origin",
        "an unverified build input recorded as confirmed clean is rejected",
    )
}

#[test]
fn unknown_or_dirty_provenance_is_diagnostic() -> Result {
    let diagnostic =
        |change: &dyn Fn(&mut mneme_eval::entry::scalingstages::schema::MeasureReport),
         what: &str|
         -> Result {
            let mut tiers = flat()?;
            tiers.iter_mut().for_each(change);
            let [_, _, scaled] = &tiers;
            require(problems(scaled).is_empty(), what)?;
            let verdict = gate(&tiers);
            let provenance: Vec<mneme_eval::entry::scalingstages::policy::RuleStatus> = verdict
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
                    && provenance
                        == vec![
                            mneme_eval::entry::scalingstages::policy::RuleStatus::Diagnostic;
                            3
                        ],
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
    )?;
    diagnostic(
        &|report| report.host.build.rats_dirty = Some(true),
        "a dirty vendor/rats is a diagnostic",
    )?;
    diagnostic(
        &|report| report.host.build.rats_dirty = None,
        "an unknown vendor/rats cleanliness is a diagnostic",
    )?;
    diagnostic(
        &|report| {
            report.host.build.rats_rev = "unknown".to_owned();
            report.host.build.rats_dirty = None;
        },
        "an unknown vendor/rats revision is a diagnostic",
    )?;
    diagnostic(
        &|report| report.host.build.rats_rev = "e".repeat(40),
        "a clean vendor/rats at another revision than the flake pin is a diagnostic",
    )?;
    diagnostic(
        &|report| report.host.build.rats_pinned_rev = "unknown".to_owned(),
        "an unknown flake pin is a diagnostic",
    )?;
    diagnostic(
        &|report| {
            let build = &mut report.host.build;
            build.source_origin =
                mneme_eval::entry::scalingstages::environment::SourceOrigin::Unknown;
            build.build_source_rev = "unknown".to_owned();
            build.build_source_dirty = None;
            build.rats_rev = "unknown".to_owned();
            build.rats_dirty = None;
        },
        "a git-less build without supplied revisions is a diagnostic",
    )?;
    diagnostic(
        &|report| {
            let build = &mut report.host.build;
            build.source_origin =
                mneme_eval::entry::scalingstages::environment::SourceOrigin::UnverifiedBuildInput;
            build.build_source_dirty = None;
            build.rats_dirty = None;
        },
        "revisions supplied without git to confirm them are a diagnostic",
    )?;
    diagnostic(
        &|report| {
            let build = &mut report.host.build;
            build.source_origin =
                mneme_eval::entry::scalingstages::environment::SourceOrigin::UnverifiedBuildInput;
            build.rats_dirty = None;
        },
        "an unconfirmed vendor/rats is a diagnostic even when git confirmed the app",
    )?;
    let mut tiers = flat()?;
    for report in &mut tiers {
        report.host.build.source_origin =
            mneme_eval::entry::scalingstages::environment::SourceOrigin::BuildInput;
    }
    require(
        gate(&tiers).passed,
        "clean supplied build inputs at the flake pin qualify",
    )
}

#[test]
fn the_p50_ratio_needs_one_host_one_storage_dataset_and_zfs_at_every_tier() -> Result {
    let ratios_only = |tiers: [mneme_eval::entry::scalingstages::schema::MeasureReport; 3],
                       what: &str|
     -> Result {
        let verdict = gate(&tiers);
        let ratios: Vec<mneme_eval::entry::scalingstages::policy::RuleStatus> = verdict
            .outcomes
            .iter()
            .filter(|outcome| outcome.rule == "p50_ratio")
            .map(|outcome| outcome.status)
            .collect();
        require(
            !verdict.passed
                && failed(&verdict)
                    == mneme_eval::entry::scalingstages::schema::OPERATIONS
                        .iter()
                        .map(|name| {
                            (
                                "p50_ratio".to_owned(),
                                Some((*name).to_owned()),
                                Some(100_000),
                            )
                        })
                        .collect::<Vec<_>>()
                && ratios
                    == vec![mneme_eval::entry::scalingstages::policy::RuleStatus::Diagnostic; 5],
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
    )?;

    // One host, all three tiers on ZFS, but the 1,000-note denominator on
    // another pool than the 10,000- and 100,000-note tiers.
    let mountinfo = "\
22 1 0:21 / / rw,relatime shared:1 - zfs zroot/root rw,xattr,posixacl
45 22 0:40 / /bench rw,relatime shared:20 - zfs fast/bench rw,xattr,posixacl
46 22 0:41 / /slow rw,relatime shared:21 - zfs slow/bench rw,xattr,posixacl
";
    let storage = |path: &str| -> Result<String> {
        let storage = mneme_eval::entry::scalingstages::environment::VaultStorage::in_mountinfo(
            mountinfo,
            std::path::Path::new(path),
        )
        .ok_or_else(|| format!("no mount holds {path}"))?;
        require(
            storage.root.filesystem == ZFS && !storage.is_split(),
            "every tier is on ZFS, its ledger with it",
        )?;
        Ok(storage.storage_id())
    };
    let [mut baseline, mut middle, mut scaled] = flat()?;
    baseline.host.storage_id = Some(storage("/slow/vault-1000")?);
    middle.host.storage_id = Some(storage("/bench/vault-10000")?);
    scaled.host.storage_id = Some(storage("/bench/vault-100000")?);
    require(
        problems(&scaled).is_empty(),
        "a derived storage identity is well-formed",
    )?;
    ratios_only(
        [baseline, middle.clone(), scaled.clone()],
        "a 1,000-note baseline on another ZFS pool makes every ratio a diagnostic",
    )?;
    let mut baseline = flat()?[0].clone();
    baseline.host.storage_id = Some(storage("/bench/vault-1000")?);
    require(
        gate(&[baseline.clone(), middle.clone(), scaled.clone()]).passed,
        "three tiers on one dataset qualify",
    )?;
    baseline.host.storage_id = None;
    baseline.host.storage_split = None;
    ratios_only(
        [baseline, middle, scaled],
        "an unidentified 1,000-note storage makes every ratio a diagnostic",
    )
}

#[test]
fn storage_identity_names_the_datasets_holding_the_vault_and_its_ledger() -> Result {
    let mountinfo = "\
22 1 0:21 / / rw,relatime shared:1 - zfs zroot/root rw,xattr,posixacl
45 22 0:40 / /bench rw,relatime shared:20 - zfs fast/bench rw,xattr,posixacl
46 22 0:41 / /bench\\040slow rw,relatime shared:21 - zfs slow/bench rw,xattr,posixacl
47 45 0:42 / /bench rw,relatime shared:22 - zfs fast/remounted rw,xattr,posixacl
48 47 0:43 / /bench/split/.mneme rw,relatime shared:23 - zfs slow/ledger rw,xattr,posixacl
";
    let mount = |path: &str| {
        mneme_eval::entry::scalingstages::environment::mount_in(
            mountinfo,
            std::path::Path::new(path),
        )
        .ok_or_else(|| format!("no mount holds {path}"))
    };
    let storage = |path: &str| {
        mneme_eval::entry::scalingstages::environment::VaultStorage::in_mountinfo(
            mountinfo,
            std::path::Path::new(path),
        )
        .ok_or_else(|| format!("no mount holds {path}"))
    };
    let bench = mount("/bench/vault-1000")?;
    require(
        bench.source == "fast/remounted" && bench.device == "0:42",
        "the last mount on a point is the one in use",
    )?;
    let slow = mount("/bench\\040slow/vault-1000")?;
    require(
        slow.source == "slow/bench",
        "an escaped mount point matches its escaped path",
    )?;
    require(
        mount("/benchmark/vault")?.source == "zroot/root",
        "mount points match whole path components",
    )?;
    let (together, slow) = (
        storage("/bench/vault-1000")?,
        storage("/bench\\040slow/vault")?,
    );
    require(
        together.storage_id() == storage("/bench/vault-100000")?.storage_id()
            && together.storage_id() != slow.storage_id()
            && together.storage_id().len() == 64
            && !together.storage_id().contains("fast")
            && !together.is_split(),
        "one dataset has one storage digest, another dataset another",
    )?;
    let split = storage("/bench/split")?;
    require(
        split.root == bench && split.ledger.source == "slow/ledger" && split.is_split(),
        "a ledger on its own child mount is split from the vault root",
    )?;
    require(
        split.storage_id() != together.storage_id(),
        "the ledger's dataset is bound into the storage digest",
    )
}

#[test]
fn a_split_or_different_ledger_mount_fails_qualifying_comparison() -> Result {
    // The 1,000-note vault root shares the benchmark dataset with the other
    // tiers, but its .mneme ledger sits on a slower child mount.
    let mountinfo = "\
22 1 0:21 / / rw,relatime shared:1 - zfs zroot/root rw,xattr,posixacl
45 22 0:40 / /bench rw,relatime shared:20 - zfs fast/bench rw,xattr,posixacl
46 45 0:41 / /bench/vault-1000/.mneme rw,relatime shared:21 - zfs slow/ledger rw,xattr,posixacl
";
    let record = |report: &mut mneme_eval::entry::scalingstages::schema::MeasureReport,
                  path: &str|
     -> Result {
        let storage = mneme_eval::entry::scalingstages::environment::VaultStorage::in_mountinfo(
            mountinfo,
            std::path::Path::new(path),
        )
        .ok_or_else(|| format!("no mount holds {path}"))?;
        report.host.filesystem = Some(storage.root.filesystem.clone());
        report.host.ledger_filesystem = Some(storage.ledger.filesystem.clone());
        report.host.storage_split = Some(storage.is_split());
        report.host.storage_id = Some(storage.storage_id());
        Ok(())
    };
    let ratio_statuses = |verdict: &mneme_eval::entry::scalingstages::policy::GateVerdict| {
        verdict
            .outcomes
            .iter()
            .filter(|outcome| outcome.rule == "p50_ratio")
            .map(|outcome| outcome.status)
            .collect::<Vec<_>>()
    };
    let diagnostic = vec![mneme_eval::entry::scalingstages::policy::RuleStatus::Diagnostic; 5];

    let [mut baseline, mut middle, mut scaled] = flat()?;
    record(&mut baseline, "/bench/vault-1000")?;
    record(&mut middle, "/bench/vault-10000")?;
    record(&mut scaled, "/bench/vault-100000")?;
    require(
        baseline.host.storage_split == Some(true)
            && middle.host.storage_split == Some(false)
            && baseline.host.storage_id != middle.host.storage_id
            && middle.host.storage_id == scaled.host.storage_id,
        "the split ledger is recorded and changes the 1,000-note storage digest",
    )?;
    require(
        problems(&scaled).is_empty()
            && mneme_eval::entry::scalingstages::policy::FROZEN_RULE
                .validate(&baseline, 1_000)
                .is_ok(),
        "derived storage records are well-formed",
    )?;
    let verdict = gate(&[baseline.clone(), middle.clone(), scaled.clone()]);
    require(
        !verdict.passed && ratio_statuses(&verdict) == diagnostic,
        "a 1,000-note ledger on a split mount makes every ratio a diagnostic",
    )?;

    let mut unsplit = baseline.clone();
    unsplit.host.storage_split = Some(false);
    let verdict = gate(&[unsplit, middle.clone(), scaled.clone()]);
    require(
        !verdict.passed && ratio_statuses(&verdict) == diagnostic,
        "a 1,000-note storage digest binding a different ledger dataset is a diagnostic",
    )?;

    let mut split_middle = middle.clone();
    split_middle.host.storage_split = Some(true);
    let mut aligned = baseline.clone();
    aligned.host.storage_split = Some(true);
    aligned.host.storage_id = middle.host.storage_id.clone();
    let verdict = gate(&[aligned, split_middle, scaled.clone()]);
    let tail = verdict
        .outcomes
        .iter()
        .find(|outcome| outcome.rule == "save_p95" && outcome.notes == Some(10_000))
        .ok_or("10,000-note save tail")?;
    require(
        !verdict.passed
            && ratio_statuses(&verdict) == diagnostic
            && tail.status == mneme_eval::entry::scalingstages::policy::RuleStatus::Diagnostic,
        "a split layout is a diagnostic even when every tier records one storage digest",
    )?;

    let mut unrecorded = scaled.clone();
    unrecorded.host.storage_split = None;
    require(
        problems(&unrecorded)
            .iter()
            .any(|problem| problem.contains("storage_split")),
        "a storage digest without its split reading is rejected",
    )?;
    require(
        gate(&flat()?).passed,
        "three tiers with each ledger on its vault's mount still qualify",
    )
}

#[test]
fn a_mount_beneath_the_vault_splits_its_storage() -> Result {
    // The 1,000-note vault root and its .mneme ledger share the benchmark
    // dataset with the other tiers, but the blobs a timed commit stages sit
    // on a slower child dataset mounted inside the ledger.
    let mountinfo = "\
22 1 0:21 / / rw,relatime shared:1 - zfs zroot/root rw,xattr,posixacl
45 22 0:40 / /bench rw,relatime shared:20 - zfs fast/bench rw,xattr,posixacl
46 45 0:41 / /bench/vault-1000/.mneme/blobs rw,relatime shared:21 - zfs slow/blobs rw,xattr,posixacl
";
    let storage = |path: &str| {
        mneme_eval::entry::scalingstages::environment::VaultStorage::in_mountinfo(
            mountinfo,
            std::path::Path::new(path),
        )
        .ok_or_else(|| format!("no mount holds {path}"))
    };
    let nested = storage("/bench/vault-1000")?;
    require(
        nested.root.source == "fast/bench"
            && nested.ledger == nested.root
            && nested.has_nested_mount
            && nested.is_split(),
        "a dataset at .mneme/blobs splits a vault whose root and ledger share a mount",
    )?;
    let sibling = storage("/bench/vault-100")?;
    require(
        !sibling.has_nested_mount && !sibling.is_split(),
        "a mount beneath another vault whose name extends this one's does not split it",
    )?;

    let [mut baseline, mut middle, mut scaled] = flat()?;
    for (report, path) in [
        (&mut baseline, "/bench/vault-1000"),
        (&mut middle, "/bench/vault-10000"),
        (&mut scaled, "/bench/vault-100000"),
    ] {
        let tier = storage(path)?;
        report.host.storage_split = Some(tier.is_split());
        report.host.storage_id = Some(tier.storage_id());
    }
    require(
        baseline.host.storage_id == middle.host.storage_id
            && middle.host.storage_id == scaled.host.storage_id
            && baseline.host.storage_split == Some(true)
            && middle.host.storage_split == Some(false),
        "the nested mount leaves the digest alone, so only the split reading tells it apart",
    )?;
    require(
        mneme_eval::entry::scalingstages::policy::FROZEN_RULE
            .validate(&baseline, 1_000)
            .is_ok(),
        "a nested-mount storage record is well-formed",
    )?;
    let mut unsplit = baseline.clone();
    unsplit.host.storage_split = Some(false);
    require(
        gate(&[unsplit, middle.clone(), scaled.clone()]).passed,
        "the same tiers qualify when the 1,000-note vault has no nested mount",
    )?;
    let verdict = gate(&[baseline, middle, scaled]);
    let ratios: Vec<_> = verdict
        .outcomes
        .iter()
        .filter(|outcome| outcome.rule == "p50_ratio")
        .map(|outcome| outcome.status)
        .collect();
    require(
        !verdict.passed
            && ratios == vec![mneme_eval::entry::scalingstages::policy::RuleStatus::Diagnostic; 5],
        "a 1,000-note vault with a nested mount makes every ratio a diagnostic",
    )
}

/// Version 5 drivers recorded `storage_split` without scanning for a mount
/// beneath the vault or its ledger, so three unedited reports from one such
/// driver match each other and would otherwise qualify on storage they never
/// checked.
#[test]
fn version_five_reports_from_before_the_nested_mount_scan_are_rejected() -> Result {
    let current = mneme_eval::entry::scalingstages::schema::REPORT_VERSION;
    require(
        current >= 6,
        "the nested-mount scan is report version 6 or later",
    )?;
    let mut tiers = flat()?;
    for report in &mut tiers {
        report.version = 5;
    }
    let verdict = gate(&tiers);
    let invalid: Vec<_> = failed(&verdict)
        .into_iter()
        .filter(|(rule, _, _)| rule == "report_valid")
        .map(|(_, _, notes)| notes)
        .collect();
    require(
        !verdict.passed && invalid == vec![Some(1_000), Some(10_000), Some(100_000)],
        "every version 5 tier is an invalid report",
    )?;
    require(
        problems(&tiers[2]).iter().any(|problem| {
            problem.contains("version 5 is not") && problem.contains(&format!("version {current}"))
        }),
        "the refusal names the old and the current version",
    )
}

/// Version 6 builds read tracked-file cleanliness from git's index, so a file
/// marked `assume-unchanged` or `skip-worktree` read as clean. Three unedited
/// reports from one such binary match each other, and matching executable
/// hashes show only that one binary ran, not that its builder checked the
/// bytes; the current version is the control.
#[test]
fn version_six_reports_from_before_byte_level_tree_verification_are_rejected() -> Result {
    require(
        mneme_eval::entry::scalingstages::schema::REPORT_VERSION == 7,
        "byte-level tree verification of tracked inputs is report version 7",
    )?;
    let control = flat()?;
    let accepted = gate(&control);
    require(
        accepted.passed && failed(&accepted).is_empty(),
        "three qualifying version 7 reports pass the gate",
    )?;
    let mut tiers = control;
    for report in &mut tiers {
        report.version = 6;
    }
    let verdict = gate(&tiers);
    let invalid: Vec<_> = failed(&verdict)
        .into_iter()
        .filter(|(rule, _, _)| rule == "report_valid")
        .map(|(_, _, notes)| notes)
        .collect();
    require(
        !verdict.passed && invalid == vec![Some(1_000), Some(10_000), Some(100_000)],
        "every version 6 tier is an invalid report",
    )?;
    require(
        problems(&tiers[2])
            .iter()
            .any(|problem| problem.contains("version 6 is not") && problem.contains("version 7")),
        "the refusal names the old and the current version",
    )
}

#[test]
fn an_observed_snapshot_count_is_rejected() -> Result {
    let [baseline, middle, scaled] = flat()?;
    let mut value = serde_json::to_value(&scaled)?;
    let refresh = mneme_eval::entry::scalingstages::schema::OPERATIONS
        .iter()
        .position(|name| *name == "refresh")
        .ok_or("refresh")?;
    *value
        .pointer_mut(&format!("/operations/{refresh}/calls/1/snapshot_builds"))
        .ok_or("a timed call")? = serde_json::json!({ "observed": 0 });
    let forged: mneme_eval::entry::scalingstages::schema::MeasureReport =
        serde_json::from_value(value)?;
    require(
        forged
            .operation("refresh")
            .and_then(|operation| operation.calls.get(1))
            .map(|call| call.snapshot_builds)
            == Some(mneme_eval::entry::scalingstages::schema::SnapshotCount::Observed(0)),
        "the forged count parses",
    )?;
    require(
        problems(&forged)
            .iter()
            .any(|problem| problem.contains("refresh call 1 records snapshot_builds")),
        "the validator names the call that claims an observed count",
    )?;
    let verdict = gate(&[baseline, middle, forged]);
    require(
        !verdict.passed
            && failed(&verdict).contains(&("report_valid".to_owned(), None, Some(100_000))),
        "a report claiming an observed snapshot count fails the gate",
    )
}

#[test]
fn a_noncanonical_seed_revision_is_rejected() -> Result {
    for revision in [
        String::new(),
        "z".repeat(32),
        "A".repeat(32),
        "a".repeat(31),
        "a".repeat(64),
    ] {
        let mut report = scaled_tier(100)?;
        report.seed.vault_starting_revision = revision.clone();
        report.seed_binding_sha256 = report.seed.sha256()?;
        require(
            problems(&report)
                .iter()
                .any(|problem| problem.contains("vault_starting_revision")),
            &format!("vault_starting_revision {revision:?} is rejected"),
        )?;
    }
    require(
        problems(&scaled_tier(100)?).is_empty(),
        "a canonical 32-digit revision is accepted",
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
            mneme_eval::entry::scalingstages::schema::CallRecord {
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
        *operation = mneme_eval::entry::scalingstages::schema::OperationReport::from_calls(
            &operation.operation,
            calls,
            None,
        )?;
    }
    require(
        failed(&gate(&[baseline, middle, longer])) == single_failure("comparable", None, None),
        "reports of different sampling protocols are not compared",
    )
}

/// The source-tree reading `mneme-build-info/build.rs` compiles into the provenance fields.
#[path = "../../../mneme-build-info/build/provenance.rs"]
mod provenance;

/// Run `git` in the scratch repository at `root`, with no user configuration.
fn scratch_git(root: &std::path::Path, arguments: &[&str]) -> Result<String> {
    let output = std::process::Command::new("git")
        .arg("-C")
        .arg(root)
        .args(["-c", "user.name=mneme", "-c", "user.email=mneme@invalid"])
        .args([
            "-c",
            "commit.gpgsign=false",
            "-c",
            "core.hooksPath=/dev/null",
        ])
        .args(arguments)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .output()?;
    require(
        output.status.success(),
        "git runs in the scratch repository",
    )?;
    Ok(String::from_utf8(output.stdout)?)
}

/// A changed tracked file reads as dirty from its bytes even where the index
/// hides the change from `git status`: marked `assume-unchanged` or
/// `skip-worktree`, or a symlink given another target.
#[test]
fn a_tracked_file_the_index_hides_still_reads_as_dirty() -> Result {
    let scratch = tempfile::tempdir()?;
    let root = scratch.path();
    let library = root.join("ratcore/src/lib.rs");
    let link = root.join("ratcore/lib.rs");
    let original = "pub fn answer() -> u8 {\n    42\n}\n";
    let edited = "pub fn answer() -> u8 {\n    41\n}\n";
    std::fs::create_dir_all(root.join("ratcore/src"))?;
    std::fs::write(&library, original)?;
    std::os::unix::fs::symlink("src/lib.rs", &link)?;
    scratch_git(root, &["init", "--quiet", "--object-format=sha1"])?;
    scratch_git(root, &["add", "."])?;
    scratch_git(root, &["commit", "--quiet", "--no-verify", "-m", "pin"])?;
    let head = scratch_git(root, &["rev-parse", "HEAD"])?;
    let read = || provenance::git_tree(root, &[]);
    let clean = read();
    require(
        clean.rev.as_deref() == Some(head.trim()) && clean.dirty == Some(false),
        "every on-disk blob hashes to the object name HEAD records",
    )?;

    for flag in ["--assume-unchanged", "--skip-worktree"] {
        scratch_git(root, &["update-index", flag, "ratcore/src/lib.rs"])?;
        std::fs::write(&library, edited)?;
        require(
            scratch_git(root, &["status", "--porcelain"])?.is_empty(),
            "the index hides the edit from git status",
        )?;
        require(read().dirty == Some(true), "the edited bytes read as dirty")?;
        std::fs::write(&library, original)?;
        require(
            read().dirty == Some(false),
            "the restored bytes read as clean",
        )?;
        let unflag = flag.replacen("--", "--no-", 1);
        scratch_git(root, &["update-index", &unflag, "ratcore/src/lib.rs"])?;
    }

    scratch_git(
        root,
        &["update-index", "--assume-unchanged", "ratcore/lib.rs"],
    )?;
    std::fs::remove_file(&link)?;
    std::os::unix::fs::symlink("src/main.rs", &link)?;
    require(
        scratch_git(root, &["status", "--porcelain"])?.is_empty(),
        "the index hides the retargeted link from git status",
    )?;
    require(
        read().dirty == Some(true),
        "a retargeted symlink reads as dirty",
    )?;
    std::fs::remove_file(&link)?;
    std::fs::write(&link, "src/lib.rs")?;
    require(
        read().dirty == Some(true),
        "a regular file standing in for a symlink reads as dirty",
    )
}

/// An ignored directory explicitly passed in `excluded` (such as the app's
/// `/vendor/` directory holding `vendor/rats`) must not mark the enclosing
/// tree dirty even though `git status --ignored=matching` still emits
/// `!! vendor/`, while ignored non-artifact files outside `excluded` still do.
#[test]
fn excluded_ignored_directory_does_not_mark_app_tree_dirty() -> Result {
    let scratch = tempfile::tempdir()?;
    let root = scratch.path();
    std::fs::write(root.join(".gitignore"), "/vendor/\n/ignored-other/\n")?;
    std::fs::write(root.join("lib.rs"), "pub fn ok() {}\n")?;
    scratch_git(root, &["init", "--quiet", "--object-format=sha1"])?;
    scratch_git(root, &["add", "."])?;
    scratch_git(root, &["commit", "--quiet", "--no-verify", "-m", "pin"])?;
    let head = scratch_git(root, &["rev-parse", "HEAD"])?;

    std::fs::create_dir_all(root.join("vendor/rats"))?;
    std::fs::write(root.join("vendor/rats/lib.rs"), "// pinned rats\n")?;
    let excluded = provenance::git_tree(root, &["vendor"]);
    require(
        excluded.rev.as_deref() == Some(head.trim()) && excluded.dirty == Some(false),
        "an ignored excluded vendor/ directory must not mark the app tree dirty",
    )?;
    require(
        provenance::git_tree(root, &[]).dirty == Some(true),
        "without excluding vendor/, an ignored vendor/ directory still reads as dirty",
    )?;

    std::fs::create_dir_all(root.join("ignored-other"))?;
    std::fs::write(root.join("ignored-other/extra.rs"), "// extra\n")?;
    require(
        provenance::git_tree(root, &["vendor"]).dirty == Some(true),
        "an ignored non-artifact outside excluded still reads as dirty",
    )
}

/// First-journey desktop operations (`open_note`, `save`, `refresh`,
/// `history_page`, and `read_history_revision`) on a seeded multi-note vault
/// must remain byte-for-byte equivalent to canonical full-snapshot reads.
#[test]
fn first_journey_single_note_paths_match_canonical_reads() -> Result {
    let temp = tempfile::tempdir()?;
    let vault_dir = temp.path().join("vault");
    mneme_eval::entry::scalingstages::corpus::seed_vault(
        &mneme_eval::entry::scalingstages::corpus::SeedOptions {
            vault: vault_dir.clone(),
            notes: 40,
            seed: 169,
            executable: executable()?,
        },
    )?;
    let scope = mneme_core::ScopeId::new(mneme_core::ScopeClass::User, "first-journey")?;
    let vault = mneme_app::notes::Vault::ensure_folder(&vault_dir, "first-journey-stages", scope)?;
    let catalog = vault.catalog()?;
    let target_note = catalog
        .notes
        .first()
        .ok_or("seeded vault must contain notes")?;
    let target = target_note.document;
    let target_path = target_note
        .path
        .clone()
        .ok_or("seeded note must carry a path")?;

    // Compare `open_note` against a full canonical DocumentReads session.
    let mut controller = vault.open_note(target)?;
    let mut canonical_ws = mneme_store::Workspace::open(
        vault.root(),
        mneme_store::WorkspaceConfig::new(
            Box::new(mneme_store::SystemClock),
            Box::new(mneme_store::NoFaults),
        ),
    )?;
    let reads = mneme_doc::Documents::new(&mut canonical_ws).current_reads()?;
    let canonical_view = reads.document(target)?;
    let canonical_source = String::from_utf8(reads.source_bytes(target)?)?;
    require(
        controller.state().revision == reads.revision()
            && controller.state().generation == reads.eligibility_generation()
            && controller.state().title == canonical_view.title
            && controller.state().path == target_path
            && controller.state().source == canonical_source
            && controller.state().source_pin == canonical_view.source,
        "open_note matches canonical DocumentReads byte-for-byte",
    )?;

    // Save + refresh match canonical committed bytes and working file.
    let edited = format!("{}\nParity check edit.\n", controller.draft_source());
    controller.set_draft(edited.as_str())?;
    let outcome = controller
        .apply(mneme_app::model::views::runtime::UiIntent::SaveDraft)?
        .ok_or("save returned no outcome")?;
    require(
        outcome.status == "committed"
            && outcome.publication == "published"
            && controller.state().source == edited
            && std::fs::read_to_string(vault_dir.join(&target_path))? == edited,
        "save publishes exact bytes and updates controller state",
    )?;
    controller.apply(mneme_app::model::views::runtime::UiIntent::Refresh)?;
    require(
        controller.state().revision == outcome.revision && controller.state().source == edited,
        "refresh reloads the exact saved revision",
    )?;

    // History page and history revision source match the seeded + saved history.
    let page = vault.history_page(target, None)?;
    require(
        page.revision == outcome.revision
            && u64::try_from(page.entries.len())?
                > mneme_eval::entry::scalingstages::generator::HISTORY_REVISIONS
            && page
                .entries
                .first()
                .map(|entry| entry.current_minus_revision_bytes)
                == Some(0),
        "history_page exposes all seeded revisions plus the new save",
    )?;
    let newest = page.entries.first().ok_or("newest history entry")?;
    let newest_source = vault.read_history_revision(target, newest.sequence)?;
    let prior = page.entries.get(1).ok_or("prior history entry")?;
    let prior_source = vault.read_history_revision(target, prior.sequence)?;
    require(
        newest_source.source == edited && prior_source.source == canonical_source,
        "history revision sources match the saved and pre-save bytes exactly",
    )
}
