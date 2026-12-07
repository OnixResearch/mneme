//! First-journey stage profiler and the frozen flat-curve scaling rule (#169).
//!
//! [`seed_vault`] writes a deterministic synthetic Markdown folder and imports
//! it through the desktop's own folder sync. [`measure_vault`] times the five
//! first-journey operations through the desktop's `Vault` and
//! `WorkspaceController`, and attributes each call to stages. [`ScalingRule`]
//! scores a scaled tier against the 1,000-note baseline. The command and the
//! frozen thresholds are documented in `docs/benchmarks.md`
//! (section "Flat-curve scaling gate (#169)").
//!
//! Stage sources are explicit. A `hook` stage is bounded by the engine's own
//! clock reads and fault points, which fire inside the timed save. A `replay`
//! stage re-runs, right after the timed call and outside its clock, the public
//! engine calls the desktop makes for that operation; its snapshot count is
//! exact for those calls. Engine-internal snapshots inside a save are not
//! observable through public hooks and are reported as unobserved.

/// The report format name.
pub const REPORT_FORMAT: &str = "mneme.first-journey-stages";
/// The seed receipt format name.
pub const SEED_FORMAT: &str = "mneme.first-journey-seed";
/// The report format version.
pub const REPORT_VERSION: u32 = 1;
/// The largest supported vault: the desktop note index cap.
pub const MAX_NOTES: u64 = 100_000;
/// The five first-journey operations, in report order.
pub const OPERATIONS: [&str; 5] = [
    "startup_recovery",
    "open_note",
    "save",
    "refresh",
    "history_page",
];
/// Revisions every history note receives after its import.
pub const HISTORY_REVISIONS: u64 = 3;
/// Approximate number of notes with extra history, independent of vault size.
const HISTORY_SET_SIZE: u64 = 1_000;
/// Stride over the history set that selects measured targets.
const TARGET_STRIDE: u64 = 397;
/// Notes are spread over this many folders.
const AREAS: u64 = 64;
const ACTOR: &str = "first-journey-stages";
const SCOPE_NAME: &str = "first-journey";
const ENGINE_SOURCE: &str = "git+https://github.com/OnixResearch/mneme-core.git?rev=";
const CARGO_LOCK: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../Cargo.lock"));

const WORDS: [&str; 48] = [
    "garden", "ledger", "river", "lantern", "harbor", "orchard", "signal", "meadow", "copper",
    "thread", "compass", "window", "summit", "archive", "ember", "harvest", "quarry", "beacon",
    "canvas", "delta", "forest", "glacier", "island", "journal", "kernel", "lattice", "mosaic",
    "nectar", "obsidian", "prairie", "quartz", "relay", "saddle", "timber", "umber", "valley",
    "willow", "yarrow", "zephyr", "anchor", "bramble", "cinder", "dune", "falcon", "granite",
    "hollow", "ivory", "juniper",
];

type Result<T, E = Box<dyn std::error::Error>> = std::result::Result<T, E>;

/// Where a stage's duration came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StageSource {
    /// Bounded by engine clock reads and fault points inside the timed call.
    Hook,
    /// Re-run public engine calls right after the timed call.
    Replay,
}

/// One stage of one call.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StageTiming {
    pub stage: String,
    pub source: StageSource,
    pub calls: u64,
    pub ms: f64,
}

/// One timed call of one operation.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CallRecord {
    pub sample: u64,
    pub warmup: bool,
    pub ms: f64,
    /// One-minute load average read just before the call.
    pub load1: Option<f64>,
    pub stages: Vec<StageTiming>,
    /// Full snapshot materializations the stages performed; `None` when they
    /// happen inside the engine where no public hook observes them.
    pub snapshot_builds: Option<u64>,
}

/// The stage breakdown of the call at the nearest-rank median.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MedianCall {
    pub sample: u64,
    pub ms: f64,
    pub stages: Vec<StageTiming>,
    pub snapshot_builds: Option<u64>,
}

/// Every call of one operation and its measured percentiles.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OperationReport {
    pub operation: String,
    pub endpoint: String,
    /// Measured (non-warmup) durations in call order.
    pub samples_ms: Vec<f64>,
    pub p50_ms: Option<f64>,
    pub p95_ms: Option<f64>,
    /// Calls, warmups included, that started below the admission load.
    pub admitted_calls: u64,
    pub median_call: Option<MedianCall>,
    pub calls: Vec<CallRecord>,
}

/// Host and build identity of one run.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HostMetadata {
    pub timestamp_unix_s: u64,
    pub load1: Option<f64>,
    /// HEAD of the source checkout the driver was built from, read at run time.
    pub app_rev: String,
    /// Whether tracked files of that checkout differ from HEAD.
    pub app_dirty: Option<bool>,
    /// The engine revision pinned by the lockfile the driver was built with.
    pub engine_rev: String,
    pub filesystem: Option<String>,
    pub platform: String,
    pub executable_blake3: String,
    pub cargo_lock_blake3: String,
}

