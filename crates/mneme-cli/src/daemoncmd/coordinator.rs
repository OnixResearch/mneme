//! One hot coordinator per workspace root.
//!
//! Readers run concurrently, each on its own WAL read handle sharing one
//! verified-record cache. Writers are queued to one writer thread, so clients
//! never contend for the SQLite write lock.
//!
//! A read first takes the workspace eligibility guard, so an erasure barrier
//! either waits for it or advances first (and the read then observes again, a
//! bounded number of times). Only then, under the guard and on a handle opened
//! after it, does the read observe the authoritative [`Stamp`]: revision,
//! sequence, eligibility generation, the restore gate (which a handle reads
//! when it is opened), and a custody digest over the suppression state and
//! every scope the session grants now with its key-puncture barriers. The
//! session is read once per request; that one read both admits the scope and
//! names the scopes the custody digest binds, and a session that cannot be
//! read refuses the request. A pending restore clears the warm results and
//! answers with the engine's own denial before any cached content is
//! considered. Warm results are keyed by the stamp, scope and request, held as
//! their encoded bytes within entry and byte budgets, bound to the identity of
//! every payload file (see [`super::cache`]), and served only while the stamp
//! they were stored under is still the one observed; path-dependent recalls (a
//! rule bundle named by path) are always computed, never cached.
//!
//! Every observation is sampled and published in one serialized order, so the
//! observation published last was also sampled last: a delayed sample can
//! never replace a newer one. Observing a new stamp clears every warm result
//! and **enqueues** one invalidation event to every registered subscriber
//! under the same lock. A computed answer is followed by a final observation;
//! if custody moved or cannot be read, the answer is discarded and the read
//! retried, so no answer leaves whose final custody check failed, and the
//! invalidation for any state a response can reflect is enqueued before that
//! response is written. Delivery to a subscriber is asynchronous; a client may
//! read a response before the event that preceded it in the daemon. The guard
//! a read was answered under travels with its [`Answer`] as a [`Fence`] and is
//! released only after the transport has written and flushed the response, so
//! a forget cannot commit while an older answer is still being sent.
//!
//! The writer and watcher threads share only the coordinator's state, never
//! the handle that owns the write queue's one sender: dropping that handle
//! disconnects the queue and raises the watcher's stop flag, and a startup
//! that fails after the writer started stops and joins it before reporting.

use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering};

use sha2::Digest as _;

use super::cache::{Encoded, Payloads};
use super::events::{Hub, lock};

/// Most warm results held at once; further results are computed, not cached.
const MAX_WARM_ENTRIES: usize = 512;

/// Most encoded bytes held across every warm result.
const MAX_WARM_BYTES: u64 = 64 * 1024 * 1024;

/// Largest single encoded result that is cached.
const MAX_ENTRY_BYTES: u64 = 1024 * 1024;

/// Largest encoded answer, escaped as a transport carries it.
const MAX_ANSWER_BYTES: u64 = super::mcp::MAX_MESSAGE_BYTES;

/// Writes waiting for the writer thread before callers wait.
const WRITE_QUEUE_DEPTH: usize = 64;

/// Observations one read may make while barriers or custody keep moving.
const MAX_OBSERVATIONS: u32 = 8;

/// How often a caller waiting on the write queue re-checks its deadline.
const QUEUE_POLL: std::time::Duration = std::time::Duration::from_millis(5);

/// How often a caller waiting for its write's answer re-checks its deadline.
const REPLY_POLL: std::time::Duration = std::time::Duration::from_millis(50);

/// How often a change made by another process is looked for.
const WATCH_INTERVAL: std::time::Duration = std::time::Duration::from_millis(200);

/// A queued write the writer has not started.
const QUEUED: u8 = 0;
/// A queued write the writer has started executing.
const STARTED: u8 = 1;
/// A queued write withdrawn before it started: its budget passed.
const ABANDONED: u8 = 2;

/// Whether the engine's restore gate currently serves reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Restore {
    Clear,
    Pending,
}

/// The authoritative state one read observed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Stamp {
    revision: mneme_core::WorkspaceRevisionId,
    sequence: u64,
    generation: u64,
    custody: [u8; 32],
    restore: Restore,
}

impl Stamp {
    /// Whether moving from `self` to `next` changes what may be served.
    fn custody_moved(self, next: Self) -> bool {
        (self.generation, self.custody, self.restore)
            != (next.generation, next.custody, next.restore)
    }
}

