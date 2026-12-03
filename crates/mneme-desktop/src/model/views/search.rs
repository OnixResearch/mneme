//! Bounded recall sessions and their background runner.

/// One recall result with execution status kept separate from coverage.
#[derive(Clone, Debug)]
pub struct RecallOutcome {
    pub query_id: u64,
    pub query: String,
    pub status: mneme_recall::Execution,
    pub response: Option<mneme_recall::Response>,
    pub error: Option<String>,
}

fn recall_outcome(
    query_id: u64,
    query: String,
    result: Result<mneme_recall::Response, super::super::UiError>,
) -> RecallOutcome {
    match result {
        Ok(response) => RecallOutcome {
            query_id,
            query,
            status: response.status,
            response: Some(response),
            error: None,
        },
        Err(error) => RecallOutcome {
            query_id,
            query,
            status: mneme_recall::Execution::Failed,
            response: None,
            error: Some(error.to_string()),
        },
    }
}

#[derive(Clone, Debug)]
struct ActiveRecall {
    query_id: u64,
    query: String,
    cancellation: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

/// UI-side recall operation slot. A response is accepted only for the currently
/// active query; superseded responses are retained with their own status.
#[derive(Clone, Debug, Default)]
pub struct RecallSession {
    next_id: u64,
    active: Option<ActiveRecall>,
    current: Option<RecallOutcome>,
    superseded: Vec<RecallOutcome>,
}

impl RecallSession {
    /// Construct an empty recall slot.
    pub fn new() -> Self {
        RecallSession {
            next_id: 0,
            active: None,
            current: None,
            superseded: Vec::new(),
        }
    }

    /// Start a new query, cancel any previous worker, and return its id/token.
    pub fn begin(
        &mut self,
        query: impl Into<String>,
    ) -> (u64, std::sync::Arc<std::sync::atomic::AtomicBool>) {
        self.cancel_active_worker();
        if let Some(previous) = self.current.take() {
            self.keep_superseded(previous);
        }
        self.next_id = self.next_id.saturating_add(1);
        let query = query.into();
        let cancellation = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        self.active = Some(ActiveRecall {
            query_id: self.next_id,
            query,
            cancellation: cancellation.clone(),
        });
        (self.next_id, cancellation)
    }

    /// Request cancellation of the active worker. The eventual response still
    /// carries its own cancelled/timeout status.
    pub fn cancel(&mut self) -> bool {
        let Some(active) = &self.active else {
            return false;
        };
        active
            .cancellation
            .store(true, std::sync::atomic::Ordering::Relaxed);
        let query_id = active.query_id;
        let query = active.query.clone();
        self.current = Some(RecallOutcome {
            query_id,
            query,
            status: mneme_recall::Execution::Cancelled,
            response: None,
            error: None,
        });
        true
    }

    /// Accept a response only when it belongs to the active query.
    pub fn finish(
        &mut self,
        query_id: u64,
        query: impl Into<String>,
        result: Result<mneme_recall::Response, super::super::UiError>,
    ) -> bool {
        let outcome = recall_outcome(query_id, query.into(), result);
        let is_accepted = self
            .active
            .as_ref()
            .is_some_and(|active| active.query_id == query_id);
        if is_accepted {
            self.active = None;
            self.current = Some(outcome);
        } else {
            self.keep_superseded(outcome);
        }
        is_accepted
    }

    fn cancel_active_worker(&self) {
        if let Some(active) = &self.active {
            active
                .cancellation
                .store(true, std::sync::atomic::Ordering::Relaxed);
        }
    }

    fn keep_superseded(&mut self, outcome: RecallOutcome) {
        self.superseded.push(outcome);
        let excess = self
            .superseded
            .len()
            .saturating_sub(super::limits::RECALL_SUPERSEDED_LIMIT);
        if excess > 0 {
            self.superseded.drain(0..excess);
        }
    }

    pub fn is_running(&self) -> bool {
        self.active.is_some()
    }

    pub fn active_query(&self) -> Option<(u64, &str)> {
        self.active
            .as_ref()
            .map(|active| (active.query_id, active.query.as_str()))
    }

    pub fn current(&self) -> Option<&RecallOutcome> {
        self.current.as_ref()
    }

    pub fn superseded(&self) -> &[RecallOutcome] {
        &self.superseded
    }
}

/// Cloneable recall runner for background UI tasks; it opens its own workspace.
#[derive(Clone)]
pub struct RecallRunner {
    workspace_root: std::path::PathBuf,
    actor: String,
    scope: mneme_core::ScopeId,
    /// The process-wide verified-record facts every handle it opens shares.
    cache: mneme_store::SharedRecordCache,
}

impl std::fmt::Debug for RecallRunner {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("RecallRunner")
            .field("workspace_root", &self.workspace_root)
            .field("actor", &self.actor)
            .field("scope", &self.scope)
            .finish_non_exhaustive()
    }
}

impl RecallRunner {
    /// Construct a runner over one workspace root, actor, scope, and shared cache.
    pub(crate) fn new(
        workspace_root: std::path::PathBuf,
        actor: String,
        scope: mneme_core::ScopeId,
        cache: mneme_store::SharedRecordCache,
    ) -> Self {
        RecallRunner {
            workspace_root,
            actor,
            scope,
            cache,
        }
    }

    pub fn recall(
        &self,
        query: &str,
        max_time_ms: u128,
        cancellation: std::sync::Arc<std::sync::atomic::AtomicBool>,
    ) -> Result<mneme_recall::Response, super::super::UiError> {
        let mut workspace = super::super::open_workspace(&self.workspace_root, &self.cache)?;
        let revision = workspace.current_revision()?;
        let mut request = mneme_recall::Request::lexical(
            &self.actor,
            self.scope.clone(),
            revision,
            current_timestamp(),
            query,
        );
        request.max_time_ms = max_time_ms;
        request.cancellation = Some(cancellation);
        mneme_recall::Service::new(&mut workspace)
            .recall(request)
            .map_err(|error| super::super::UiError::State(error.to_string()))
    }
}

#[allow(unknown_lints, ambient_clock, fallible_int_fallback, sentinel_fallback)] // UI timestamp boundary
fn current_timestamp() -> mneme_core::Timestamp {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| i64::try_from(duration.as_nanos()).unwrap_or(i64::MAX))
        .unwrap_or(0);
    mneme_core::Timestamp::from_nanos(nanos)
}