/// One `measure` run.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MeasureReport {
    pub format: String,
    pub version: u32,
    pub notes: u64,
    pub warmup: u64,
    pub samples: u64,
    pub admission_load1: f64,
    pub host: HostMetadata,
    pub load1_end: Option<f64>,
    /// Every timed call of every operation started below the admission load.
    pub admitted: bool,
    pub operations: Vec<OperationReport>,
    pub unmeasured: Vec<String>,
    pub scaling: Option<ScalingVerdict>,
}

impl MeasureReport {
    /// The report of one operation.
    pub fn operation(&self, name: &str) -> Option<&OperationReport> {
        self.operations
            .iter()
            .find(|operation| operation.operation == name)
    }
}

/// One `seed` run.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SeedReceipt {
    pub format: String,
    pub notes: u64,
    pub seed: u64,
    pub history_notes: u64,
    pub history_revisions: u64,
    pub import_commits_bound: u64,
    pub revision: String,
    pub write_ms: f64,
    pub import_ms: f64,
    pub history_ms: f64,
    pub host: HostMetadata,
}

/// What `seed` writes.
#[derive(Clone, Debug)]
pub struct SeedOptions {
    pub vault: std::path::PathBuf,
    pub notes: u64,
    pub seed: u64,
}

/// What `measure` times.
#[derive(Clone, Debug)]
pub struct MeasureOptions {
    pub vault: std::path::PathBuf,
    pub warmup: u64,
    pub samples: u64,
}

// ---------------------------------------------------------------------------
// Deterministic synthetic vault.

/// SplitMix64: a small deterministic generator, stable across platforms.
struct SplitMix64(u64);

impl SplitMix64 {
    fn new(seed: u64, stream: u64) -> Self {
        SplitMix64(seed ^ stream.wrapping_mul(0xD1B5_4A32_D192_ED03))
    }

    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    fn below(&mut self, bound: u64) -> u64 {
        self.next() % bound.max(1)
    }

    fn word(&mut self) -> &'static str {
        let index = usize::try_from(self.below(48)).unwrap_or(0);
        WORDS.get(index).copied().unwrap_or("note")
    }

    fn sentence(&mut self, links: Option<u64>) -> String {
        let length = 8 + self.below(10);
        let mut words = Vec::with_capacity(usize::try_from(length).unwrap_or(0) + 1);
        for _ in 0..length {
            words.push(self.word().to_owned());
        }
        if let Some(notes) = links
            && self.below(3) == 0
        {
            words.push(format!("[[{}]]", note_stem(self.below(notes))));
        }
        let mut sentence = words.join(" ");
        if let Some(first) = sentence.get(..1) {
            sentence = format!(
                "{}{}",
                first.to_uppercase(),
                sentence.get(1..).unwrap_or("")
            );
        }
        sentence.push('.');
        sentence
    }

    fn paragraph(&mut self, links: Option<u64>) -> String {
        let count = 2 + self.below(3);
        (0..count)
            .map(|_| self.sentence(links))
            .collect::<Vec<_>>()
            .join(" ")
    }
}

fn note_stem(index: u64) -> String {
    format!("note-{index:06}")
}

/// The vault-relative path of one synthetic note.
pub fn note_path(index: u64) -> String {
    format!("area-{:02}/{}.md", index % AREAS, note_stem(index))
}

/// The source of one synthetic note after `revision` history edits.
///
/// The text depends only on its arguments: front matter with tags, a title,
/// headings, prose paragraphs and wiki-links to other notes of the vault.
pub fn note_source(seed: u64, index: u64, notes: u64, revision: u64) -> String {
    let mut rng = SplitMix64::new(seed, index);
    let title = format!("{} {} {index}", capitalized(rng.word()), rng.word());
    let tags = [rng.word(), rng.word()];
    let day = 1 + rng.below(28);
    let mut source = format!(
        "---\ntags: [{}, {}]\ncreated: 2026-01-{day:02}\n---\n# {title}\n\n{}\n",
        tags[0],
        tags[1],
        rng.paragraph(Some(notes)),
    );
    let sections = 1 + rng.below(3);
    for _ in 0..sections {
        source.push_str(&format!(
            "\n## {}\n\n{}\n",
            capitalized(rng.word()),
            rng.paragraph(Some(notes))
        ));
    }
    for edit in 1..=revision {
        let mut history = SplitMix64::new(seed ^ edit.wrapping_mul(0xA24B_AED4_963E_E407), index);
        source.push_str(&format!(
            "\n## Revision {edit}\n\n{}\n",
            history.paragraph(Some(notes))
        ));
    }
    source
}

fn capitalized(word: &str) -> String {
    let mut characters = word.chars();
    characters
        .next()
        .map(|first| first.to_uppercase().chain(characters).collect())
        .unwrap_or_default()
}

/// Every how many notes one note belongs to the history set.
pub fn history_every(notes: u64) -> u64 {
    (notes / HISTORY_SET_SIZE).max(1)
}

/// How many notes carry extra history.
pub fn history_notes(notes: u64) -> u64 {
    notes.div_ceil(history_every(notes))
}

