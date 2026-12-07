//! Timing the five first-journey operations against a freshly seeded vault,
//! and the exact integer statistics of their calls.

type Result<T, E = Box<dyn std::error::Error>> = super::Result<T, E>;

const NANOS_PER_MILLI: u64 = 1_000_000;

/// What `measure` times.
#[derive(Clone, Debug)]
pub struct MeasureOptions {
    pub vault: std::path::PathBuf,
    pub warmup: u64,
    pub samples: u64,
    /// The running executable, identified in the report.
    pub executable: std::path::PathBuf,
}

/// A load average as integer hundredths, rounded down: `"3.999"` is `399`.
pub fn parse_load_centis(text: &str) -> Option<u64> {
    let (whole, fraction) = text.split_once('.').unwrap_or((text, ""));
    let is_digits = |part: &str| part.bytes().all(|byte| byte.is_ascii_digit());
    if whole.is_empty() || !is_digits(whole) || !is_digits(fraction) {
        return None;
    }
    let mut digits = fraction
        .chars()
        .filter_map(|digit| digit.to_digit(10))
        .map(u64::from);
    let tenths = digits.next().unwrap_or(0);
    let hundredths = digits.next().unwrap_or(0);
    let fraction_centis = tenths.checked_mul(10)?.checked_add(hundredths)?;
    whole
        .parse::<u64>()
        .ok()?
        .checked_mul(100)?
        .checked_add(fraction_centis)
}

/// The one-minute load average in hundredths, where the host reports it.
pub(super) fn load1_centis() -> Option<u64> {
    parse_load_centis(
        std::fs::read_to_string("/proc/loadavg")
            .ok()?
            .split_whitespace()
            .next()?,
    )
}

pub(super) fn is_admitted(load: Option<u64>, admission_centis: u64) -> bool {
    load.is_some_and(|load| load < admission_centis)
}

/// The position, in call order, of the nearest-rank quantile of `samples`.
///
/// The quantile is given in thousandths (`500` is the median, `950` the 95th
/// percentile). The nearest rank of `n` samples is `ceil(n * q / 1000)`;
/// equal samples keep their call order.
pub(super) fn nearest_rank_position(samples: &[u64], per_mille: u64) -> Option<usize> {
    let count = u64::try_from(samples.len()).ok()?;
    if count == 0 || per_mille == 0 || per_mille > 1_000 {
        return None;
    }
    let rank = count.checked_mul(per_mille)?.div_ceil(1_000).max(1);
    let mut order: Vec<usize> = (0..samples.len()).collect();
    order.sort_by_key(|position| (samples.get(*position).copied(), *position));
    order
        .get(usize::try_from(rank.checked_sub(1)?).ok()?)
        .copied()
}

/// The nearest-rank quantile of `samples`, given in thousandths.
pub fn nearest_rank(samples: &[u64], per_mille: u64) -> Option<u64> {
    nearest_rank_position(samples, per_mille).and_then(|index| samples.get(index).copied())
}

/// Timed calls of one operation as they accumulate.
struct Operation {
    name: &'static str,
    calls: Vec<super::schema::CallRecord>,
}

impl Operation {
    fn new(name: &'static str, expected_calls: usize) -> Self {
        Operation {
            name,
            calls: Vec::with_capacity(expected_calls),
        }
    }

    fn push(
        &mut self,
        warmup: bool,
        elapsed_ns: u64,
        load: Option<u64>,
        target: Option<&str>,
    ) -> Result<()> {
        self.calls.push(super::schema::CallRecord {
            sample: u64::try_from(self.calls.len())?,
            warmup,
            elapsed_ns,
            load1_centis: load,
            target: target.map(str::to_owned),
            snapshot_builds: super::schema::SnapshotCount::UnknownPendingEngineHook,
        });
        Ok(())
    }

    fn report(self) -> Result<super::schema::OperationReport> {
        Ok(super::schema::OperationReport::from_calls(
            self.name, self.calls, None,
        )?)
    }
}

/// A vault ready to measure: its verified seed binding, that binding's
/// digest, and the deterministic target of every call.
struct Preflight {
    binding: super::corpus::SeedBinding,
    binding_sha256: String,
    targets: Vec<u64>,
}

