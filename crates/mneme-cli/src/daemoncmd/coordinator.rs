//! One hot coordinator per workspace root.
//!
//! Readers run concurrently, each on its own WAL read handle sharing one
//! verified-record cache. Writers are queued to one writer thread, so clients
//! never contend for the SQLite write lock. Warm read results are keyed by
//! `(revision, eligibility generation, scope, request)` and are served only
//! after the read has taken the workspace eligibility guard for the generation
//! it observed: an erasure barrier either waits for that read or advances
//! first and makes the guard fail, and a read never serves a warm result while
//! a publication (restore) is pending. Observing a new revision or generation
//! clears every warm result and broadcasts one invalidation event before any
//! read at the new state is answered.

use std::sync::atomic::{AtomicU64, Ordering};

use super::events::Hub;

/// Most warm results held at once; further results are computed, not cached.
const MAX_WARM_ENTRIES: usize = 512;

/// Writes waiting for the writer thread before callers block.
const WRITE_QUEUE_DEPTH: usize = 64;

/// How often a change made by another process is looked for.
const WATCH_INTERVAL: std::time::Duration = std::time::Duration::from_millis(200);

/// The authoritative state one read observed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Stamp {
    revision: mneme_core::WorkspaceRevisionId,
    sequence: u64,
    generation: u64,
}

impl Stamp {
    fn of(status: &mneme_store::WorkspaceStatus) -> Self {
        Self {
            revision: status.revision,
            sequence: status.sequence,
            generation: status.eligibility_generation,
        }
    }

    fn supersedes(self, observed: Self) -> bool {
        (self.generation, self.sequence) > (observed.generation, observed.sequence)
    }
}

/// Warm read results for the one observed state.
#[derive(Default)]
struct Warm {
    observed: Option<Stamp>,
    entries: std::collections::BTreeMap<String, mneme_core::Value>,
    events: u64,
}

#[derive(Default)]
struct Counters {
    hits: AtomicU64,
    misses: AtomicU64,
    invalidations: AtomicU64,
    writes: AtomicU64,
}

/// One queued mutation and where its answer goes.
struct WriteJob {
    scope: mneme_core::ScopeId,
    command: mneme_api::ApiCommand,
    reply: std::sync::mpsc::SyncSender<mneme_api::CallResponse>,
}