/// The distinct history-set notes `measure` targets, in call order.
pub fn target_indices(notes: u64, count: u64) -> Result<Vec<u64>> {
    let members = history_notes(notes);
    if count > members {
        return Err(format!("{count} targets exceed the {members} history notes").into());
    }
    let mut seen = std::collections::BTreeSet::new();
    let mut targets = Vec::with_capacity(usize::try_from(count)?);
    for step in 0..count {
        let member = step
            .checked_mul(TARGET_STRIDE)
            .ok_or("target stride overflows")?
            % members;
        if !seen.insert(member) {
            return Err("deterministic target notes repeat".into());
        }
        targets.push(member * history_every(notes));
    }
    Ok(targets)
}

fn scope() -> Result<mneme_core::ScopeId> {
    Ok(mneme_core::ScopeId::new(
        mneme_core::ScopeClass::User,
        SCOPE_NAME,
    )?)
}

fn ensure_vault(folder: &std::path::Path) -> Result<mneme_desktop::notes::Vault> {
    let vault = mneme_desktop::notes::Vault::ensure_folder(folder, ACTOR, scope()?)?;
    if let Some(failure) = vault.recovery() {
        return Err(format!("startup recovery failed: {failure}").into());
    }
    Ok(vault)
}

fn write_note(folder: &std::path::Path, index: u64, source: &str) -> Result<()> {
    let path = folder.join(note_path(index));
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(path, source)?;
    Ok(())
}

fn require_clean(
    report: &mneme_desktop::notes::folder::Report,
    added: u64,
    changed: u64,
) -> Result<()> {
    if u64::try_from(report.added)? != added
        || u64::try_from(report.changed)? != changed
        || !report.failed.is_empty()
        || !report.refused.is_empty()
        || !report.missing.is_empty()
        || !report.conflicts.is_empty()
    {
        return Err(format!(
            "folder sync expected {added} added and {changed} changed, got {} added, {} changed, \
             {} failed, {} refused, {} missing, {} conflicts",
            report.added,
            report.changed,
            report.failed.len(),
            report.refused.len(),
            report.missing.len(),
            report.conflicts.len()
        )
        .into());
    }
    Ok(())
}

/// Write and import a synthetic vault of `notes` notes into an empty folder.
///
/// The desktop's folder sync imports the files in its own bounded commits of
/// at most 500 files. Every history-set note then receives
/// [`HISTORY_REVISIONS`] edits, each imported by another folder sync.
pub fn seed_vault(options: &SeedOptions) -> Result<SeedReceipt> {
    if options.notes == 0 || options.notes > MAX_NOTES {
        return Err(format!("--notes must be between 1 and {MAX_NOTES}").into());
    }
    std::fs::create_dir_all(&options.vault)?;
    if std::fs::read_dir(&options.vault)?.next().is_some() {
        return Err("the seed folder must be empty".into());
    }
    let host = HostMetadata::capture(&options.vault)?;
    let ((), write_ms) = timed(|| {
        for index in 0..options.notes {
            write_note(
                &options.vault,
                index,
                &note_source(options.seed, index, options.notes, 0),
            )?;
        }
        Ok(())
    })?;
    let (mut scan, import_ms) = timed(|| {
        let vault = ensure_vault(&options.vault)?;
        let report = vault.sync_folder(&mneme_desktop::notes::folder::Scan::empty())?;
        require_clean(&report, options.notes, 0)?;
        Ok(report.scan)
    })?;
    let every = history_every(options.notes);
    let members = history_notes(options.notes);
    let (revision, history_ms) = timed(|| {
        let vault = ensure_vault(&options.vault)?;
        for edit in 1..=HISTORY_REVISIONS {
            for member in 0..members {
                let index = member * every;
                write_note(
                    &options.vault,
                    index,
                    &note_source(options.seed, index, options.notes, edit),
                )?;
            }
            let report = vault.sync_folder(&scan)?;
            require_clean(&report, 0, members)?;
            scan = report.scan;
        }
        let catalog = vault.catalog()?;
        if u64::try_from(catalog.notes.len())? != options.notes {
            return Err("the committed catalog differs from the generated note count".into());
        }
        Ok(catalog.key.revision.to_hex())
    })?;
    Ok(SeedReceipt {
        format: SEED_FORMAT.to_owned(),
        notes: options.notes,
        seed: options.seed,
        history_notes: members,
        history_revisions: HISTORY_REVISIONS,
        import_commits_bound: options.notes.div_ceil(500)
            + HISTORY_REVISIONS * members.div_ceil(500),
        revision,
        write_ms,
        import_ms,
        history_ms,
        host,
    })
}

// ---------------------------------------------------------------------------
// Timing and stage attribution.

#[allow(unknown_lints, ambient_clock)] // measurement brackets one production call
fn now() -> std::time::Instant {
    std::time::Instant::now()
}

/// Milliseconds at microsecond resolution, so reports keep short decimals that
/// parse back to the same value.
fn round_micros(ms: f64) -> f64 {
    (ms * 1_000.0).round() / 1_000.0
}

