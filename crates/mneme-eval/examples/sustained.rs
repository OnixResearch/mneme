//! Synthetic sustained-workload driver. See docs/benchmarks.md.
#![forbid(unsafe_code)]

mod sustained_support;

use std::io::Write;

type Result<T, E = Box<dyn std::error::Error>> = std::result::Result<T, E>;

/// Orthogonal workload dimensions; the configuration is retained in each report.
#[derive(Clone, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Parameters {
    live_records: u64,
    historical_revisions: u64,
    source_count: u64,
    source_bytes: usize,
    scopes: u64,
    repetitions: u32,
    mixed_cycles: u32,
    storage_medium: String,
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct Sample {
    operation: String,
    ownership: String,
    iteration: u32,
    microseconds: u128,
    succeeded: bool,
    outcome: &'static str,
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct Report {
    format: &'static str,
    version: u32,
    parameters: Parameters,
    // v1 uses BLAKE3 under historical wire names. Keep both bytes and names stable.
    #[serde(rename = "executableSha256")]
    executable_blake3: String,
    #[serde(rename = "cargoLockSha256")]
    cargo_lock_blake3: &'static str,
    platform: String,
    failure: Option<String>,
    samples: Vec<Sample>,
    ledger_bytes: u64,
    wal_bytes: u64,
    resident_peak_kib: Option<u64>,
    unmeasured: Vec<&'static str>,
}

fn main() -> std::process::ExitCode {
    match execute() {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("sustained: {error}");
            std::process::ExitCode::FAILURE
        }
    }
}

fn execute() -> Result<()> {
    let [operation, configuration, root, output] = read_arguments()?;
    let parameters: Parameters = serde_json::from_slice(&std::fs::read(configuration)?)?;
    validate_parameters(&parameters)?;
    let root = std::path::Path::new(&root);
    let mut samples = Vec::new();
    let outcome = match operation.to_str() {
        Some("seed") => seed(root, &parameters, &mut samples),
        Some("measure") => measure(root, &parameters, &mut samples),
        Some("mixed") => sustained_support::mixed(root, &parameters, &mut samples),
        _ => return Err("unknown workload operation".into()),
    };
    let report = build_report(root, parameters, &outcome, samples)?;
    write_report(std::path::Path::new(&output), &report)?;
    outcome
}

#[allow(unknown_lints, ambient_env)] // the standalone benchmark reads its command-line inputs
fn read_arguments() -> Result<[std::ffi::OsString; 4]> {
    let mut arguments = std::env::args_os().skip(1);
    match [
        arguments.next(),
        arguments.next(),
        arguments.next(),
        arguments.next(),
        arguments.next(),
    ] {
        [
            Some(operation),
            Some(configuration),
            Some(root),
            Some(output),
            None,
        ] => Ok([operation, configuration, root, output]),
        _ => Err("usage: sustained seed|measure|mixed CONFIG.json WORKSPACE REPORT.json".into()),
    }
}

fn build_report(
    root: &std::path::Path,
    parameters: Parameters,
    outcome: &Result<()>,
    samples: Vec<Sample>,
) -> Result<Report> {
    Ok(Report {
        format: "mneme.sustained-workload",
        version: 1,
        parameters,
        executable_blake3: executable_digest()?,
        cargo_lock_blake3: env!("MNEME_BUILD_LOCK_BLAKE3"),
        platform: format!("{}-{}", std::env::consts::ARCH, std::env::consts::OS),
        failure: outcome.as_ref().err().map(std::string::ToString::to_string),
        samples,
        ledger_bytes: file_length(&root.join("ledger.sqlite3"))?,
        wal_bytes: file_length(&root.join("ledger.sqlite3-wal"))?,
        resident_peak_kib: resident_peak(),
        unmeasured: vec![
            "allocator calls and allocated bytes",
            "kernel block cache coldness (no global cache drop)",
            "per-phase bytes read and hashed",
            "SQLite VM steps and cache hit counts",
        ],
    })
}