/// Warm read results for the one observed state, the payload identities they
/// were computed against, and their encoded size.
#[derive(Default)]
struct Warm {
    observed: Option<Stamp>,
    entries: std::collections::BTreeMap<String, Encoded>,
    payloads: Option<std::sync::Arc<Payloads>>,
    bytes: u64,
    events: u64,
}

impl Warm {
    fn clear(&mut self) {
        self.entries.clear();
        self.payloads = None;
        self.bytes = 0;
    }
}

#[derive(Default)]
struct Counters {
    hits: AtomicU64,
    misses: AtomicU64,
    invalidations: AtomicU64,
    writes: AtomicU64,
}

/// One queued mutation, the budget it must start within, its lifecycle, and
/// where its answer goes.
struct WriteJob {
    scope: mneme_core::ScopeId,
    command: mneme_api::ApiCommand,
    deadline: super::wire::Deadline,
    state: std::sync::Arc<AtomicU8>,
    reply: std::sync::mpsc::SyncSender<mneme_api::CallResponse>,
}

/// How a command is served.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Route {
    /// A read answered warm when the observed state still matches.
    Warm,
    /// A read that depends on more than the state and request: always computed.
    Cold,
    /// A mutation, serialized through the writer thread.
    Write,
}

/// A read whose observation was overtaken by an advancing barrier or by
/// custody that moved (or could not be read) while it was answered.
struct Moved;

/// Why the eligibility guard was not taken.
enum Guarding {
    Moved,
    Failed(mneme_store::Failure),
}

/// One validated API command, its request-identity-free cache text, and the
/// work budget of the exchange carrying it.
pub(super) struct Call<'a> {
    pub(super) command: &'a mneme_api::ApiCommand,
    pub(super) canonical: &'a str,
    pub(super) deadline: &'a super::wire::Deadline,
}

/// The eligibility guard a read was answered under, held until its response
/// has been written; dropping it lets a waiting barrier proceed.
#[derive(Default)]
pub(super) struct Fence {
    _guard: Option<mneme_store::coordinator::CommitGuard>,
}

/// One encoded answer and the fence that must outlive its delivery.
pub(super) struct Answer {
    pub(super) text: String,
    pub(super) ok: bool,
    pub(super) fence: Fence,
}

impl Answer {
    fn fenced(response: &mneme_api::CallResponse, fence: Fence) -> Self {
        let (text, ok) = encoded(response);
        Self { text, ok, fence }
    }

    fn unfenced(response: &mneme_api::CallResponse) -> Self {
        Self::fenced(response, Fence::default())
    }
}

/// The session as read once for one request: a service for exactly the
/// requested scope, and every scope the session grants now.
struct Grant {
    service: mneme_api::ApiService,
    scopes: Vec<mneme_core::ScopeId>,
}

/// The hot per-workspace daemon: shared state and the write queue's sender.
pub(super) struct Coordinator {
    core: std::sync::Arc<Core>,
    writer: std::sync::mpsc::SyncSender<WriteJob>,
    stop: std::sync::Arc<AtomicBool>,
}

/// The state every connection, the writer and the watcher share.
struct Core {
    session: std::path::PathBuf,
    root: std::path::PathBuf,
    cache: mneme_store::SharedRecordCache,
    /// Stands for the caller's request identity inside cached encodings.
    placeholder: String,
    /// Serializes sampling with publishing, so observations stay ordered.
    sampling: std::sync::Mutex<()>,
    warm: std::sync::Mutex<Warm>,
    counters: Counters,
    events: Hub,
}

impl Coordinator {
    /// Load the session, recover the workspace and start the writer and
    /// watcher; a recovery or integrity failure refuses to start, and a
    /// thread that cannot start leaves none running.
    pub(super) fn start(session: &std::path::Path) -> Result<std::sync::Arc<Self>, String> {
        let core = std::sync::Arc::new(Core::recover(session)?);
        let (writer, queue) = std::sync::mpsc::sync_channel(WRITE_QUEUE_DEPTH);
        let writing = std::sync::Arc::clone(&core);
        let written = std::thread::Builder::new()
            .name("mnemed-writer".to_owned())
            .spawn(move || writing.write_loop(&queue))
            .map_err(|error| format!("start writer: {error}"))?;
        let stop = std::sync::Arc::new(AtomicBool::new(false));
        let watching = std::sync::Arc::clone(&core);
        let stopping = std::sync::Arc::clone(&stop);
        let watcher = std::thread::Builder::new()
            .name("mnemed-watcher".to_owned())
            .spawn(move || watching.watch_loop(&stopping));
        match watcher {
            Ok(_watcher) => Ok(std::sync::Arc::new(Self { core, writer, stop })),
            Err(error) => {
                // The writer ends once the queue's only sender is gone.
                drop(writer);
                let stopped = written.join();
                let writer_state = if stopped.is_ok() { "stopped" } else { "failed" };
                Err(format!("start watcher: {error} (writer {writer_state})"))
            }
        }
    }