fn millis(duration: std::time::Duration) -> f64 {
    round_micros(duration.as_secs_f64() * 1_000.0)
}

fn timed<T>(action: impl FnOnce() -> Result<T>) -> Result<(T, f64)> {
    let start = now();
    let value = action()?;
    Ok((value, millis(start.elapsed())))
}

/// One engine boundary observed through the workspace configuration.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ProbeEvent {
    Clock,
    Fault(mneme_store::FaultPoint),
}

/// Engine boundaries in the order the engine reached them.
#[derive(Clone, Default)]
struct Probe(std::sync::Arc<std::sync::Mutex<Vec<(ProbeEvent, std::time::Instant)>>>);

impl Probe {
    fn mark(&self, event: ProbeEvent) {
        let at = now();
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push((event, at));
    }

    fn take(&self) -> Vec<(ProbeEvent, std::time::Instant)> {
        std::mem::take(
            &mut *self
                .0
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner),
        )
    }
}

/// The production clock, observing every recorded-time read.
struct ProbeClock(Probe);

impl mneme_store::Clock for ProbeClock {
    fn now(&self) -> mneme_core::Timestamp {
        self.0.mark(ProbeEvent::Clock);
        mneme_store::Clock::now(&mneme_store::SystemClock)
    }
}

/// No injected faults, observing every durable boundary.
struct ProbeFaults(Probe);

impl mneme_store::FaultInjector for ProbeFaults {
    fn inject(&self, point: mneme_store::FaultPoint) -> bool {
        self.0.mark(ProbeEvent::Fault(point));
        false
    }
}

fn add_stage(stages: &mut Vec<StageTiming>, stage: &str, source: StageSource, ms: f64) {
    if let Some(existing) = stages
        .iter_mut()
        .find(|existing| existing.stage == stage && existing.source == source)
    {
        existing.calls = existing.calls.saturating_add(1);
        existing.ms = round_micros(existing.ms + ms);
    } else {
        stages.push(StageTiming {
            stage: stage.to_owned(),
            source,
            calls: 1,
            ms,
        });
    }
}

/// The hook stage an engine boundary closes, if it closes one.
fn closing_stage(event: ProbeEvent, seen_clock: bool) -> Option<&'static str> {
    match event {
        ProbeEvent::Clock if !seen_clock => Some("save.document"),
        ProbeEvent::Clock => None,
        ProbeEvent::Fault(mneme_store::FaultPoint::AfterBlobStaging) => Some("commit.prepare"),
        ProbeEvent::Fault(mneme_store::FaultPoint::BeforeCommitTransaction) => {
            Some("commit.manifest")
        }
        ProbeEvent::Fault(mneme_store::FaultPoint::AfterCommit) => Some("commit.transaction"),
        ProbeEvent::Fault(mneme_store::FaultPoint::BeforeFileReplace) => {
            Some("publication.prepare")
        }
        ProbeEvent::Fault(mneme_store::FaultPoint::AfterFileReplace) => Some("publication.replace"),
        ProbeEvent::Fault(_) => None,
    }
}

/// Split one save into the intervals between its engine boundaries.
fn hook_stages(
    start: std::time::Instant,
    end: std::time::Instant,
    events: &[(ProbeEvent, std::time::Instant)],
) -> Vec<StageTiming> {
    let mut stages = Vec::with_capacity(8);
    let mut previous = start;
    let mut seen_clock = false;
    for (event, at) in events {
        if *at < start || *at > end {
            continue;
        }
        let Some(stage) = closing_stage(*event, seen_clock) else {
            continue;
        };
        seen_clock = true;
        add_stage(
            &mut stages,
            stage,
            StageSource::Hook,
            millis(at.saturating_duration_since(previous)),
        );
        previous = *at;
    }
    add_stage(
        &mut stages,
        "save.finish",
        StageSource::Hook,
        millis(end.saturating_duration_since(previous)),
    );
    stages
}

/// Public engine calls re-run after a timed call, with their snapshot count.
#[derive(Default)]
struct Replay {
    stages: Vec<StageTiming>,
    snapshots: u64,
}

impl Replay {
    fn stage<T>(
        &mut self,
        stage: &str,
        snapshot: bool,
        action: impl FnOnce() -> Result<T>,
    ) -> Result<T> {
        let (value, ms) = timed(action)?;
        add_stage(&mut self.stages, stage, StageSource::Replay, ms);
        if snapshot {
            self.snapshots = self.snapshots.saturating_add(1);
        }
        Ok(value)
    }
}

fn replay_startup(vault: &mneme_desktop::notes::Vault) -> Result<Replay> {
    let mut replay = Replay::default();
    let mut workspace = replay.stage("workspace_open", false, || {
        Ok(vault.open_workspace_handle()?)
    })?;
    replay.stage("recovery", false, || Ok(workspace.recover()?))?;
    Ok(replay)
}