/// Check everything `measure` can before it opens the vault: the protocol,
/// the binding, the call count against the history set, and that the vault
/// is still at its seeded revision (read without any write).
fn preflight(options: &MeasureOptions) -> Result<Preflight> {
    if options.samples == 0 {
        return Err("--samples must be at least 1".into());
    }
    let total = options
        .warmup
        .checked_add(options.samples)
        .ok_or("too many calls")?;
    let (binding, binding_sha256) = super::corpus::verified_binding(&options.vault)?;
    let targets = super::generator::target_indices(
        super::generator::VaultNotes(binding.note_count),
        super::generator::CallCount(total),
    )?;
    let revision = super::corpus::committed_revision(&options.vault)?;
    if revision != binding.vault_starting_revision {
        return Err(format!(
            "the vault is at revision {revision}, but its seed binding records {}: it changed \
             after seeding (a measured vault cannot be measured again); seed a fresh vault",
            binding.vault_starting_revision
        )
        .into());
    }
    debug_assert!(binding.problems().is_empty(), "the binding was verified");
    debug_assert_eq!(
        u64::try_from(targets.len()).ok(),
        Some(total),
        "one target per call"
    );
    Ok(Preflight {
        binding,
        binding_sha256,
        targets,
    })
}

/// Time `total` startups of the vault; returns them and the last vault.
fn time_startup(
    options: &MeasureOptions,
    total: usize,
) -> Result<(Operation, mneme_desktop::notes::Vault)> {
    let mut startup = Operation::new("startup_recovery", total);
    let mut vault = None;
    for call in (0u64..).take(total) {
        let load = load1_centis();
        let (opened, elapsed_ns) =
            super::timing::timed(|| super::corpus::ensure_vault(&options.vault))?;
        startup.push(call < options.warmup, elapsed_ns, load, None)?;
        vault = Some(opened);
    }
    let vault = vault.ok_or("no startup call ran")?;
    Ok((startup, vault))
}

/// Every cataloged note's document by path, refused unless the catalog holds
/// the bound number of notes.
fn notes_by_path(
    vault: &mneme_desktop::notes::Vault,
    binding: &super::corpus::SeedBinding,
) -> Result<std::collections::BTreeMap<String, mneme_core::RecordId>> {
    let catalog = vault.catalog()?;
    let notes = u64::try_from(catalog.notes.len())?;
    if notes != binding.note_count {
        return Err(format!(
            "the catalog has {notes} notes; the seed binding records {}",
            binding.note_count
        )
        .into());
    }
    Ok(catalog
        .notes
        .iter()
        .filter_map(|note| note.path.clone().map(|path| (path, note.document)))
        .collect())
}

/// What a report says it does not measure.
fn unmeasured() -> Vec<String> {
    [
        "snapshot materializations inside timed calls: the pinned engine exposes no counting \
         hook (snapshot_builds is unknown_pending_engine_hook until the Wave 2 mneme-core#169 \
         stage hooks)",
        "engine-internal stage events inside the timed calls: stage breakdowns are diagnostics \
         taken after every timed call, each listing its omissions, until the Wave 2 \
         mneme-core#169 stage hooks",
        "kernel page cache state (no global cache drop)",
        "host CPU and I/O contention beyond the sampled one-minute load",
    ]
    .map(str::to_owned)
    .to_vec()
}