    /// Require the session file, read now, to still grant `scope` here.
    pub(super) fn admit(&self, scope: &mneme_core::ScopeId) -> Result<(), mneme_api::ApiError> {
        self.core.grant(scope).map(drop)
    }

    /// Execute one command for a connection bound to `scope`.
    pub(super) fn execute(&self, scope: &mneme_core::ScopeId, call: &Call<'_>) -> Answer {
        match route(call.command) {
            Route::Write => Answer::unfenced(&self.write(scope, call)),
            route => match self.core.grant(scope) {
                Ok(grant) => self.core.read(&grant, scope, call, route),
                Err(error) => Answer::unfenced(&refused(&error)),
            },
        }
    }

    /// Queue one mutation and wait for its answer within the deadline.
    ///
    /// A write whose budget has passed is refused as `cancelled` without
    /// being queued; one still queued when it passes is withdrawn (by its
    /// caller or by the writer, whichever looks first) and never executed;
    /// one the writer started within budget is reported `unavailable`
    /// because it may still commit.
    fn write(&self, scope: &mneme_core::ScopeId, call: &Call<'_>) -> mneme_api::CallResponse {
        if call.deadline.passed() {
            return refused(&not_executed());
        }
        let state = std::sync::Arc::new(AtomicU8::new(QUEUED));
        let (reply, answer) = std::sync::mpsc::sync_channel(1);
        let mut job = WriteJob {
            scope: scope.clone(),
            command: call.command.clone(),
            deadline: call.deadline.clone(),
            state: std::sync::Arc::clone(&state),
            reply,
        };
        loop {
            match self.writer.try_send(job) {
                Ok(()) => break,
                Err(std::sync::mpsc::TrySendError::Disconnected(_)) => {
                    return refused(&writer_unavailable());
                }
                Err(std::sync::mpsc::TrySendError::Full(_)) if call.deadline.passed() => {
                    return refused(&not_executed());
                }
                Err(std::sync::mpsc::TrySendError::Full(back)) => {
                    job = back;
                    std::thread::sleep(QUEUE_POLL);
                }
            }
        }
        loop {
            match answer.recv_timeout(REPLY_POLL) {
                Ok(response) => return response,
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
                    return refused(&writer_unavailable());
                }
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) if call.deadline.passed() => {
                    return abandon(&state);
                }
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
            }
        }
    }

    /// Register a subscriber and its first event, atomically with publishing.
    pub(super) fn subscribe(&self) -> Option<(super::events::Subscription<'_>, serde_json::Value)> {
        self.core.subscribe()
    }

    /// Revision, generation and counters; never vault content.
    pub(super) fn status(&self) -> serde_json::Value {
        self.core.status()
    }
}

impl Drop for Coordinator {
    /// Stop the watcher; the writer stops when the queue's sender drops next.
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
    }
}

impl Core {
    /// Load the session, recover the workspace and take a first observation.
    fn recover(session: &std::path::Path) -> Result<Self, String> {
        let loaded =
            mneme_api::LocalSession::load(session).map_err(|error| format!("session: {error}"))?;
        let scopes: Vec<mneme_core::ScopeId> = loaded.scopes().cloned().collect();
        let root = std::fs::canonicalize(&loaded.workspace_root)
            .map_err(|error| format!("workspace root: {error}"))?;
        let cache = mneme_store::SharedRecordCache::new();
        let mut workspace = open(&root, &cache).map_err(|error| error.to_string())?;
        workspace
            .recover()
            .map_err(|error| format!("workspace recovery failed: {error}"))?;
        let (stamp, _) = authoritative(&workspace, &scopes).map_err(|error| error.to_string())?;
        let mut nonce = [0_u8; 32];
        getrandom::fill(&mut nonce).map_err(|error| format!("placeholder entropy: {error}"))?;
        let placeholder: String = nonce.iter().map(|byte| format!("{byte:02x}")).collect();
        Ok(Self {
            session: session.to_path_buf(),
            root,
            cache,
            placeholder,
            sampling: std::sync::Mutex::new(()),
            warm: std::sync::Mutex::new(Warm {
                observed: Some(stamp),
                ..Warm::default()
            }),
            counters: Counters::default(),
            events: Hub::default(),
        })
    }

