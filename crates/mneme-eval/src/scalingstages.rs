//! First-journey stage profiler and the frozen flat-curve scaling gate (#169).
//!
//! [`seed_vault`] writes a deterministic synthetic Markdown folder, imports it
//! through the desktop's own folder sync, and binds the result in a seed
//! receipt written beside the vault. [`measure_vault`] refuses a vault whose
//! committed revision differs from that receipt, then times the five
//! first-journey operations through the desktop's `Vault` and the
//! `WorkspaceController` that `Vault::open_note` returned. [`ScalingRule`]
//! validates one report of each of the three tiers from their raw calls,
//! including the exact deterministic target note of every call, and returns
//! one combined verdict. The command and the frozen thresholds are
//! documented in `docs/benchmarks.md` (section "Flat-curve scaling gate
//! (#169)").
//!
//! Every duration is an integer count of nanoseconds and every load is an
//! integer count of hundredths, so no gate decision rounds. Each timed call
//! records what the engine observed inside it; the pinned engine exposes no
//! hook that counts snapshot materializations, so that count is reported as
//! [`SnapshotCount::UnknownPendingEngineHook`], never as zero. Stage
//! breakdowns are diagnostics taken after every timed call has finished, for
//! the median call of each operation, and say how they were obtained and what
//! they leave out.
//!
//! This module reads no clock of its own: monotonic instants come from the
//! crate's experiment latency boundary and the wall-clock timestamp from the
//! engine's system clock. The executable to identify is passed in by the
//! caller, and the build identity is compiled in by `build.rs`.

/// The measurement report format name.
pub const REPORT_FORMAT: &str = "mneme.first-journey-stages";
/// The measurement report format version.
pub const REPORT_VERSION: u32 = 3;
/// The seed run receipt format name.
pub const SEED_FORMAT: &str = "mneme.first-journey-seed";
/// The format name of the seed binding written beside a seeded vault.
pub const SEED_BINDING_FORMAT: &str = "mneme.first-journey-seed-binding";
/// The seed binding and generator schema version.
pub const SEED_SCHEMA_VERSION: u32 = 1;
/// The combined gate verdict format name.
pub const GATE_FORMAT: &str = "mneme.first-journey-gate";
/// The combined gate verdict format version.
pub const GATE_VERSION: u32 = 1;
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
/// The timed endpoint of each operation, in [`OPERATIONS`] order.
pub const ENDPOINTS: [&str; 5] = [
    "Vault::ensure_folder",
    "Vault::open_note",
    "WorkspaceController::apply(SaveDraft)",
    "WorkspaceController::apply(Refresh)",
    "Vault::history_page",
];
/// Revisions every history note receives after its import.
pub const HISTORY_REVISIONS: u64 = 3;
/// Approximate number of notes with extra history, independent of vault size.
const HISTORY_SET_SIZE: u64 = 1_000;
/// The first stride tried over the history set when selecting targets.
const TARGET_STRIDE: u64 = 397;
/// Notes are spread over this many folders.
const AREAS: u64 = 64;
const ACTOR: &str = "first-journey-stages";
const SCOPE_NAME: &str = "first-journey";
const ENGINE_SOURCE: &str = "git+https://github.com/OnixResearch/mneme-core.git?rev=";
const CARGO_LOCK: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../Cargo.lock"));
const SEED_BINDING_SUFFIX: &str = ".first-journey-seed.json";
/// What `build.rs` and [`compiled_source`] record when a value is not known.
const UNKNOWN: &str = "unknown";
/// The domain separating this tool's host identity from other digests of the
/// machine id.
const HOST_ID_DOMAIN: &str = "mneme.first-journey-host\0";
const MACHINE_ID_FILE: &str = "/etc/machine-id";
const NANOS_PER_SECOND: u64 = 1_000_000_000;
const NANOS_PER_MILLI: u64 = 1_000_000;

const WORDS: [&str; 48] = [
    "garden", "ledger", "river", "lantern", "harbor", "orchard", "signal", "meadow", "copper",
    "thread", "compass", "window", "summit", "archive", "ember", "harvest", "quarry", "beacon",
    "canvas", "delta", "forest", "glacier", "island", "journal", "kernel", "lattice", "mosaic",
    "nectar", "obsidian", "prairie", "quartz", "relay", "saddle", "timber", "umber", "valley",
    "willow", "yarrow", "zephyr", "anchor", "bramble", "cinder", "dune", "falcon", "granite",
    "hollow", "ivory", "juniper",
];

type Result<T, E = Box<dyn std::error::Error>> = std::result::Result<T, E>;

// ---------------------------------------------------------------------------
// Report types.

/// Full snapshot materializations inside one timed call.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SnapshotCount {
    /// Counted by an engine hook inside the timed call.
    Observed(u64),
    /// The pinned engine exposes no hook that counts them; the count is
    /// unknown, not zero.
    UnknownPendingEngineHook,
}

/// Where a diagnostic stage's duration came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StageSource {
    /// Bounded by engine clock reads and fault points inside a hooked save.
    Hook,
    /// A public engine call re-run on its own.
    Replay,
}

/// How a stage diagnostic was taken.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DiagnosticMethod {
    /// The public engine calls the desktop makes, re-run after all timed calls.
    Replay,
    /// One extra save on a separately opened, hooked controller after all
    /// timed calls.
    HookedSave,
}

/// One stage of a diagnostic.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StageTiming {
    pub stage: String,
    pub source: StageSource,
    pub calls: u64,
    pub elapsed_ns: u64,
}

/// The stage breakdown taken for the median call of one operation.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StageDiagnostic {
    /// The median call this diagnostic describes.
    pub sample: u64,
    pub method: DiagnosticMethod,
    /// The diagnostic's own duration, not the timed call's.
    pub elapsed_ns: u64,
    pub stages: Vec<StageTiming>,
    /// Replayed public calls that read a full snapshot by the pinned engine's
    /// contract (`Workspace::recover`, `Workspace::snapshot`,
    /// `Documents::current_reads`); `None` when the diagnostic cannot tell.
    pub replayed_snapshot_reads: Option<u64>,
    /// What the diagnostic leaves out of the timed call.
    pub omissions: Vec<String>,
}

/// One timed call of one operation.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CallRecord {
    /// The call's position among all calls of its operation, warmups first.
    pub sample: u64,
    pub warmup: bool,
    pub elapsed_ns: u64,
    /// One-minute load average read just before the call, in hundredths and
    /// rounded down; `None` when the host does not report it.
    pub load1_centis: Option<u64>,
    /// The vault-relative note the call targeted.
    pub target: Option<String>,
    pub snapshot_builds: SnapshotCount,
}

/// Every call of one operation and the summary derived from them.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OperationReport {
    pub operation: String,
    pub endpoint: String,
    /// Nearest-rank p50 of the measured (non-warmup) calls.
    pub p50_ns: u64,
    /// Nearest-rank p95 of the measured calls.
    pub p95_ns: u64,
    /// The `sample` of the measured call at the nearest-rank median.
    pub median_sample: u64,
    /// Calls, warmups included, that started below the admission load.
    pub admitted_calls: u64,
    pub calls: Vec<CallRecord>,
    pub diagnostic: Option<StageDiagnostic>,
}

/// What a build compiled in, bound to the executable digest.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BuildIdentity {
    /// SHA-256 of the executable that ran.
    pub executable_sha256: String,
    /// The mneme-core revision the compiled lockfile pins.
    pub compiled_engine_rev: String,
    /// Git HEAD when the build script last ran for this build.
    pub build_source_rev: String,
    /// Whether tracked files differed from that HEAD at the same time.
    pub build_source_dirty: Option<bool>,
    /// BLAKE3 of the lockfile the build compiled against.
    pub cargo_lock_blake3: String,
}

