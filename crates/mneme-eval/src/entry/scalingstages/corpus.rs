//! Seeding a synthetic vault and the binding written beside it.

type Result<T, E = Box<dyn std::error::Error>> = super::Result<T, E>;

/// The seed run receipt format name.
const SEED_FORMAT: &str = "mneme.first-journey-seed";

/// The format name of the seed binding written beside a seeded vault.
pub const SEED_BINDING_FORMAT: &str = "mneme.first-journey-seed-binding";

/// The seed binding and generator schema version.
pub const SEED_SCHEMA_VERSION: u32 = 1;

/// The largest supported vault: the desktop note index cap.
const MAX_NOTES: u64 = 100_000;

const ACTOR: &str = "first-journey-stages";

const SCOPE_NAME: &str = "first-journey";

const SEED_BINDING_SUFFIX: &str = ".first-journey-seed.json";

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
    /// Captured after the import, once the vault's `.mneme` ledger exists.
    pub host: super::environment::HostMetadata,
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

fn scope() -> Result<mneme_core::ScopeId> {
    Ok(mneme_core::ScopeId::new(
        mneme_core::ScopeClass::User,
        SCOPE_NAME,
    )?)
}

pub(super) fn ensure_vault(folder: &std::path::Path) -> Result<mneme_desktop::notes::Vault> {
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
        mneme_store::WorkspaceConfig::new(
            Box::new(mneme_store::SystemClock),
            Box::new(mneme_store::NoFaults),
        ),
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
        Ok(super::sha256_hex(&self.canonical_bytes()?))
    }

    /// Problems with the binding's format and its generator parameters.
    pub(super) fn problems(&self) -> Vec<String> {
        [
            self.format_problem(),
            self.count_problem(),
            self.history_problem(),
            self.revision_problem(),
        ]
        .into_iter()
        .flatten()
        .collect()
    }

    fn format_problem(&self) -> Option<String> {
        let is_format = self.format == SEED_BINDING_FORMAT;
        let is_schema = self.schema_version == SEED_SCHEMA_VERSION;
        (!(is_format && is_schema)).then(|| {
            format!(
                "seed binding {} version {} is not {SEED_BINDING_FORMAT} version \
                 {SEED_SCHEMA_VERSION}",
                self.format, self.schema_version
            )
        })
    }

    fn count_problem(&self) -> Option<String> {
        (!(1..=MAX_NOTES).contains(&self.note_count)).then(|| {
            format!(
                "seed binding note count {} is outside 1..={MAX_NOTES}",
                self.note_count
            )
        })
    }

    fn history_problem(&self) -> Option<String> {
        let is_generator_history = self.history_notes
            == super::generator::history_notes(self.note_count)
            && self.history_revisions == super::generator::HISTORY_REVISIONS;
        (!is_generator_history)
            .then(|| "seed binding history parameters differ from the generator".to_owned())
    }

    /// Whether `vault_starting_revision` is a workspace revision in the
    /// canonical lowercase form `WorkspaceRevisionId::to_hex` writes.
    fn revision_problem(&self) -> Option<String> {
        let revision = &self.vault_starting_revision;
        mneme_core::WorkspaceRevisionId::from_hex(revision)
            .err()
            .map(|error| format!("seed binding vault_starting_revision {revision:?}: {error}"))
    }
}

fn write_note(folder: &std::path::Path, index: u64, source: &str) -> Result<()> {
    let path = folder.join(super::generator::note_path(index));
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(path, source)?;
    Ok(())
}

/// What one folder sync of the seed must report.
#[derive(Clone, Copy)]
struct ExpectedSync {
    added: u64,
    changed: u64,
}

fn require_clean(
    report: &mneme_desktop::notes::folder::Report,
    expected: ExpectedSync,
) -> Result<()> {
    let ExpectedSync { added, changed } = expected;
    let has_counts =
        u64::try_from(report.added)? == added && u64::try_from(report.changed)? == changed;
    let is_clean = [
        report.failed.is_empty(),
        report.refused.is_empty(),
        report.missing.is_empty(),
        report.conflicts.is_empty(),
    ]
    .into_iter()
    .all(std::convert::identity);
    if !(has_counts && is_clean) {
        return Err(sync_mismatch(report, expected).into());
    }
    Ok(())
}

/// What a folder sync reported against what the seed expected of it.
fn sync_mismatch(report: &mneme_desktop::notes::folder::Report, expected: ExpectedSync) -> String {
    let ExpectedSync { added, changed } = expected;
    format!(
        "folder sync expected {added} added and {changed} changed, got {} added, {} changed, {} \
         failed, {} refused, {} missing, {} conflicts",
        report.added,
        report.changed,
        report.failed.len(),
        report.refused.len(),
        report.missing.len(),
        report.conflicts.len()
    )
}

