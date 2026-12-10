//! Stage diagnostics of each operation's median call, taken after every
//! timed call: replays of the public engine calls and one hooked save.

type Result<T, E = Box<dyn std::error::Error>> = super::Result<T, E>;

/// One engine boundary observed through the workspace configuration.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
enum ProbeEvent {
    Clock,
    Fault(mneme_store::FaultPoint),
}

/// Engine boundaries in the order the engine reached them.
#[derive(Clone, Default)]
struct Probe(std::sync::Arc<std::sync::Mutex<Vec<(ProbeEvent, std::time::Instant)>>>);

impl Probe {
    fn mark(&self, event: ProbeEvent) {
        let at = super::timing::now();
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

fn add_stage(
    stages: &mut Vec<super::schema::StageTiming>,
    stage: &str,
    source: super::schema::StageSource,
    elapsed_ns: u64,
) {
    if let Some(existing) = stages
        .iter_mut()
        .find(|existing| existing.stage == stage && existing.source == source)
    {
        existing.calls = existing.calls.saturating_add(1);
        existing.elapsed_ns = existing.elapsed_ns.saturating_add(elapsed_ns);
    } else {
        stages.push(super::schema::StageTiming {
            stage: stage.to_owned(),
            source,
            calls: 1,
            elapsed_ns,
        });
    }
}

/// The hook stage an engine boundary closes, if it closes one.
fn closing_stage(event: ProbeEvent, has_seen_clock: bool) -> Option<&'static str> {
    match event {
        ProbeEvent::Clock if !has_seen_clock => Some("save.document"),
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
) -> Vec<super::schema::StageTiming> {
    let mut stages = Vec::with_capacity(8);
    let mut previous = start;
    let mut has_seen_clock = false;
    debug_assert!(start <= end, "a save ends after it starts");
    for (event, at) in events {
        if *at < start || *at > end {
            continue;
        }
        let Some(stage) = closing_stage(*event, has_seen_clock) else {
            continue;
        };
        has_seen_clock = true;
        add_stage(
            &mut stages,
            stage,
            super::schema::StageSource::Hook,
            super::timing::nanos_between(previous, *at),
        );
        previous = *at;
    }
    add_stage(
        &mut stages,
        "save.finish",
        super::schema::StageSource::Hook,
        super::timing::nanos_between(previous, end),
    );
    debug_assert!(
        stages.iter().any(|stage| stage.stage == "save.finish"),
        "the interval after the last boundary is always a stage"
    );
    stages
}

/// Public engine calls re-run as a diagnostic, with the snapshot reads they
/// make by the pinned engine's contract.
#[derive(Default)]
struct Replay {
    stages: Vec<super::schema::StageTiming>,
    snapshot_reads: u64,
}

impl Replay {
    fn stage<T>(
        &mut self,
        stage: &str,
        reads_snapshot: bool,
        action: impl FnOnce() -> Result<T>,
    ) -> Result<T> {
        let (value, elapsed_ns) = super::timing::timed(action)?;
        add_stage(
            &mut self.stages,
            stage,
            super::schema::StageSource::Replay,
            elapsed_ns,
        );
        if reads_snapshot {
            self.snapshot_reads = self.snapshot_reads.saturating_add(1);
        }
        Ok(value)
    }

    fn into_diagnostic(self, sample: u64, omissions: &[&str]) -> super::schema::StageDiagnostic {
        super::schema::StageDiagnostic {
            sample,
            method: super::schema::DiagnosticMethod::Replay,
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
    // `Workspace::recover` checks blob shard stamps and pending publications in O(1)
    // without loading a full-vault snapshot.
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
        replay.stage("publication_recovery", false, || {
            Ok(workspace.publish_pending()?)
        })?;
    }
    {
        let documents = mneme_doc::Documents::new(&mut workspace);
        let handle = replay.stage("document_handle", false, || Ok(documents.current_handle()?))?;
        replay.stage("read", false, || {
            let view = handle.document(document)?;
            let bytes = handle.source_bytes(document)?;
            Ok((view, bytes))
        })?;
    }
    debug_assert_eq!(
        replay.snapshot_reads, 0,
        "targeted document handle replay reads no full snapshot"
    );
    debug_assert_eq!(
        workspace.read_trace().snapshot_builds,
        0,
        "targeted document handle replay builds no full snapshot"
    );
    debug_assert!(
        replay.stages.iter().any(|stage| stage.stage == "read"),
        "the document read is replayed"
    );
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
    let (sequence, revision, generation) = replay.stage("head_pin", false, || {
        let sequence = workspace.current_sequence()?;
        let revision = workspace
            .revision_at_sequence(sequence)?
            .ok_or("the head revision is missing from the ledger")?;
        let generation = workspace.eligibility_generation()?;
        let _manifest_digest = workspace.head_revision_digest()?;
        Ok((sequence, revision, generation))
    })?;
    replay.stage("suppressions", false, || {
        Ok(workspace.active_suppressions()?)
    })?;
    replay.stage("current_record", false, || {
        Ok(workspace.current_record(document)?)
    })?;
    replay.stage("history_lookup", false, || {
        Ok(workspace.record_revision_commits(document, sequence.checked_add(1))?)
    })?;
    replay.stage("recheck", false, || {
        workspace.recheck_generation(generation)?;
        if workspace.current_revision()? != revision {
            return Err("workspace head changed during history replay".into());
        }
        Ok(())
    })?;
    debug_assert_eq!(
        replay.snapshot_reads, 0,
        "point-read history replay reads no full snapshot"
    );
    debug_assert_eq!(
        workspace.read_trace().snapshot_builds,
        0,
        "point-read history replay builds no full snapshot"
    );
    Ok(replay)
}

/// One extra save of `document` on a separately opened controller whose
/// clock and fault injector only observe, split at the engine's boundaries.
fn hooked_save(
    vault: &mneme_desktop::notes::Vault,
    document: mneme_core::RecordId,
    sample: u64,
) -> Result<super::schema::StageDiagnostic> {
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
    let start = super::timing::now();
    let outcome = controller.apply(mneme_desktop::model::views::runtime::UiIntent::SaveDraft);
    let end = super::timing::now();
    let outcome = outcome?.ok_or("the diagnostic save returned no outcome")?;
    if outcome.status != "committed" || outcome.publication != "published" {
        return Err("the diagnostic save did not commit and publish".into());
    }
    let stages = hook_stages(start, end, &probe.take());
    debug_assert!(start <= end, "the diagnostic save ends after it starts");
    debug_assert!(
        !stages.is_empty(),
        "a hooked save has at least its finish stage"
    );
    Ok(super::schema::StageDiagnostic {
        sample,
        method: super::schema::DiagnosticMethod::HookedSave,
        elapsed_ns: super::timing::nanos_between(start, end),
        stages,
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

/// The stage diagnostic of one operation's median call.
pub(super) fn diagnose(
    vault: &mneme_desktop::notes::Vault,
    by_path: &std::collections::BTreeMap<String, mneme_core::RecordId>,
    operation: &super::schema::OperationReport,
) -> Result<super::schema::StageDiagnostic> {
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
    let diagnostic = match operation.operation.as_str() {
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
    };
    debug_assert_eq!(
        diagnostic.sample, sample,
        "the diagnostic describes the median call"
    );
    debug_assert!(
        !diagnostic.omissions.is_empty(),
        "every diagnostic lists its omissions"
    );
    Ok(diagnostic)
}
