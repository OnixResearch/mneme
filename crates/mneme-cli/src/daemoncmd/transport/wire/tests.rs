//! The production watchdog expiring the queued job registered with it.

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

/// Work budget the watchdog is armed with in these tests.
const WORK: std::time::Duration = std::time::Duration::from_millis(50);

/// Time before the watchdog severs, far past the test.
const TOTAL: std::time::Duration = std::time::Duration::from_secs(60);

/// Polls the tests make for the watchdog to fire, [`POLL`] apart.
const POLLS: u32 = 3000;

/// Pause between polls.
const POLL: std::time::Duration = std::time::Duration::from_millis(10);

/// A watchdog armed on one end of a fresh socket pair, and that pair.
fn armed() -> TestResult<(
    super::Watchdog,
    std::os::unix::net::UnixStream,
    std::os::unix::net::UnixStream,
)> {
    let (near, far) = std::os::unix::net::UnixStream::pair()?;
    let watchdog = super::Watchdog::arm_within(&near, WORK, TOTAL)?;
    Ok((watchdog, near, far))
}

/// Wait until `deadline` has passed, or fail after [`POLLS`] polls.
fn wait_for(deadline: &super::Deadline) -> TestResult {
    for _ in 0..POLLS {
        if deadline.passed() {
            return Ok(());
        }
        std::thread::sleep(POLL);
    }
    Err("the watchdog did not fire in time".into())
}

#[test]
fn the_watchdog_itself_expires_the_queued_job_registered_with_it() -> TestResult {
    let (watchdog, _near, _far) = armed()?;
    let deadline = watchdog.deadline();
    let job = std::sync::Arc::new(super::Job::queued());
    deadline.register(&job);
    wait_for(&deadline)?;
    // The firing watchdog decided the job: its writer can no longer start it.
    assert!(!job.start(), "a job the watchdog expired was started");
    assert!(!job.is_started(), "an expired job reads as started");
    drop(watchdog);
    Ok(())
}

#[test]
fn a_job_registered_after_the_watchdog_fired_is_expired_at_once() -> TestResult {
    let (watchdog, _near, _far) = armed()?;
    let deadline = watchdog.deadline();
    wait_for(&deadline)?;
    let job = std::sync::Arc::new(super::Job::queued());
    deadline.register(&job);
    assert!(
        !job.start(),
        "a job registered past its deadline was started"
    );
    drop(watchdog);
    Ok(())
}

#[test]
fn a_started_job_is_not_withdrawn_when_the_watchdog_fires() -> TestResult {
    let (watchdog, _near, _far) = armed()?;
    let deadline = watchdog.deadline();
    let job = std::sync::Arc::new(super::Job::queued());
    deadline.register(&job);
    assert!(job.start(), "a queued job could not start");
    wait_for(&deadline)?;
    assert!(job.is_started(), "the watchdog overrode a started job");
    assert!(!job.expire(), "a started job was expired");
    drop(watchdog);
    Ok(())
}

#[test]
fn expiry_and_start_of_a_queued_job_are_one_decision() -> TestResult {
    for _ in 0..1000 {
        let job = std::sync::Arc::new(super::Job::queued());
        let barrier = std::sync::Arc::new(std::sync::Barrier::new(2));
        let (starting, ready) = (std::sync::Arc::clone(&job), std::sync::Arc::clone(&barrier));
        let writer = std::thread::spawn(move || {
            ready.wait();
            starting.start()
        });
        barrier.wait();
        let is_expired = job.expire();
        let is_started = writer.join().map_err(|_| "the writer stopped")?;
        assert_ne!(
            is_started, is_expired,
            "expiry and start did not exclude each other"
        );
        assert_eq!(job.is_started(), is_started);
    }
    Ok(())
}

#[test]
fn a_spent_budget_is_never_observed_before_its_job_is_settled() -> TestResult {
    for _ in 0..1000 {
        let deadline = super::Deadline::default();
        let job = std::sync::Arc::new(super::Job::queued());
        deadline.register(&job);
        let expiring = deadline.clone();
        let watchdog = std::thread::spawn(move || expiring.expire());
        while !deadline.passed() {
            std::hint::spin_loop();
        }
        // A writer that sees the budget spent can no longer start its job.
        assert!(!job.start(), "a job started after its budget read as spent");
        assert!(job.is_expired(), "a spent budget left its job queued");
        watchdog.join().map_err(|_| "the watchdog stopped")?;
    }
    Ok(())
}