    /// Read the session once: a service authorized for exactly `scope`,
    /// never the whole grant, and every scope the session grants now.
    ///
    /// The session document is re-read for every call, so a scope removed
    /// from it stops being served without restarting the daemon, and a
    /// session that cannot be read refuses rather than binding no scopes.
    fn grant(&self, scope: &mneme_core::ScopeId) -> Result<Grant, mneme_api::ApiError> {
        let unavailable = || {
            mneme_api::ApiError::new(
                mneme_api::ApiErrorCode::Unavailable,
                "session is unavailable",
            )
        };
        let session = mneme_api::LocalSession::load(&self.session).map_err(|_| unavailable())?;
        session.authorize(scope)?;
        let root = std::fs::canonicalize(&session.workspace_root).map_err(|_| unavailable())?;
        if root != self.root {
            return Err(unavailable());
        }
        let scopes = session.scopes().cloned().collect();
        let scoped = mneme_api::LocalSession::for_scope(session.principal, root, scope.clone())?;
        Ok(Grant {
            service: mneme_api::ApiService::new(scoped).with_record_cache(self.cache.clone()),
            scopes,
        })
    }

    /// Serve one read, observing again while barriers or custody keep moving.
    fn read(
        &self,
        grant: &Grant,
        scope: &mneme_core::ScopeId,
        call: &Call<'_>,
        route: Route,
    ) -> Answer {
        for _ in 0..MAX_OBSERVATIONS {
            if call.deadline.passed() {
                return Answer::unfenced(&refused(&deadline_passed()));
            }
            if let Ok(answer) = self.attempt(grant, scope, call, route) {
                return answer;
            }
        }
        Answer::unfenced(&refused(&mneme_api::ApiError::new(
            mneme_api::ApiErrorCode::Unavailable,
            "erasure barriers or custody kept changing; retry the read",
        )))
    }

    /// Take the eligibility guard on a handle of its own.
    ///
    /// Lock boundary, pinned `mneme-core@50aa72f`: `eligibility_guard()` waits
    /// in a blocking `lock_shared()` with no deadline, so the caller rechecks
    /// its budget once it returns. In that revision `open_restored()` writes
    /// the restore marker, and a direct key puncture rewrites the key tree
    /// before recording its barrier, without taking the exclusive workspace
    /// lock (both are Wave 3 `mneme-core` engine fixes), so this guard cannot
    /// yet hold those writers off. The daemon enforces the strictest order it
    /// can on its own side: `lock_shared()`, then a fresh observation of the
    /// restore marker and custody on a handle opened under the lock, then the
    /// answer, then write and flush, then unlock.
    fn guard(&self) -> Result<mneme_store::coordinator::CommitGuard, Guarding> {
        let workspace = open(&self.root, &self.cache).map_err(Guarding::Failed)?;
        let guarded = workspace
            .eligibility_generation()
            .and_then(|generation| workspace.eligibility_guard(generation));
        match guarded {
            Ok(guard) => Ok(guard),
            Err(mneme_store::Failure::BarrierAdvanced { .. }) => Err(Guarding::Moved),
            Err(failure) => Err(Guarding::Failed(failure)),
        }
    }

    /// One observation and answer under the eligibility guard.
    fn attempt(
        &self,
        grant: &Grant,
        scope: &mneme_core::ScopeId,
        call: &Call<'_>,
        route: Route,
    ) -> Result<Answer, Moved> {
        let store_failure = |failure| refused(&mneme_api::ApiError::from_store(failure));
        let guard = match self.guard() {
            Ok(guard) => guard,
            Err(Guarding::Moved) => return Err(Moved),
            Err(Guarding::Failed(failure)) => return Ok(Answer::unfenced(&store_failure(failure))),
        };
        // The lock wait has no deadline of its own: a client whose budget ran
        // out meanwhile gets no engine work done on its behalf.
        if call.deadline.passed() {
            drop(guard);
            return Ok(Answer::unfenced(&refused(&deadline_passed())));
        }
        let fence = Fence {
            _guard: Some(guard),
        };
        let (stamp, denial) = match self.sample(&grant.scopes) {
            Ok(observed) => observed,
            Err(failure) => return Ok(Answer::fenced(&store_failure(failure), fence)),
        };
        if let Some(denial) = denial {
            self.warm().clear();
            return Ok(Answer::fenced(&store_failure(denial), fence));
        }
        let key = (route == Route::Warm).then(|| warm_key(stamp, scope, call.canonical));
        if let Some(text) = key
            .as_deref()
            .and_then(|key| self.lookup(stamp, key, call.command.request_id()))
        {
            self.counters.hits.fetch_add(1, Ordering::Relaxed);
            return Ok(Answer {
                text,
                ok: true,
                fence,
            });
        }
        if call.deadline.passed() {
            return Ok(Answer::fenced(&refused(&deadline_passed()), fence));
        }
        self.cold(grant, call, stamp, key, fence)
    }

