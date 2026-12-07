//! One hot coordinator per workspace root.
//!
//! Readers run concurrently, each on its own WAL read handle sharing one
//! verified-record cache. Writers are queued to one writer thread, so clients
//! never contend for the SQLite write lock.
//!
//! A read first takes the workspace eligibility guard on a fresh handle, so an
//! erasure barrier either waits for it or advances first (and the read then
//! observes again, a bounded number of times). Under the guard it observes the
//! authoritative [`Stamp`]: revision, sequence, eligibility generation, the
//! restore gate, and a custody digest over the suppression state and every
//! granted scope's key-puncture barriers, so a same-generation puncture or
//! suppression change is noticed like any other. A pending restore clears the
//! warm results and answers with the engine's own denial before any cached
//! content is considered. Warm results are keyed by the stamp, scope and
//! request, and are budgeted in entries and encoded bytes; path-dependent
//! recalls (a rule bundle named by path) are always computed, never cached.
//!
//! Ordering contract: observing a new stamp clears every warm result and
//! **enqueues** one invalidation event to every registered subscriber under
//! the same lock, and a cold answer re-observes the state afterwards, so the
//! invalidation for any state a response can reflect is enqueued before that
//! response is written. Delivery to a subscriber is asynchronous; a client may
//! read a response before the event that preceded it in the daemon. The guard
//! a read was answered under travels with its [`Answer`] as a [`Fence`] and is
//! released only after the transport has written and flushed the response, so
//! a forget cannot commit while an older answer is still being sent.

use std::sync::atomic::{AtomicU8, AtomicU64, Ordering};

use sha2::Digest as _;

use super::events::Hub;

/// Most warm results held at once; further results are computed, not cached.
const MAX_WARM_ENTRIES: usize = 512;

/// Most encoded bytes held across every warm result.
const MAX_WARM_BYTES: u64 = 64 * 1024 * 1024;

/// Largest single encoded result that is cached.
const MAX_ENTRY_BYTES: u64 = 1024 * 1024;

/// Writes waiting for the writer thread before callers wait.
const WRITE_QUEUE_DEPTH: usize = 64;

/// Observations one read may make while barriers keep advancing.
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
/// A queued write its caller gave up on before it started.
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
    fn supersedes(self, observed: Self) -> bool {
        (self.generation, self.sequence) > (observed.generation, observed.sequence)
    }

    /// Whether moving from `self` to `next` changes what may be served.
    fn custody_moved(self, next: Self) -> bool {
        (self.generation, self.custody, self.restore)
            != (next.generation, next.custody, next.restore)
    }
}

/// Warm read results for the one observed state and their encoded size.
#[derive(Default)]
struct Warm {
    observed: Option<Stamp>,
    entries: std::collections::BTreeMap<String, mneme_core::Value>,
    bytes: u64,
    events: u64,
}