fn replay_document(
    vault: &mneme_desktop::notes::Vault,
    document: mneme_core::RecordId,
    publications: bool,
) -> Result<Replay> {
    let mut replay = Replay::default();
    let mut workspace = replay.stage("workspace_open", false, || {
        Ok(vault.open_workspace_handle()?)
    })?;
    if publications {
        replay.stage("recovery", false, || Ok(workspace.publish_pending()?))?;
    }
    let reads = replay.stage("snapshot", true, || {
        Ok(mneme_doc::Documents::new(&mut workspace).current_reads()?)
    })?;
    replay.stage("read", false, || {
        let view = reads.document(document)?;
        let bytes = reads.source_bytes(document)?;
        Ok((view, bytes))
    })?;
    Ok(replay)
}

fn replay_history(
    vault: &mneme_desktop::notes::Vault,
    document: mneme_core::RecordId,
) -> Result<Replay> {
    let mut replay = Replay::default();
    let workspace = replay.stage("workspace_open", false, || {
        Ok(vault.open_workspace_handle()?)
    })?;
    let snapshot = replay.stage("snapshot", true, || Ok(workspace.snapshot()?))?;
    replay.stage("suppressions", false, || {
        Ok(workspace.active_suppressions()?)
    })?;
    replay.stage("history_lookup", false, || {
        Ok(workspace.record_revision_commits(document, snapshot.sequence.checked_add(1))?)
    })?;
    replay.stage("recheck", false, || Ok(workspace.recheck(&snapshot)?))?;
    Ok(replay)
}

// ---------------------------------------------------------------------------
// Measurement.

/// The one-minute load average, where the host reports it.
pub fn load1() -> Option<f64> {
    std::fs::read_to_string("/proc/loadavg")
        .ok()?
        .split_whitespace()
        .next()?
        .parse()
        .ok()
}

/// Calls of one operation as they accumulate.
struct Operation {
    name: &'static str,
    endpoint: &'static str,
    calls: Vec<CallRecord>,
}

impl Operation {
    fn new(name: &'static str, endpoint: &'static str) -> Self {
        Operation {
            name,
            endpoint,
            calls: Vec::new(),
        }
    }

    fn push(
        &mut self,
        warmup: bool,
        ms: f64,
        load: Option<f64>,
        stages: Vec<StageTiming>,
        snapshot_builds: Option<u64>,
    ) -> Result<()> {
        self.calls.push(CallRecord {
            sample: u64::try_from(self.calls.len())?,
            warmup,
            ms,
            load1: load,
            stages,
            snapshot_builds,
        });
        Ok(())
    }

    fn push_replay(
        &mut self,
        warmup: bool,
        ms: f64,
        load: Option<f64>,
        replay: Replay,
    ) -> Result<()> {
        let snapshots = replay.snapshots;
        self.push(warmup, ms, load, replay.stages, Some(snapshots))
    }

    fn report(self, admission: f64) -> Result<OperationReport> {
        let measured: Vec<&CallRecord> = self.calls.iter().filter(|call| !call.warmup).collect();
        let samples_ms: Vec<f64> = measured.iter().map(|call| call.ms).collect();
        let median_call = nearest_rank_index(&samples_ms, 500)
            .and_then(|position| measured.get(position))
            .map(|call| MedianCall {
                sample: call.sample,
                ms: call.ms,
                stages: call.stages.clone(),
                snapshot_builds: call.snapshot_builds,
            });
        let admitted_calls = self
            .calls
            .iter()
            .filter(|call| is_admitted(call.load1, admission))
            .count();
        Ok(OperationReport {
            operation: self.name.to_owned(),
            endpoint: self.endpoint.to_owned(),
            p50_ms: nearest_rank(&samples_ms, 500),
            p95_ms: nearest_rank(&samples_ms, 950),
            samples_ms,
            admitted_calls: u64::try_from(admitted_calls)?,
            median_call,
            calls: self.calls,
        })
    }
}

fn is_admitted(load: Option<f64>, limit: f64) -> bool {
    load.is_some_and(|load| load < limit)
}

/// The position, in call order, of the nearest-rank quantile of `samples`.
///
/// The quantile is given in thousandths (`500` is the median, `950` the 95th
/// percentile). The nearest rank of `n` samples is `ceil(n * q / 1000)`.
fn nearest_rank_index(samples: &[f64], per_mille: u64) -> Option<usize> {
    let count = u64::try_from(samples.len()).ok()?;
    if count == 0 || per_mille == 0 || per_mille > 1_000 {
        return None;
    }
    let rank = count.checked_mul(per_mille)?.div_ceil(1_000).max(1);
    let mut order: Vec<usize> = (0..samples.len()).collect();
    order.sort_by(|left, right| {
        let (Some(left), Some(right)) = (samples.get(*left), samples.get(*right)) else {
            return std::cmp::Ordering::Equal;
        };
        left.total_cmp(right)
    });
    order.get(usize::try_from(rank - 1).ok()?).copied()
}

/// The nearest-rank quantile of `samples`, given in thousandths.
pub fn nearest_rank(samples: &[f64], per_mille: u64) -> Option<f64> {
    nearest_rank_index(samples, per_mille).and_then(|index| samples.get(index).copied())
}