/// Host and build identity of one run.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HostMetadata {
    pub timestamp_unix_s: u64,
    /// SHA-256 of this tool's domain and the host's `/etc/machine-id`, so
    /// reports from one benchmark host can be matched without publishing the
    /// machine id; `None` when the host has none.
    pub host_id: Option<String>,
    pub load1_centis: Option<u64>,
    pub filesystem: Option<String>,
    pub platform: String,
    pub build: BuildIdentity,
}

/// The deterministic binding between a seeded vault and its generator.
///
/// `seed` writes it beside the vault; `measure` refuses a vault whose
/// committed revision differs from `vault_starting_revision`.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SeedBinding {
    pub format: String,
    pub schema_version: u32,
    pub generator_seed: u64,
    pub note_count: u64,
    pub history_notes: u64,
    pub history_revisions: u64,
    pub vault_starting_revision: String,
}

/// One `measure` run.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MeasureReport {
    pub format: String,
    pub version: u32,
    pub notes: u64,
    pub warmup: u64,
    pub samples: u64,
    /// Every timed call must start below this one-minute load, in hundredths.
    pub admission_load1_centis: u64,
    pub seed: SeedBinding,
    /// SHA-256 of the canonical seed binding bytes.
    pub seed_binding_sha256: String,
    pub host: HostMetadata,
    pub load1_end_centis: Option<u64>,
    /// Every timed call of every operation started below the admission load.
    pub admitted: bool,
    pub operations: Vec<OperationReport>,
    pub unmeasured: Vec<String>,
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
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SeedReceipt {
    pub format: String,
    pub binding: SeedBinding,
    pub binding_path: String,
    pub binding_sha256: String,
    pub import_commits_bound: u64,
    pub write_ns: u64,
    pub import_ns: u64,
    pub history_ns: u64,
    pub host: HostMetadata,
}

/// What `seed` writes.
#[derive(Clone, Debug)]
pub struct SeedOptions {
    pub vault: std::path::PathBuf,
    pub notes: u64,
    pub seed: u64,
    /// The running executable, identified in the receipt.
    pub executable: std::path::PathBuf,
}

/// What `measure` times.
#[derive(Clone, Debug)]
pub struct MeasureOptions {
    pub vault: std::path::PathBuf,
    pub warmup: u64,
    pub samples: u64,
    /// The running executable, identified in the report.
    pub executable: std::path::PathBuf,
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
        // The draw is below 48, so its low byte is the whole value.
        let [index, ..] = self.below(48).to_le_bytes();
        WORDS.get(usize::from(index)).copied().unwrap_or("note")
    }

    fn sentence(&mut self, links: Option<u64>) -> String {
        let length = 8 + self.below(10);
        let mut words: Vec<String> = (0..length).map(|_| self.word().to_owned()).collect();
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

/// Everything the source of one synthetic note depends on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NoteSpec {
    /// The generator seed of the vault.
    pub seed: u64,
    /// The note's index in the vault.
    pub index: u64,
    /// The vault's note count, which bounds the note's wiki-links.
    pub notes: u64,
    /// How many history edits the source carries.
    pub revision: u64,
}