    /// Compute one answer, then observe again before it may leave.
    fn cold(
        &self,
        grant: &Grant,
        call: &Call<'_>,
        stamp: Stamp,
        key: Option<String>,
        fence: Fence,
    ) -> Result<Answer, Moved> {
        self.counters.misses.fetch_add(1, Ordering::Relaxed);
        // Sampled before the answer is computed, so any later change to a
        // payload it read is visible to the warm result's check.
        let payloads = key.as_ref().and_then(|_| self.payloads(stamp));
        let response = grant.service.execute(call.command);
        let (after, _) = self.sample(&grant.scopes).map_err(|_| Moved)?;
        if stamp.custody_moved(after) {
            return Err(Moved);
        }
        let cacheable = response.ok && after == stamp;
        let stored = match (key, payloads) {
            (Some(key), Some(payloads)) if cacheable => {
                let request_id = call.command.request_id();
                self.store(stamp, key, (&response.value, request_id), &payloads)
            }
            _ => None,
        };
        let (text, ok) = match stored {
            Some(text) => (text, true),
            None => encoded(&response),
        };
        Ok(Answer { text, ok, fence })
    }

    /// The writer thread: one mutation at a time, then invalidate and notify
    /// before the writer's own client hears the outcome.
    ///
    /// A job whose budget passed while it was queued is withdrawn here,
    /// before it starts, so only a write started within budget can run.
    fn write_loop(&self, queue: &std::sync::mpsc::Receiver<WriteJob>) {
        for job in queue {
            if job.deadline.passed() {
                let withdrawn = job.state.compare_exchange(
                    QUEUED,
                    ABANDONED,
                    Ordering::AcqRel,
                    Ordering::Acquire,
                );
                if withdrawn.is_ok() && job.reply.send(refused(&not_executed())).is_err() {
                    eprintln!("mnemed: a withdrawn writer's client left before its answer");
                }
                continue;
            }
            let started =
                job.state
                    .compare_exchange(QUEUED, STARTED, Ordering::AcqRel, Ordering::Acquire);
            if started.is_err() {
                continue;
            }
            let response = match self.grant(&job.scope) {
                Ok(grant) => grant.service.execute(&job.command),
                Err(error) => refused(&error),
            };
            self.counters.writes.fetch_add(1, Ordering::Relaxed);
            if let Err(error) = self.refresh() {
                eprintln!("mnemed: cannot observe the workspace state: {error}");
            }
            if job.reply.send(response).is_err() {
                eprintln!("mnemed: a writer's client left before its answer");
            }
        }
    }

    /// Notice changes committed by other processes, including a restore
    /// marker, which only a freshly opened handle reports, until stopped.
    fn watch_loop(&self, stop: &AtomicBool) {
        let mut failing = false;
        loop {
            std::thread::sleep(WATCH_INTERVAL);
            if stop.load(Ordering::Acquire) {
                return;
            }
            match self.refresh() {
                Ok(_) => failing = false,
                Err(_) if failing => {}
                Err(error) => {
                    failing = true;
                    eprintln!("mnemed: cannot observe the workspace state: {error}");
                }
            }
        }
    }

    /// Re-read the session and the authoritative state and observe them.
    ///
    /// When either cannot be read, every warm result is discarded and an
    /// unknown-state invalidation is published instead, so a failure can
    /// never leave a stale result servable.
    fn refresh(&self) -> Result<Stamp, String> {
        match mneme_api::LocalSession::load(&self.session) {
            Ok(session) => {
                let scopes: Vec<mneme_core::ScopeId> = session.scopes().cloned().collect();
                self.sample(&scopes)
                    .map(|(stamp, _)| stamp)
                    .map_err(|failure| failure.to_string())
            }
            Err(error) => {
                let _order = lock(&self.sampling);
                self.lose_track();
                Err(format!("session: {error}"))
            }
        }
    }

