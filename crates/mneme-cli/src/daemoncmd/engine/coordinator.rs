//! One hot coordinator per workspace root.
//!
//! Readers run concurrently, each on its own WAL read handle sharing one
//! verified-record cache. Writers are queued to one writer thread, so clients
//! never contend for the SQLite write lock.
//!
//! A request is admitted by one read of the session, which yields an
//! [`Admission`]: a service authorized for exactly the requested scope. The
//! transport admits once and passes that admission through dispatch, so a
//! read is authorized by that one session read end to end. A write is
//! authorized again by the writer when it starts, deliberately: a scope
//! revoked while a write waited in the queue is refused, not executed.
//!
//! A read first takes the workspace eligibility guard, so an erasure barrier
//! either waits for it or advances first (and the read then observes again, a
//! bounded number of times). Only then, under the guard and on a handle opened
//! after it, does the read observe the authoritative [`Stamp`]: revision,
//! sequence, eligibility generation, the restore gate (which a handle reads
//! when it is opened), and a custody digest over the suppression state and
//! every scope the session grants with its key-puncture barriers. A pending
//! restore clears the warm results and answers with the engine's own denial
//! before any cached content is considered. Warm results are keyed by the
//! stamp, scope and request, held as their encoded bytes within entry and byte
//! budgets, bound to a complete manifest of the payload and key-tree files
//! (see [`super::payloads`]) captured before the answer was computed, cached
//! only when a capture taken after it is identical, captured again for every
//! hit, and served only while the stamp they were stored under is still the
//! one observed; path-dependent recalls (a rule bundle named by path) are
//! always computed, never cached, and so is every content read while any
//! granted scope encrypts its payloads (or the workspace holds key trees), so
//! decrypted plaintext is never held past the key that decrypted it. The request budget is checked after the guard is taken,
//! during every manifest capture, and immediately before the engine executes.
//!
//! Every observation is sampled and published in one serialized order, and
//! the session's grant list the custody digest binds is read inside that same
//! order, so the observation published last was also sampled last, from the
//! newest grant: a delayed sample can never pair an older grant with a newer
//! event sequence. Observing a new stamp clears every warm result and
//! **enqueues** one invalidation event to every registered subscriber under
//! the same lock. A computed answer is followed by a final observation; if
//! custody moved or cannot be read, the answer is discarded and the read
//! retried, so no answer leaves whose final custody check failed, and the
//! invalidation for any state a response can reflect is enqueued before that
//! response is written. Delivery to a subscriber is asynchronous; a client may
//! read a response before the event that preceded it in the daemon. The guard
//! a read was answered under travels with its [`Answer`] as a [`Fence`] and is
//! released only after the transport has written and flushed the response, so
//! a forget cannot commit while an older answer is still being sent.
//!
//! A queued write carries one job state that its expiry and the writer's
//! start compete for with a single compare-and-swap: exactly one wins, so an
//! expired write never starts and only a write that started is ever reported
//! as possibly committed. The job is registered with the request's deadline,
//! so the watchdog that fires it expires the job itself.
//!
//! The writer and watcher threads share only the coordinator's state, never
//! the handle that owns the write queue's one sender: dropping that handle
//! disconnects the queue and raises the watcher's stop flag, and a startup
//! that fails after the writer started stops and joins it before reporting.

use sha2::Digest as _;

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
    /// Whether any granted scope encrypts its payloads (or the workspace
    /// holds key trees at all); content reads are then always computed,
    /// never served warm.
    is_encrypted: bool,
}

impl Stamp {
    /// Whether moving from `self` to `next` changes what may be served.
    fn custody_moved(self, next: Self) -> bool {
        (self.generation, self.custody, self.restore)
            != (next.generation, next.custody, next.restore)
    }
}

/// Warm read results for the one observed state, the manifest they were
/// computed against, and their encoded size.
#[derive(Default)]
struct Warm {
    observed: Option<Stamp>,
    entries: std::collections::BTreeMap<String, super::cache::Encoded>,
    payloads: Option<std::sync::Arc<super::payloads::Manifest>>,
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
    hits: std::sync::atomic::AtomicU64,
    misses: std::sync::atomic::AtomicU64,
    invalidations: std::sync::atomic::AtomicU64,
    writes: std::sync::atomic::AtomicU64,
}

/// One queued mutation payload executed by the single writer thread.
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
enum WritePayload {
    Api(mneme_api::ApiCommand),
    Branch(mneme_cli::branches::mcp::ParsedBranchCall),
    Playbook(mneme_cli::playbooks::mcp::ParsedPlaybookCall),
    ScopePolicyPromote(mneme_cli::scopepolicy::mcp::ParsedPromoteClaimCall),
}

/// Reply delivered from the single writer thread.
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
enum WriteReply {
    Api(mneme_api::CallResponse),
    Branch { text: String, ok: bool },
    Playbook { text: String, ok: bool },
    ScopePolicy { text: String, ok: bool },
}

/// One queued mutation, the budget it must start within, the one state its
/// expiry and its start compete for, and where its answer goes.
struct WriteJob {
    scope: mneme_core::ScopeId,
    payload: WritePayload,
    deadline: super::wire::Deadline,
    state: std::sync::Arc<super::wire::Job>,
    reply: std::sync::mpsc::SyncSender<WriteReply>,
}

/// How a command is served.
#[derive(Clone, Copy, PartialEq, Eq)]
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
enum Route {
    /// A content read, answered warm when the observed state still matches
    /// and no granted scope encrypts its payloads.
    Warm,
    /// A read of daemon metadata only, answered warm whenever the observed
    /// state still matches.
    Metadata,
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

/// Why the authoritative state could not be sampled.
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
enum Unsampled {
    /// The session document could not be read.
    Session(String),
    /// The workspace could not be read.
    Store(mneme_store::Failure),
}

impl Unsampled {
    /// The bounded refusal a read answers with.
    fn response(self) -> mneme_api::CallResponse {
        match self {
            Self::Session(_) => refused(&session_unavailable()),
            Self::Store(failure) => refused(&mneme_api::ApiError::from_store(failure)),
        }
    }

