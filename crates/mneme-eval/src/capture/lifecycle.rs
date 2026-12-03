/// A deterministic protocol worker. It is explicitly not a speech/OCR model.
/// Only the engine header and original bytes enter stdin; fault modes and
/// synchronization gates are operator-owned lifecycle controls.
pub fn worker(mode: &str, gate: Option<&std::path::Path>) -> Result<Vec<u8>, String> {
    let mut input = Vec::new();
    std::io::Read::read_to_end(
        &mut std::io::Read::take(
            std::io::stdin().lock(),
            crate::capture::corpus::ASSET_LIMIT + 65537,
        ),
        &mut input,
    )
    .map_err(crate::capture::err)?;
    let newline = input
        .iter()
        .take(65536)
        .position(|byte| *byte == b'\n')
        .ok_or("worker header missing")?;
    let header: serde_json::Value =
        serde_json::from_slice(&input[..newline]).map_err(crate::capture::err)?;
    let bytes = &input[newline + 1..];
    if header["protocol"].as_str() != Some("mneme.recognition/1")
        || header["media-bytes"].as_u64() != Some(bytes.len() as u64)
    {
        return Err("worker header/original byte length differs".to_owned());
    }
    if let Some(gate) = gate {
        std::fs::write(gate.join("started"), crate::capture::corpus::digest(bytes))
            .map_err(crate::capture::err)?;
        let mut is_released = false;
        for _ in 0..600 {
            if gate.join("release").exists() {
                is_released = true;
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        if !is_released {
            return Err("lifecycle gate was not released within 30 seconds".to_owned());
        }
    }
    match mode {
        "malformed" => return Ok(b"{not-json}".to_vec()),
        "oversized" => return Ok(vec![b'x'; 128 * 1024]),
        "failed" => return Err("deliberate deterministic worker failure".to_owned()),
        "unsupported" => {
            return serde_json::to_vec(&serde_json::json!({"status":"unsupported"}))
                .map_err(crate::capture::err);
        }
        "partial" if header["unit"].as_u64() != Some(0) => {
            return serde_json::to_vec(&serde_json::json!({"status":"unsupported"}))
                .map_err(crate::capture::err);
        }
        "control" | "partial" => {}
        _ => return Err("unknown deterministic lifecycle worker mode".to_owned()),
    }
    let location = match header["selector"]["kind"].as_str() {
        Some("audio") => {
            serde_json::json!({"kind":"audio","start-tick":header["selector"]["start-tick"],"end-tick":header["selector"]["end-tick"],"channel":0})
        }
        Some("page") => {
            serde_json::json!({"kind":"region","frame":"normalized","x":0.1,"y":0.1,"width":0.5,"height":0.1})
        }
        Some("whole") if header["time-base"].is_array() => {
            serde_json::json!({"kind":"audio","start-tick":0,"end-tick":1000,"channel":0})
        }
        Some("whole") => {
            serde_json::json!({"kind":"region","frame":"normalized","x":0.1,"y":0.1,"width":0.5,"height":0.1})
        }
        _ => return Err("unsupported deterministic worker selector".to_owned()),
    };
    serde_json::to_vec(&serde_json::json!({"status":"complete","text":"control signal","segments":[{"start":0,"end":13,"location":location}]})).map_err(crate::capture::err)
}

/// The protocol controls and fault mode one deterministic job runs under.
pub(super) struct ControlRun<'a> {
    pub(super) modality: crate::capture::Modality,
    pub(super) mode: &'a str,
    pub(super) gate: Option<&'a std::path::Path>,
    pub(super) arm: &'a str,
}

pub(super) fn control_job(
    vault: &mneme_desktop::notes::Vault,
    capture: mneme_core::SourcePin,
    run: ControlRun<'_>,
) -> Result<mneme_consolidation::recognition::Job, String> {
    let executable = std::env::current_exe().map_err(crate::capture::err)?;
    let mut args: Vec<std::ffi::OsString> = vec![
        "eval".into(),
        "capture".into(),
        "worker".into(),
        "--mode".into(),
        run.mode.into(),
    ];
    if let Some(gate) = run.gate {
        args.extend(["--gate".into(), gate.as_os_str().to_owned()]);
    }
    Ok(mneme_consolidation::recognition::Job {
        job_id: format!(
            "capture-control:{}:{}:{}:{}",
            capture.source().to_hex(),
            capture.revision().to_hex(),
            run.mode,
            run.arm
        ),
        actor: crate::capture::product::ACTOR.to_owned(),
        scope: vault.scope().clone(),
        access: mneme_memory::Access::Operator,
        media: capture,
        recognizer: mneme_consolidation::recognition::Recognizer {
            worker: mneme_recall::inference::WorkerCommand {
                executable: executable.clone(),
                args,
            },
            model: "deterministic lifecycle control; no inference".to_owned(),
            runtime: format!(
                "mneme sha256:{}",
                crate::capture::corpus::file_digest(&executable)?
            ),
            adapter: "mneme eval capture worker /1".to_owned(),
            preprocessing: "original bytes and engine selectors; no truth access".to_owned(),
            configuration: format!("{}:{}; gate={:?}", run.mode, run.arm, run.gate),
        },
        plan: if run.modality == crate::capture::Modality::Audio {
            mneme_consolidation::recognition::UnitPlan::AudioChunks { ticks: 1000 }
        } else {
            mneme_consolidation::recognition::UnitPlan::Pages
        },
        limits: mneme_consolidation::recognition::Limits {
            max_units: 32,
            max_attempts_per_unit: 3,
            unit: mneme_recall::inference::MediaInvocationLimits {
                max_media_bytes: 256 * 1024 * 1024,
                max_output_bytes: 64 * 1024,
                max_wall_time: std::time::Duration::from_secs(45),
            },
            max_run_time: std::time::Duration::from_secs(120),
        },
    })
}

/// Child runner used to prove process-death recovery at a real dispatched
/// unit. It calls run, never retry, so uncertain work cannot silently repeat.
pub fn run_child(
    root: &std::path::Path,
    capture: &str,
    gate: &std::path::Path,
    report: &std::path::Path,
) -> Result<(), String> {
    let vault = mneme_desktop::notes::Vault::open(
        root,
        crate::capture::product::ACTOR,
        crate::capture::product::scope()?,
    );
    let job = control_job(
        &vault,
        crate::capture::product::parse_pin(capture)?,
        ControlRun {
            modality: crate::capture::Modality::Audio,
            mode: "control",
            gate: Some(gate),
            arm: "restart",
        },
    )?;
    let mut workspace = vault.open_workspace_handle().map_err(crate::capture::err)?;
    let result = mneme_consolidation::recognition::run(
        &mut workspace,
        &job,
        &mneme_recall::inference::InvocationControl::new(),
    )
    .map_err(crate::capture::err)?;
    crate::capture::corpus::create_json(
        report,
        &serde_json::json!({"progress":format!("{result:?}")}),
    )
}

struct Space {
    directory: std::path::PathBuf,
    vault: mneme_desktop::notes::Vault,
    capture: mneme_core::SourcePin,
    document: mneme_core::RecordId,
}

impl Space {
    fn new(root: &std::path::Path, name: &str) -> Result<Self, String> {
        let directory = root.join(name);
        std::fs::create_dir(&directory).map_err(crate::capture::err)?;
        let vault = mneme_desktop::notes::Vault::ensure(
            directory.join("workspace"),
            crate::capture::product::ACTOR,
            crate::capture::product::scope()?,
        )
        .map_err(crate::capture::err)?;
        let imported = vault
            .import_audio(
                &super::generate::wav(2, "fragmented-tones")?,
                "Lifecycle control",
                &mneme_desktop::model::media::intake::AudioOrigin::File {
                    name: "input.wav".to_owned(),
                },
            )
            .map_err(crate::capture::err)?;
        Ok(Self {
            directory,
            vault,
            capture: imported.capture,
            document: imported.document,
        })
    }

    fn job(
        &self,
        mode: &str,
        gate: Option<&std::path::Path>,
        arm: &str,
    ) -> Result<mneme_consolidation::recognition::Job, String> {
        control_job(
            &self.vault,
            self.capture,
            ControlRun {
                modality: crate::capture::Modality::Audio,
                mode,
                gate,
                arm,
            },
        )
    }
}

fn wait_started(gate: &std::path::Path) -> Result<(), String> {
    for _ in 0..600 {
        if gate.join("started").exists() {
            return Ok(());
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    Err("production worker did not reach its synchronization gate".to_owned())
}

fn run_gated(
    space: &Space,
    mode: &str,
    action: impl FnOnce(
        &mneme_consolidation::recognition::Job,
    ) -> Result<Vec<crate::capture::Check>, String>,
) -> Result<
    (
        mneme_consolidation::recognition::Report,
        Vec<crate::capture::Check>,
    ),
    String,
> {
    let gate = space.directory.join("gate");
    std::fs::create_dir(&gate).map_err(crate::capture::err)?;
    let job = space.job(mode, Some(&gate), "gated")?;
    let vault = space.vault.clone();
    let run_job = job.clone();
    let runner = std::thread::spawn(move || {
        let mut workspace = vault.open_workspace_handle().map_err(crate::capture::err)?;
        mneme_consolidation::recognition::run(
            &mut workspace,
            &run_job,
            &mneme_recall::inference::InvocationControl::new(),
        )
        .map_err(crate::capture::err)
    });
    let action_result = wait_started(&gate).and_then(|()| action(&job));
    let release = std::fs::write(gate.join("release"), b"release").map_err(crate::capture::err);
    let report = runner
        .join()
        .map_err(|_| "lifecycle runner thread panicked".to_owned())??;
    release?;
    Ok((report, action_result?))
}

pub(super) fn fault_cases(root: &std::path::Path) -> Result<Vec<crate::capture::Check>, String> {
    let mut checks: Vec<crate::capture::Check> = [
        (
            "malformed",
            mneme_consolidation::recognition::UnitState::Rejected,
        ),
        (
            "oversized",
            mneme_consolidation::recognition::UnitState::Rejected,
        ),
        (
            "unsupported",
            mneme_consolidation::recognition::UnitState::Unsupported,
        ),
        (
            "failed",
            mneme_consolidation::recognition::UnitState::Failed,
        ),
    ]
    .into_iter()
    .map(|(mode, state)| fault_case(root, mode, state))
    .collect::<Result<Vec<_>, String>>()?;
    let space = Space::new(root, "partial")?;
    let (space, competing) = partial_and_competing_runs(root, &mut checks, space)?;
    checks.extend(competing);
    let second = space.job("control", None, "derivative")?;
    space
        .vault
        .run_job(&second, &mneme_recall::inference::InvocationControl::new())
        .map_err(crate::capture::err)?;
    checks.extend(crate::capture::product::held_search_checks(
        &space.vault,
        space.document,
        space.capture,
        "signal",
        &space.directory.join("session.json"),
    )?);
    Ok(checks)
}

fn fault_case(
    root: &std::path::Path,
    mode: &str,
    state: mneme_consolidation::recognition::UnitState,
) -> Result<crate::capture::Check, String> {
    let space = Space::new(root, mode)?;
    let job = space.job(mode, None, mode)?;
    let mut workspace = space
        .vault
        .open_workspace_handle()
        .map_err(crate::capture::err)?;
    let report = mneme_consolidation::recognition::run(
        &mut workspace,
        &job,
        &mneme_recall::inference::InvocationControl::new(),
    )
    .map_err(crate::capture::err)?;
    let is_unread = crate::capture::product::observe(&space.vault, space.capture)?
        .text
        .is_empty();
    Ok(crate::capture::protocol::check(
        mode,
        Some(
            report
                .units
                .iter()
                .all(|unit| unit.state == state && unit.attempts == 1)
                && report.published == 0
                && is_unread,
        ),
        format!("{report:?}"),
    ))
}

/// A partial job's page denominator, and one publication when a second runner
/// competes for the same job.
fn partial_and_competing_runs(
    root: &std::path::Path,
    checks: &mut Vec<super::Check>,
    space: Space,
) -> Result<(Space, Vec<super::Check>), String> {
    let mut workspace = space
        .vault
        .open_workspace_handle()
        .map_err(crate::capture::err)?;
    let partial = mneme_consolidation::recognition::run(
        &mut workspace,
        &space.job("partial", None, "partial")?,
        &mneme_recall::inference::InvocationControl::new(),
    )
    .map_err(crate::capture::err)?;
    checks.push(crate::capture::protocol::check(
        "partial-denominator",
        Some(
            partial.state == mneme_consolidation::recognition::JobState::Partial
                && partial.total == 2
                && partial.published == 1
                && partial.units.iter().map(|unit| unit.attempts).sum::<u32>() == 2,
        ),
        format!("{partial:?}"),
    ));
    let space = Space::new(root, "competing")?;
    let (report, mut competing) = run_gated(&space, "control", |job| {
        let mut workspace = space
            .vault
            .open_workspace_handle()
            .map_err(crate::capture::err)?;
        let other = mneme_consolidation::recognition::run(
            &mut workspace,
            job,
            &mneme_recall::inference::InvocationControl::new(),
        );
        Ok(vec![crate::capture::protocol::check(
            "competing-runner",
            Some(matches!(
                other,
                Err(mneme_consolidation::recognition::Failure::Busy(_))
            )),
            format!("{other:?}"),
        )])
    })?;
    competing.push(crate::capture::protocol::check(
        "single-publication-after-competing-runner",
        Some(
            report.state == mneme_consolidation::recognition::JobState::Complete
                && report.units.iter().all(|unit| unit.attempts == 1),
        ),
        format!("{report:?}"),
    ));
    Ok((space, competing))
}

pub(super) fn suppression_cases(
    root: &std::path::Path,
) -> Result<Vec<crate::capture::Check>, String> {
    let mut checks = Vec::new();
    let space = Space::new(root, "forgotten-late")?;
    let (report, _) = run_gated(&space, "control", |_| {
        crate::capture::product::forget(&space.vault, space.capture)?;
        Ok(Vec::new())
    })?;
    checks.push(crate::capture::protocol::check(
        "forgotten-late-completion",
        Some(
            report.published == 0
                && report.units.iter().all(|unit| {
                    unit.state == mneme_consolidation::recognition::UnitState::Suppressed
                })
                && crate::capture::product::observe(&space.vault, space.capture)?
                    .text
                    .is_empty(),
        ),
        format!("{report:?}"),
    ));
    let space = Space::new(root, "source-revised-late")?;
    let (report, _) = run_gated(&space, "control", |_| {
        let mut workspace = space
            .vault
            .open_workspace_handle()
            .map_err(crate::capture::err)?;
        let bytes = super::generate::wav(3, "noise")?;
        let revision = mneme_core::RevisionId::from_bytes([0x7c; 16]);
        let (mut source, blob) = mneme_memory::build_captured_source(
            space.capture.source(),
            revision,
            space.vault.scope(),
            mneme_memory::SourceOptions {
                bytes: &bytes,
                media_type: "audio/wav",
                entity: None,
                path_hint: None,
            },
            mneme_core::MediaExtent::Audio {
                duration_ticks: 3000,
                time_base: mneme_core::TimeBase::new(1, 1000).map_err(crate::capture::err)?,
                channels: 1,
            },
        )
        .map_err(crate::capture::err)?;
        source.predecessor = Some(space.capture.revision());
        mneme_memory::Engine::new(&mut workspace, mneme_memory::Access::Operator)
            .commit(mneme_memory::Batch {
                actor: crate::capture::product::ACTOR.to_owned(),
                scope: space.vault.scope().clone(),
                idempotency_key: "revise-original-while-recognizing".to_owned(),
                records: vec![source],
                source_blobs: vec![blob],
                publications: vec![],
            })
            .map_err(crate::capture::err)?;
        Ok(Vec::new())
    })?;
    late_and_out_of_scope_runs(root, &mut checks, report)?;
    Ok(checks)
}

/// A run that completes after its source was revised publishes nothing, and a
/// scope change before dispatch reads nothing.
fn late_and_out_of_scope_runs(
    root: &std::path::Path,
    checks: &mut Vec<super::Check>,
    report: mneme_consolidation::recognition::Report,
) -> Result<(), String> {
    checks.push(crate::capture::protocol::check(
        "revised-source-late-completion",
        Some(
            report.published == 0
                && report.units.iter().all(|unit| {
                    unit.state == mneme_consolidation::recognition::UnitState::Suppressed
                }),
        ),
        format!("{report:?}"),
    ));
    let space = Space::new(root, "scope")?;
    let elsewhere = mneme_desktop::notes::Vault::open(
        space.vault.root(),
        crate::capture::product::ACTOR,
        mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "denied")
            .map_err(crate::capture::err)?,
    );
    let job = control_job(
        &elsewhere,
        space.capture,
        ControlRun {
            modality: crate::capture::Modality::Audio,
            mode: "control",
            gate: None,
            arm: "wrong-scope",
        },
    )?;
    let mut workspace = space
        .vault
        .open_workspace_handle()
        .map_err(crate::capture::err)?;
    let result = mneme_consolidation::recognition::run(
        &mut workspace,
        &job,
        &mneme_recall::inference::InvocationControl::new(),
    );
    checks.push(crate::capture::protocol::check(
        "scope-change-before-dispatch",
        Some(
            (result.is_err() || result.as_ref().is_ok_and(|report| report.published == 0))
                && crate::capture::product::observe(&elsewhere, space.capture)?
                    .text
                    .is_empty(),
        ),
        format!("{result:?}"),
    ));
    Ok(())
}

pub(super) fn restart_case(root: &std::path::Path) -> Result<Vec<crate::capture::Check>, String> {
    let space = Space::new(root, "restart")?;
    let gate = space.directory.join("gate");
    std::fs::create_dir(&gate).map_err(crate::capture::err)?;
    let mut child =
        std::process::Command::new(std::env::current_exe().map_err(crate::capture::err)?)
            .args(["eval", "capture", "lifecycle-child", "--workspace"])
            .arg(space.vault.root())
            .arg("--capture")
            .arg(crate::capture::product::pin_text(space.capture))
            .arg("--gate")
            .arg(&gate)
            .arg("--report")
            .arg(space.directory.join("child.json"))
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .map_err(crate::capture::err)?;
    let started = wait_started(&gate);
    let kill = child.kill().map_err(crate::capture::err);
    let waited = child.wait().map_err(crate::capture::err);
    std::fs::write(gate.join("release"), b"release").map_err(crate::capture::err)?;
    started?;
    kill?;
    waited?;
    let restarted = mneme_desktop::notes::Vault::open(
        space.vault.root(),
        crate::capture::product::ACTOR,
        crate::capture::product::scope()?,
    );
    let job = control_job(
        &restarted,
        space.capture,
        ControlRun {
            modality: crate::capture::Modality::Audio,
            mode: "control",
            gate: Some(&gate),
            arm: "restart",
        },
    )?;
    let mut workspace = restarted
        .open_workspace_handle()
        .map_err(crate::capture::err)?;
    let (settled, is_uncertain, no_implicit_retry, is_first_still_uncertain) =
        settle_without_retry(&job, &mut workspace)?;
    mneme_consolidation::recognition::retry(&mut workspace, &job).map_err(crate::capture::err)?;
    let resumed = mneme_consolidation::recognition::run(
        &mut workspace,
        &job,
        &mneme_recall::inference::InvocationControl::new(),
    )
    .map_err(crate::capture::err)?;
    Ok(vec![
        crate::capture::protocol::check(
            "restart-mid-unit-uncertain",
            Some(is_uncertain && is_first_still_uncertain),
            format!("settled={settled:?}; without retry={no_implicit_retry:?}"),
        ),
        crate::capture::protocol::check(
            "explicit-retry-after-restart",
            Some(
                resumed.state == mneme_consolidation::recognition::JobState::Complete
                    && resumed.units.first().is_some_and(|unit| unit.attempts == 2),
            ),
            format!("{resumed:?}"),
        ),
    ])
}

/// Settle a restarted job and run it again without an explicit retry: the
/// uncertain unit must stay uncertain.
fn settle_without_retry(
    job: &mneme_consolidation::recognition::Job,
    workspace: &mut mneme_store::Workspace,
) -> Result<
    (
        mneme_consolidation::recognition::Report,
        bool,
        mneme_consolidation::recognition::Report,
        bool,
    ),
    String,
> {
    let settled =
        mneme_consolidation::recognition::queue(workspace, job).map_err(crate::capture::err)?;
    let is_uncertain = settled.units.iter().any(|unit| {
        unit.state == mneme_consolidation::recognition::UnitState::Uncertain && unit.attempts == 1
    });
    let no_implicit_retry = mneme_consolidation::recognition::run(
        workspace,
        job,
        &mneme_recall::inference::InvocationControl::new(),
    )
    .map_err(crate::capture::err)?;
    let is_first_still_uncertain = no_implicit_retry.units.first().is_some_and(|unit| {
        unit.state == mneme_consolidation::recognition::UnitState::Uncertain
            && unit.attempts == 1
            && unit.run.is_none()
    });
    Ok((
        settled,
        is_uncertain,
        no_implicit_retry,
        is_first_still_uncertain,
    ))
}

/// Reuse the archived production suites, then add process-death, competing
/// runner and hostile-result probes. Source fixture digests and each case's
/// actual verdict are retained; a missing suite is never an empty pass.
pub fn run_suites(
    fixtures: &std::path::Path,
    source: &std::path::Path,
    directory: &std::path::Path,
) -> Result<serde_json::Value, String> {
    std::fs::create_dir(directory).map_err(crate::capture::err)?;
    let manifest = crate::entry::load_manifest(fixtures).map_err(crate::capture::err)?;
    let executors = suite_executors();
    let mut report = SuiteReport::new(executors.len());
    let build = crate::capture::protocol::build(source)?;
    report.write_interim(directory, &build)?;
    for (suite, execute) in executors {
        if run_suite(fixtures, &manifest, suite, execute, &mut report)? {
            report.write_interim(directory, &build)?;
        }
    }
    let has_passed = all_checks_passed(&report.checks);
    let value = report_value(&build, &report, has_passed);
    crate::capture::corpus::atomic_json(&directory.join("report.json"), &value)?;
    Ok(value)
}

/// Digest set and checks accumulated across lifecycle suites.
struct SuiteReport {
    files: std::collections::BTreeMap<String, String>,
    checks: Vec<super::Check>,
}

impl SuiteReport {
    fn new(slots: usize) -> Self {
        Self {
            files: std::collections::BTreeMap::new(),
            checks: Vec::with_capacity(slots),
        }
    }

    /// Publish the in-progress report as each suite completes.
    fn write_interim(
        &self,
        directory: &std::path::Path,
        build: &crate::capture::BuildIdentity,
    ) -> Result<(), String> {
        crate::capture::corpus::atomic_json(
            &directory.join("report.json"),
            &serde_json::json!({"version":super::VERSION,"lane":"deterministic-lifecycle","build":build,"fixtures":self.files,"checks":self.checks,"complete":false}),
        )
    }
}

/// The suites the lifecycle lane reuses, in stable order.
fn suite_executors() -> [(&'static str, crate::suites::Executor); 4] {
    [
        ("ui/voice-notes", crate::suites::voicenotes::execute),
        ("ui/recognized-text", crate::suites::recognition::execute),
        ("ui/media-exchange", crate::suites::mediaexchange::execute),
        ("evaluation/capture", super::acceptance),
    ]
}

/// Run one suite, retaining digests and checks; false when its fixtures are absent.
fn run_suite(
    fixtures: &std::path::Path,
    manifest: &crate::cases::FixtureManifest,
    suite: &str,
    execute: crate::suites::Executor,
    report: &mut SuiteReport,
) -> Result<bool, String> {
    let resolved = resolve_suite(fixtures, manifest, suite);
    if resolved.is_empty() {
        report.checks.push(crate::capture::protocol::check(
            suite,
            None,
            "required lifecycle fixtures are absent",
        ));
        return Ok(false);
    }
    retain_digests(&mut report.files, suite_digests(&resolved)?);
    record_suite(report, suite, execute(fixtures, &resolved));
    Ok(true)
}

/// The manifest entries for one suite, resolved against the fixtures root.
fn resolve_suite(
    fixtures: &std::path::Path,
    manifest: &crate::cases::FixtureManifest,
    suite: &str,
) -> Vec<crate::cases::ResolvedFixture> {
    manifest
        .fixtures
        .iter()
        .filter(|entry| entry.suite == suite)
        .map(|entry| crate::cases::ResolvedFixture {
            path: fixtures.join(&entry.path),
            entry: entry.clone(),
        })
        .collect()
}

/// One digest per fixture file, keyed by the entry's recorded path.
fn suite_digests(
    resolved: &[crate::cases::ResolvedFixture],
) -> Result<Vec<(String, String)>, String> {
    resolved
        .iter()
        .map(|fixture| {
            crate::capture::corpus::file_digest(&fixture.path)
                .map(|digest| (fixture.entry.path.clone(), digest))
        })
        .collect()
}

/// Record a suite's verdict, or the executor's refusal, as one or more checks.
fn record_suite(
    report: &mut SuiteReport,
    suite: &str,
    result: Result<crate::summary::SuiteOutcome, crate::HarnessError>,
) {
    match result {
        Ok(outcome) => record_suite_cases(&mut report.checks, suite, outcome),
        Err(error) => report.checks.push(crate::capture::protocol::check(
            suite,
            Some(false),
            error.to_string(),
        )),
    }
}

/// Whether every retained check passed; an empty lane is never complete.
fn all_checks_passed(checks: &[super::Check]) -> bool {
    !checks.is_empty() && checks.iter().all(|check| check.passed == Some(true))
}

/// The final report, including the lane's own non-claims.
fn report_value(
    build: &crate::capture::BuildIdentity,
    report: &SuiteReport,
    is_complete: bool,
) -> serde_json::Value {
    serde_json::json!({"version":super::VERSION,"lane":"deterministic-lifecycle","build":build,"fixtures":report.files,"checks":report.checks,"complete":is_complete,
        "non-claims":["no model quality or physical playback/stylus result follows from these deterministic controls","jobs and storage and signed folder transfers execute production code; SQLite is never a transported artifact"]})
}

/// One check per case of a suite, or a failed check when it observed none.
fn record_suite_cases(
    checks: &mut Vec<super::Check>,
    suite: &str,
    outcome: crate::summary::SuiteOutcome,
) {
    if outcome.cases.is_empty() {
        checks.push(crate::capture::protocol::check(
            suite,
            None,
            "suite returned no observed cases",
        ));
    }
    for case in outcome.cases {
        checks.push(crate::capture::protocol::check(
            format!("{suite}/{}", case.id),
            Some(case.status == crate::summary::Status::Passed),
            format!("{case:?}"),
        ));
    }
}

/// Add one suite's fixture digests to the retained manifest digest set.
fn retain_digests(
    files: &mut std::collections::BTreeMap<String, String>,
    digests: Vec<(String, String)>,
) {
    for (path, digest) in digests {
        files.insert(path, digest);
    }
}