    /// Sample the authoritative state on a fresh handle and publish it, both
    /// in one serialized order; a failure is published as an unknown state.
    fn sample(
        &self,
        scopes: &[mneme_core::ScopeId],
    ) -> Result<(Stamp, Option<mneme_store::Failure>), mneme_store::Failure> {
        let _order = lock(&self.sampling);
        let sampled =
            open(&self.root, &self.cache).and_then(|workspace| authoritative(&workspace, scopes));
        match sampled {
            Ok((stamp, denial)) => {
                self.observe(stamp);
                Ok((stamp, denial))
            }
            Err(failure) => {
                self.lose_track();
                Err(failure)
            }
        }
    }

    /// Record `stamp`, sampled last, as the observed state.
    ///
    /// A different state clears every warm result and publishes its
    /// invalidation under the same lock, so the event is queued before any
    /// read at the new state can be answered.
    fn observe(&self, stamp: Stamp) {
        let mut warm = self.warm();
        let previous = warm.observed;
        if previous == Some(stamp) {
            return;
        }
        warm.clear();
        warm.observed = Some(stamp);
        self.announce(
            &mut warm,
            previous.is_none_or(|previous| previous.custody_moved(stamp)),
            Some(stamp),
        );
    }

    /// Forget the observed state after it could not be read.
    fn lose_track(&self) {
        let mut warm = self.warm();
        if warm.observed.take().is_none() {
            return;
        }
        warm.clear();
        self.announce(&mut warm, true, None);
    }

    /// Publish one invalidation while the warm state is locked.
    fn announce(&self, warm: &mut Warm, barrier: bool, state: Option<Stamp>) {
        warm.events = warm.events.saturating_add(1);
        self.counters.invalidations.fetch_add(1, Ordering::Relaxed);
        self.events.publish(&serde_json::json!({
            "kind": "invalidate",
            "sequence": warm.events,
            "barrier": barrier,
            "state": state.map(state_json),
        }));
    }

    /// The warm answer for `key` at `stamp`, addressed to `request_id`, while
    /// `stamp` is still the observed state and every payload file it was
    /// computed against is unchanged.
    fn lookup(&self, stamp: Stamp, key: &str, request_id: &str) -> Option<String> {
        let (entry, payloads) = {
            let warm = self.warm();
            if warm.observed != Some(stamp) {
                return None;
            }
            let entry = warm.entries.get(key)?.clone();
            (entry, std::sync::Arc::clone(warm.payloads.as_ref()?))
        };
        if payloads.unchanged() {
            return Some(entry.addressed(request_id));
        }
        let mut warm = self.warm();
        let bound = warm
            .payloads
            .as_ref()
            .is_some_and(|held| std::sync::Arc::ptr_eq(held, &payloads));
        if bound {
            warm.clear();
        }
        None
    }

    /// The payload identities warm results at `stamp` are bound to, sampled
    /// now when none are held; `None` when they cannot be sampled.
    fn payloads(&self, stamp: Stamp) -> Option<std::sync::Arc<Payloads>> {
        {
            let warm = self.warm();
            if warm.observed != Some(stamp) {
                return None;
            }
            if let Some(held) = &warm.payloads {
                return Some(std::sync::Arc::clone(held));
            }
        }
        let captured = std::sync::Arc::new(Payloads::capture(&self.root)?);
        let mut warm = self.warm();
        if warm.observed != Some(stamp) {
            return None;
        }
        Some(std::sync::Arc::clone(warm.payloads.get_or_insert(captured)))
    }

