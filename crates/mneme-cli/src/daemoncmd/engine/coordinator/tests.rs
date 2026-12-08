//! Deadline boundaries that need the engine's own workspace lock.

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

/// A fresh workspace, a session granting `project:cedar`, and its coordinator.
struct Fixture {
    _temp: tempfile::TempDir,
    root: std::path::PathBuf,
    coordinator: std::sync::Arc<super::Daemon>,
}

fn config() -> mneme_store::WorkspaceConfig {
    mneme_store::WorkspaceConfig::new(
        Box::new(mneme_store::SystemClock),
        Box::new(mneme_store::NoFaults),
    )
}

fn fixture() -> TestResult<Fixture> {
    let temp = tempfile::tempdir()?;
    let root = temp.path().join("workspace");
    assert!(
        root.ends_with("workspace"),
        "the fixture root is the joined workspace"
    );
    mneme_store::Workspace::create(&root, config())?;
    let session = temp.path().join("session.json");
    std::fs::write(
        &session,
        serde_json::to_vec(&serde_json::json!({
            "principal": "daemon-test",
            "workspace_root": root,
            "scopes": ["project:cedar"],
        }))?,
    )?;
    let coordinator = super::Daemon::start(&session, getrandom::fill)?;
    assert_eq!(
        std::sync::Arc::strong_count(&coordinator),
        1,
        "the fixture owns the only handle"
    );
    Ok(Fixture {
        _temp: temp,
        root,
        coordinator,
    })
}

fn cedar() -> TestResult<mneme_core::ScopeId> {
    Ok(mneme_core::ScopeId::new(
        mneme_core::ScopeClass::Project,
        "cedar",
    )?)
}

fn revision(root: &std::path::Path) -> TestResult<mneme_core::WorkspaceRevisionId> {
    Ok(mneme_store::Workspace::open(root, config())?.current_revision()?)
}

fn expired() -> super::super::wire::Deadline {
    let deadline = super::super::wire::Deadline::default();
    deadline.expire();
    deadline
}

#[test]
fn a_read_whose_budget_ran_out_waiting_for_the_guard_runs_no_engine_work() -> TestResult {
    let fixture = fixture()?;
    let holder = mneme_store::Workspace::open(&fixture.root, config())?;
    let sweep = holder.exclusive_sweep_lock()?;
    let deadline = super::super::wire::Deadline::default();
    let budget = deadline.clone();
    let reading = std::sync::Arc::clone(&fixture.coordinator);
    let admission = fixture.coordinator.admit(&cedar()?)?;
    let reader = std::thread::spawn(move || {
        let command = mneme_api::ApiCommand::Capabilities {
            request_id: "late".to_owned(),
        };
        let call = super::Call {
            command: &command,
            canonical: "capabilities",
            deadline: &budget,
        };
        reading.execute(&admission, &call)
    });
    // The reader is now waiting in the engine's blocking shared lock; its
    // budget runs out before the exclusive holder lets it through.
    std::thread::sleep(std::time::Duration::from_millis(500));
    deadline.expire();
    drop(sweep);
    let answer = reader.join().map_err(|_| "the reader stopped")?;
    assert!(answer.text.contains("deadline passed"), "{}", answer.text);
    let misses = fixture
        .coordinator
        .core
        .counters
        .misses
        .load(std::sync::atomic::Ordering::Relaxed);
    assert_eq!(misses, 0, "engine work ran after the budget passed");
    Ok(())
}

#[test]
fn an_expired_write_is_never_admitted_or_started() -> TestResult {
    let fixture = fixture()?;
    let before = revision(&fixture.root)?;
    let command = mneme_api::ApiCommand::Record {
        request_id: "expired".to_owned(),
        scope: cedar()?,
        base: before,
        key: "expired".to_owned(),
        records: Vec::new(),
        sources: Vec::new(),
    };
    let budget = expired();
    let call = super::Call {
        command: &command,
        canonical: "",
        deadline: &budget,
    };
    let admission = fixture.coordinator.admit(&cedar()?)?;
    let admitted = fixture.coordinator.execute(&admission, &call);
    assert!(admitted.text.contains("not executed"), "{}", admitted.text);

    // A job whose budget passed after admission is withdrawn by the writer
    // before it starts.
    let (reply, answer) = std::sync::mpsc::sync_channel(1);
    let job = super::WriteJob {
        scope: cedar()?,
        payload: super::WritePayload::Api(command),
        deadline: budget,
        state: std::sync::Arc::new(super::super::wire::Job::queued()),
        reply,
    };
    fixture
        .coordinator
        .writer
        .send(job)
        .map_err(|_| "the write queue closed")?;
    let super::WriteReply::Api(withdrawn) =
        answer.recv_timeout(std::time::Duration::from_secs(30))?
    else {
        return Err("expected API write reply".into());
    };
    let text = mneme_core::encode_document_string(&withdrawn.value);
    assert!(text.contains("not executed"), "{text}");
    let writes = fixture
        .coordinator
        .core
        .counters
        .writes
        .load(std::sync::atomic::Ordering::Relaxed);
    assert_eq!(writes, 0, "an expired write was executed");
    assert_eq!(revision(&fixture.root)?, before);
    Ok(())
}

#[test]
fn a_write_the_watchdog_expired_is_reported_not_executed() -> TestResult {
    let fixture = fixture()?;
    let before = revision(&fixture.root)?;
    let cancelled = super::refused(&super::not_executed()).value;
    // The watchdog fires first: it settles the registered job itself, so
    // the writer's own expiry finds nothing left to decide.
    let deadline = super::super::wire::Deadline::default();
    let state = std::sync::Arc::new(super::super::wire::Job::queued());
    deadline.register(&state);
    deadline.expire();
    assert!(!state.expire(), "the watchdog did not win the job");
    let (reply, answer) = std::sync::mpsc::sync_channel(1);
    let job = super::WriteJob {
        scope: cedar()?,
        payload: super::WritePayload::Api(mneme_api::ApiCommand::Record {
            request_id: "watchdog".to_owned(),
            scope: cedar()?,
            base: before,
            key: "watchdog".to_owned(),
            records: Vec::new(),
            sources: Vec::new(),
        }),
        deadline,
        state: std::sync::Arc::clone(&state),
        reply,
    };
    fixture
        .coordinator
        .writer
        .send(job)
        .map_err(|_| "the write queue closed")?;
    let super::WriteReply::Api(answered) =
        answer.recv_timeout(std::time::Duration::from_secs(30))?
    else {
        return Err("expected API write reply".into());
    };
    assert_eq!(answered.value, cancelled);
    // A caller whose reply channel closed instead reports the same.
    assert_eq!(super::abandoned(&state).value, cancelled);
    assert_eq!(revision(&fixture.root)?, before);
    Ok(())
}