/// Time the five first-journey operations against a seeded vault.
///
/// The vault is edited: every measured save adds a revision to its target.
pub fn measure_vault(options: &MeasureOptions) -> Result<MeasureReport> {
    if options.samples == 0 {
        return Err("--samples must be at least 1".into());
    }
    let ledger = options
        .vault
        .join(mneme_store::FOLDER_WORKSPACE_DIRECTORY)
        .join(mneme_store::LEDGER_FILE);
    if !ledger.is_file() {
        return Err("the vault is not a seeded Mneme folder workspace".into());
    }
    let host = HostMetadata::capture(&options.vault)?;
    let total = options
        .warmup
        .checked_add(options.samples)
        .ok_or("too many calls")?;
    let mut startup = Operation::new("startup_recovery", "Vault::ensure_folder");
    let mut vault = None;
    for call in 0..total {
        let load = load1();
        let (opened, ms) = timed(|| ensure_vault(&options.vault))?;
        let replay = replay_startup(&opened)?;
        startup.push_replay(call < options.warmup, ms, load, replay)?;
        vault = Some(opened);
    }
    let vault = vault.ok_or("no startup call ran")?;
    let catalog = vault.catalog()?;
    let notes = u64::try_from(catalog.notes.len())?;
    let by_path: std::collections::BTreeMap<String, mneme_core::RecordId> = catalog
        .notes
        .iter()
        .filter_map(|note| note.path.clone().map(|path| (path, note.document)))
        .collect();
    drop(catalog);
    let mut journey = Journey::new(&vault, &options.vault);
    for (call, index) in target_indices(notes, total)?.into_iter().enumerate() {
        let path = note_path(index);
        let document = *by_path
            .get(&path)
            .ok_or_else(|| format!("the catalog is missing {path}"))?;
        let warmup = u64::try_from(call)? < options.warmup;
        journey.run(warmup, &path, document)?;
    }
    let admission = FROZEN_RULE.max_load1;
    let mut operations = vec![startup.report(admission)?];
    for operation in journey.into_operations() {
        operations.push(operation.report(admission)?);
    }
    let admitted = operations.iter().all(|operation| {
        operation.admitted_calls == u64::try_from(operation.calls.len()).unwrap_or(u64::MAX)
    });
    Ok(MeasureReport {
        format: REPORT_FORMAT.to_owned(),
        version: REPORT_VERSION,
        notes,
        warmup: options.warmup,
        samples: options.samples,
        admission_load1: admission,
        host,
        load1_end: load1(),
        admitted,
        operations,
        unmeasured: vec![
            "engine-internal snapshot builds inside a save (no public hook)".to_owned(),
            "replay stages are re-run after the timed call, not inside it".to_owned(),
            "kernel page cache state (no global cache drop)".to_owned(),
            "host CPU and I/O contention beyond the sampled one-minute load".to_owned(),
        ],
        scaling: None,
    })
}

/// The open, save, refresh and history-page loop over distinct target notes.
struct Journey<'a> {
    vault: &'a mneme_desktop::notes::Vault,
    folder: &'a std::path::Path,
    open: Operation,
    save: Operation,
    refresh: Operation,
    history: Operation,
}

impl<'a> Journey<'a> {
    fn new(vault: &'a mneme_desktop::notes::Vault, folder: &'a std::path::Path) -> Self {
        Journey {
            vault,
            folder,
            open: Operation::new("open_note", "Vault::open_note"),
            save: Operation::new("save", "WorkspaceController::apply(SaveDraft)"),
            refresh: Operation::new("refresh", "WorkspaceController::apply(Refresh)"),
            history: Operation::new("history_page", "Vault::history_page"),
        }
    }

    fn into_operations(self) -> [Operation; 4] {
        [self.open, self.save, self.refresh, self.history]
    }