    /// What the operator log reports.
    fn detail(&self) -> String {
        match self {
            Self::Session(error) => format!("session: {error}"),
            Self::Store(failure) => failure.to_string(),
        }
    }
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
    guard: Option<mneme_store::coordinator::CommitGuard>,
}

impl Fence {
    /// Whether delivering the answer holds off a waiting barrier.
    pub(super) fn is_held(&self) -> bool {
        self.guard.is_some()
    }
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

/// A request admitted by one read of the session: a service authorized for
/// exactly its scope, never the whole grant.
pub(super) struct Admission {
    scope: mneme_core::ScopeId,
    principal: String,
    service: mneme_api::ApiService,
}

impl Admission {
    /// The one scope this admission serves.
    pub(super) fn scope(&self) -> &mneme_core::ScopeId {
        &self.scope
    }
}

/// The hot per-workspace daemon: shared state and the write queue's sender.
pub(super) struct Daemon {
    core: std::sync::Arc<Core>,
    writer: std::sync::mpsc::SyncSender<WriteJob>,
    stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

/// The state every connection, the writer and the watcher share.
struct Core {
    // Lock order: sampling -> warm -> the event hub's subscriber list; a
    // thread holding a later lock never takes an earlier one.
    session: std::path::PathBuf,
    root: std::path::PathBuf,
    /// Watches `root` for a payload or key tree appearing or vanishing, from
    /// before the first manifest is captured.
    sentinel: super::payloads::Sentinel,
    cache: mneme_store::SharedRecordCache,
    /// Stands for the caller's request identity inside cached encodings.
    placeholder: String,
    /// Serializes grant reads and sampling with publishing, so observations
    /// stay ordered.
    sampling: std::sync::Mutex<()>,
    warm: std::sync::Mutex<Warm>,
    /// Bounded warm standing-view cache for prospective memory DBSP watches.
    watches: std::sync::Mutex<mneme_cli::watches::WatchCache>,
    counters: Counters,
    events: super::events::Hub,
}

impl Daemon {
    /// Load the session, recover the workspace and start the writer and
    /// watcher; a recovery or integrity failure refuses to start, and a
    /// thread that cannot start leaves none running.
    pub(super) fn start(
        session: &std::path::Path,
        entropy: super::Entropy,
    ) -> Result<std::sync::Arc<Self>, String> {
        let core = std::sync::Arc::new(Core::recover(session, entropy)?);
        debug_assert_eq!(
            core.placeholder.len(),
            64,
            "the placeholder is one hex pair per nonce byte"
        );
        let (writer, queue) = std::sync::mpsc::sync_channel(WRITE_QUEUE_DEPTH);
        let writing = std::sync::Arc::clone(&core);
        let written = std::thread::Builder::new()
            .name("mnemed-writer".to_owned())
            .spawn(move || writing.write_loop(&queue))
            .map_err(|error| format!("start writer: {error}"))?;
        let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let watching = std::sync::Arc::clone(&core);
        let stopping = std::sync::Arc::clone(&stop);
        let watcher = std::thread::Builder::new()
            .name("mnemed-watcher".to_owned())
            .spawn(move || watching.watch_loop(&stopping));
        debug_assert!(
            !stop.load(std::sync::atomic::Ordering::Acquire),
            "the stop flag starts unset"
        );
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

    /// Admit one request for `scope` by reading the session now.
    pub(super) fn admit(
        &self,
        scope: &mneme_core::ScopeId,
    ) -> Result<Admission, mneme_api::ApiError> {
        self.core.admit(scope)
    }

    /// Execute one command under the admission the transport obtained.
    pub(super) fn execute(&self, admission: &Admission, call: &Call<'_>) -> Answer {
        match route(call.command) {
            Route::Write => Answer::unfenced(&self.write(&admission.scope, call)),
            route => self.core.read(admission, call, route),
        }
    }

    /// Compile one bounded context packet under the eligibility guard and
    /// custody verification of this coordinator.
    pub(super) fn compile_context(
        &self,
        admission: &Admission,
        request: &super::context::Request,
        deadline: &super::wire::Deadline,
    ) -> Answer {
        self.core.compile_context(admission, request, deadline)
    }

    /// Execute one read-only branch MCP call (`mneme_branch_list` / `mneme_branch_diff`)
    /// under the coordinator's eligibility guard and custody fence.
    pub(super) fn read_branch(
        &self,
        admission: &Admission,
        call: &mneme_cli::branches::mcp::ParsedBranchCall,
        deadline: &super::wire::Deadline,
    ) -> Answer {
        self.core.read_branch(admission, call, deadline)
    }

    /// Execute one mutating branch MCP call (`mneme_branch_create` / `merge` / `abort`)
    /// on the single serialized writer thread with cache invalidation.
    pub(super) fn write_branch(
        &self,
        scope: &mneme_core::ScopeId,
        call: &mneme_cli::branches::mcp::ParsedBranchCall,
        deadline: &super::wire::Deadline,
    ) -> Answer {
        let state = std::sync::Arc::new(super::wire::Job::queued());
        deadline.register(&state);
        let (reply, answer) = std::sync::mpsc::sync_channel(1);
        let job = WriteJob {
            scope: scope.clone(),
            payload: WritePayload::Branch(call.clone()),
            deadline: deadline.clone(),
            state: std::sync::Arc::clone(&state),
            reply,
        };
        if let Err(refusal) = self.enqueue(job, deadline) {
            return Answer::unfenced(&refusal);
        }
        loop {
            match answer.recv_timeout(REPLY_POLL) {
                Ok(WriteReply::Branch { text, ok }) => {
                    return Answer {
                        text,
                        ok,
                        fence: Fence::default(),
                    };
                }
                Ok(WriteReply::Playbook { .. } | WriteReply::ScopePolicy { .. }) => {
                    return Answer::unfenced(&refused(&writer_unavailable()));
                }
                Ok(WriteReply::Api(response)) => return Answer::unfenced(&response),
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
                    return Answer::unfenced(&abandoned(&state));
                }
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) if deadline.passed() => {
                    return Answer::unfenced(&withdraw(&state));
                }
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
            }
        }
    }

    /// Execute one read-only playbook MCP call (`mneme_playbook_list` / `inspect`)
    /// under the coordinator's eligibility guard and custody fence.
    pub(super) fn read_playbook(
        &self,
        admission: &Admission,
        call: &mneme_cli::playbooks::mcp::ParsedPlaybookCall,
        deadline: &super::wire::Deadline,
    ) -> Answer {
        self.core.read_playbook(admission, call, deadline)
    }

    /// Execute one mutating playbook MCP call (`mneme_playbook_create` / `reverify`)
    /// on the single serialized writer thread with cache invalidation.
    pub(super) fn write_playbook(
        &self,
        scope: &mneme_core::ScopeId,
        call: &mneme_cli::playbooks::mcp::ParsedPlaybookCall,
        deadline: &super::wire::Deadline,
    ) -> Answer {
        let state = std::sync::Arc::new(super::wire::Job::queued());
        deadline.register(&state);
        let (reply, answer) = std::sync::mpsc::sync_channel(1);
        let job = WriteJob {
            scope: scope.clone(),
            payload: WritePayload::Playbook(call.clone()),
            deadline: deadline.clone(),
            state: std::sync::Arc::clone(&state),
            reply,
        };
        if let Err(refusal) = self.enqueue(job, deadline) {
            return Answer::unfenced(&refusal);
        }
        loop {
            match answer.recv_timeout(REPLY_POLL) {
                Ok(WriteReply::Playbook { text, ok }) => {
                    return Answer {
                        text,
                        ok,
                        fence: Fence::default(),
                    };
                }
                Ok(WriteReply::Branch { .. } | WriteReply::ScopePolicy { .. }) => {
                    return Answer::unfenced(&refused(&writer_unavailable()));
                }
                Ok(WriteReply::Api(response)) => return Answer::unfenced(&response),
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
                    return Answer::unfenced(&abandoned(&state));
                }
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) if deadline.passed() => {
                    return Answer::unfenced(&withdraw(&state));
                }
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
            }
        }
    }