/// Time the five first-journey operations against a freshly seeded vault.
///
/// The vault must still be at the revision its seed binding records; the
/// count of calls is checked against the history set before anything is
/// timed. The vault is edited: every timed save, and the save diagnostic,
/// adds a revision to its target, so a measured vault cannot be measured
/// again.
pub fn measure_vault(options: &MeasureOptions) -> Result<super::schema::MeasureReport> {
    let operation_names = super::schema::OPERATIONS;
    let rule = super::policy::FROZEN_RULE;
    let Preflight {
        binding,
        binding_sha256,
        targets,
    } = preflight(options)?;
    let host = super::environment::HostMetadata::capture(&options.vault, &options.executable)?;
    let (startup, vault) = time_startup(options, targets.len())?;
    let by_path = notes_by_path(&vault, &binding)?;
    let mut journey = Journey::new(&vault, &options.vault, targets.len());
    for (call, index) in (0u64..).zip(targets) {
        let path = super::generator::note_path(index);
        let document = *by_path
            .get(&path)
            .ok_or_else(|| format!("the catalog is missing {path}"))?;
        journey.run(call < options.warmup, &path, document)?;
    }
    let mut operations = Vec::with_capacity(operation_names.len());
    operations.push(startup.report()?);
    for operation in journey.into_operations() {
        operations.push(operation.report()?);
    }
    for operation in &mut operations {
        operation.diagnostic = Some(super::diagnostics::diagnose(&vault, &by_path, operation)?);
    }
    debug_assert_eq!(
        operations.len(),
        operation_names.len(),
        "every operation is reported"
    );
    let was_admitted = operations.iter().all(|operation| {
        operation
            .calls
            .iter()
            .all(|call| is_admitted(call.load1_centis, rule.max_load1_centis))
    });
    debug_assert!(
        operations
            .iter()
            .all(|operation| operation.diagnostic.is_some()),
        "every operation has its median call's diagnostic"
    );
    Ok(super::schema::MeasureReport {
        format: super::schema::REPORT_FORMAT.to_owned(),
        version: super::schema::REPORT_VERSION,
        notes: binding.note_count,
        warmup: options.warmup,
        samples: options.samples,
        admission_load1_centis: rule.max_load1_centis,
        seed: binding,
        seed_binding_sha256: binding_sha256,
        host,
        load1_end_centis: load1_centis(),
        admitted: was_admitted,
        operations,
        unmeasured: unmeasured(),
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
        expected_calls: usize,
    ) -> Self {
        Journey {
            vault,
            folder,
            open: Operation::new("open_note", expected_calls),
            save: Operation::new("save", expected_calls),
            refresh: Operation::new("refresh", expected_calls),
            history: Operation::new("history_page", expected_calls),
        }
    }

    fn into_operations(self) -> [Operation; 4] {
        [self.open, self.save, self.refresh, self.history]
    }

    fn run(&mut self, warmup: bool, path: &str, document: mneme_core::RecordId) -> Result<()> {
        debug_assert_eq!(
            self.open.calls.len(),
            self.history.calls.len(),
            "every earlier note ran all four operations"
        );
        let working = self.folder.join(path);
        let load = load1_centis();
        let (mut controller, elapsed_ns) =
            super::timing::timed(|| Ok(self.vault.open_note(document)?))?;
        let state = controller.state();
        let is_clean_open =
            state.document == document && state.unavailable.is_none() && state.recovery.is_none();
        if !is_clean_open || state.source != std::fs::read_to_string(&working)? {
            return Err(format!("open_note returned the wrong source for {path}").into());
        }
        self.open.push(warmup, elapsed_ns, load, Some(path))?;

        let sample = self.save.calls.len();
        let edited = format!("{}\nMeasured edit {sample}.\n", controller.draft_source());
        controller.set_draft(edited.as_str())?;
        let load = load1_centis();
        let (outcome, elapsed_ns) = super::timing::timed(|| {
            Ok(controller.apply(mneme_desktop::model::views::runtime::UiIntent::SaveDraft)?)
        })?;
        let outcome = outcome.ok_or("save returned no outcome")?;
        let is_published = outcome.status == "committed" && outcome.publication == "published";
        let is_current = controller.state().revision == outcome.revision;
        if !(is_published && is_current) || std::fs::read_to_string(&working)? != edited {
            return Err(format!("save did not commit and publish {path}").into());
        }
        self.save.push(warmup, elapsed_ns, load, Some(path))?;

        let load = load1_centis();
        let ((), elapsed_ns) = super::timing::timed(|| {
            controller.apply(mneme_desktop::model::views::runtime::UiIntent::Refresh)?;
            Ok(())
        })?;
        if controller.state().revision != outcome.revision || controller.state().source != edited {
            return Err(format!("refresh did not reload the saved revision of {path}").into());
        }
        self.refresh.push(warmup, elapsed_ns, load, Some(path))?;
        drop(controller);

        let load = load1_centis();
        let (page, elapsed_ns) =
            super::timing::timed(|| Ok(self.vault.history_page(document, None)?))?;
        if u64::try_from(page.entries.len())? < super::generator::HISTORY_REVISIONS
            || page.revision != outcome.revision
        {
            return Err(format!("history page of {path} lacks its seeded revisions").into());
        }
        self.history.push(warmup, elapsed_ns, load, Some(path))?;
        debug_assert_eq!(
            self.save.calls.len(),
            self.refresh.calls.len(),
            "every save is followed by its refresh"
        );
        Ok(())
    }
}

/// A duration in milliseconds with three decimals, for display only.
pub fn display_ms(nanos: u64) -> String {
    format!(
        "{}.{:03}",
        nanos / NANOS_PER_MILLI,
        nanos % NANOS_PER_MILLI / 1_000
    )
}