impl Warm {
    fn clear(&mut self) {
        self.entries.clear();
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

/// One queued mutation, its lifecycle, and where its answer goes.
struct WriteJob {
    scope: mneme_core::ScopeId,
    command: mneme_api::ApiCommand,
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

/// A read whose observation was overtaken by an advancing barrier.
struct Moved;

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

/// One answer and the fence that must outlive its delivery.
pub(super) struct Answer {
    pub(super) response: mneme_api::CallResponse,
    pub(super) fence: Fence,
}

impl Answer {
    fn unfenced(response: mneme_api::CallResponse) -> Self {
        Self {
            response,
            fence: Fence::default(),
        }
    }
}

/// The hot per-workspace state shared by every connection.
pub(super) struct Coordinator {
    session: std::path::PathBuf,
    root: std::path::PathBuf,
    cache: mneme_store::SharedRecordCache,
    warm: std::sync::Mutex<Warm>,
    counters: Counters,
    events: Hub,
    writer: std::sync::mpsc::SyncSender<WriteJob>,
}

impl Coordinator {
    /// Load the session, recover the workspace and start the writer and
    /// watcher; a recovery or integrity failure refuses to start.
    pub(super) fn start(session: &std::path::Path) -> Result<std::sync::Arc<Self>, String> {
        let loaded =
            mneme_api::LocalSession::load(session).map_err(|error| format!("session: {error}"))?;
        let root = std::fs::canonicalize(&loaded.workspace_root)
            .map_err(|error| format!("workspace root: {error}"))?;
        let cache = mneme_store::SharedRecordCache::new();
        let mut workspace = open(&root, &cache).map_err(|error| error.to_string())?;
        workspace
            .recover()
            .map_err(|error| format!("workspace recovery failed: {error}"))?;
        let (stamp, _) = authoritative(&workspace, session).map_err(|error| error.to_string())?;
        let (writer, queue) = std::sync::mpsc::sync_channel(WRITE_QUEUE_DEPTH);
        let coordinator = std::sync::Arc::new(Self {
            session: session.to_path_buf(),
            root,
            cache,
            warm: std::sync::Mutex::new(Warm {
                observed: Some(stamp),
                ..Warm::default()
            }),
            counters: Counters::default(),
            events: Hub::default(),
            writer,
        });
        let writing = std::sync::Arc::clone(&coordinator);
        let _writer = std::thread::Builder::new()
            .name("mnemed-writer".to_owned())
            .spawn(move || writing.write_loop(&queue))
            .map_err(|error| format!("start writer: {error}"))?;
        let watching = std::sync::Arc::clone(&coordinator);
        let _watcher = std::thread::Builder::new()
            .name("mnemed-watcher".to_owned())
            .spawn(move || watching.watch_loop())
            .map_err(|error| format!("start watcher: {error}"))?;
        Ok(coordinator)
    }

    /// Require the session file, read now, to still grant `scope` here.
    pub(super) fn admit(&self, scope: &mneme_core::ScopeId) -> Result<(), mneme_api::ApiError> {
        self.service_for(scope).map(drop)
    }

    /// A service authorized for exactly `scope`, never the whole grant.
    ///
    /// The session document is re-read for every call, so a scope removed
    /// from it stops being served without restarting the daemon.
    fn service_for(
        &self,
        scope: &mneme_core::ScopeId,
    ) -> Result<mneme_api::ApiService, mneme_api::ApiError> {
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
        let scoped = mneme_api::LocalSession::for_scope(session.principal, root, scope.clone())?;
        Ok(mneme_api::ApiService::new(scoped).with_record_cache(self.cache.clone()))
    }

    /// Execute one command for a connection bound to `scope`.
    pub(super) fn execute(&self, scope: &mneme_core::ScopeId, call: &Call<'_>) -> Answer {
        match route(call.command) {
            Route::Write => Answer::unfenced(self.write(scope, call)),
            route => match self.service_for(scope) {
                Ok(service) => self.read(&service, scope, call, route),
                Err(error) => Answer::unfenced(refused(&error)),
            },
        }
    }

    /// Serve one read, observing again while barriers keep advancing.
    fn read(
        &self,
        service: &mneme_api::ApiService,
        scope: &mneme_core::ScopeId,
        call: &Call<'_>,
        route: Route,
    ) -> Answer {
        for _ in 0..MAX_OBSERVATIONS {
            if call.deadline.passed() {
                return Answer::unfenced(refused(&deadline_passed()));
            }
            if let Ok(answer) = self.attempt(service, scope, call, route) {
                return answer;
            }
        }
        Answer::unfenced(refused(&mneme_api::ApiError::new(
            mneme_api::ApiErrorCode::Unavailable,
            "erasure barriers kept advancing; retry the read",
        )))
    }

    /// One observation and answer under the eligibility guard.
    fn attempt(
        &self,
        service: &mneme_api::ApiService,
        scope: &mneme_core::ScopeId,
        call: &Call<'_>,
        route: Route,
    ) -> Result<Answer, Moved> {
        let store_failure = |failure| {
            Ok(Answer::unfenced(refused(&mneme_api::ApiError::from_store(
                failure,
            ))))
        };
        let workspace = match open(&self.root, &self.cache) {
            Ok(workspace) => workspace,
            Err(failure) => return store_failure(failure),
        };
        let guard = match workspace
            .eligibility_generation()
            .and_then(|generation| workspace.eligibility_guard(generation))
        {
            Ok(guard) => guard,
            Err(mneme_store::Failure::BarrierAdvanced { .. }) => return Err(Moved),
            Err(failure) => return store_failure(failure),
        };
        let (stamp, denial) = match authoritative(&workspace, &self.session) {
            Ok(observed) => observed,
            Err(failure) => return store_failure(failure),
        };
        let current = self.observe(stamp);
        let fence = Fence {
            _guard: Some(guard),
        };
        if let Some(denial) = denial {
            self.warm().clear();
            let response = refused(&mneme_api::ApiError::from_store(denial));
            return Ok(Answer { response, fence });
        }
        let key = (route == Route::Warm && current).then(|| warm_key(stamp, scope, call.canonical));
        if let Some(value) = key.as_deref().and_then(|key| self.lookup(key)) {
            self.counters.hits.fetch_add(1, Ordering::Relaxed);
            let value = with_request_id(value, call.command.request_id());
            let response = mneme_api::CallResponse { value, ok: true };
            return Ok(Answer { response, fence });
        }
        self.counters.misses.fetch_add(1, Ordering::Relaxed);
        let response = service.execute(call.command);
        // Observed again before answering: an invalidation for any state the
        // answer can reflect is queued before the answer is written.
        if self.refresh() == Some(stamp)
            && response.ok
            && let Some(key) = key
        {
            self.store(stamp, key, &response.value);
        }
        Ok(Answer { response, fence })
    }

    /// Queue one mutation and wait for its answer within the deadline.
    ///
    /// A write still queued when the deadline passes is withdrawn and refused
    /// as `cancelled` (never executed); one the writer already started is
    /// reported `unavailable` because it may still commit.
    fn write(&self, scope: &mneme_core::ScopeId, call: &Call<'_>) -> mneme_api::CallResponse {
        let state = std::sync::Arc::new(AtomicU8::new(QUEUED));
        let (reply, answer) = std::sync::mpsc::sync_channel(1);
        let mut job = WriteJob {
            scope: scope.clone(),
            command: call.command.clone(),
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

    /// The writer thread: one mutation at a time, then invalidate and notify
    /// before the writer's own client hears the outcome.
    fn write_loop(&self, queue: &std::sync::mpsc::Receiver<WriteJob>) {
        for job in queue {
            let started =
                job.state
                    .compare_exchange(QUEUED, STARTED, Ordering::AcqRel, Ordering::Acquire);
            if started.is_err() {
                continue;
            }
            let response = match self.service_for(&job.scope) {
                Ok(service) => service.execute(&job.command),
                Err(error) => refused(&error),
            };
            self.counters.writes.fetch_add(1, Ordering::Relaxed);
            self.refresh();
            if job.reply.send(response).is_err() {
                eprintln!("mnemed: a writer's client left before its answer");
            }
        }
    }

    /// Notice changes committed by other processes, including a restore
    /// marker, which only a freshly opened handle reports.
    fn watch_loop(&self) {
        loop {
            std::thread::sleep(WATCH_INTERVAL);
            self.refresh();
        }
    }

    /// Re-read the authoritative state on a fresh handle and observe it.
    ///
    /// When the state cannot be read, every warm result is discarded and an
    /// unknown-state invalidation is published instead, so a failure can
    /// never leave a stale result servable.
    fn refresh(&self) -> Option<Stamp> {
        let observed = open(&self.root, &self.cache)
            .and_then(|workspace| authoritative(&workspace, &self.session));
        match observed {
            Ok((stamp, _)) => {
                self.observe(stamp);
                Some(stamp)
            }
            Err(failure) => {
                self.lose_track(&failure.to_string());
                None
            }
        }
    }

    /// Record `stamp` as observed; whether it is the current state.
    ///
    /// A newer state clears every warm result and publishes its invalidation
    /// under the same lock, so the event is queued before any read at the new
    /// state can be answered.
    fn observe(&self, stamp: Stamp) -> bool {
        let mut warm = self.warm();
        let previous = warm.observed;
        if let Some(observed) = previous {
            if observed == stamp {
                return true;
            }
            if observed.supersedes(stamp) {
                return false;
            }
        }
        warm.clear();
        warm.observed = Some(stamp);
        self.announce(
            &mut warm,
            previous.is_none_or(|previous| previous.custody_moved(stamp)),
            Some(stamp),
        );
        true
    }

    /// Forget the observed state after it could not be read.
    fn lose_track(&self, error: &str) {
        let mut warm = self.warm();
        if warm.observed.take().is_none() {
            return;
        }
        eprintln!("mnemed: cannot observe the workspace state: {error}");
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

    fn lookup(&self, key: &str) -> Option<mneme_core::Value> {
        self.warm().entries.get(key).cloned()
    }

    /// Cache `value` for `stamp` within the entry and byte budgets.
    fn store(&self, stamp: Stamp, key: String, value: &mneme_core::Value) {
        if stamp.restore != Restore::Clear {
            return;
        }
        let encoded = mneme_core::encode_document_string(value).len();
        let Ok(bytes) = u64::try_from(encoded.saturating_add(key.len())) else {
            return;
        };
        if bytes > MAX_ENTRY_BYTES {
            return;
        }
        let mut warm = self.warm();
        let fits = warm.bytes.saturating_add(bytes) <= MAX_WARM_BYTES
            && warm.entries.len() < MAX_WARM_ENTRIES
            && !warm.entries.contains_key(&key);
        if warm.observed == Some(stamp) && fits {
            warm.bytes = warm.bytes.saturating_add(bytes);
            warm.entries.insert(key, value.clone());
        }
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
    pub(super) fn subscribe(&self) -> Option<(super::events::Subscription<'_>, serde_json::Value)> {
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
    pub(super) fn status(&self) -> serde_json::Value {
        self.refresh();
        let warm = self.warm();
        serde_json::json!({
            "state": warm.observed.map(state_json),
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
/// Only operations whose answers depend on nothing but the observed state and
/// the request are served warm. A recall that names its rule bundle by path
/// reads that file, so it is computed every time. Anything not listed,
/// including any operation a newer engine adds, takes the serialized writer
/// path and is never served warm.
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

/// The authoritative stamp `workspace` reports, and the engine's restore
/// denial while a restore is pending.
fn authoritative(
    workspace: &mneme_store::Workspace,
    session: &std::path::Path,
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
        custody: custody(workspace, session)?,
        restore: if denial.is_some() {
            Restore::Pending
        } else {
            Restore::Clear
        },
    };
    Ok((stamp, denial))
}

/// A digest over the suppression state and the key-puncture barriers of every
/// scope the session grants now.
///
/// Neither a direct key puncture nor its barrier record advances the
/// eligibility generation, so both are bound here explicitly.
fn custody(
    workspace: &mneme_store::Workspace,
    session: &std::path::Path,
) -> Result<[u8; 32], mneme_store::Failure> {
    let mut hasher = sha2::Sha256::new();
    hasher.update(workspace.suppression_state_digest()?.as_bytes());
    let scopes: Vec<mneme_core::ScopeId> = mneme_api::LocalSession::load(session)
        .map(|loaded| loaded.scopes().cloned().collect())
        .unwrap_or_default();
    for scope in &scopes {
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

/// A warm answer re-addressed to the caller's own request identity.
fn with_request_id(value: mneme_core::Value, request_id: &str) -> mneme_core::Value {
    let Some(entries) = value.as_dictionary() else {
        return value;
    };
    let mut entries = entries.clone();
    entries.insert(
        mneme_core::Value::symbol("request-id"),
        mneme_core::Value::string(request_id),
    );
    mneme_core::Value::dictionary(entries)
}

/// Withdraw a write whose deadline passed, reporting whether it ran.
fn abandon(state: &AtomicU8) -> mneme_api::CallResponse {
    match state.compare_exchange(QUEUED, ABANDONED, Ordering::AcqRel, Ordering::Acquire) {
        Ok(_) => refused(&not_executed()),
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