fn validate_parameters(parameters: &Parameters) -> Result<()> {
    if parameters.live_records == 0
        || parameters.live_records > 100_000
        || parameters.historical_revisions > 1_000_000
        || parameters.source_count > 1_000
        || parameters.source_bytes > 16 * 1024 * 1024
        || parameters.scopes == 0
        || parameters.scopes > parameters.live_records
        || parameters.repetitions == 0
        || parameters.repetitions > 10_000
        || parameters.mixed_cycles > 1_000
    {
        return Err("parameters exceed the declared synthetic driver bounds".into());
    }
    Ok(())
}

fn write_report(output: &std::path::Path, report: &Report) -> Result<()> {
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(output)?;
    file.write_all(&serde_json::to_vec_pretty(report)?)?;
    file.write_all(b"\n")?;
    file.sync_all()?;
    println!(
        "{} samples; report {}",
        report.samples.len(),
        output.display()
    );
    Ok(())
}

fn executable_digest() -> std::io::Result<String> {
    let digest = blake3::Hasher::new()
        .update_reader(std::fs::File::open(std::env::current_exe()?)?)?
        .finalize();
    Ok(digest.to_string())
}

fn file_length(path: &std::path::Path) -> Result<u64> {
    match std::fs::metadata(path) {
        Ok(metadata) => Ok(metadata.len()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(0),
        Err(error) => Err(error.into()),
    }
}

fn resident_peak() -> Option<u64> {
    std::fs::read_to_string("/proc/self/status")
        .ok()?
        .lines()
        .find_map(|line| {
            let fields: Vec<_> = line.split_whitespace().collect();
            match fields.as_slice() {
                ["VmHWM:", value, "kB"] => value.parse().ok(),
                _ => None,
            }
        })
}

#[allow(unknown_lints, ambient_clock)] // measurement records the workload's elapsed wall time
fn timed<T>(
    samples: &mut Vec<Sample>,
    operation: &str,
    ownership: &str,
    iteration: u32,
    action: impl FnOnce() -> Result<T>,
) -> Result<T> {
    let start = std::time::Instant::now();
    let value = action();
    samples.push(Sample {
        operation: operation.to_owned(),
        ownership: ownership.to_owned(),
        iteration,
        microseconds: start.elapsed().as_micros(),
        succeeded: value.is_ok(),
        outcome: if value.is_ok() { "returned" } else { "error" },
    });
    value
}

fn config() -> mneme_store::WorkspaceConfig {
    mneme_store::WorkspaceConfig {
        clock: Box::new(mneme_store::FixedClock::new(
            mneme_core::Timestamp::from_nanos(1_000),
        )),
        faults: Box::new(mneme_store::NoFaults),
    }
}

fn scope(number: u64) -> Result<mneme_core::ScopeId> {
    Ok(mneme_core::ScopeId::new(
        mneme_core::ScopeClass::Project,
        format!("workload-{number}"),
    )?)
}

fn rid(number: u64) -> mneme_core::RecordId {
    mneme_core::RecordId::from_bytes(u128::from(number).to_le_bytes())
}

fn revision(number: u64) -> mneme_core::RevisionId {
    mneme_core::RevisionId::from_bytes(u128::from(number).to_le_bytes())
}

fn entity(number: u64, serial: u64, scope: mneme_core::ScopeId) -> mneme_store::RecordDraft {
    let fixture = mneme_core::fixtures::entity();
    mneme_store::RecordDraft {
        schema_version: fixture.schema_version,
        kind: fixture.kind,
        record_id: rid(number),
        revision_id: revision(serial),
        predecessor: None,
        scope,
        payload: fixture.payload,
    }
}

fn command(
    workspace: &mneme_store::Workspace,
    key: String,
    records: Vec<mneme_store::RecordDraft>,
    blobs: Vec<mneme_store::SourceBlobDraft>,
) -> Result<mneme_store::CommitCommand> {
    let scope = records
        .first()
        .map(|record| record.scope.clone())
        .unwrap_or(scope(0)?);
    Ok(mneme_store::CommitCommand {
        base: workspace.current_revision()?,
        actor: "synthetic-workload".to_owned(),
        scope,
        idempotency_key: key,
        records,
        source_blobs: blobs,
        publications: Vec::new(),
        import_candidates: Vec::new(),
        retention: None,
    })
}

fn seed(root: &std::path::Path, parameters: &Parameters, samples: &mut Vec<Sample>) -> Result<()> {
    if parameters.scopes == 0 {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "scope count must be nonzero",
        )
        .into());
    }
    let mut workspace = mneme_store::Workspace::create(root, config())?;
    seed_live_records(&mut workspace, parameters, samples)?;
    seed_history(&mut workspace, parameters, samples)?;
    seed_sources(&mut workspace, parameters, samples)?;
    verify_micro(&workspace, parameters)?;
    Ok(())
}