    /// Encode one successful answer once, cache it for `stamp` within the
    /// entry and byte budgets while `payloads` are still the ones held, and
    /// return the text addressed to `request_id`; `None` when it cannot be
    /// encoded for caching.
    fn store(
        &self,
        stamp: Stamp,
        key: String,
        (value, request_id): (&mneme_core::Value, &str),
        payloads: &std::sync::Arc<Payloads>,
    ) -> Option<String> {
        if stamp.restore != Restore::Clear {
            return None;
        }
        let entry = Encoded::cacheable(value, &self.placeholder, MAX_ANSWER_BYTES)?;
        let text = entry.addressed(request_id);
        let Some(bytes) = entry
            .bytes()
            .zip(u64::try_from(key.len()).ok())
            .map(|(text, key)| text.saturating_add(key))
        else {
            return Some(text);
        };
        let mut warm = self.warm();
        let bound = warm
            .payloads
            .as_ref()
            .is_some_and(|held| std::sync::Arc::ptr_eq(held, payloads));
        let fits = bytes <= MAX_ENTRY_BYTES
            && warm.bytes.saturating_add(bytes) <= MAX_WARM_BYTES
            && warm.entries.len() < MAX_WARM_ENTRIES
            && !warm.entries.contains_key(&key);
        if warm.observed == Some(stamp) && bound && fits {
            warm.bytes = warm.bytes.saturating_add(bytes);
            warm.entries.insert(key, entry);
        }
        Some(text)
    }

    /// The warm state, discarded entirely if a thread stopped while holding it.
    fn warm(&self) -> std::sync::MutexGuard<'_, Warm> {
        match self.warm.lock() {
            Ok(guard) => guard,
            Err(poisoned) => {
                let mut guard = poisoned.into_inner();
                guard.clear();
                guard.observed = None;
                self.warm.clear_poison();
                guard
            }
        }
    }

    /// Register a subscriber and its first event, atomically with publishing.
    fn subscribe(&self) -> Option<(super::events::Subscription<'_>, serde_json::Value)> {
        let warm = self.warm();
        let subscription = self.events.subscribe()?;
        let ready = serde_json::json!({
            "kind": "ready",
            "sequence": warm.events,
            "state": warm.observed.map(state_json),
        });
        Some((subscription, ready))
    }

    /// Revision, generation and counters; never vault content.
    fn status(&self) -> serde_json::Value {
        let state = self.refresh().ok().map(state_json);
        let warm = self.warm();
        serde_json::json!({
            "state": state,
            "events": warm.events,
            "warmEntries": warm.entries.len() as u64,
            "warmBytes": warm.bytes,
            "warmHits": self.counters.hits.load(Ordering::Relaxed),
            "coldReads": self.counters.misses.load(Ordering::Relaxed),
            "invalidations": self.counters.invalidations.load(Ordering::Relaxed),
            "writes": self.counters.writes.load(Ordering::Relaxed),
            "subscribers": self.events.count(),
        })
    }
}

/// How `command` is served.
///
/// Only operations whose answers depend on nothing but the observed state,
/// the payload files and the request are served warm. A recall that names its
/// rule bundle by path reads that file, so it is computed every time.
/// Anything not listed, including any operation a newer engine adds, takes
/// the serialized writer path and is never served warm.
fn route(command: &mneme_api::ApiCommand) -> Route {
    match command {
        mneme_api::ApiCommand::Recall {
            structured: Some(query),
            ..
        } if query.bundle_path.is_some() => Route::Cold,
        mneme_api::ApiCommand::Recall { .. }
        | mneme_api::ApiCommand::Explain { .. }
        | mneme_api::ApiCommand::Resume { .. }
        | mneme_api::ApiCommand::ImageRead { .. }
        | mneme_api::ApiCommand::RecognitionRead { .. }
        | mneme_api::ApiCommand::ProposalInspect { .. }
        | mneme_api::ApiCommand::ReasonQuery { .. }
        | mneme_api::ApiCommand::Capabilities { .. } => Route::Warm,
        _ => Route::Write,
    }
}

fn open(
    root: &std::path::Path,
    cache: &mneme_store::SharedRecordCache,
) -> Result<mneme_store::Workspace, mneme_store::Failure> {
    let config = mneme_store::WorkspaceConfig::new(
        Box::new(mneme_store::SystemClock),
        Box::new(mneme_store::NoFaults),
    );
    mneme_store::Workspace::open_with_cache(root, config, cache.clone())
}

/// The authoritative stamp `workspace` reports for the granted `scopes`, and
/// the engine's restore denial while a restore is pending.
fn authoritative(
    workspace: &mneme_store::Workspace,
    scopes: &[mneme_core::ScopeId],
) -> Result<(Stamp, Option<mneme_store::Failure>), mneme_store::Failure> {
    let status = workspace.status()?;
    // The restore gate every engine read takes; a handle reads the marker
    // when it is opened, so this must be a fresh handle.
    let denial = match workspace.revision_at_sequence(status.sequence) {
        Ok(_) => None,
        Err(denial @ mneme_store::Failure::MissingRetentionState { .. }) => Some(denial),
        Err(failure) => return Err(failure),
    };
    let stamp = Stamp {
        revision: status.revision,
        sequence: status.sequence,
        generation: status.eligibility_generation,
        custody: custody(workspace, scopes)?,
        restore: if denial.is_some() {
            Restore::Pending
        } else {
            Restore::Clear
        },
    };
    Ok((stamp, denial))
}