    fn run(&mut self, warmup: bool, path: &str, document: mneme_core::RecordId) -> Result<()> {
        let working = self.folder.join(path);
        let load = load1();
        let (opened, ms) = timed(|| Ok(self.vault.open_note(document)?))?;
        let state = opened.state();
        if state.document != document
            || state.unavailable.is_some()
            || state.recovery.is_some()
            || state.source != std::fs::read_to_string(&working)?
        {
            return Err(format!("open_note returned the wrong source for {path}").into());
        }
        drop(opened);
        let replay = replay_document(self.vault, document, true)?;
        self.open.push_replay(warmup, ms, load, replay)?;

        let probe = Probe::default();
        let mut controller = mneme_desktop::model::WorkspaceController::open_with_config(
            self.vault.root(),
            self.vault.actor(),
            self.vault.scope().clone(),
            document,
            mneme_store::WorkspaceConfig::new(
                Box::new(ProbeClock(probe.clone())),
                Box::new(ProbeFaults(probe.clone())),
            ),
        )?;
        let sample = self.save.calls.len();
        let edited = format!("{}\nMeasured edit {sample}.\n", controller.draft_source());
        controller.set_draft(edited.as_str())?;
        drop(probe.take());
        let load = load1();
        let start = now();
        let outcome = controller.apply(mneme_desktop::model::views::runtime::UiIntent::SaveDraft);
        let end = now();
        let outcome = outcome?.ok_or("save returned no outcome")?;
        let stages = hook_stages(start, end, &probe.take());
        if outcome.status != "committed"
            || outcome.publication != "published"
            || controller.state().revision != outcome.revision
            || std::fs::read_to_string(&working)? != edited
        {
            return Err(format!("save did not commit and publish {path}").into());
        }
        self.save.push(
            warmup,
            millis(end.saturating_duration_since(start)),
            load,
            stages,
            None,
        )?;

        let load = load1();
        let (_, ms) = timed(|| {
            Ok(controller.apply(mneme_desktop::model::views::runtime::UiIntent::Refresh)?)
        })?;
        if controller.state().revision != outcome.revision || controller.state().source != edited {
            return Err(format!("refresh did not reload the saved revision of {path}").into());
        }
        let replay = replay_document(self.vault, document, false)?;
        self.refresh.push_replay(warmup, ms, load, replay)?;

        let load = load1();
        let (page, ms) = timed(|| Ok(self.vault.history_page(document, None)?))?;
        if u64::try_from(page.entries.len())? < HISTORY_REVISIONS
            || page.revision != outcome.revision
        {
            return Err(format!("history page of {path} lacks its seeded revisions").into());
        }
        let replay = replay_history(self.vault, document)?;
        self.history.push_replay(warmup, ms, load, replay)?;
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// Host identity.

impl HostMetadata {
    /// Capture the host and build identity for a run against `vault`.
    pub fn capture(vault: &std::path::Path) -> Result<Self> {
        let (app_rev, app_dirty) = app_revision();
        Ok(HostMetadata {
            timestamp_unix_s: unix_seconds(),
            load1: load1(),
            app_rev,
            app_dirty,
            engine_rev: engine_revision().unwrap_or("unknown").to_owned(),
            filesystem: filesystem_type(vault),
            platform: format!("{}-{}", std::env::consts::ARCH, std::env::consts::OS),
            executable_blake3: executable_digest()?,
            cargo_lock_blake3: env!("MNEME_BUILD_LOCK_BLAKE3").to_owned(),
        })
    }
}

#[allow(unknown_lints, ambient_clock)] // the receipt records when the run started
fn unix_seconds() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs())
        .unwrap_or(0)
}

#[allow(unknown_lints, ambient_env)] // the receipt names the running executable
fn executable_digest() -> Result<String> {
    let digest = blake3::Hasher::new()
        .update_reader(std::fs::File::open(std::env::current_exe()?)?)?
        .finalize();
    Ok(digest.to_string())
}

/// The mneme-core revision the build's lockfile pins.
pub fn engine_revision() -> Option<&'static str> {
    CARGO_LOCK.lines().find_map(|line| {
        let start = line.find(ENGINE_SOURCE)?;
        let rest = line.get(start + ENGINE_SOURCE.len()..)?;
        let hash = rest.get(rest.find('#')? + 1..)?;
        hash.split('"').next()
    })
}

#[allow(unknown_lints, ambient_process)] // the receipt names the measured source revision
fn app_revision() -> (String, Option<bool>) {
    let checkout = env!("CARGO_MANIFEST_DIR");
    let git = |arguments: &[&str]| {
        std::process::Command::new("git")
            .arg("-C")
            .arg(checkout)
            .args(arguments)
            .output()
            .ok()
            .filter(|output| output.status.success())
            .and_then(|output| String::from_utf8(output.stdout).ok())
    };
    let revision = git(&["rev-parse", "HEAD"])
        .map(|revision| revision.trim().to_owned())
        .filter(|revision| !revision.is_empty())
        .unwrap_or_else(|| "unknown".to_owned());
    let dirty = git(&["status", "--porcelain", "--untracked-files=no"])
        .map(|status| !status.trim().is_empty());
    (revision, dirty)
}

/// The file system type of the mount holding `path`, from Linux mountinfo.
pub fn filesystem_type(path: &std::path::Path) -> Option<String> {
    let path = std::fs::canonicalize(path).ok()?;
    let mountinfo = std::fs::read_to_string("/proc/self/mountinfo").ok()?;
    let mut best: Option<(usize, String)> = None;
    for line in mountinfo.lines() {
        let (mount, rest) = line.split_once(" - ")?;
        let mount_point = mount.split(' ').nth(4)?.replace("\\040", " ");
        let kind = rest.split(' ').next()?;
        if path.starts_with(&mount_point)
            && best
                .as_ref()
                .is_none_or(|(length, _)| mount_point.len() >= *length)
        {
            best = Some((mount_point.len(), kind.to_owned()));
        }
    }
    best.map(|(_, kind)| kind)
}

// ---------------------------------------------------------------------------
// The frozen flat-curve rule.