fn seed_live_records(
    workspace: &mut mneme_store::Workspace,
    parameters: &Parameters,
    samples: &mut Vec<Sample>,
) -> Result<()> {
    for partition in 0..parameters.scopes {
        let records = (1..=parameters.live_records)
            .filter(|number| {
                number
                    .checked_sub(1)
                    .and_then(|number| number.checked_rem(parameters.scopes))
                    .is_some_and(|owner| owner == partition)
            })
            .map(|number| Ok(entity(number, number, scope(partition)?)))
            .collect::<Result<Vec<_>>>()?;
        let command = command(workspace, format!("seed-{partition}"), records, Vec::new())?;
        timed(
            samples,
            "seed-live-records",
            "private",
            u32::try_from(partition)?,
            || Ok(workspace.commit(command)?),
        )?;
    }
    Ok(())
}

fn seed_history(
    workspace: &mut mneme_store::Workspace,
    parameters: &Parameters,
    samples: &mut Vec<Sample>,
) -> Result<()> {
    for serial in 0..parameters.historical_revisions {
        let next = parameters.live_records + serial + 1;
        let mut draft = entity(1, next, scope(0)?);
        draft.predecessor = Some(revision(if serial == 0 { 1 } else { next - 1 }));
        let command = command(
            workspace,
            format!("history-{serial}"),
            vec![draft],
            Vec::new(),
        )?;
        timed(
            samples,
            "seed-history",
            "private",
            u32::try_from(serial)?,
            || Ok(workspace.commit(command)?),
        )?;
    }
    Ok(())
}

fn seed_sources(
    workspace: &mut mneme_store::Workspace,
    parameters: &Parameters,
    samples: &mut Vec<Sample>,
) -> Result<()> {
    for number in 0..parameters.source_count {
        let bytes = format!("synthetic source {number} cedar ").into_bytes();
        let mut content = vec![b'x'; parameters.source_bytes];
        for (target, value) in content.iter_mut().zip(bytes) {
            *target = value;
        }
        let (record, blob) = mneme_memory::build_source(
            rid(2_000_000 + number),
            revision(2_000_000 + number),
            &scope(number.checked_rem(parameters.scopes).ok_or_else(|| {
                std::io::Error::new(
                    std::io::ErrorKind::InvalidInput,
                    "scope count must be nonzero",
                )
            })?)?,
            mneme_memory::SourceOptions {
                bytes: &content,
                media_type: "text/plain",
                entity: None,
                path_hint: None,
            },
        )?;
        let command = command(
            workspace,
            format!("source-{number}"),
            vec![record],
            vec![blob],
        )?;
        timed(
            samples,
            "seed-source",
            "private",
            u32::try_from(number)?,
            || Ok(workspace.commit(command)?),
        )?;
    }
    Ok(())
}