/// Refuse a note count outside the index cap, an existing binding or a
/// nonempty folder, then create the folder; returns the binding's path.
fn prepare_seed(options: &SeedOptions) -> Result<std::path::PathBuf> {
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
    Ok(binding_path)
}

/// Write revision `revision` of every note in `indices`.
fn write_notes(
    options: &SeedOptions,
    indices: impl Iterator<Item = u64>,
    revision: u64,
) -> Result<()> {
    for index in indices {
        let source = super::generator::note_source(super::generator::NoteSpec {
            seed: options.seed,
            index,
            notes: options.notes,
            revision,
        });
        write_note(&options.vault, index, &source)?;
    }
    Ok(())
}

/// Give every history-set note its [`super::generator::HISTORY_REVISIONS`]
/// edits, each round imported by one folder sync, starting from the import's
/// `scan`.
fn seed_history(options: &SeedOptions, mut scan: mneme_desktop::notes::folder::Scan) -> Result<()> {
    let every = super::generator::history_every(options.notes);
    let members = super::generator::history_notes(options.notes);
    debug_assert!(every >= 1, "the history set steps forward");
    debug_assert!(
        members <= options.notes,
        "the history set is part of the vault"
    );
    let vault = ensure_vault(&options.vault)?;
    for edit in 1..=super::generator::HISTORY_REVISIONS {
        let indices = (0..members).map(|member| member.saturating_mul(every));
        write_notes(options, indices, edit)?;
        let report = vault.sync_folder(&scan)?;
        require_clean(
            &report,
            ExpectedSync {
                added: 0,
                changed: members,
            },
        )?;
        scan = report.scan;
    }
    if u64::try_from(vault.catalog()?.notes.len())? != options.notes {
        return Err("the committed catalog differs from the generated note count".into());
    }
    Ok(())
}

/// Write and import a synthetic vault of `notes` notes into an empty folder,
/// then write its seed binding beside it.
///
/// The desktop's folder sync imports the files in its own bounded commits of
/// at most 500 files. Every history-set note then receives
/// [`super::generator::HISTORY_REVISIONS`] edits, each imported by another
/// folder sync. The host and storage are captured after the import, so the
/// receipt names the mount serving the vault's `.mneme` ledger.
pub fn seed_vault(options: &SeedOptions) -> Result<SeedReceipt> {
    let revisions = super::generator::HISTORY_REVISIONS;
    let binding_path = prepare_seed(options)?;
    let ((), write_ns) = super::timing::timed(|| write_notes(options, 0..options.notes, 0))?;
    let (scan, import_ns) = super::timing::timed(|| {
        let vault = ensure_vault(&options.vault)?;
        let report = vault.sync_folder(&mneme_desktop::notes::folder::Scan::empty())?;
        let expected = ExpectedSync {
            added: options.notes,
            changed: 0,
        };
        require_clean(&report, expected)?;
        Ok(report.scan)
    })?;
    let ((), history_ns) = super::timing::timed(|| seed_history(options, scan))?;
    let host = super::environment::HostMetadata::capture(&options.vault, &options.executable)?;
    let members = super::generator::history_notes(options.notes);
    let binding = SeedBinding {
        format: SEED_BINDING_FORMAT.to_owned(),
        schema_version: SEED_SCHEMA_VERSION,
        generator_seed: options.seed,
        note_count: options.notes,
        history_notes: members,
        history_revisions: revisions,
        vault_starting_revision: committed_revision(&options.vault)?,
    };
    let bytes = binding.canonical_bytes()?;
    std::fs::write(&binding_path, &bytes)?;
    debug_assert!(
        binding.problems().is_empty(),
        "seed writes a well-formed binding"
    );
    let import_commits_bound = revisions
        .saturating_mul(members.div_ceil(500))
        .saturating_add(options.notes.div_ceil(500));
    debug_assert!(
        import_commits_bound > revisions,
        "import and history commit"
    );
    Ok(SeedReceipt {
        format: SEED_FORMAT.to_owned(),
        binding_sha256: super::sha256_hex(&bytes),
        binding,
        binding_path: binding_path.display().to_string(),
        import_commits_bound,
        write_ns,
        import_ns,
        history_ns,
        host,
    })
}

/// Read and check the binding beside `vault`, and require the vault to still
/// be at the revision it binds.
pub(super) fn verified_binding(vault: &std::path::Path) -> Result<(SeedBinding, String)> {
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
    Ok((binding, super::sha256_hex(&bytes)))
}