/// The source of one synthetic note after `spec.revision` history edits.
///
/// The text depends only on `spec`: front matter with tags, a title,
/// headings, prose paragraphs and wiki-links to other notes of the vault.
pub fn note_source(spec: NoteSpec) -> String {
    let NoteSpec {
        seed,
        index,
        notes,
        revision,
    } = spec;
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
fn history_every(notes: u64) -> u64 {
    (notes / HISTORY_SET_SIZE).max(1)
}

/// How many notes carry extra history.
pub fn history_notes(notes: u64) -> u64 {
    notes.div_ceil(history_every(notes))
}

fn gcd(mut left: u64, mut right: u64) -> u64 {
    while right != 0 {
        (left, right) = (right, left % right);
    }
    left
}

/// The stride over a history set of `members` notes: the first value from
/// [`TARGET_STRIDE`] up that is coprime to `members`, so the targets visit
/// every member once before any repeats. An empty set has no stride.
pub fn target_stride(members: u64) -> Option<u64> {
    if members == 0 {
        return None;
    }
    let mut stride = TARGET_STRIDE;
    while gcd(stride, members) != 1 {
        stride += 1;
    }
    Some(stride)
}

/// The distinct history-set notes `measure` targets, in call order.
///
/// The sequence depends only on the vault's note count and the number of
/// calls; the generator seed decides the notes' text, not which notes are
/// targeted. [`ScalingRule::validate`] derives the same sequence to check
/// every recorded target.
pub fn target_indices(notes: u64, count: u64) -> Result<Vec<u64>> {
    let members = history_notes(notes);
    let stride = target_stride(members).ok_or("a vault without notes has no target notes")?;
    if count > members {
        return Err(format!(
            "--warmup plus --samples asks for {count} target notes, but the {notes}-note vault \
             has {members} history notes"
        )
        .into());
    }
    let mut seen = std::collections::BTreeSet::new();
    let mut targets = Vec::with_capacity(usize::try_from(count)?);
    for step in 0..count {
        let member = u64::try_from(u128::from(step) * u128::from(stride) % u128::from(members))?;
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

/// The committed revision of a folder vault, read from its ledger without
/// recovery, publication or any other write: the ledger is opened strictly
/// read-only, so neither WAL setup nor a migration runs before a stale or
/// outdated vault is refused.
pub fn committed_revision(folder: &std::path::Path) -> Result<String> {
    let workspace = mneme_store::Workspace::open_read_only(
        folder.join(mneme_store::FOLDER_WORKSPACE_DIRECTORY),
        mneme_store::WorkspaceConfig::default(),
    )?;
    Ok(workspace.current_revision()?.to_hex())
}

/// Where `seed` writes the binding of the vault folder `vault`: beside it, as
/// `<folder name>.first-journey-seed.json`.
pub fn seed_binding_path(vault: &std::path::Path) -> Result<std::path::PathBuf> {
    let name = vault
        .file_name()
        .ok_or("the vault path must end in a folder name")?;
    let mut file = name.to_os_string();
    file.push(SEED_BINDING_SUFFIX);
    Ok(vault.with_file_name(file))
}

fn sha256_hex(bytes: &[u8]) -> String {
    format!("{:x}", <sha2::Sha256 as sha2::Digest>::digest(bytes))
}

impl SeedBinding {
    /// The canonical bytes written beside the vault: pretty JSON in field
    /// order with a trailing newline.
    pub fn canonical_bytes(&self) -> Result<Vec<u8>, serde_json::Error> {
        let mut bytes = serde_json::to_vec_pretty(self)?;
        bytes.push(b'\n');
        Ok(bytes)
    }

    /// SHA-256 of [`SeedBinding::canonical_bytes`].
    pub fn sha256(&self) -> Result<String, serde_json::Error> {
        Ok(sha256_hex(&self.canonical_bytes()?))
    }

    /// Problems with the binding's format and its generator parameters.
    fn problems(&self) -> Vec<String> {
        let mut problems = Vec::new();
        if self.format != SEED_BINDING_FORMAT || self.schema_version != SEED_SCHEMA_VERSION {
            problems.push(format!(
                "seed binding {} version {} is not {SEED_BINDING_FORMAT} version \
                 {SEED_SCHEMA_VERSION}",
                self.format, self.schema_version
            ));
        }
        if self.note_count == 0 || self.note_count > MAX_NOTES {
            problems.push(format!(
                "seed binding note count {} is outside 1..={MAX_NOTES}",
                self.note_count
            ));
        }
        if self.history_notes != history_notes(self.note_count)
            || self.history_revisions != HISTORY_REVISIONS
        {
            problems.push("seed binding history parameters differ from the generator".to_owned());
        }
        problems
    }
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

/// Write and import a synthetic vault of `notes` notes into an empty folder,
/// then write its seed binding beside it.
///
/// The desktop's folder sync imports the files in its own bounded commits of
/// at most 500 files. Every history-set note then receives
/// [`HISTORY_REVISIONS`] edits, each imported by another folder sync.
pub fn seed_vault(options: &SeedOptions) -> Result<SeedReceipt> {
    if options.notes == 0 || options.notes > MAX_NOTES {
        return Err(format!("--notes must be between 1 and {MAX_NOTES}").into());
    }
    let binding_path = seed_binding_path(&options.vault)?;
    if binding_path.exists() {
        return Err(format!("{} already exists", binding_path.display()).into());
    }
    std::fs::create_dir_all(&options.vault)?;
    if std::fs::read_dir(&options.vault)?.next().is_some() {
        return Err("the seed folder must be empty".into());
    }
    let host = HostMetadata::capture(&options.vault, &options.executable)?;
    let ((), write_ns) = timed(|| {
        for index in 0..options.notes {
            write_note(
                &options.vault,
                index,
                &note_source(NoteSpec {
                    seed: options.seed,
                    index,
                    notes: options.notes,
                    revision: 0,
                }),
            )?;
        }
        Ok(())
    })?;
    let (mut scan, import_ns) = timed(|| {
        let vault = ensure_vault(&options.vault)?;
        let report = vault.sync_folder(&mneme_desktop::notes::folder::Scan::empty())?;
        require_clean(&report, options.notes, 0)?;
        Ok(report.scan)
    })?;
    let every = history_every(options.notes);
    let members = history_notes(options.notes);
    let ((), history_ns) = timed(|| {
        let vault = ensure_vault(&options.vault)?;
        for edit in 1..=HISTORY_REVISIONS {
            for member in 0..members {
                let index = member * every;
                write_note(
                    &options.vault,
                    index,
                    &note_source(NoteSpec {
                        seed: options.seed,
                        index,
                        notes: options.notes,
                        revision: edit,
                    }),
                )?;
            }
            let report = vault.sync_folder(&scan)?;
            require_clean(&report, 0, members)?;
            scan = report.scan;
        }
        if u64::try_from(vault.catalog()?.notes.len())? != options.notes {
            return Err("the committed catalog differs from the generated note count".into());
        }
        Ok(())
    })?;
    let binding = SeedBinding {
        format: SEED_BINDING_FORMAT.to_owned(),
        schema_version: SEED_SCHEMA_VERSION,
        generator_seed: options.seed,
        note_count: options.notes,
        history_notes: members,
        history_revisions: HISTORY_REVISIONS,
        vault_starting_revision: committed_revision(&options.vault)?,
    };
    let bytes = binding.canonical_bytes()?;
    std::fs::write(&binding_path, &bytes)?;
    Ok(SeedReceipt {
        format: SEED_FORMAT.to_owned(),
        binding_sha256: sha256_hex(&bytes),
        binding,
        binding_path: binding_path.display().to_string(),
        import_commits_bound: options.notes.div_ceil(500)
            + HISTORY_REVISIONS * members.div_ceil(500),
        write_ns,
        import_ns,
        history_ns,
        host,
    })
}

/// Read and check the binding beside `vault`, and require the vault to still
/// be at the revision it binds.
fn verified_binding(vault: &std::path::Path) -> Result<(SeedBinding, String)> {
    let path = seed_binding_path(vault)?;
    let bytes = std::fs::read(&path).map_err(|error| {
        format!(
            "{} is not readable ({error}); measure needs a vault seeded by `seed`",
            path.display()
        )
    })?;
    let binding: SeedBinding = serde_json::from_slice(&bytes)?;
    let problems = binding.problems();
    if !problems.is_empty() {
        return Err(problems.join("; ").into());
    }
    if binding.canonical_bytes()? != bytes {
        return Err(format!("{} is not in canonical form", path.display()).into());
    }
    Ok((binding, sha256_hex(&bytes)))
}

// ---------------------------------------------------------------------------
// Timing and stage attribution.

/// A monotonic instant from the crate's experiment latency boundary.
fn now() -> std::time::Instant {
    crate::reader::experiment::measure::start()
}

fn nanos_between(start: std::time::Instant, end: std::time::Instant) -> u64 {
    crate::reader::experiment::measure::saturate(end.saturating_duration_since(start).as_nanos())
}

fn timed<T>(action: impl FnOnce() -> Result<T>) -> Result<(T, u64)> {
    let start = now();
    let value = action()?;
    Ok((value, nanos_between(start, now())))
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

fn add_stage(stages: &mut Vec<StageTiming>, stage: &str, source: StageSource, elapsed_ns: u64) {
    if let Some(existing) = stages
        .iter_mut()
        .find(|existing| existing.stage == stage && existing.source == source)
    {
        existing.calls = existing.calls.saturating_add(1);
        existing.elapsed_ns = existing.elapsed_ns.saturating_add(elapsed_ns);
    } else {
        stages.push(StageTiming {
            stage: stage.to_owned(),
            source,
            calls: 1,
            elapsed_ns,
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
            nanos_between(previous, *at),
        );
        previous = *at;
    }
    add_stage(
        &mut stages,
        "save.finish",
        StageSource::Hook,
        nanos_between(previous, end),
    );
    stages
}

/// Public engine calls re-run as a diagnostic, with the snapshot reads they
/// make by the pinned engine's contract.
#[derive(Default)]
struct Replay {
    stages: Vec<StageTiming>,
    snapshot_reads: u64,
}

impl Replay {
    fn stage<T>(
        &mut self,
        stage: &str,
        reads_snapshot: bool,
        action: impl FnOnce() -> Result<T>,
    ) -> Result<T> {
        let (value, elapsed_ns) = timed(action)?;
        add_stage(&mut self.stages, stage, StageSource::Replay, elapsed_ns);
        if reads_snapshot {
            self.snapshot_reads = self.snapshot_reads.saturating_add(1);
        }
        Ok(value)
    }

    fn into_diagnostic(self, sample: u64, omissions: &[&str]) -> StageDiagnostic {
        StageDiagnostic {
            sample,
            method: DiagnosticMethod::Replay,
            elapsed_ns: self.stages.iter().fold(0, |total: u64, stage| {
                total.saturating_add(stage.elapsed_ns)
            }),
            stages: self.stages,
            replayed_snapshot_reads: Some(self.snapshot_reads),
            omissions: omissions.iter().map(|text| (*text).to_owned()).collect(),
        }
    }
}

fn replay_startup(vault: &mneme_desktop::notes::Vault) -> Result<Replay> {
    let mut replay = Replay::default();
    let mut workspace = replay.stage("workspace_open", false, || {
        Ok(vault.open_workspace_handle()?)
    })?;
    // `Workspace::recover` re-reads the whole snapshot from disk every time.
    replay.stage("recovery", true, || Ok(workspace.recover()?))?;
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
        replay.stage("publication_recovery", false, || {
            Ok(workspace.publish_pending()?)
        })?;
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

/// One extra save of `document` on a separately opened controller whose
/// clock and fault injector only observe, split at the engine's boundaries.
fn hooked_save(
    vault: &mneme_desktop::notes::Vault,
    document: mneme_core::RecordId,
    sample: u64,
) -> Result<StageDiagnostic> {
    let probe = Probe::default();
    let mut controller = mneme_desktop::model::WorkspaceController::open_with_config(
        vault.root(),
        vault.actor(),
        vault.scope().clone(),
        document,
        mneme_store::WorkspaceConfig::new(
            Box::new(ProbeClock(probe.clone())),
            Box::new(ProbeFaults(probe.clone())),
        ),
    )?;
    let edited = format!("{}\nDiagnostic edit.\n", controller.draft_source());
    controller.set_draft(edited.as_str())?;
    drop(probe.take());
    let start = now();
    let outcome = controller.apply(mneme_desktop::model::views::runtime::UiIntent::SaveDraft);
    let end = now();
    let outcome = outcome?.ok_or("the diagnostic save returned no outcome")?;
    if outcome.status != "committed" || outcome.publication != "published" {
        return Err("the diagnostic save did not commit and publish".into());
    }
    Ok(StageDiagnostic {
        sample,
        method: DiagnosticMethod::HookedSave,
        elapsed_ns: nanos_between(start, end),
        stages: hook_stages(start, end, &probe.take()),
        replayed_snapshot_reads: None,
        omissions: vec![
            "an extra save after every timed call, not the timed save".to_owned(),
            "its controller is opened by WorkspaceController::open_with_config: own record \
             cache and startup recovery, not the vault's shared cache"
                .to_owned(),
            "snapshot builds inside the save are not counted (no engine hook)".to_owned(),
        ],
    })
}

// ---------------------------------------------------------------------------
// Measurement.

/// A load average as integer hundredths, rounded down: `"3.999"` is `399`.
pub fn parse_load_centis(text: &str) -> Option<u64> {
    let (whole, fraction) = text.split_once('.').unwrap_or((text, ""));
    if whole.is_empty()
        || !whole.bytes().all(|byte| byte.is_ascii_digit())
        || !fraction.bytes().all(|byte| byte.is_ascii_digit())
    {
        return None;
    }
    let mut digits = fraction.bytes().map(|byte| u64::from(byte - b'0'));
    let tenths = digits.next().unwrap_or(0);
    let hundredths = digits.next().unwrap_or(0);
    whole
        .parse::<u64>()
        .ok()?
        .checked_mul(100)?
        .checked_add(tenths * 10 + hundredths)
}

/// The one-minute load average in hundredths, where the host reports it.
pub fn load1_centis() -> Option<u64> {
    parse_load_centis(
        std::fs::read_to_string("/proc/loadavg")
            .ok()?
            .split_whitespace()
            .next()?,
    )
}

fn is_admitted(load: Option<u64>, limit_centis: u64) -> bool {
    load.is_some_and(|load| load < limit_centis)
}

/// The position, in call order, of the nearest-rank quantile of `samples`.
///
/// The quantile is given in thousandths (`500` is the median, `950` the 95th
/// percentile). The nearest rank of `n` samples is `ceil(n * q / 1000)`;
/// equal samples keep their call order.
fn nearest_rank_position(samples: &[u64], per_mille: u64) -> Option<usize> {
    let count = u64::try_from(samples.len()).ok()?;
    if count == 0 || per_mille == 0 || per_mille > 1_000 {
        return None;
    }
    let rank = count.checked_mul(per_mille)?.div_ceil(1_000).max(1);
    let mut order: Vec<usize> = (0..samples.len()).collect();
    order.sort_by_key(|position| (samples.get(*position).copied(), *position));
    order.get(usize::try_from(rank - 1).ok()?).copied()
}

/// The nearest-rank quantile of `samples`, given in thousandths.
pub fn nearest_rank(samples: &[u64], per_mille: u64) -> Option<u64> {
    nearest_rank_position(samples, per_mille).and_then(|index| samples.get(index).copied())
}

/// The summary fields of an [`OperationReport`], derived from its calls.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Summary {
    p50_ns: u64,
    p95_ns: u64,
    median_sample: u64,
    admitted_calls: u64,
}

fn summarize(calls: &[CallRecord], admission_centis: u64) -> std::result::Result<Summary, String> {
    let measured: Vec<&CallRecord> = calls.iter().filter(|call| !call.warmup).collect();
    let samples: Vec<u64> = measured.iter().map(|call| call.elapsed_ns).collect();
    let median = nearest_rank_position(&samples, 500)
        .and_then(|position| measured.get(position))
        .ok_or("no measured calls")?;
    let p95_ns = nearest_rank(&samples, 950).ok_or("no measured calls")?;
    let admitted = calls
        .iter()
        .filter(|call| is_admitted(call.load1_centis, admission_centis))
        .count();
    Ok(Summary {
        p50_ns: median.elapsed_ns,
        p95_ns,
        median_sample: median.sample,
        admitted_calls: u64::try_from(admitted).map_err(|error| error.to_string())?,
    })
}

impl OperationReport {
    /// The report of `operation` with its summary derived from `calls`.
    pub fn from_calls(
        operation: &str,
        calls: Vec<CallRecord>,
        diagnostic: Option<StageDiagnostic>,
    ) -> std::result::Result<Self, String> {
        let endpoint = endpoint(operation)
            .ok_or_else(|| format!("{operation} is not a first-journey operation"))?;
        let summary = summarize(&calls, FROZEN_RULE.max_load1_centis)?;
        Ok(OperationReport {
            operation: operation.to_owned(),
            endpoint: endpoint.to_owned(),
            p50_ns: summary.p50_ns,
            p95_ns: summary.p95_ns,
            median_sample: summary.median_sample,
            admitted_calls: summary.admitted_calls,
            calls,
            diagnostic,
        })
    }

    fn median_target(&self) -> Option<&str> {
        self.calls
            .iter()
            .find(|call| call.sample == self.median_sample)
            .and_then(|call| call.target.as_deref())
    }
}

/// The timed endpoint of one operation.
pub fn endpoint(operation: &str) -> Option<&'static str> {
    OPERATIONS
        .iter()
        .position(|name| *name == operation)
        .and_then(|index| ENDPOINTS.get(index).copied())
}

/// Timed calls of one operation as they accumulate.
struct Operation {
    name: &'static str,
    calls: Vec<CallRecord>,
}

impl Operation {
    fn new(name: &'static str, capacity: usize) -> Self {
        Operation {
            name,
            calls: Vec::with_capacity(capacity),
        }
    }

    fn push(
        &mut self,
        warmup: bool,
        elapsed_ns: u64,
        load: Option<u64>,
        target: Option<&str>,
    ) -> Result<()> {
        self.calls.push(CallRecord {
            sample: u64::try_from(self.calls.len())?,
            warmup,
            elapsed_ns,
            load1_centis: load,
            target: target.map(str::to_owned),
            snapshot_builds: SnapshotCount::UnknownPendingEngineHook,
        });
        Ok(())
    }

    fn report(self) -> Result<OperationReport> {
        Ok(OperationReport::from_calls(self.name, self.calls, None)?)
    }
}

/// Time the five first-journey operations against a freshly seeded vault.
///
/// The vault must still be at the revision its seed binding records; the
/// count of calls is checked against the history set before anything is
/// timed. The vault is edited: every timed save, and the save diagnostic,
/// adds a revision to its target, so a measured vault cannot be measured
/// again.
pub fn measure_vault(options: &MeasureOptions) -> Result<MeasureReport> {
    if options.samples == 0 {
        return Err("--samples must be at least 1".into());
    }
    let total = options
        .warmup
        .checked_add(options.samples)
        .ok_or("too many calls")?;
    let (binding, binding_sha256) = verified_binding(&options.vault)?;
    let targets = target_indices(binding.note_count, total)?;
    let revision = committed_revision(&options.vault)?;
    if revision != binding.vault_starting_revision {
        return Err(format!(
            "the vault is at revision {revision}, but its seed binding records {}: it changed \
             after seeding (a measured vault cannot be measured again); seed a fresh vault",
            binding.vault_starting_revision
        )
        .into());
    }
    let host = HostMetadata::capture(&options.vault, &options.executable)?;
    let capacity = usize::try_from(total)?;
    let mut startup = Operation::new("startup_recovery", capacity);
    let mut vault = None;
    for call in 0..total {
        let load = load1_centis();
        let (opened, elapsed_ns) = timed(|| ensure_vault(&options.vault))?;
        startup.push(call < options.warmup, elapsed_ns, load, None)?;
        vault = Some(opened);
    }
    let vault = vault.ok_or("no startup call ran")?;
    let catalog = vault.catalog()?;
    let notes = u64::try_from(catalog.notes.len())?;
    if notes != binding.note_count {
        return Err(format!(
            "the catalog has {notes} notes; the seed binding records {}",
            binding.note_count
        )
        .into());
    }
    let by_path: std::collections::BTreeMap<String, mneme_core::RecordId> = catalog
        .notes
        .iter()
        .filter_map(|note| note.path.clone().map(|path| (path, note.document)))
        .collect();
    drop(catalog);
    let mut journey = Journey::new(&vault, &options.vault, capacity);
    for (call, index) in targets.into_iter().enumerate() {
        let path = note_path(index);
        let document = *by_path
            .get(&path)
            .ok_or_else(|| format!("the catalog is missing {path}"))?;
        journey.run(u64::try_from(call)? < options.warmup, &path, document)?;
    }
    let mut operations = vec![startup.report()?];
    for operation in journey.into_operations() {
        operations.push(operation.report()?);
    }
    for operation in &mut operations {
        operation.diagnostic = Some(diagnose(&vault, &by_path, operation)?);
    }
    let admitted = operations.iter().all(|operation| {
        operation
            .calls
            .iter()
            .all(|call| is_admitted(call.load1_centis, FROZEN_RULE.max_load1_centis))
    });
    Ok(MeasureReport {
        format: REPORT_FORMAT.to_owned(),
        version: REPORT_VERSION,
        notes,
        warmup: options.warmup,
        samples: options.samples,
        admission_load1_centis: FROZEN_RULE.max_load1_centis,
        seed: binding,
        seed_binding_sha256: binding_sha256,
        host,
        load1_end_centis: load1_centis(),
        admitted,
        operations,
        unmeasured: vec![
            "snapshot materializations inside timed calls: the pinned engine exposes no counting \
             hook (snapshot_builds is unknown_pending_engine_hook until the Wave 2 \
             mneme-core#169 stage hooks)"
                .to_owned(),
            "engine-internal stage events inside the timed calls: stage breakdowns are \
             diagnostics taken after every timed call, each listing its omissions, until the \
             Wave 2 mneme-core#169 stage hooks"
                .to_owned(),
            "kernel page cache state (no global cache drop)".to_owned(),
            "host CPU and I/O contention beyond the sampled one-minute load".to_owned(),
        ],
    })
}

/// The stage diagnostic of one operation's median call.
fn diagnose(
    vault: &mneme_desktop::notes::Vault,
    by_path: &std::collections::BTreeMap<String, mneme_core::RecordId>,
    operation: &OperationReport,
) -> Result<StageDiagnostic> {
    let sample = operation.median_sample;
    let document = || -> Result<mneme_core::RecordId> {
        let path = operation
            .median_target()
            .ok_or("the median call names no target")?;
        Ok(*by_path
            .get(path)
            .ok_or_else(|| format!("the catalog is missing {path}"))?)
    };
    let after = "re-run after every timed call, on the vault's shared record cache";
    Ok(match operation.operation.as_str() {
        "startup_recovery" => replay_startup(vault)?.into_diagnostic(
            sample,
            &[
                after,
                "replays Workspace::open and Workspace::recover only; folder protection and vault \
                 setup in Vault::ensure_folder are not replayed",
            ],
        ),
        "open_note" => replay_document(vault, document()?, true)?.into_diagnostic(
            sample,
            &[
                after,
                "omits the scope check and entity projection of WorkspaceController::open_from",
                "reads the note after its timed save, not the revision the timed open read",
            ],
        ),
        "refresh" => replay_document(vault, document()?, false)?.into_diagnostic(
            sample,
            &[
                after,
                "uses a vault workspace handle, not the timed controller's own handle",
                "omits the scope check and entity projection of the controller reload",
            ],
        ),
        "history_page" => replay_history(vault, document()?)?.into_diagnostic(
            sample,
            &[
                after,
                "makes one record_revision_commits lookup; the page also looks up each retained \
                 source pin",
            ],
        ),
        "save" => hooked_save(vault, document()?, sample)?,
        other => return Err(format!("no diagnostic for {other}").into()),
    })
}

/// The open, save, refresh and history-page loop over distinct target notes.
///
/// One controller serves each note's open, save and refresh: the one
/// `Vault::open_note` returned, with the vault's shared record cache and its
/// publication recovery.
struct Journey<'a> {
    vault: &'a mneme_desktop::notes::Vault,
    folder: &'a std::path::Path,
    open: Operation,
    save: Operation,
    refresh: Operation,
    history: Operation,
}

impl<'a> Journey<'a> {
    fn new(
        vault: &'a mneme_desktop::notes::Vault,
        folder: &'a std::path::Path,
        capacity: usize,
    ) -> Self {
        Journey {
            vault,
            folder,
            open: Operation::new("open_note", capacity),
            save: Operation::new("save", capacity),
            refresh: Operation::new("refresh", capacity),
            history: Operation::new("history_page", capacity),
        }
    }

    fn into_operations(self) -> [Operation; 4] {
        [self.open, self.save, self.refresh, self.history]
    }

    fn run(&mut self, warmup: bool, path: &str, document: mneme_core::RecordId) -> Result<()> {
        let working = self.folder.join(path);
        let load = load1_centis();
        let (mut controller, elapsed_ns) = timed(|| Ok(self.vault.open_note(document)?))?;
        let state = controller.state();
        if state.document != document
            || state.unavailable.is_some()
            || state.recovery.is_some()
            || state.source != std::fs::read_to_string(&working)?
        {
            return Err(format!("open_note returned the wrong source for {path}").into());
        }
        self.open.push(warmup, elapsed_ns, load, Some(path))?;

        let sample = self.save.calls.len();
        let edited = format!("{}\nMeasured edit {sample}.\n", controller.draft_source());
        controller.set_draft(edited.as_str())?;
        let load = load1_centis();
        let (outcome, elapsed_ns) = timed(|| {
            Ok(controller.apply(mneme_desktop::model::views::runtime::UiIntent::SaveDraft)?)
        })?;
        let outcome = outcome.ok_or("save returned no outcome")?;
        if outcome.status != "committed"
            || outcome.publication != "published"
            || controller.state().revision != outcome.revision
            || std::fs::read_to_string(&working)? != edited
        {
            return Err(format!("save did not commit and publish {path}").into());
        }
        self.save.push(warmup, elapsed_ns, load, Some(path))?;

        let load = load1_centis();
        let ((), elapsed_ns) = timed(|| {
            controller.apply(mneme_desktop::model::views::runtime::UiIntent::Refresh)?;
            Ok(())
        })?;
        if controller.state().revision != outcome.revision || controller.state().source != edited {
            return Err(format!("refresh did not reload the saved revision of {path}").into());
        }
        self.refresh.push(warmup, elapsed_ns, load, Some(path))?;
        drop(controller);

        let load = load1_centis();
        let (page, elapsed_ns) = timed(|| Ok(self.vault.history_page(document, None)?))?;
        if u64::try_from(page.entries.len())? < HISTORY_REVISIONS
            || page.revision != outcome.revision
        {
            return Err(format!("history page of {path} lacks its seeded revisions").into());
        }
        self.history.push(warmup, elapsed_ns, load, Some(path))?;
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// Host and build identity.

impl BuildIdentity {
    /// The identity of `executable` and of the build compiled into this crate.
    pub fn of_executable(executable: &std::path::Path) -> Result<Self> {
        let mut hasher = <sha2::Sha256 as sha2::Digest>::new();
        std::io::copy(&mut std::fs::File::open(executable)?, &mut hasher)?;
        let (build_source_rev, build_source_dirty) = compiled_source();
        Ok(BuildIdentity {
            executable_sha256: format!("{:x}", sha2::Digest::finalize(hasher)),
            compiled_engine_rev: engine_revision().unwrap_or("unknown").to_owned(),
            build_source_rev: build_source_rev.to_owned(),
            build_source_dirty,
            cargo_lock_blake3: env!("MNEME_BUILD_LOCK_BLAKE3").to_owned(),
        })
    }
}

/// The git HEAD and tracked-file cleanliness `build.rs` compiled in.
pub fn compiled_source() -> (&'static str, Option<bool>) {
    let dirty = match env!("MNEME_BUILD_SOURCE_DIRTY") {
        "true" => Some(true),
        "false" => Some(false),
        _ => None,
    };
    (env!("MNEME_BUILD_SOURCE_REV"), dirty)
}

impl HostMetadata {
    /// Capture the host identity for a run of `executable` against `vault`.
    pub fn capture(vault: &std::path::Path, executable: &std::path::Path) -> Result<Self> {
        let nanos = mneme_store::Clock::now(&mneme_store::SystemClock).nanos();
        Ok(HostMetadata {
            timestamp_unix_s: nanos.max(0).unsigned_abs() / NANOS_PER_SECOND,
            host_id: host_id(),
            load1_centis: load1_centis(),
            filesystem: filesystem_type(vault),
            platform: format!("{}-{}", std::env::consts::ARCH, std::env::consts::OS),
            build: BuildIdentity::of_executable(executable)?,
        })
    }
}

/// This tool's identity of the host: SHA-256 of [`HOST_ID_DOMAIN`] and the
/// trimmed `/etc/machine-id`, or `None` when the host has no machine id.
fn host_id() -> Option<String> {
    let machine = std::fs::read_to_string(MACHINE_ID_FILE).ok()?;
    let machine = machine.trim();
    if machine.is_empty() {
        return None;
    }
    Some(sha256_hex(format!("{HOST_ID_DOMAIN}{machine}").as_bytes()))
}

/// Whether `text` is exactly `digits` lowercase hexadecimal digits.
fn is_lower_hex(text: &str, digits: usize) -> bool {
    text.len() == digits
        && text
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

/// Whether `text` is a full git object name: SHA-1 or SHA-256, lowercase.
fn is_git_revision(text: &str) -> bool {
    is_lower_hex(text, 40) || is_lower_hex(text, 64)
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

/// A duration in milliseconds with three decimals, for display only.
pub fn display_ms(nanos: u64) -> String {
    format!(
        "{}.{:03}",
        nanos / NANOS_PER_MILLI,
        nanos % NANOS_PER_MILLI / 1_000
    )
}

// ---------------------------------------------------------------------------
// The frozen flat-curve gate.

/// The flat-curve thresholds the three tiers must meet together.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScalingRule {
    /// The required tiers, in order: baseline, middle, scaled.
    pub tiers: [u64; 3],
    /// `p50(scaled) <= max_p50_multiple * p50(baseline)` for every operation.
    pub max_p50_multiple: u64,
    pub save_p95_limit_ns: u64,
    pub save_p95_tiers: [u64; 2],
    /// The file system every tier must be measured on for a save tail or a
    /// p50 ratio to qualify.
    pub qualifying_filesystem: &'static str,
    /// Every timed call must start below this one-minute load, in hundredths.
    pub max_load1_centis: u64,
}

/// The #169 rule, frozen before any 100,000-note measurement.
pub const FROZEN_RULE: ScalingRule = ScalingRule {
    tiers: [1_000, 10_000, 100_000],
    max_p50_multiple: 2,
    save_p95_limit_ns: 50_000_000,
    save_p95_tiers: [10_000, 100_000],
    qualifying_filesystem: "zfs",
    max_load1_centis: 400,
};

/// Whether one check passed, failed, or met its threshold under conditions
/// that do not qualify.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RuleStatus {
    Pass,
    Fail,
    /// Within the threshold, but not a qualifying result (for example a save
    /// tail measured off ZFS, a p50 ratio across hosts, or a build of unknown
    /// or dirty source). The gate does not pass on it.
    Diagnostic,
}

/// One check of the gate.
///
/// `observed` and `limit` are integers: nanoseconds for `p50_ratio` (the
/// scaled p50 against twice the baseline p50) and `save_p95`, hundredths of a
/// load for `admission` (the peak against an exclusive limit).
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RuleOutcome {
    pub rule: String,
    pub operation: Option<String>,
    pub notes: Option<u64>,
    pub observed: Option<u64>,
    pub limit: Option<u64>,
    pub status: RuleStatus,
    pub detail: String,
}

/// The one combined verdict over all three tiers.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GateVerdict {
    pub format: String,
    pub version: u32,
    pub tiers: [u64; 3],
    pub outcomes: Vec<RuleOutcome>,
    /// Every check passed.
    pub passed: bool,
}

/// One tier's report as the gate received it.
#[derive(Clone, Copy, Debug)]
pub enum TierInput<'a> {
    Missing,
    Unreadable(&'a str),
    Report(&'a MeasureReport),
}

fn outcome(
    rule: &str,
    operation: Option<&str>,
    notes: Option<u64>,
    status: RuleStatus,
    detail: String,
) -> RuleOutcome {
    RuleOutcome {
        rule: rule.to_owned(),
        operation: operation.map(str::to_owned),
        notes,
        observed: None,
        limit: None,
        status,
        detail,
    }
}

/// The values two tiers must share to be compared.
fn comparison_fields(report: &MeasureReport) -> [(&'static str, String); 13] {
    let build = &report.host.build;
    [
        ("executable_sha256", build.executable_sha256.clone()),
        ("compiled_engine_rev", build.compiled_engine_rev.clone()),
        ("build_source_rev", build.build_source_rev.clone()),
        (
            "build_source_dirty",
            format!("{:?}", build.build_source_dirty),
        ),
        ("cargo_lock_blake3", build.cargo_lock_blake3.clone()),
        ("platform", report.host.platform.clone()),
        ("version", report.version.to_string()),
        ("warmup", report.warmup.to_string()),
        ("samples", report.samples.to_string()),
        (
            "admission_load1_centis",
            report.admission_load1_centis.to_string(),
        ),
        ("generator_seed", report.seed.generator_seed.to_string()),
        (
            "seed_schema_version",
            report.seed.schema_version.to_string(),
        ),
        (
            "history_revisions",
            report.seed.history_revisions.to_string(),
        ),
    ]
}

/// The SHA-256 and BLAKE3 fields that are not 64 lowercase hex digits.
fn digest_problems(host: &HostMetadata) -> impl Iterator<Item = String> {
    let build = &host.build;
    [
        ("executable_sha256", Some(&build.executable_sha256)),
        ("cargo_lock_blake3", Some(&build.cargo_lock_blake3)),
        ("host_id", host.host_id.as_ref()),
    ]
    .into_iter()
    .filter_map(|(field, value)| value.map(|value| (field, value)))
    .filter(|(_, value)| !is_lower_hex(value, 64))
    .map(|(field, value)| format!("{field} {value:?} is not 64 lowercase hex digits"))
}

/// The revision fields that are neither a full git revision nor unknown, and
/// a cleanliness reading recorded without a source revision.
fn revision_problems(build: &BuildIdentity) -> impl Iterator<Item = String> {
    let malformed = [
        ("compiled_engine_rev", &build.compiled_engine_rev),
        ("build_source_rev", &build.build_source_rev),
    ]
    .into_iter()
    .filter(|(_, value)| *value != UNKNOWN && !is_git_revision(value))
    .map(|(field, value)| {
        format!("{field} {value:?} is neither a full lowercase git revision nor {UNKNOWN:?}")
    });
    let orphaned = (build.build_source_rev == UNKNOWN && build.build_source_dirty.is_some())
        .then(|| "build_source_dirty is recorded without a build source revision".to_owned());
    malformed.chain(orphaned)
}

/// Every malformed identity field of one report's host metadata.
fn identity_problems(host: &HostMetadata) -> impl Iterator<Item = String> {
    digest_problems(host).chain(revision_problems(&host.build))
}

/// Why `build` is not pinned to known, clean source; empty when it is.
fn provenance_gaps(build: &BuildIdentity) -> Vec<&'static str> {
    let dirty = match build.build_source_dirty {
        Some(false) => None,
        Some(true) => Some("tracked sources differed from the build source revision"),
        None => Some("whether tracked sources were clean is unknown"),
    };
    [
        (build.compiled_engine_rev == UNKNOWN).then_some("the compiled engine revision is unknown"),
        (build.build_source_rev == UNKNOWN).then_some("the build source revision is unknown"),
        dirty,
    ]
    .into_iter()
    .flatten()
    .collect()
}

/// Why one tier's report does not come from a qualifying environment: an
/// identified host and the qualifying file system.
fn tier_environment(notes: u64, report: Option<&MeasureReport>, filesystem: &str) -> Vec<String> {
    let Some(host) = report.map(|report| &report.host) else {
        return vec![format!("the {notes}-note tier has no valid report")];
    };
    let measured_on = host
        .filesystem
        .as_deref()
        .unwrap_or("an unknown file system");
    let unidentified =
        (host.host_id.is_none()).then(|| format!("the {notes}-note host is unidentified"));
    let elsewhere = (measured_on != filesystem)
        .then(|| format!("the {notes}-note tier ran on {measured_on}, not {filesystem}"));
    unidentified.into_iter().chain(elsewhere).collect()
}

/// Why the valid tiers' identified hosts differ, if they do.
fn mixed_hosts(valid: &[Option<&MeasureReport>; 3]) -> Option<String> {
    let hosts: std::collections::BTreeSet<&str> = valid
        .iter()
        .flatten()
        .filter_map(|report| report.host.host_id.as_deref())
        .collect();
    (hosts.len() > 1).then(|| format!("the tiers ran on {} different hosts", hosts.len()))
}

impl ScalingRule {
    /// Every reason `report` is not a well-formed `notes`-note tier: its
    /// format, the syntax of its identity fields, its operations and their
    /// raw calls, the target note of every call, which must be the one the
    /// driver's deterministic sequence names for `notes` notes at that
    /// position, and every summary field, which must equal the value derived
    /// from those calls.
    pub fn validate(
        &self,
        report: &MeasureReport,
        notes: u64,
    ) -> std::result::Result<(), Vec<String>> {
        let mut problems = Vec::new();
        if report.format != REPORT_FORMAT || report.version != REPORT_VERSION {
            problems.push(format!(
                "report {} version {} is not {REPORT_FORMAT} version {REPORT_VERSION}",
                report.format, report.version
            ));
        }
        if report.notes != notes || report.seed.note_count != notes {
            problems.push(format!(
                "report has {} notes and binds {}; this tier needs {notes}",
                report.notes, report.seed.note_count
            ));
        }
        problems.extend(report.seed.problems());
        match report.seed.sha256() {
            Ok(digest) if digest == report.seed_binding_sha256 => {}
            _ => problems.push("seed_binding_sha256 does not match the seed binding".to_owned()),
        }
        if report.admission_load1_centis != self.max_load1_centis {
            problems.push(format!(
                "admission load {} differs from the frozen {}",
                report.admission_load1_centis, self.max_load1_centis
            ));
        }
        problems.extend(identity_problems(&report.host));
        let total = report.warmup.checked_add(report.samples);
        if report.samples == 0 || total.is_none() {
            problems.push("the sampling protocol has no measured calls".to_owned());
        }
        let targets = match total.map(|total| target_indices(notes, total)) {
            Some(Ok(indices)) => Some(indices.into_iter().map(note_path).collect::<Vec<_>>()),
            Some(Err(error)) => {
                problems.push(format!("the protocol's targets: {error}"));
                None
            }
            None => None,
        };
        for name in OPERATIONS {
            let count = report
                .operations
                .iter()
                .filter(|operation| operation.operation == name)
                .count();
            if count != 1 {
                problems.push(format!("operation {name} appears {count} times"));
            }
        }
        let mut admitted = true;
        for operation in &report.operations {
            problems.extend(self.operation_problems(report, operation, targets.as_deref()));
            admitted &= operation
                .calls
                .iter()
                .all(|call| is_admitted(call.load1_centis, self.max_load1_centis));
        }
        if report.admitted != admitted {
            problems.push(format!(
                "admitted is {} but the calls say {admitted}",
                report.admitted
            ));
        }
        if problems.is_empty() {
            Ok(())
        } else {
            Err(problems)
        }
    }

    fn operation_problems(
        &self,
        report: &MeasureReport,
        operation: &OperationReport,
        targets: Option<&[String]>,
    ) -> Vec<String> {
        let name = operation.operation.as_str();
        let Some(endpoint) = endpoint(name) else {
            return vec![format!("unknown operation {name}")];
        };
        let mut problems = Vec::new();
        if operation.endpoint != endpoint {
            problems.push(format!("{name} endpoint is {}", operation.endpoint));
        }
        let total = report.warmup.checked_add(report.samples);
        if total != u64::try_from(operation.calls.len()).ok() {
            problems.push(format!(
                "{name} has {} calls; the protocol needs {} warmup and {} measured",
                operation.calls.len(),
                report.warmup,
                report.samples
            ));
        }
        let is_startup = name == "startup_recovery";
        let mut expected = targets.map(|targets| targets.iter());
        for (position, call) in (0u64..).zip(&operation.calls) {
            if call.sample != position || call.warmup != (position < report.warmup) {
                problems.push(format!(
                    "{name} call {position} has sample {} and warmup {}",
                    call.sample, call.warmup
                ));
                break;
            }
            // Startup targets no note; every other call must target the note
            // the deterministic sequence names at its position. Without a
            // derivable sequence the protocol problem is already recorded.
            let wanted = if is_startup {
                Some(None)
            } else {
                expected.as_mut().map(Iterator::next)
            };
            if let Some(wanted) = wanted
                && call.target.as_ref() != wanted
            {
                problems.push(format!(
                    "{name} call {position} targets {:?}, but the deterministic sequence for {} \
                     notes names {wanted:?}",
                    call.target, report.notes
                ));
                break;
            }
        }
        match summarize(&operation.calls, self.max_load1_centis) {
            Ok(summary) => {
                let recorded = Summary {
                    p50_ns: operation.p50_ns,
                    p95_ns: operation.p95_ns,
                    median_sample: operation.median_sample,
                    admitted_calls: operation.admitted_calls,
                };
                if recorded != summary {
                    problems.push(format!(
                        "{name} summary {recorded:?} contradicts its calls, which give {summary:?}"
                    ));
                }
            }
            Err(error) => problems.push(format!("{name}: {error}")),
        }
        problems
    }

    /// The checks one valid tier answers on its own: its save tail, where the
    /// rule sets one, its admission and its build provenance. `measure`
    /// prints these as per-tier diagnostics; only [`ScalingRule::evaluate`]
    /// decides the gate.
    pub fn tier_checks(&self, report: &MeasureReport) -> Vec<RuleOutcome> {
        let mut outcomes = Vec::with_capacity(3);
        if self.save_p95_tiers.contains(&report.notes) {
            outcomes.push(self.save_tail(report));
        }
        outcomes.push(self.admission(report));
        outcomes.push(Self::provenance(report));
        outcomes
    }

    /// Whether the build is pinned to known, clean source. A report of an
    /// unknown or dirty source is a diagnostic: it says what ran, not which
    /// committed source it ran.
    fn provenance(report: &MeasureReport) -> RuleOutcome {
        let build = &report.host.build;
        let gaps = provenance_gaps(build);
        let (status, detail) = if gaps.is_empty() {
            (
                RuleStatus::Pass,
                format!(
                    "built from clean source {} against engine {}",
                    build.build_source_rev, build.compiled_engine_rev
                ),
            )
        } else {
            (RuleStatus::Diagnostic, gaps.join("; "))
        };
        outcome("provenance", None, Some(report.notes), status, detail)
    }

    fn save_tail(&self, report: &MeasureReport) -> RuleOutcome {
        let p95 = report.operation("save").map(|save| save.p95_ns);
        let filesystem = report.host.filesystem.as_deref();
        let within = p95.is_some_and(|p95| p95 <= self.save_p95_limit_ns);
        let qualifies = filesystem == Some(self.qualifying_filesystem);
        let (status, detail) = match (within, qualifies) {
            (false, _) => (RuleStatus::Fail, "save p95 exceeds the limit".to_owned()),
            (true, true) => (RuleStatus::Pass, "save p95 within the limit".to_owned()),
            (true, false) => (
                RuleStatus::Diagnostic,
                format!(
                    "within the limit on {}, but only a {} result qualifies",
                    filesystem.unwrap_or("an unknown file system"),
                    self.qualifying_filesystem
                ),
            ),
        };
        RuleOutcome {
            observed: p95,
            limit: Some(self.save_p95_limit_ns),
            ..outcome("save_p95", Some("save"), Some(report.notes), status, detail)
        }
    }

    fn admission(&self, report: &MeasureReport) -> RuleOutcome {
        let calls = report
            .operations
            .iter()
            .flat_map(|operation| operation.calls.iter());
        let peak = calls.clone().try_fold(0, |peak: u64, call| {
            call.load1_centis.map(|load| peak.max(load))
        });
        let admitted = calls
            .clone()
            .all(|call| is_admitted(call.load1_centis, self.max_load1_centis));
        let (status, detail) = if admitted {
            (
                RuleStatus::Pass,
                "every call started below the admission load",
            )
        } else {
            (
                RuleStatus::Fail,
                "a call started at or above the admission load, or without a load reading",
            )
        };
        RuleOutcome {
            observed: peak,
            limit: Some(self.max_load1_centis),
            ..outcome(
                "admission",
                None,
                Some(report.notes),
                status,
                detail.to_owned(),
            )
        }
    }

    fn p50_ratio(
        &self,
        operation: &str,
        baseline: Option<&MeasureReport>,
        scaled: Option<&MeasureReport>,
        environment: Option<&str>,
    ) -> RuleOutcome {
        let [base_notes, _, scaled_notes] = self.tiers;
        let p50 = |report: Option<&MeasureReport>| {
            report
                .and_then(|report| report.operation(operation))
                .map(|report| report.p50_ns)
        };
        let Some((base, current)) = p50(baseline).zip(p50(scaled)) else {
            return outcome(
                "p50_ratio",
                Some(operation),
                Some(scaled_notes),
                RuleStatus::Fail,
                format!("needs valid {base_notes}- and {scaled_notes}-note reports"),
            );
        };
        let limit = u128::from(base) * u128::from(self.max_p50_multiple);
        let is_within = u128::from(current) <= limit;
        let verb = if is_within { "within" } else { "exceeds" };
        let mut detail = format!(
            "p50 {current} ns {verb} {} x the {base_notes}-note p50 of {base} ns",
            self.max_p50_multiple
        );
        let status = match (is_within, environment) {
            (false, _) => RuleStatus::Fail,
            (true, None) => RuleStatus::Pass,
            (true, Some(reason)) => {
                detail.push_str(&format!(
                    ", but the tiers do not share one environment: {reason}"
                ));
                RuleStatus::Diagnostic
            }
        };
        RuleOutcome {
            observed: Some(current),
            limit: u64::try_from(limit).ok(),
            ..outcome(
                "p50_ratio",
                Some(operation),
                Some(scaled_notes),
                status,
                detail,
            )
        }
    }

    /// Why the three tiers do not share one qualifying benchmark host and
    /// storage, or `None` when they do: every tier must name the same known
    /// `host_id` and be measured on [`ScalingRule::qualifying_filesystem`].
    fn environment(&self, valid: &[Option<&MeasureReport>; 3]) -> Option<String> {
        let tiers = self.tiers.iter().zip(valid);
        let reasons: Vec<String> = tiers
            .flat_map(|(notes, report)| {
                tier_environment(*notes, *report, self.qualifying_filesystem)
            })
            .chain(mixed_hosts(valid))
            .collect();
        if reasons.is_empty() {
            None
        } else {
            Some(reasons.join("; "))
        }
    }

    /// The checks of a tier without a valid report, each failing.
    fn missing_tier(&self, notes: u64) -> Vec<RuleOutcome> {
        let detail = "no valid report for this tier";
        let tail = self.save_p95_tiers.contains(&notes).then(|| {
            outcome(
                "save_p95",
                Some("save"),
                Some(notes),
                RuleStatus::Fail,
                detail.to_owned(),
            )
        });
        tail.into_iter()
            .chain(
                ["admission", "provenance"].map(|rule| {
                    outcome(rule, None, Some(notes), RuleStatus::Fail, detail.to_owned())
                }),
            )
            .collect()
    }

    fn comparability(&self, valid: &[Option<&MeasureReport>; 3]) -> RuleOutcome {
        let [Some(first), Some(second), Some(third)] = *valid else {
            return outcome(
                "comparable",
                None,
                None,
                RuleStatus::Fail,
                "comparison needs a valid report of every tier".to_owned(),
            );
        };
        let reference = comparison_fields(first);
        let mut differences = Vec::new();
        for other in [second, third] {
            for ((field, expected), (_, value)) in reference.iter().zip(comparison_fields(other)) {
                if *expected != value {
                    differences.push(format!(
                        "{field}: {expected} at {} notes, {value} at {} notes",
                        first.notes, other.notes
                    ));
                }
            }
        }
        if differences.is_empty() {
            outcome(
                "comparable",
                None,
                None,
                RuleStatus::Pass,
                "one build and one sampling protocol across the tiers".to_owned(),
            )
        } else {
            outcome(
                "comparable",
                None,
                None,
                RuleStatus::Fail,
                differences.join("; "),
            )
        }
    }

    /// The one combined verdict over the baseline, middle and scaled tiers.
    ///
    /// Each tier must be present and valid ([`ScalingRule::validate`]); the
    /// three must share one build and one sampling protocol; every
    /// operation's p50 must stay within the multiple of the baseline at the
    /// scaled tier, with all three tiers on one identified host and on ZFS;
    /// the save tail must stay within its limit, on ZFS, at both save-tail
    /// tiers; every call of every tier must be admitted; and every tier's
    /// build must come from known, clean source. The gate passes only if
    /// every check passes.
    pub fn evaluate(&self, inputs: [TierInput<'_>; 3]) -> GateVerdict {
        let mut outcomes = Vec::with_capacity(19);
        let mut valid: [Option<&MeasureReport>; 3] = [None; 3];
        for ((notes, input), slot) in self.tiers.iter().zip(inputs).zip(valid.iter_mut()) {
            let (status, detail) = match input {
                TierInput::Missing => (RuleStatus::Fail, "no report for this tier".to_owned()),
                TierInput::Unreadable(error) => {
                    (RuleStatus::Fail, format!("unreadable report: {error}"))
                }
                TierInput::Report(report) => match self.validate(report, *notes) {
                    Ok(()) => {
                        *slot = Some(report);
                        (
                            RuleStatus::Pass,
                            "raw calls validated; summaries recomputed".to_owned(),
                        )
                    }
                    Err(problems) => (RuleStatus::Fail, problems.join("; ")),
                },
            };
            outcomes.push(outcome("report_valid", None, Some(*notes), status, detail));
        }
        outcomes.push(self.comparability(&valid));
        let environment = self.environment(&valid);
        let [baseline, _, scaled] = valid;
        for operation in OPERATIONS {
            outcomes.push(self.p50_ratio(operation, baseline, scaled, environment.as_deref()));
        }
        for (notes, report) in self.tiers.iter().zip(valid) {
            match report {
                Some(report) => outcomes.extend(self.tier_checks(report)),
                None => outcomes.extend(self.missing_tier(*notes)),
            }
        }
        let passed = outcomes
            .iter()
            .all(|outcome| outcome.status == RuleStatus::Pass);
        GateVerdict {
            format: GATE_FORMAT.to_owned(),
            version: GATE_VERSION,
            tiers: self.tiers,
            outcomes,
            passed,
        }
    }
}