/// One validated API command and its request-identity-free cache text.
pub(super) struct Call<'a> {
    pub(super) command: &'a mneme_api::ApiCommand,
    pub(super) canonical: &'a str,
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
    /// Load the session, recover the workspace and start the writer and watcher.
    pub(super) fn start(session: &std::path::Path) -> Result<std::sync::Arc<Self>, String> {
        let loaded =
            mneme_api::LocalSession::load(session).map_err(|error| format!("session: {error}"))?;
        let root = std::fs::canonicalize(&loaded.workspace_root)
            .map_err(|error| format!("workspace root: {error}"))?;
        let cache = mneme_store::SharedRecordCache::new();
        let mut workspace = open(&root, &cache)?;
        if let Err(error) = workspace.recover() {
            eprintln!("mnemed: recovery failed: {error}");
        }
        let status = workspace.status().map_err(|error| error.to_string())?;
        let (writer, queue) = std::sync::mpsc::sync_channel(WRITE_QUEUE_DEPTH);
        let coordinator = std::sync::Arc::new(Self {
            session: session.to_path_buf(),
            root,
            cache,
            warm: std::sync::Mutex::new(Warm {
                observed: Some(Stamp::of(&status)),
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
    pub(super) fn execute(
        &self,
        scope: &mneme_core::ScopeId,
        call: &Call<'_>,
    ) -> mneme_api::CallResponse {
        if cacheable_read(call.command) {
            match self.service_for(scope) {
                Ok(service) => self.read(&service, scope, call),
                Err(error) => refused(&error),
            }
        } else {
            self.write(scope, call.command)
        }
    }

    /// Serve one read, warm when the authoritative state still matches.
    fn read(
        &self,
        service: &mneme_api::ApiService,
        scope: &mneme_core::ScopeId,
        call: &Call<'_>,
    ) -> mneme_api::CallResponse {
        let Ok(workspace) = open(&self.root, &self.cache) else {
            return self.cold(service, call);
        };
        let Ok(status) = workspace.status() else {
            return self.cold(service, call);
        };
        // Held until this read is answered: a barrier waits for it, or
        // advanced first and this read is served cold by the engine instead.
        let Ok(_barrier) = workspace.eligibility_guard(status.eligibility_generation) else {
            return self.cold(service, call);
        };
        let stamp = Stamp::of(&status);
        let current = self.observe(stamp);
        let unchanged = || {
            workspace
                .current_revision()
                .is_ok_and(|revision| revision == stamp.revision)
        };
        let warmable = current && status.pending_publications == 0 && unchanged();
        let key = warm_key(stamp, scope, call.canonical);
        if warmable && let Some(value) = self.lookup(&key) {
            self.counters.hits.fetch_add(1, Ordering::Relaxed);
            let value = with_request_id(value, call.command.request_id());
            return mneme_api::CallResponse { value, ok: true };
        }
        let response = self.cold(service, call);
        if warmable && response.ok && unchanged() {
            self.store(stamp, key, &response.value);
        }
        response
    }

    fn cold(&self, service: &mneme_api::ApiService, call: &Call<'_>) -> mneme_api::CallResponse {
        self.counters.misses.fetch_add(1, Ordering::Relaxed);
        service.execute(call.command)
    }

    /// Queue one mutation for the writer thread and wait for its answer.
    fn write(
        &self,
        scope: &mneme_core::ScopeId,
        command: &mneme_api::ApiCommand,
    ) -> mneme_api::CallResponse {
        let (reply, answer) = std::sync::mpsc::sync_channel(1);
        let job = WriteJob {
            scope: scope.clone(),
            command: command.clone(),
            reply,
        };
        if self.writer.send(job).is_err() {
            return refused(&writer_unavailable());
        }
        answer
            .recv()
            .unwrap_or_else(|_| refused(&writer_unavailable()))
    }

    /// The writer thread: one mutation at a time, then invalidate and notify
    /// before the writer's own client hears the outcome.
    fn write_loop(&self, queue: &std::sync::mpsc::Receiver<WriteJob>) {
        for job in queue {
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

    /// Notice changes committed by other processes.
    fn watch_loop(&self) {
        let mut handle: Option<mneme_store::Workspace> = None;
        loop {
            std::thread::sleep(WATCH_INTERVAL);
            if handle.is_none() {
                handle = open(&self.root, &self.cache).ok();
            }
            match handle.as_ref().map(mneme_store::Workspace::status) {
                Some(Ok(status)) => {
                    self.observe(Stamp::of(&status));
                }
                Some(Err(_)) => handle = None,
                None => {}
            }
        }
    }

    /// Re-read the authoritative state and observe it.
    fn refresh(&self) {
        if let Ok(workspace) = open(&self.root, &self.cache)
            && let Ok(status) = workspace.status()
        {
            self.observe(Stamp::of(&status));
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
        warm.entries.clear();
        warm.observed = Some(stamp);
        warm.events = warm.events.saturating_add(1);
        self.counters.invalidations.fetch_add(1, Ordering::Relaxed);
        self.events
            .publish(&invalidation(warm.events, previous, stamp));
        true
    }

    fn lookup(&self, key: &str) -> Option<mneme_core::Value> {
        self.warm().entries.get(key).cloned()
    }

    fn store(&self, stamp: Stamp, key: String, value: &mneme_core::Value) {
        let mut warm = self.warm();
        if warm.observed == Some(stamp) && warm.entries.len() < MAX_WARM_ENTRIES {
            warm.entries.insert(key, value.clone());
        }
    }

    /// The warm state, discarded entirely if a thread stopped while holding it.
    fn warm(&self) -> std::sync::MutexGuard<'_, Warm> {
        match self.warm.lock() {
            Ok(guard) => guard,
            Err(poisoned) => {
                let mut guard = poisoned.into_inner();
                guard.entries.clear();
                guard.observed = None;
                self.warm.clear_poison();
                guard
            }
        }
    }

    /// Register a subscriber and its first event, atomically with publishing.
    pub(super) fn subscribe(
        &self,
    ) -> Option<(
        std::sync::mpsc::Receiver<serde_json::Value>,
        serde_json::Value,
    )> {
        let warm = self.warm();
        let receiver = self.events.subscribe()?;
        let ready = serde_json::json!({
            "kind": "ready",
            "sequence": warm.events,
            "state": warm.observed.map(state_json),
        });
        Some((receiver, ready))
    }

    /// Revision, generation and counters; never vault content.
    pub(super) fn status(&self) -> serde_json::Value {
        self.refresh();
        let warm = self.warm();
        serde_json::json!({
            "state": warm.observed.map(state_json),
            "events": warm.events,
            "warmEntries": warm.entries.len() as u64,
            "warmHits": self.counters.hits.load(Ordering::Relaxed),
            "coldReads": self.counters.misses.load(Ordering::Relaxed),
            "invalidations": self.counters.invalidations.load(Ordering::Relaxed),
            "writes": self.counters.writes.load(Ordering::Relaxed),
            "subscribers": self.events.count(),
        })
    }
}

/// Operations whose answers depend only on the observed state and request.
///
/// Anything not listed, including any operation a newer engine adds, takes
/// the serialized writer path and is never served warm.
fn cacheable_read(command: &mneme_api::ApiCommand) -> bool {
    matches!(
        command,
        mneme_api::ApiCommand::Recall { .. }
            | mneme_api::ApiCommand::Explain { .. }
            | mneme_api::ApiCommand::Resume { .. }
            | mneme_api::ApiCommand::ImageRead { .. }
            | mneme_api::ApiCommand::RecognitionRead { .. }
            | mneme_api::ApiCommand::ProposalInspect { .. }
            | mneme_api::ApiCommand::ReasonQuery { .. }
            | mneme_api::ApiCommand::Capabilities { .. }
    )
}

fn open(
    root: &std::path::Path,
    cache: &mneme_store::SharedRecordCache,
) -> Result<mneme_store::Workspace, String> {
    let config = mneme_store::WorkspaceConfig::new(
        Box::new(mneme_store::SystemClock),
        Box::new(mneme_store::NoFaults),
    );
    mneme_store::Workspace::open_with_cache(root, config, cache.clone())
        .map_err(|error| error.to_string())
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

fn state_json(stamp: Stamp) -> serde_json::Value {
    serde_json::json!({
        "revision": stamp.revision.to_hex(),
        "sequence": stamp.sequence,
        "generation": stamp.generation,
    })
}

fn invalidation(sequence: u64, previous: Option<Stamp>, current: Stamp) -> serde_json::Value {
    let barrier = previous.is_some_and(|previous| previous.generation != current.generation);
    serde_json::json!({
        "kind": "invalidate",
        "sequence": sequence,
        "barrier": barrier,
        "state": state_json(current),
    })
}