fn verify_micro(workspace: &mneme_store::Workspace, parameters: &Parameters) -> Result<()> {
    let snapshot = workspace.snapshot()?;
    if snapshot.records.len() != usize::try_from(parameters.live_records + parameters.source_count)?
    {
        return Err("snapshot record count differs from the generated model".into());
    }
    let expected_revision = if parameters.historical_revisions == 0 {
        1
    } else {
        parameters.live_records + parameters.historical_revisions
    };
    let first = snapshot
        .records
        .iter()
        .find(|record| record.record_id == rid(1))
        .ok_or("missing entity")?;
    if first.revision_id != revision(expected_revision) || first.scope != scope(0)? {
        return Err("latest entity identity differs from the generated model".into());
    }
    let history = workspace.record_revisions(rid(1))?;
    if history.len() != usize::try_from(parameters.historical_revisions + 1)? {
        return Err("history count differs from the generated model".into());
    }
    for (index, record) in history.iter().enumerate() {
        let expected = if index == 0 {
            1
        } else {
            parameters.live_records + u64::try_from(index)?
        };
        if record.revision_id != revision(expected) {
            return Err("historical identity/order differs from the generated model".into());
        }
    }
    Ok(())
}

fn measure(
    root: &std::path::Path,
    parameters: &Parameters,
    samples: &mut Vec<Sample>,
) -> Result<()> {
    {
        let mut private = timed(samples, "open", "fresh-process-private", 0, || {
            Ok(mneme_store::Workspace::open(root, config())?)
        })?;
        measure_private_replays(&mut private, parameters, samples)?;
    }
    measure_cache_handles(root, parameters, samples)
}

fn measure_private_replays(
    private: &mut mneme_store::Workspace,
    parameters: &Parameters,
    samples: &mut Vec<Sample>,
) -> Result<()> {
    for iteration in 0..parameters.repetitions {
        let snapshot = timed(
            samples,
            "snapshot",
            if iteration == 0 {
                "first-private-read"
            } else {
                "warm-private"
            },
            iteration,
            || Ok(private.snapshot()?),
        )?;
        timed(samples, "histories", "warm-private", iteration, || {
            Ok(private.record_histories(&snapshot)?)
        })?;
        let draft = entity(
            3_000_000 + u64::from(iteration),
            3_000_000 + u64::from(iteration),
            scope(0)?,
        );
        let request = command(
            private,
            format!("measurement-{iteration}"),
            vec![draft],
            Vec::new(),
        )?;
        let original = timed(
            samples,
            "single-record-commit",
            "warm-private",
            iteration,
            || Ok(private.commit(request.clone())?),
        )?;
        let replay = timed(
            samples,
            "identical-replay",
            "warm-private",
            iteration,
            || Ok(private.commit(request.clone())?),
        )?;
        if original != replay {
            return Err("identical request replay changed the outcome".into());
        }
        let mut conflict = request.clone();
        conflict.records[0].revision_id = revision(4_000_000 + u64::from(iteration));
        if private.commit(conflict).is_ok() {
            return Err("changed-content replay was admitted".into());
        }
        let mut stale = request;
        stale.idempotency_key = format!("stale-{iteration}");
        if private.commit(stale).is_ok() {
            return Err("stale base was admitted".into());
        }
        let pinned =
            private.snapshot_at(snapshot.revision, Some(snapshot.eligibility_generation))?;
        if pinned != snapshot {
            return Err("pinned snapshot changed after commit".into());
        }
    }
    Ok(())
}

fn measure_cache_handles(
    root: &std::path::Path,
    parameters: &Parameters,
    samples: &mut Vec<Sample>,
) -> Result<()> {
    let cache = mneme_store::SharedRecordCache::new();
    for iteration in 0..parameters.repetitions {
        let shared = timed(
            samples,
            "open",
            "shared-cache-new-handle",
            iteration,
            || {
                Ok(mneme_store::Workspace::open_with_cache(
                    root,
                    config(),
                    cache.clone(),
                )?)
            },
        )?;
        timed(
            samples,
            "snapshot",
            "shared-cache-new-handle",
            iteration,
            || Ok(shared.snapshot()?),
        )?;
        let isolated = timed(samples, "open", "private-new-handle", iteration, || {
            Ok(mneme_store::Workspace::open(root, config())?)
        })?;
        timed(samples, "snapshot", "private-new-handle", iteration, || {
            Ok(isolated.snapshot()?)
        })?;
    }
    Ok(())
}