/// The flat-curve thresholds a scaled tier must meet.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScalingRule {
    pub baseline_notes: u64,
    pub scaled_notes: u64,
    /// `p50(scaled) <= max_p50_ratio * p50(baseline)` for every operation.
    pub max_p50_ratio: f64,
    pub save_p95_limit_ms: f64,
    pub save_p95_tiers: [u64; 2],
    /// Every timed call must start below this one-minute load.
    pub max_load1: f64,
}

/// The #169 rule, frozen before any 100,000-note measurement.
pub const FROZEN_RULE: ScalingRule = ScalingRule {
    baseline_notes: 1_000,
    scaled_notes: 100_000,
    max_p50_ratio: 2.0,
    save_p95_limit_ms: 50.0,
    save_p95_tiers: [10_000, 100_000],
    max_load1: 4.0,
};

/// Whether one check passed, failed, or does not apply to these tiers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RuleStatus {
    Pass,
    Fail,
    NotApplicable,
}

/// One threshold check.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RuleOutcome {
    pub rule: String,
    pub operation: Option<String>,
    pub notes: u64,
    pub observed: Option<f64>,
    pub limit: f64,
    pub status: RuleStatus,
}

/// The rule's verdict on a scaled tier against the baseline tier.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ScalingVerdict {
    pub baseline_notes: u64,
    pub current_notes: u64,
    pub outcomes: Vec<RuleOutcome>,
    /// No check failed and at least one tier threshold applied.
    pub passed: bool,
}

fn status(applies: bool, passes: bool) -> RuleStatus {
    match (applies, passes) {
        (false, _) => RuleStatus::NotApplicable,
        (true, true) => RuleStatus::Pass,
        (true, false) => RuleStatus::Fail,
    }
}

impl ScalingRule {
    /// Score `current` against `baseline`, which must be the baseline tier.
    pub fn evaluate(
        &self,
        baseline: &MeasureReport,
        current: &MeasureReport,
    ) -> std::result::Result<ScalingVerdict, String> {
        if baseline.notes != self.baseline_notes {
            return Err(format!(
                "the baseline report has {} notes; the rule needs the {}-note tier",
                baseline.notes, self.baseline_notes
            ));
        }
        let mut outcomes = Vec::with_capacity(OPERATIONS.len() + 4);
        for operation in OPERATIONS {
            let ratio = baseline
                .operation(operation)
                .and_then(|report| report.p50_ms)
                .zip(
                    current
                        .operation(operation)
                        .and_then(|report| report.p50_ms),
                )
                .filter(|(base, _)| *base > 0.0)
                .map(|(base, scaled)| (scaled / base * 1e6).round() / 1e6);
            outcomes.push(RuleOutcome {
                rule: "p50_ratio".to_owned(),
                operation: Some(operation.to_owned()),
                notes: current.notes,
                observed: ratio,
                limit: self.max_p50_ratio,
                status: status(
                    current.notes == self.scaled_notes,
                    ratio.is_some_and(|ratio| ratio <= self.max_p50_ratio),
                ),
            });
        }
        for report in [baseline, current] {
            let p95 = report.operation("save").and_then(|save| save.p95_ms);
            let applies = self.save_p95_tiers.contains(&report.notes);
            if applies || std::ptr::eq(report, current) {
                outcomes.push(RuleOutcome {
                    rule: "save_p95_ms".to_owned(),
                    operation: Some("save".to_owned()),
                    notes: report.notes,
                    observed: p95,
                    limit: self.save_p95_limit_ms,
                    status: status(
                        applies,
                        p95.is_some_and(|p95| p95 <= self.save_p95_limit_ms),
                    ),
                });
            }
        }
        for report in [baseline, current] {
            outcomes.push(self.admission(report));
        }
        let failed = outcomes
            .iter()
            .any(|outcome| outcome.status == RuleStatus::Fail);
        let applied = outcomes
            .iter()
            .any(|outcome| outcome.rule != "admission" && outcome.status == RuleStatus::Pass);
        Ok(ScalingVerdict {
            baseline_notes: baseline.notes,
            current_notes: current.notes,
            outcomes,
            passed: applied && !failed,
        })
    }

    fn admission(&self, report: &MeasureReport) -> RuleOutcome {
        let loads: Vec<Option<f64>> = OPERATIONS
            .iter()
            .flat_map(|name| {
                report
                    .operation(name)
                    .map(|operation| operation.calls.as_slice())
                    .unwrap_or(&[])
            })
            .map(|call| call.load1)
            .collect();
        let complete = OPERATIONS.iter().all(|name| {
            report
                .operation(name)
                .is_some_and(|operation| !operation.calls.is_empty())
        });
        let peak = loads.iter().try_fold(f64::NEG_INFINITY, |peak, load| {
            load.map(|load| peak.max(load))
        });
        RuleOutcome {
            rule: "admission".to_owned(),
            operation: None,
            notes: report.notes,
            observed: peak.filter(|peak| peak.is_finite()),
            limit: self.max_load1,
            status: status(
                true,
                complete && loads.iter().all(|load| is_admitted(*load, self.max_load1)),
            ),
        }
    }
}