    /// Execute one read-only prospective watch MCP call (`mneme_watch_poll`)
    /// under the coordinator's eligibility guard and custody fence.
    pub(super) fn poll_watch(
        &self,
        admission: &Admission,
        call: &mneme_cli::watches::mcp::ParsedWatchCall,
        deadline: &super::wire::Deadline,
    ) -> Answer {
        self.core.poll_watch(admission, call, deadline)
    }

    /// Execute one read-only scope-tier MCP call (`mneme_scope_tier`) under
    /// the coordinator's eligibility guard and custody fence.
    pub(super) fn read_scope_tier(
        &self,
        admission: &Admission,
        call: &mneme_cli::scopepolicy::mcp::ParsedScopeTierCall,
        deadline: &super::wire::Deadline,
    ) -> Answer {
        self.core.read_scope_tier(admission, call, deadline)
    }

    /// Execute one mutating cross-tier promotion MCP call (`mneme_promote_claim`)
    /// on the single serialized writer thread with cache invalidation.
    pub(super) fn write_promote_claim(
        &self,
        call: &mneme_cli::scopepolicy::mcp::ParsedPromoteClaimCall,
        deadline: &super::wire::Deadline,
    ) -> Answer {
        let state = std::sync::Arc::new(super::wire::Job::queued());
        deadline.register(&state);
        let (reply, answer) = std::sync::mpsc::sync_channel(1);
        let job = WriteJob {
            scope: call.target_scope.clone(),
            payload: WritePayload::ScopePolicyPromote(call.clone()),
            deadline: deadline.clone(),
            state: std::sync::Arc::clone(&state),
            reply,
        };
        if let Err(refusal) = self.enqueue(job, deadline) {
            return Answer::unfenced(&refusal);
        }
        loop {
            match answer.recv_timeout(REPLY_POLL) {
                Ok(WriteReply::ScopePolicy { text, ok }) => {
                    return Answer {
                        text,
                        ok,
                        fence: Fence::default(),
                    };
                }
                Ok(WriteReply::Branch { .. } | WriteReply::Playbook { .. }) => {
                    return Answer::unfenced(&refused(&writer_unavailable()));
                }
                Ok(WriteReply::Api(response)) => return Answer::unfenced(&response),
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
                    return Answer::unfenced(&abandoned(&state));
                }
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) if deadline.passed() => {
                    return Answer::unfenced(&withdraw(&state));
                }
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
            }
        }
    }

    /// Canonical workspace root served by this coordinator.
    pub(super) fn workspace_root(&self) -> &std::path::Path {
        &self.core.root
    }
    /// Queue one mutation and wait for its answer within the deadline.
    ///
    /// The budget is checked before every enqueue attempt; a write still
    /// queued when it passes is expired (by the watchdog that fires the
    /// deadline, by its caller or by the writer, whichever reaches the job
    /// state first) and never executed; one the writer started first is
    /// reported `unavailable` because it may still commit.
    fn write(&self, scope: &mneme_core::ScopeId, call: &Call<'_>) -> mneme_api::CallResponse {
        let state = std::sync::Arc::new(super::wire::Job::queued());
        debug_assert!(!state.is_started(), "a queued job has not started");
        // The watchdog that fires this deadline expires the job itself.
        call.deadline.register(&state);
        debug_assert!(
            std::sync::Arc::strong_count(&state) >= 2,
            "the deadline holds the registered job"
        );
        let (reply, answer) = std::sync::mpsc::sync_channel(1);
        let job = WriteJob {
            scope: scope.clone(),
            payload: WritePayload::Api(call.command.clone()),
            deadline: call.deadline.clone(),
            state: std::sync::Arc::clone(&state),
            reply,
        };
        if let Err(refusal) = self.enqueue(job, call.deadline) {
            return refusal;
        }
        loop {
            match answer.recv_timeout(REPLY_POLL) {
                Ok(WriteReply::Api(response)) => return response,
                Ok(
                    WriteReply::Branch { .. }
                    | WriteReply::Playbook { .. }
                    | WriteReply::ScopePolicy { .. },
                ) => {
                    return refused(&writer_unavailable());
                }
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
                    return abandoned(&state);
                }
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) if call.deadline.passed() => {
                    return withdraw(&state);
                }
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
            }
        }
    }

    /// Hand `job` to the writer, checking the budget before every attempt.
    fn enqueue(
        &self,
        mut job: WriteJob,
        deadline: &super::wire::Deadline,
    ) -> Result<(), mneme_api::CallResponse> {
        loop {
            if deadline.passed() {
                return Err(refused(&not_executed()));
            }
            match self.writer.try_send(job) {
                Ok(()) => return Ok(()),
                Err(std::sync::mpsc::TrySendError::Disconnected(_)) => {
                    return Err(refused(&writer_unavailable()));
                }
                Err(std::sync::mpsc::TrySendError::Full(back)) => {
                    job = back;
                    std::thread::sleep(QUEUE_POLL);
                }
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

impl Drop for Daemon {
    /// Stop the watcher; the writer stops when the queue's sender drops next.
    fn drop(&mut self) {
        self.stop.store(true, std::sync::atomic::Ordering::Release);
    }
}

impl Core {
    /// Load the session, recover the workspace and take a first observation.
    fn recover(session: &std::path::Path, entropy: super::Entropy) -> Result<Self, String> {
        let loaded =
            mneme_api::LocalSession::load(session).map_err(|error| format!("session: {error}"))?;
        let scopes: Vec<mneme_core::ScopeId> = loaded.scopes().cloned().collect();
        let root = std::fs::canonicalize(&loaded.workspace_root)
            .map_err(|error| format!("workspace root: {error}"))?;
        debug_assert!(root.is_absolute(), "a canonical root is absolute");
        let cache = mneme_store::SharedRecordCache::new();
        let mut workspace = open(&root, &cache).map_err(|error| error.to_string())?;
        workspace
            .recover()
            .map_err(|error| format!("workspace recovery failed: {error}"))?;
        let (stamp, _) = authoritative(&workspace, &scopes).map_err(|error| error.to_string())?;
        let mut nonce = [0_u8; 32];
        entropy(&mut nonce).map_err(|error| format!("placeholder entropy: {error}"))?;
        let placeholder: String = nonce.iter().map(|byte| format!("{byte:02x}")).collect();
        debug_assert_eq!(
            placeholder.len(),
            64,
            "the placeholder is one hex pair per nonce byte"
        );
        Ok(Self {
            session: session.to_path_buf(),
            sentinel: super::payloads::Sentinel::watch(&root),
            root,
            cache,
            placeholder,
            sampling: std::sync::Mutex::new(()),
            warm: std::sync::Mutex::new(Warm {
                observed: Some(stamp),
                ..Warm::default()
            }),
            watches: std::sync::Mutex::new(mneme_cli::watches::WatchCache::new()),
            counters: Counters::default(),
            events: super::events::Hub::default(),
        })
    }

    /// Read the session once and admit `scope`.
    ///
    /// The session document is re-read for every request, so a scope removed
    /// from it stops being served without restarting the daemon, and a
    /// session that cannot be read refuses rather than admitting.
    fn admit(&self, scope: &mneme_core::ScopeId) -> Result<Admission, mneme_api::ApiError> {
        let session =
            mneme_api::LocalSession::load(&self.session).map_err(|_| session_unavailable())?;
        session.authorize(scope)?;
        let root =
            std::fs::canonicalize(&session.workspace_root).map_err(|_| session_unavailable())?;
        if root != self.root {
            return Err(session_unavailable());
        }
        let principal = session.principal.clone();
        let scoped = mneme_api::LocalSession::for_scope(session.principal, root, scope.clone())?;
        Ok(Admission {
            scope: scope.clone(),
            principal,
            service: mneme_api::ApiService::new(scoped).with_record_cache(self.cache.clone()),
        })
    }

    /// Compile one context packet under the eligibility guard and custody check.
    fn compile_context(
        &self,
        admission: &Admission,
        request: &super::context::Request,
        deadline: &super::wire::Deadline,
    ) -> Answer {
        for _ in 0..MAX_OBSERVATIONS {
            if deadline.passed() {
                return Answer::unfenced(&refused(&deadline_passed()));
            }
            if let Ok(answer) = self.attempt_compile_context(admission, request, deadline) {
                return answer;
            }
        }
        Answer::unfenced(&refused(&mneme_api::ApiError::new(
            mneme_api::ApiErrorCode::Unavailable,
            "erasure barriers or custody kept changing; retry the read",
        )))
    }

    fn attempt_compile_context(
        &self,
        admission: &Admission,
        request: &super::context::Request,
        deadline: &super::wire::Deadline,
    ) -> Result<Answer, Moved> {
        let store_failure = |failure| refused(&mneme_api::ApiError::from_store(failure));
        let guard = match self.guard() {
            Ok(guard) => guard,
            Err(Guarding::Moved) => return Err(Moved),
            Err(Guarding::Failed(failure)) => return Ok(Answer::unfenced(&store_failure(failure))),
        };
        if deadline.passed() {
            drop(guard);
            return Ok(Answer::unfenced(&refused(&deadline_passed())));
        }
        let fence = Fence { guard: Some(guard) };
        let (stamp, denial) = match self.sample() {
            Ok(observed) => observed,
            Err(unsampled) => return Ok(Answer::fenced(&unsampled.response(), fence)),
        };
        if let Some(denial) = denial {
            self.warm().clear();
            return Ok(Answer::fenced(&store_failure(denial), fence));
        }
        self.counters
            .misses
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let compiled = super::context::compile(
            &self.root,
            &self.cache,
            &admission.principal,
            request,
            stamp.generation,
        );
        let (after, _) = self.sample().map_err(|_| Moved)?;
        if stamp.custody_moved(after) {
            return Err(Moved);
        }
        match compiled {
            Ok(text) => {
                let over = u64::try_from(text.len())
                    .ok()
                    .is_none_or(|length| length > MAX_ANSWER_BYTES);
                if over {
                    let (text, ok) = oversized();
                    Ok(Answer { text, ok, fence })
                } else {
                    Ok(Answer {
                        text,
                        ok: true,
                        fence,
                    })
                }
            }
            Err(error) => Ok(Answer::fenced(&refused(&error), fence)),
        }
    }

    /// Execute a read-only branch call under the eligibility guard and custody check.
    fn read_branch(
        &self,
        admission: &Admission,
        call: &mneme_cli::branches::mcp::ParsedBranchCall,
        deadline: &super::wire::Deadline,
    ) -> Answer {
        for _ in 0..MAX_OBSERVATIONS {
            if deadline.passed() {
                return Answer::unfenced(&refused(&deadline_passed()));
            }
            if let Ok(answer) = self.attempt_read_branch(admission, call, deadline) {
                return answer;
            }
        }
        Answer::unfenced(&refused(&mneme_api::ApiError::new(
            mneme_api::ApiErrorCode::Unavailable,
            "erasure barriers or custody kept changing; retry the read",
        )))
    }

    fn attempt_read_branch(
        &self,
        _admission: &Admission,
        call: &mneme_cli::branches::mcp::ParsedBranchCall,
        deadline: &super::wire::Deadline,
    ) -> Result<Answer, Moved> {
        let store_failure = |failure| refused(&mneme_api::ApiError::from_store(failure));
        let guard = match self.guard() {
            Ok(guard) => guard,
            Err(Guarding::Moved) => return Err(Moved),
            Err(Guarding::Failed(failure)) => return Ok(Answer::unfenced(&store_failure(failure))),
        };
        if deadline.passed() {
            drop(guard);
            return Ok(Answer::unfenced(&refused(&deadline_passed())));
        }
        let fence = Fence { guard: Some(guard) };
        let (stamp, denial) = match self.sample() {
            Ok(observed) => observed,
            Err(unsampled) => return Ok(Answer::fenced(&unsampled.response(), fence)),
        };
        if let Some(denial) = denial {
            self.warm().clear();
            return Ok(Answer::fenced(&store_failure(denial), fence));
        }
        self.counters
            .misses
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let config = mneme_store::WorkspaceConfig::new(
            Box::new(mneme_store::SystemClock),
            Box::new(mneme_store::NoFaults),
        );
        let executed = mneme_store::Workspace::open_read_only_with_cache(
            &self.root,
            config,
            self.cache.clone(),
        )
        .map_err(mneme_api::ApiError::from_store)
        .and_then(|workspace| mneme_cli::branches::mcp::execute_read(&workspace, call));
        let (after, _) = self.sample().map_err(|_| Moved)?;
        if stamp.custody_moved(after) {
            return Err(Moved);
        }
        match executed {
            Ok(reply) => {
                let over = u64::try_from(reply.text.len())
                    .ok()
                    .is_none_or(|length| length > MAX_ANSWER_BYTES);
                if over {
                    let (text, ok) = oversized();
                    Ok(Answer { text, ok, fence })
                } else {
                    Ok(Answer {
                        text: reply.text,
                        ok: reply.ok,
                        fence,
                    })
                }
            }
            Err(error) => Ok(Answer::fenced(&refused(&error), fence)),
        }
    }

    /// Execute a read-only playbook call under the eligibility guard and custody check.
    fn read_playbook(
        &self,
        admission: &Admission,
        call: &mneme_cli::playbooks::mcp::ParsedPlaybookCall,
        deadline: &super::wire::Deadline,
    ) -> Answer {
        for _ in 0..MAX_OBSERVATIONS {
            if deadline.passed() {
                return Answer::unfenced(&refused(&deadline_passed()));
            }
            if let Ok(answer) = self.attempt_read_playbook(admission, call, deadline) {
                return answer;
            }
        }
        Answer::unfenced(&refused(&mneme_api::ApiError::new(
            mneme_api::ApiErrorCode::Unavailable,
            "erasure barriers or custody kept changing; retry the read",
        )))
    }

    fn attempt_read_playbook(
        &self,
        _admission: &Admission,
        call: &mneme_cli::playbooks::mcp::ParsedPlaybookCall,
        deadline: &super::wire::Deadline,
    ) -> Result<Answer, Moved> {
        let store_failure = |failure| refused(&mneme_api::ApiError::from_store(failure));
        let guard = match self.guard() {
            Ok(guard) => guard,
            Err(Guarding::Moved) => return Err(Moved),
            Err(Guarding::Failed(failure)) => return Ok(Answer::unfenced(&store_failure(failure))),
        };
        if deadline.passed() {
            drop(guard);
            return Ok(Answer::unfenced(&refused(&deadline_passed())));
        }
        let fence = Fence { guard: Some(guard) };
        let (stamp, denial) = match self.sample() {
            Ok(observed) => observed,
            Err(unsampled) => return Ok(Answer::fenced(&unsampled.response(), fence)),
        };
        if let Some(denial) = denial {
            self.warm().clear();
            return Ok(Answer::fenced(&store_failure(denial), fence));
        }
        self.counters
            .misses
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let config = mneme_store::WorkspaceConfig::new(
            Box::new(mneme_store::SystemClock),
            Box::new(mneme_store::NoFaults),
        );
        let executed = mneme_store::Workspace::open_read_only_with_cache(
            &self.root,
            config,
            self.cache.clone(),
        )
        .map_err(mneme_api::ApiError::from_store)
        .and_then(|mut workspace| mneme_cli::playbooks::mcp::execute_read(&mut workspace, call));
        let (after, _) = self.sample().map_err(|_| Moved)?;
        if stamp.custody_moved(after) {
            return Err(Moved);
        }
        match executed {
            Ok(reply) => {
                let over = u64::try_from(reply.text.len())
                    .ok()
                    .is_none_or(|length| length > MAX_ANSWER_BYTES);
                if over {
                    let (text, ok) = oversized();
                    Ok(Answer { text, ok, fence })
                } else {
                    Ok(Answer {
                        text: reply.text,
                        ok: reply.ok,
                        fence,
                    })
                }
            }
            Err(error) => Ok(Answer::fenced(&refused(&error), fence)),
        }
    }

    /// Execute a read-only watch poll under the eligibility guard and custody check.
    fn poll_watch(
        &self,
        admission: &Admission,
        call: &mneme_cli::watches::mcp::ParsedWatchCall,
        deadline: &super::wire::Deadline,
    ) -> Answer {
        for _ in 0..MAX_OBSERVATIONS {
            if deadline.passed() {
                return Answer::unfenced(&refused(&deadline_passed()));
            }
            if let Ok(answer) = self.attempt_poll_watch(admission, call, deadline) {
                return answer;
            }
        }
        Answer::unfenced(&refused(&mneme_api::ApiError::new(
            mneme_api::ApiErrorCode::Unavailable,
            "erasure barriers or custody kept changing; retry the read",
        )))
    }

    fn attempt_poll_watch(
        &self,
        _admission: &Admission,
        call: &mneme_cli::watches::mcp::ParsedWatchCall,
        deadline: &super::wire::Deadline,
    ) -> Result<Answer, Moved> {
        let store_failure = |failure| refused(&mneme_api::ApiError::from_store(failure));
        let guard = match self.guard() {
            Ok(guard) => guard,
            Err(Guarding::Moved) => return Err(Moved),
            Err(Guarding::Failed(failure)) => return Ok(Answer::unfenced(&store_failure(failure))),
        };
        if deadline.passed() {
            drop(guard);
            return Ok(Answer::unfenced(&refused(&deadline_passed())));
        }
        let fence = Fence { guard: Some(guard) };
        let (stamp, denial) = match self.sample() {
            Ok(observed) => observed,
            Err(unsampled) => return Ok(Answer::fenced(&unsampled.response(), fence)),
        };
        if let Some(denial) = denial {
            self.warm().clear();
            return Ok(Answer::fenced(&store_failure(denial), fence));
        }
        self.counters
            .misses
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let config = mneme_store::WorkspaceConfig::new(
            Box::new(mneme_store::SystemClock),
            Box::new(mneme_store::NoFaults),
        );
        let executed = mneme_store::Workspace::open_read_only_with_cache(
            &self.root,
            config,
            self.cache.clone(),
        )
        .map_err(mneme_api::ApiError::from_store)
        .and_then(|mut workspace| {
            let mut watches = super::events::lock(&self.watches);
            mneme_cli::watches::mcp::execute_read_cached(&mut watches, &mut workspace, call)
        });
        let (after, _) = self.sample().map_err(|_| Moved)?;
        if stamp.custody_moved(after) {
            super::events::lock(&self.watches).evict(&call.request);
            return Err(Moved);
        }
        match executed {
            Ok(reply) => {
                let over = u64::try_from(reply.text.len())
                    .ok()
                    .is_none_or(|length| length > MAX_ANSWER_BYTES);
                if over {
                    let (text, ok) = oversized();
                    Ok(Answer { text, ok, fence })
                } else {
                    Ok(Answer {
                        text: reply.text,
                        ok: reply.ok,
                        fence,
                    })
                }
            }
            Err(error) => Ok(Answer::fenced(&refused(&error), fence)),
        }
    }

    /// Execute a read-only `mneme_scope_tier` lookup under the eligibility guard and custody check.
    fn read_scope_tier(
        &self,
        admission: &Admission,
        call: &mneme_cli::scopepolicy::mcp::ParsedScopeTierCall,
        deadline: &super::wire::Deadline,
    ) -> Answer {
        for _ in 0..MAX_OBSERVATIONS {
            if deadline.passed() {
                return Answer::unfenced(&refused(&deadline_passed()));
            }
            if let Ok(answer) = self.attempt_read_scope_tier(admission, call, deadline) {
                return answer;
            }
        }
        Answer::unfenced(&refused(&mneme_api::ApiError::new(
            mneme_api::ApiErrorCode::Unavailable,
            "erasure barriers or custody kept changing; retry the read",
        )))
    }

    fn attempt_read_scope_tier(
        &self,
        _admission: &Admission,
        call: &mneme_cli::scopepolicy::mcp::ParsedScopeTierCall,
        deadline: &super::wire::Deadline,
    ) -> Result<Answer, Moved> {
        let store_failure = |failure| refused(&mneme_api::ApiError::from_store(failure));
        let guard = match self.guard() {
            Ok(guard) => guard,
            Err(Guarding::Moved) => return Err(Moved),
            Err(Guarding::Failed(failure)) => return Ok(Answer::unfenced(&store_failure(failure))),
        };
        if deadline.passed() {
            drop(guard);
            return Ok(Answer::unfenced(&refused(&deadline_passed())));
        }
        let fence = Fence { guard: Some(guard) };
        let (stamp, denial) = match self.sample() {
            Ok(observed) => observed,
            Err(unsampled) => return Ok(Answer::fenced(&unsampled.response(), fence)),
        };
        if let Some(denial) = denial {
            self.warm().clear();
            return Ok(Answer::fenced(&store_failure(denial), fence));
        }
        self.counters
            .misses
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let executed = mneme_cli::scopepolicy::mcp::execute_read(call);
        let (after, _) = self.sample().map_err(|_| Moved)?;
        if stamp.custody_moved(after) {
            return Err(Moved);
        }
        match executed {
            Ok(reply) => {
                let over = u64::try_from(reply.text.len())
                    .ok()
                    .is_none_or(|length| length > MAX_ANSWER_BYTES);
                if over {
                    let (text, ok) = oversized();
                    Ok(Answer { text, ok, fence })
                } else {
                    Ok(Answer {
                        text: reply.text,
                        ok: reply.ok,
                        fence,
                    })
                }
            }
            Err(error) => Ok(Answer::fenced(&refused(&error), fence)),
        }
    }

    /// Serve one read, observing again while barriers or custody keep moving.
    fn read(&self, admission: &Admission, call: &Call<'_>, route: Route) -> Answer {
        for _ in 0..MAX_OBSERVATIONS {
            if call.deadline.passed() {
                return Answer::unfenced(&refused(&deadline_passed()));
            }
            if let Ok(answer) = self.attempt(admission, call, route) {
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
    /// Lock boundary, pinned `mneme-core@0819287`: `eligibility_guard()` waits
    /// in a blocking `lock_shared()` with no deadline, so the caller rechecks
    /// its budget once it returns. In that revision `open_restored()` writes
    /// the restore marker, and `apply_key_puncture_barrier()` rewrites the
    /// key tree and records its barrier, under the exclusive workspace lock,
    /// so this guard holds both writers off until it is dropped. The daemon
    /// keeps the strictest order on its own side: `lock_shared()`, then a
    /// fresh observation of the restore marker and custody on a handle opened
    /// under the lock, then the answer, then write and flush, then unlock.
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
        admission: &Admission,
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
        let fence = Fence { guard: Some(guard) };
        debug_assert!(fence.is_held(), "the read is answered under the guard");
        let (stamp, denial) = match self.sample() {
            Ok(observed) => observed,
            Err(unsampled) => return Ok(Answer::fenced(&unsampled.response(), fence)),
        };
        if let Some(denial) = denial {
            self.warm().clear();
            return Ok(Answer::fenced(&store_failure(denial), fence));
        }
        let is_warm = match route {
            Route::Metadata => true,
            Route::Warm => !stamp.is_encrypted,
            Route::Cold | Route::Write => false,
        };
        let key = is_warm.then(|| warm_key(stamp, &admission.scope, call.canonical));
        debug_assert_eq!(key.is_some(), is_warm, "only a warm route carries a key");
        if let Some(addressed) = key.as_deref().and_then(|key| self.lookup(stamp, key, call)) {
            self.counters
                .hits
                .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let (text, ok) = addressed.map_or_else(|_| oversized(), |text| (text, true));
            return Ok(Answer { text, ok, fence });
        }
        self.cold(admission, call, (stamp, key), fence)
    }

    /// Compute one answer, then observe again before it may leave.
    fn cold(
        &self,
        admission: &Admission,
        call: &Call<'_>,
        (stamp, key): (Stamp, Option<String>),
        fence: Fence,
    ) -> Result<Answer, Moved> {
        // Captured before the answer is computed and compared with a capture
        // taken after it, so a file that changed while the engine read it
        // keeps the answer out of the warm results.
        let payloads = key
            .as_ref()
            .and_then(|_| self.payloads(stamp, call.deadline));
        // The capture may have spent the rest of the budget.
        if call.deadline.passed() {
            return Ok(Answer::fenced(&refused(&deadline_passed()), fence));
        }
        self.counters
            .misses
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        debug_assert!(
            self.counters
                .misses
                .load(std::sync::atomic::Ordering::Relaxed)
                > 0,
            "the cold read was counted"
        );
        let response = admission.service.execute(call.command);
        let (after, _) = self.sample().map_err(|_| Moved)?;
        if stamp.custody_moved(after) {
            return Err(Moved);
        }
        debug_assert_eq!(after.generation, stamp.generation, "custody did not move");
        let unmoved = payloads.filter(|before| {
            response.ok
                && after == stamp
                && super::payloads::Manifest::capture(&self.sentinel, call.deadline).as_ref()
                    == Some(&**before)
        });
        let stored = match (key, unmoved) {
            (Some(key), Some(payloads)) => {
                let request_id = call.command.request_id();
                self.store(stamp, key, (&response.value, request_id), &payloads)
            }
            (None, Some(_) | None) | (Some(_), None) => {
                Err(super::cache::EncodeError::NotCacheable)
            }
        };
        let (text, ok) = match stored {
            Ok(text) => (text, true),
            // Final: an encoding over its budget is never attempted again.
            Err(super::cache::EncodeError::OverBudget) => oversized(),
            Err(super::cache::EncodeError::NotCacheable) => encoded(&response),
        };
        Ok(Answer { text, ok, fence })
    }

    /// The writer thread: one mutation at a time, then invalidate and notify
    /// before the writer's own client hears the outcome.
    ///
    /// A job whose budget passed while it was queued is expired here before
    /// it starts; a job the watchdog or its caller expired first is answered
    /// as not executed without starting. The write is authorized again when
    /// it starts, not when it was queued.
    fn write_loop(&self, queue: &std::sync::mpsc::Receiver<WriteJob>) {
        for job in queue {
            if job.deadline.passed() {
                let _decided = job.state.expire();
            }
            // Whichever side expired it, an expired job is never started.
            if !job.state.start() {
                debug_assert!(job.state.is_expired(), "a job not started expired");
                if job
                    .reply
                    .send(WriteReply::Api(refused(&not_executed())))
                    .is_err()
                {
                    eprintln!("mnemed: an expired writer's client left before its answer");
                }
                continue;
            }
            let reply = match job.payload {
                WritePayload::Api(command) => {
                    let response = match self.admit(&job.scope) {
                        Ok(admission) => admission.service.execute(&command),
                        Err(error) => refused(&error),
                    };
                    WriteReply::Api(response)
                }
                WritePayload::Branch(call) => match self.admit(&job.scope) {
                    Ok(admission) => {
                        let executed = open(&self.root, &self.cache)
                            .map_err(mneme_api::ApiError::from_store)
                            .and_then(|mut workspace| {
                                mneme_cli::branches::mcp::execute_write(
                                    &mut workspace,
                                    &admission.principal,
                                    &call,
                                )
                            });
                        match executed {
                            Ok(branch_reply) => WriteReply::Branch {
                                text: branch_reply.text,
                                ok: branch_reply.ok,
                            },
                            Err(error) => WriteReply::Api(refused(&error)),
                        }
                    }
                    Err(error) => WriteReply::Api(refused(&error)),
                },
                WritePayload::Playbook(call) => match self.admit(&job.scope) {
                    Ok(admission) => {
                        let executed = open(&self.root, &self.cache)
                            .map_err(mneme_api::ApiError::from_store)
                            .and_then(|mut workspace| {
                                mneme_cli::playbooks::mcp::execute_write(
                                    &mut workspace,
                                    &admission.principal,
                                    &call,
                                )
                            });
                        match executed {
                            Ok(playbook_reply) => WriteReply::Playbook {
                                text: playbook_reply.text,
                                ok: playbook_reply.ok,
                            },
                            Err(error) => WriteReply::Api(refused(&error)),
                        }
                    }
                    Err(error) => WriteReply::Api(refused(&error)),
                },
                WritePayload::ScopePolicyPromote(call) => {
                    match self.admit(&call.source_scope).and_then(|source_admission| {
                        self.admit(&call.target_scope).map(|_| source_admission)
                    }) {
                        Ok(admission) => {
                            let executed = open(&self.root, &self.cache)
                                .map_err(mneme_api::ApiError::from_store)
                                .and_then(|mut workspace| {
                                    mneme_cli::scopepolicy::mcp::execute_write(
                                        &mut workspace,
                                        &admission.principal,
                                        &call,
                                    )
                                });
                            match executed {
                                Ok(policy_reply) => WriteReply::ScopePolicy {
                                    text: policy_reply.text,
                                    ok: policy_reply.ok,
                                },
                                Err(error) => WriteReply::Api(refused(&error)),
                            }
                        }
                        Err(error) => WriteReply::Api(refused(&error)),
                    }
                }
            };
            self.counters
                .writes
                .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            if let Err(error) = self.refresh() {
                eprintln!("mnemed: cannot observe the workspace state: {error}");
            }
            if job.reply.send(reply).is_err() {
                eprintln!("mnemed: a writer's client left before its answer");
            }
        }
    }

    /// Notice changes committed by other processes, including a restore
    /// marker, which only a freshly opened handle reports, until stopped.
    fn watch_loop(&self, stop: &std::sync::atomic::AtomicBool) {
        let mut is_failing = false;
        loop {
            std::thread::sleep(WATCH_INTERVAL);
            if stop.load(std::sync::atomic::Ordering::Acquire) {
                return;
            }
            match self.refresh() {
                Ok(_) => is_failing = false,
                Err(_) if is_failing => {}
                Err(error) => {
                    is_failing = true;
                    eprintln!("mnemed: cannot observe the workspace state: {error}");
                }
            }
        }
    }

    /// Sample and publish the authoritative state, reporting a failure.
    fn refresh(&self) -> Result<Stamp, String> {
        self.sample()
            .map(|(stamp, _)| stamp)
            .map_err(|unsampled| unsampled.detail())
    }

    /// Read the session's grant list, sample the authoritative state on a
    /// fresh handle, and publish it, all in one serialized order.
    ///
    /// When either the session or the workspace cannot be read, every warm
    /// result is discarded and an unknown-state invalidation is published
    /// instead, so a failure can never leave a stale result servable.
    fn sample(&self) -> Result<(Stamp, Option<mneme_store::Failure>), Unsampled> {
        let _order = super::events::lock(&self.sampling);
        debug_assert!(
            !self.root.as_os_str().is_empty(),
            "the canonical root is never empty"
        );
        let scopes: Vec<mneme_core::ScopeId> = match mneme_api::LocalSession::load(&self.session) {
            Ok(session) => session.scopes().cloned().collect(),
            Err(error) => {
                self.lose_track();
                return Err(Unsampled::Session(error.to_string()));
            }
        };
        let sampled =
            open(&self.root, &self.cache).and_then(|workspace| authoritative(&workspace, &scopes));
        match sampled {
            Ok((stamp, denial)) => {
                self.observe(stamp);
                debug_assert_eq!(
                    stamp.restore == Restore::Pending,
                    denial.is_some(),
                    "a pending restore is exactly a read denial"
                );
                Ok((stamp, denial))
            }
            Err(failure) => {
                self.lose_track();
                Err(Unsampled::Store(failure))
            }
        }
    }

    /// Record `stamp`, sampled last, as the observed state.
    ///
    /// A different state clears every warm result and publishes its
    /// invalidation under the same lock, so the event is queued before any
    /// read at the new state can be answered.
    fn observe(&self, stamp: Stamp) {
        if stamp.restore == Restore::Pending {
            super::events::lock(&self.watches).clear();
        }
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
        super::events::lock(&self.watches).clear();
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
        self.counters
            .invalidations
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        self.events.publish(&serde_json::json!({
            "kind": "invalidate",
            "sequence": warm.events,
            "barrier": barrier,
            "state": state.map(state_json),
        }));
    }

    /// The warm answer for `key` at `stamp`, addressed to the identity of
    /// `call`, while `stamp` is still the observed state and a complete
    /// manifest captured within the call's budget now is identical to the
    /// one the answer was computed against; an identity that would carry it
    /// past the answer budget is refused before the addressed text is
    /// allocated.
    fn lookup(
        &self,
        stamp: Stamp,
        key: &str,
        call: &Call<'_>,
    ) -> Option<Result<String, super::cache::EncodeError>> {
        let (entry, held) = {
            let warm = self.warm();
            if warm.observed != Some(stamp) {
                return None;
            }
            let entry = warm.entries.get(key)?.clone();
            (entry, std::sync::Arc::clone(warm.payloads.as_ref()?))
        };
        let current = super::payloads::Manifest::capture(&self.sentinel, call.deadline);
        if current.as_ref() == Some(&*held) {
            return Some(entry.addressed(call.command.request_id()));
        }
        // A capture cut short by the budget is no evidence of change.
        if current.is_some() || !call.deadline.passed() {
            self.unbind(&held);
        }
        None
    }

    /// Discard every warm result while `held` is still the manifest they are
    /// bound to.
    fn unbind(&self, held: &std::sync::Arc<super::payloads::Manifest>) {
        let mut warm = self.warm();
        let is_bound = warm
            .payloads
            .as_ref()
            .is_some_and(|current| std::sync::Arc::ptr_eq(current, held));
        if is_bound {
            warm.clear();
        }
    }

    /// A manifest captured now for an answer about to be computed at `stamp`:
    /// the one held when identical, otherwise it replaces the held manifest
    /// and every warm result bound to it; `None` when it cannot be captured.
    fn payloads(
        &self,
        stamp: Stamp,
        deadline: &super::wire::Deadline,
    ) -> Option<std::sync::Arc<super::payloads::Manifest>> {
        let captured = super::payloads::Manifest::capture(&self.sentinel, deadline)?;
        let mut warm = self.warm();
        if warm.observed != Some(stamp) {
            return None;
        }
        if let Some(held) = &warm.payloads
            && **held == captured
        {
            return Some(std::sync::Arc::clone(held));
        }
        warm.clear();
        Some(std::sync::Arc::clone(
            warm.payloads.insert(std::sync::Arc::new(captured)),
        ))
    }

    /// Encode one successful answer once, cache it for `stamp` within the
    /// entry and byte budgets while `payloads` are still the ones held, and
    /// return the text addressed to `request_id`.
    fn store(
        &self,
        stamp: Stamp,
        key: String,
        (value, request_id): (&mneme_core::Value, &str),
        payloads: &std::sync::Arc<super::payloads::Manifest>,
    ) -> Result<String, super::cache::EncodeError> {
        if stamp.restore != Restore::Clear {
            return Err(super::cache::EncodeError::NotCacheable);
        }
        let entry = super::cache::Encoded::cacheable(value, &self.placeholder, MAX_ANSWER_BYTES)?;
        let text = entry.addressed(request_id);
        let Some(bytes) = entry
            .bytes()
            .zip(u64::try_from(key.len()).ok())
            .map(|(text, key)| text.saturating_add(key))
        else {
            return text;
        };
        let mut warm = self.warm();
        let is_bound = warm
            .payloads
            .as_ref()
            .is_some_and(|held| std::sync::Arc::ptr_eq(held, payloads));
        let has_room = bytes <= MAX_ENTRY_BYTES
            && warm.bytes.saturating_add(bytes) <= MAX_WARM_BYTES
            && warm.entries.len() < MAX_WARM_ENTRIES
            && !warm.entries.contains_key(&key);
        if warm.observed == Some(stamp) && is_bound && has_room {
            debug_assert!(
                !warm.entries.contains_key(&key),
                "the key had no warm entry"
            );
            warm.bytes = warm.bytes.saturating_add(bytes);
            debug_assert!(warm.bytes >= bytes, "the byte total covers the new entry");
            warm.entries.insert(key, entry);
        }
        text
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
        let count = |counter: &std::sync::atomic::AtomicU64| {
            counter.load(std::sync::atomic::Ordering::Relaxed)
        };
        serde_json::json!({
            "state": state,
            "events": warm.events,
            "warmEntries": warm.entries.len(),
            "warmBytes": warm.bytes,
            "warmHits": count(&self.counters.hits),
            "coldReads": count(&self.counters.misses),
            "invalidations": count(&self.counters.invalidations),
            "writes": count(&self.counters.writes),
            "subscribers": self.events.count(),
        })
    }
}

/// Whether `command` mutates the workspace.
pub(super) fn is_write_command(command: &mneme_api::ApiCommand) -> bool {
    matches!(route(command), Route::Write)
}

/// How `command` is served.
///
/// Only operations whose answers depend on nothing but the observed state,
/// the payload and key-tree files and the request are served warm, and a
/// content read only while no granted scope encrypts its payloads: an
/// encrypted answer is computed every time, so its plaintext can never
/// outlive (or be cached against a manifest that lacks) the key that
/// decrypted it. A recall
/// that names its rule bundle by path reads that file, so it is computed every
/// time. Every engine command is named here, so an operation a newer engine
/// adds does not compile until it is routed deliberately.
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
        | mneme_api::ApiCommand::ReasonQuery { .. } => Route::Warm,
        mneme_api::ApiCommand::Capabilities { .. } => Route::Metadata,
        mneme_api::ApiCommand::Record { .. }
        | mneme_api::ApiCommand::Accept { .. }
        | mneme_api::ApiCommand::Revise { .. }
        | mneme_api::ApiCommand::Forget { .. } => Route::Write,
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
    let is_encrypted = has_key_trees(workspace.root())
        || scopes
            .iter()
            .any(|scope| mneme_store::keytree::is_scope_encrypted(workspace.root(), scope));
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
        is_encrypted,
    };
    debug_assert_eq!(
        stamp.sequence, status.sequence,
        "the stamp carries the sampled sequence"
    );
    debug_assert_eq!(
        stamp.restore == Restore::Pending,
        denial.is_some(),
        "a pending restore is exactly a read denial"
    );
    Ok((stamp, denial))
}

/// Whether the workspace has (or may have) a key-tree directory: once any
/// scope's payloads were encrypted, content reads stay cold even after a key
/// tree is removed, and a directory that cannot be inspected counts as one.
fn has_key_trees(root: &std::path::Path) -> bool {
    let key_trees = root.join(mneme_store::keytree::KEYTREE_DIRECTORY);
    !matches!(
        std::fs::symlink_metadata(key_trees),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound
    )
}

/// A digest over the suppression state and the key-puncture barriers of every
/// granted scope.
///
/// Neither a direct key puncture nor its barrier record advances the
/// eligibility generation, so both are bound here explicitly. In the pinned
/// `mneme-core@0819287` a direct puncture rewrites the key tree and commits
/// its barrier under the exclusive workspace lock, so a reader holding the
/// shared lock sees both or neither; the digest moves with the barrier, and
/// the key tree's files themselves are bound by every warm result's manifest.
fn custody(
    workspace: &mneme_store::Workspace,
    scopes: &[mneme_core::ScopeId],
) -> Result<[u8; 32], mneme_store::Failure> {
    let mut hasher = sha2::Sha256::new();
    hasher.update(workspace.suppression_state_digest()?.as_bytes());
    let labels: Vec<String> = scopes.iter().map(ToString::to_string).collect();
    debug_assert_eq!(labels.len(), scopes.len(), "one label per granted scope");
    for (scope, label) in scopes.iter().zip(&labels) {
        hasher.update(label.as_bytes());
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
    debug_assert!(
        !labels.iter().any(String::is_empty),
        "every scope label is non-empty"
    );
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
        Ok(text) => (text, response.ok),
        Err(super::cache::EncodeError::OverBudget | super::cache::EncodeError::NotCacheable) => {
            oversized()
        }
    }
}

/// The bounded refusal that replaces an answer over the response limit.
fn oversized() -> (String, bool) {
    let error = mneme_api::ApiError::new(
        mneme_api::ApiErrorCode::Unavailable,
        "the result exceeds the daemon's response limit",
    );
    let document = mneme_api::error_document_for(&error);
    (mneme_core::encode_document_string(&document), false)
}

/// Withdraw a write whose deadline passed, reporting whether it may run.
fn withdraw(state: &super::wire::Job) -> mneme_api::CallResponse {
    // Expired here, by the watchdog or by the writer: it never runs.
    if state.expire() || state.is_expired() {
        return refused(&not_executed());
    }
    refused(&mneme_api::ApiError::new(
        mneme_api::ApiErrorCode::Unavailable,
        "the write deadline passed while it was executing; it may have committed",
    ))
}

/// The answer to a write whose reply channel closed unanswered: a job that
/// expired (whichever side won) was not executed; otherwise the queue failed.
fn abandoned(state: &super::wire::Job) -> mneme_api::CallResponse {
    if state.is_expired() {
        return refused(&not_executed());
    }
    refused(&writer_unavailable())
}

fn refused(error: &mneme_api::ApiError) -> mneme_api::CallResponse {
    mneme_api::CallResponse {
        value: mneme_api::error_document_for(error),
        ok: false,
    }
}

fn session_unavailable() -> mneme_api::ApiError {
    mneme_api::ApiError::new(
        mneme_api::ApiErrorCode::Unavailable,
        "session is unavailable",
    )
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
        "encrypted": stamp.is_encrypted,
    })
}

#[cfg(test)]
#[path = "coordinator/tests.rs"]
mod tests;
