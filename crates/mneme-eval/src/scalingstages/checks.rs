//! The per-report checks the gate composes: identity syntax, provenance,
//! qualifying environment and the raw-call protocol.

/// Hexadecimal digits of a SHA-256 or BLAKE3 digest.
const DIGEST_HEX_DIGITS: usize = 64;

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

/// The values two tiers must share to be compared.
pub(super) fn comparison_fields(
    report: &super::schema::MeasureReport,
) -> [(&'static str, String); 17] {
    let build = &report.host.build;
    debug_assert!(
        is_lower_hex(&build.executable_sha256, DIGEST_HEX_DIGITS),
        "only valid reports are compared"
    );
    debug_assert!(report.samples > 0, "a valid report has measured calls");
    [
        ("executable_sha256", build.executable_sha256.clone()),
        ("compiled_engine_rev", build.compiled_engine_rev.clone()),
        ("source_origin", format!("{:?}", build.source_origin)),
        ("build_source_rev", build.build_source_rev.clone()),
        (
            "build_source_dirty",
            format!("{:?}", build.build_source_dirty),
        ),
        ("rats_rev", build.rats_rev.clone()),
        ("rats_dirty", format!("{:?}", build.rats_dirty)),
        ("rats_pinned_rev", build.rats_pinned_rev.clone()),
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
fn digest_problems(host: &super::environment::HostMetadata) -> impl Iterator<Item = String> {
    let build = &host.build;
    [
        ("executable_sha256", Some(&build.executable_sha256)),
        ("cargo_lock_blake3", Some(&build.cargo_lock_blake3)),
        ("host_id", host.host_id.as_ref()),
        ("storage_id", host.storage_id.as_ref()),
    ]
    .into_iter()
    .filter_map(|(field, value)| value.map(|value| (field, value)))
    .filter(|(_, value)| !is_lower_hex(value, DIGEST_HEX_DIGITS))
    .map(|(field, value)| format!("{field} {value:?} is not 64 lowercase hex digits"))
}

/// The revision fields that are neither a full git revision nor unknown, a
/// cleanliness reading recorded without its revision, and a source origin
/// the revisions contradict.
fn revision_problems(build: &super::environment::BuildIdentity) -> impl Iterator<Item = String> {
    let malformed = [
        ("compiled_engine_rev", &build.compiled_engine_rev),
        ("build_source_rev", &build.build_source_rev),
        ("rats_rev", &build.rats_rev),
        ("rats_pinned_rev", &build.rats_pinned_rev),
    ]
    .into_iter()
    .filter(|(_, value)| *value != super::UNKNOWN && !is_git_revision(value))
    .map(|(field, value)| {
        format!(
            "{field} {value:?} is neither a full lowercase git revision nor {:?}",
            super::UNKNOWN
        )
    });
    malformed
        .chain(orphaned_cleanliness(build))
        .chain(origin_problem(build))
}

/// A cleanliness reading recorded without the revision it is relative to.
fn orphaned_cleanliness(build: &super::environment::BuildIdentity) -> impl Iterator<Item = String> {
    [
        (
            "build_source_dirty",
            &build.build_source_rev,
            build.build_source_dirty,
        ),
        ("rats_dirty", &build.rats_rev, build.rats_dirty),
    ]
    .into_iter()
    .filter(|(_, rev, dirty)| *rev == super::UNKNOWN && dirty.is_some())
    .map(|(field, _, _)| format!("{field} is recorded without its revision"))
}

/// Whether the source origin agrees with the recorded revisions: `build.rs`
/// records no revision without a source, a confirmed build input as clean,
/// and an unconfirmed one with at least one unknown, never dirty, reading.
fn is_origin_consistent(build: &super::environment::BuildIdentity) -> bool {
    let revisions = [&build.build_source_rev, &build.rats_rev];
    let readings = [build.build_source_dirty, build.rats_dirty];
    let is_known = revisions.iter().all(|rev| *rev != super::UNKNOWN);
    match build.source_origin {
        super::environment::SourceOrigin::Git => true,
        super::environment::SourceOrigin::Unknown => {
            revisions.iter().all(|rev| *rev == super::UNKNOWN)
        }
        super::environment::SourceOrigin::BuildInput => is_known && readings == [Some(false); 2],
        super::environment::SourceOrigin::UnverifiedBuildInput => {
            let is_unconfirmed = readings.contains(&None) && !readings.contains(&Some(true));
            is_known && is_unconfirmed
        }
    }
}

/// The source origin, when it contradicts the recorded revisions.
fn origin_problem(build: &super::environment::BuildIdentity) -> Option<String> {
    (!is_origin_consistent(build)).then(|| {
        format!(
            "source_origin {:?} contradicts the recorded source revisions",
            build.source_origin
        )
    })
}

/// A storage identity recorded without its split reading, or the reverse:
/// both come from the same two mounts.
fn storage_record_problem(host: &super::environment::HostMetadata) -> Option<String> {
    (host.storage_id.is_some() != host.storage_split.is_some())
        .then(|| "storage_id and storage_split must be recorded together".to_owned())
}

/// Every malformed identity field of one report's host metadata.
pub(super) fn identity_problems(
    host: &super::environment::HostMetadata,
) -> impl Iterator<Item = String> {
    digest_problems(host)
        .chain(revision_problems(&host.build))
        .chain(storage_record_problem(host))
}

/// One compiled source tree's recorded revision and cleanliness.
struct SourceTree<'a> {
    name: &'static str,
    rev: &'a str,
    dirty: Option<bool>,
}

impl SourceTree<'_> {
    /// The app and `vendor/rats` trees `build` records.
    fn of(build: &super::environment::BuildIdentity) -> [SourceTree<'_>; 2] {
        [
            SourceTree {
                name: "build source",
                rev: &build.build_source_rev,
                dirty: build.build_source_dirty,
            },
            SourceTree {
                name: "vendor/rats",
                rev: &build.rats_rev,
                dirty: build.rats_dirty,
            },
        ]
    }

    /// Why the tree is not known, clean source.
    fn gaps(&self) -> impl Iterator<Item = String> {
        let name = self.name;
        let unknown =
            (self.rev == super::UNKNOWN).then(|| format!("the {name} revision is unknown"));
        let dirty = match self.dirty {
            Some(false) => None,
            Some(true) => Some(format!(
                "tracked {name} sources differed from their revision"
            )),
            None => Some(format!(
                "whether tracked {name} sources were clean is unknown"
            )),
        };
        unknown.into_iter().chain(dirty)
    }
}

/// Why the compiled `vendor/rats` is not the revision `flake.nix` pins.
fn rats_pin_gap(build: &super::environment::BuildIdentity) -> Option<String> {
    if build.rats_pinned_rev == super::UNKNOWN {
        return Some("the flake's rats pin is unknown".to_owned());
    }
    let is_unpinned = build.rats_rev != super::UNKNOWN && build.rats_rev != build.rats_pinned_rev;
    is_unpinned.then(|| {
        format!(
            "vendor/rats is at {}, not the flake pin {}",
            build.rats_rev, build.rats_pinned_rev
        )
    })
}

/// Why `build` is not pinned to known, clean source, its `vendor/rats` path
/// dependency included; empty when it is. Revisions a builder supplied
/// without git to confirm them are never confirmed source.
pub(super) fn provenance_gaps(build: &super::environment::BuildIdentity) -> Vec<String> {
    let engine = (build.compiled_engine_rev == super::UNKNOWN)
        .then(|| "the compiled engine revision is unknown".to_owned());
    let unverified = (build.source_origin
        == super::environment::SourceOrigin::UnverifiedBuildInput)
        .then(|| {
            "MNEME_APP_REV and MNEME_RATS_REV were supplied without git to confirm the source \
             bytes they name"
                .to_owned()
        });
    let trees = SourceTree::of(build);
    engine
        .into_iter()
        .chain(unverified)
        .chain(trees.iter().flat_map(SourceTree::gaps))
        .chain(rats_pin_gap(build))
        .collect()
}

/// Why the vault root and its `.mneme` ledger are not known to share one
/// mount: a split layout times the note files and the commits on different
/// storage, and an unknown one cannot be told from a split.
fn split_storage_gap(notes: u64, split: Option<bool>) -> Option<String> {
    match split {
        Some(false) => None,
        Some(true) => Some(format!(
            "the {notes}-note vault root and its .mneme ledger are on different mounts or devices"
        )),
        None => Some(format!(
            "whether the {notes}-note vault root and its .mneme ledger share one mount is unknown"
        )),
    }
}

/// Why the vault root's or the ledger's file system is not `filesystem`.
fn filesystem_gaps(
    notes: u64,
    host: &super::environment::HostMetadata,
    filesystem: &str,
) -> impl Iterator<Item = String> {
    [
        ("vault root", host.filesystem.as_deref()),
        (".mneme ledger", host.ledger_filesystem.as_deref()),
    ]
    .into_iter()
    .map(|(what, on)| (what, on.unwrap_or("an unknown file system")))
    .filter(move |(_, on)| *on != filesystem)
    .map(move |(what, on)| format!("the {notes}-note {what} is on {on}, not {filesystem}"))
}

/// Why one tier's report does not come from a qualifying environment: an
/// identified host, identified storage with the vault root and its ledger on
/// one mount, and the qualifying file system under both.
pub(super) fn tier_environment(
    notes: u64,
    report: Option<&super::schema::MeasureReport>,
    filesystem: &str,
) -> Vec<String> {
    let Some(host) = report.map(|report| &report.host) else {
        return vec![format!("the {notes}-note tier has no valid report")];
    };
    let unidentified =
        (host.host_id.is_none()).then(|| format!("the {notes}-note host is unidentified"));
    let unstored =
        (host.storage_id.is_none()).then(|| format!("the {notes}-note storage is unidentified"));
    [unidentified, unstored]
        .into_iter()
        .flatten()
        .chain(filesystem_gaps(notes, host, filesystem))
        .chain(split_storage_gap(notes, host.storage_split))
        .collect()
}

/// Why the valid tiers' recorded identities differ, if they do: `what` names
/// what `identity` reads, such as hosts.
pub(super) fn mixed(
    valid: &[Option<&super::schema::MeasureReport>; 3],
    what: &str,
    identity: fn(&super::environment::HostMetadata) -> Option<&str>,
) -> Option<String> {
    let identities: std::collections::BTreeSet<&str> = valid
        .iter()
        .flatten()
        .filter_map(|report| identity(&report.host))
        .collect();
    let count = identities.len();
    (count > 1).then(|| format!("the tiers ran on {count} different {what}"))
}

/// The deterministic target path of every call of the report's protocol at
/// `notes` notes, or why the protocol has none.
pub(super) fn protocol_targets(
    report: &super::schema::MeasureReport,
    notes: u64,
) -> std::result::Result<Vec<String>, String> {
    let total = report
        .warmup
        .checked_add(report.samples)
        .filter(|_| report.samples > 0)
        .ok_or("the sampling protocol has no measured calls")?;
    let indices = super::generator::target_indices(
        super::generator::VaultNotes(notes),
        super::generator::CallCount(total),
    )
    .map_err(|error| format!("the protocol's targets: {error}"))?;
    Ok(indices
        .into_iter()
        .map(super::generator::note_path)
        .collect())
}

/// The first operation of the five that is missing or repeated.
pub(super) fn operation_count_problems(
    report: &super::schema::MeasureReport,
) -> impl Iterator<Item = String> {
    super::schema::OPERATIONS.into_iter().filter_map(|name| {
        let count = report
            .operations
            .iter()
            .filter(|operation| operation.operation == name)
            .count();
        (count != 1).then(|| format!("operation {name} appears {count} times"))
    })
}

/// The first call out of protocol order, or targeting another note than the
/// deterministic sequence names at its position.
pub(super) fn call_sequence_problem(
    report: &super::schema::MeasureReport,
    operation: &super::schema::OperationReport,
    targets: Option<&[String]>,
) -> Option<String> {
    let name = operation.operation.as_str();
    debug_assert!(
        super::schema::OPERATIONS.contains(&name),
        "only known operations are sequenced"
    );
    debug_assert!(
        targets.is_none_or(|targets| u64::try_from(targets.len()).ok()
            == report.warmup.checked_add(report.samples)),
        "the targets cover the protocol's calls"
    );
    let is_startup = name == "startup_recovery";
    let mut expected = targets.map(|targets| targets.iter());
    for (position, call) in (0u64..).zip(&operation.calls) {
        if call.sample != position || call.warmup != (position < report.warmup) {
            return Some(format!(
                "{name} call {position} has sample {} and warmup {}",
                call.sample, call.warmup
            ));
        }
        // Startup targets no note; every other call must target the note the
        // deterministic sequence names at its position. Without a derivable
        // sequence the protocol problem is already recorded.
        let wanted = if is_startup {
            Some(None)
        } else {
            expected.as_mut().map(Iterator::next)
        };
        if let Some(wanted) = wanted
            && call.target.as_ref() != wanted
        {
            return Some(format!(
                "{name} call {position} targets {:?}, but the deterministic sequence for {} \
                 notes names {wanted:?}",
                call.target, report.notes
            ));
        }
    }
    None
}

/// The first call claiming a snapshot count. The pinned engine has no hook
/// that counts snapshot materializations, so a report of this version can
/// only say the count is unknown; an observed count, zero included, is
/// something the driver cannot have measured.
pub(super) fn snapshot_problem(operation: &super::schema::OperationReport) -> Option<String> {
    let version = super::schema::REPORT_VERSION;
    let call = operation.calls.iter().find(|call| {
        call.snapshot_builds != super::schema::SnapshotCount::UnknownPendingEngineHook
    })?;
    Some(format!(
        "{} call {} records snapshot_builds {:?}, but a version {version} report records \
         only unknown_pending_engine_hook: the pinned engine has no counting hook",
        operation.operation, call.sample, call.snapshot_builds
    ))
}

/// Whether the operation has as many calls as the protocol.
pub(super) fn call_count_problem(
    report: &super::schema::MeasureReport,
    operation: &super::schema::OperationReport,
) -> Option<String> {
    let total = report.warmup.checked_add(report.samples);
    (total != u64::try_from(operation.calls.len()).ok()).then(|| {
        format!(
            "{} has {} calls; the protocol needs {} warmup and {} measured",
            operation.operation,
            operation.calls.len(),
            report.warmup,
            report.samples
        )
    })
}