/// A digest over the suppression state and the key-puncture barriers of every
/// granted scope.
///
/// Neither a direct key puncture nor its barrier record advances the
/// eligibility generation, so both are bound here explicitly. In the pinned
/// `mneme-core@50aa72f` a direct puncture rewrites the key tree before its
/// barrier is recorded and without the exclusive workspace lock (a Wave 3
/// engine fix), so the digest moves once the barrier is recorded.
fn custody(
    workspace: &mneme_store::Workspace,
    scopes: &[mneme_core::ScopeId],
) -> Result<[u8; 32], mneme_store::Failure> {
    let mut hasher = sha2::Sha256::new();
    hasher.update(workspace.suppression_state_digest()?.as_bytes());
    for scope in scopes {
        hasher.update(scope.to_string().as_bytes());
        hasher.update([0]);
        for barrier in workspace.key_puncture_barriers(scope)? {
            hasher.update(barrier.key_slot.to_le_bytes());
            hasher.update(barrier.generation.to_le_bytes());
            match barrier.digest {
                Some(digest) => {
                    hasher.update([1]);
                    hasher.update(digest.as_bytes());
                }
                None => hasher.update([0]),
            }
        }
        hasher.update([0xff]);
    }
    Ok(hasher.finalize().into())
}

fn warm_key(stamp: Stamp, scope: &mneme_core::ScopeId, canonical: &str) -> String {
    format!(
        "{}/{}/{}/{scope}\n{canonical}",
        stamp.revision.to_hex(),
        stamp.sequence,
        stamp.generation
    )
}

/// `response` encoded once within the answer budget, and whether it succeeded;
/// an answer over the budget is replaced by a bounded refusal.
fn encoded(response: &mneme_api::CallResponse) -> (String, bool) {
    match super::cache::encode(&response.value, MAX_ANSWER_BYTES) {
        Some(text) => (text, response.ok),
        None => {
            let error = mneme_api::ApiError::new(
                mneme_api::ApiErrorCode::Unavailable,
                "the result exceeds the daemon's response limit",
            );
            let document = mneme_api::error_document_for(&error);
            (mneme_core::encode_document_string(&document), false)
        }
    }
}

/// Withdraw a write whose deadline passed, reporting whether it ran.
fn abandon(state: &AtomicU8) -> mneme_api::CallResponse {
    match state.compare_exchange(QUEUED, ABANDONED, Ordering::AcqRel, Ordering::Acquire) {
        Ok(_) => refused(&not_executed()),
        Err(ABANDONED) => refused(&not_executed()),
        Err(_) => refused(&mneme_api::ApiError::new(
            mneme_api::ApiErrorCode::Unavailable,
            "the write deadline passed while it was executing; it may have committed",
        )),
    }
}

fn refused(error: &mneme_api::ApiError) -> mneme_api::CallResponse {
    mneme_api::CallResponse {
        value: mneme_api::error_document_for(error),
        ok: false,
    }
}

fn writer_unavailable() -> mneme_api::ApiError {
    mneme_api::ApiError::new(
        mneme_api::ApiErrorCode::Unavailable,
        "the write queue is unavailable",
    )
}

fn not_executed() -> mneme_api::ApiError {
    mneme_api::ApiError::new(
        mneme_api::ApiErrorCode::Cancelled,
        "the write deadline passed before it was executed; it was not executed",
    )
}

fn deadline_passed() -> mneme_api::ApiError {
    mneme_api::ApiError::new(
        mneme_api::ApiErrorCode::Unavailable,
        "the request deadline passed before it was answered",
    )
}

fn state_json(stamp: Stamp) -> serde_json::Value {
    let custody: String = stamp
        .custody
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    serde_json::json!({
        "revision": stamp.revision.to_hex(),
        "sequence": stamp.sequence,
        "generation": stamp.generation,
        "custody": custody,
        "restorePending": stamp.restore == Restore::Pending,
    })
}

#[cfg(test)]
#[path = "coordinator/tests.rs"]
mod tests;
