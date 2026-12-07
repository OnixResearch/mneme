//! The authorized envelope, the scope-fenced read-only snapshot pin and the
//! publication fence every bounded typed tool shares (#175).
//!
//! A pin opens the workspace strictly read-only (no migration, no DDL) and
//! builds its memory view from the records of exactly the one authorized
//! scope: a record or endpoint held in any other scope is absent from the
//! view, so an inaccessible reference reads exactly like a missing one.
//!
//! A result is released only under a [`Fence`]: a shared hold of the
//! workspace commit lock taken after the pinned eligibility generation is
//! re-read from a fresh read-only handle. Retention barriers take the lock
//! exclusively, so while the server holds the fence through writing and
//! flushing the response frame, no forget can commit; a barrier that
//! committed first advanced the generation and the result is discarded.

/// One authorized typed-tool envelope.
///
/// The session file is reloaded and the scope authorized before any workspace
/// is opened; the scope is never widened past the one the caller named.
pub(super) struct Envelope {
    pub(super) request_id: String,
    pub(super) scope: mneme_core::ScopeId,
    pub(super) session: mneme_api::LocalSession,
    pub(super) arguments: serde_json::Map<String, serde_json::Value>,
}

/// Inclusive bounds of one caller-lowerable ceiling.
#[derive(Clone, Copy)]
pub(super) struct Bounds {
    pub(super) default: u32,
    pub(super) min: u32,
    pub(super) max: u32,
}

/// One snapshot pinned at one eligibility generation, read under the caller's
/// single authorized scope.
pub(super) struct Pinned {
    pub(super) workspace: mneme_store::Workspace,
    pub(super) view: mneme_memory::View,
    pub(super) generation: u64,
}

/// A shared hold of the workspace commit lock proving the pinned eligibility
/// generation is current. The server keeps it until the response frame is
/// written and flushed; dropping it releases the lock.
pub(super) struct Fence {
    _lock: std::fs::File,
}

const CONTRACT_VERSION: u64 = 1;
const MAX_REQUEST_ID_BYTES: usize = 256;
const MAX_SCOPE_BYTES: usize = 4096;

/// Parse and authorize the envelope every bounded tool shares.
pub(super) fn envelope(
    session_path: &std::path::Path,
    raw: &str,
    allowed: &[&str],
) -> Result<Envelope, mneme_api::ApiError> {
    let text = super::typed::raw_arguments(raw)
        .ok_or_else(|| invalid("tool arguments must be one unambiguous JSON object"))?;
    let super::typed::UniqueJson(value) = serde_json::from_str(text)
        .map_err(|_| invalid("tool arguments must be valid JSON without duplicate members"))?;
    let serde_json::Value::Object(arguments) = value else {
        return Err(invalid("tool arguments must be a JSON object"));
    };
    if let Some(name) = arguments
        .keys()
        .find(|name| !allowed.contains(&name.as_str()))
    {
        return Err(invalid(format!("unsupported argument {name}")));
    }
    let version = arguments
        .get("contract_version")
        .and_then(serde_json::Value::as_u64)
        .ok_or_else(|| invalid("contract_version must be a non-negative integer"))?;
    if version != CONTRACT_VERSION {
        return Err(mneme_api::ApiError::new(
            mneme_api::ApiErrorCode::UnsupportedVersion,
            format!("unsupported contract_version {version}; supported version is 1"),
        ));
    }
    let request_id = bounded_text(&arguments, "request_id", MAX_REQUEST_ID_BYTES)?.to_owned();
    let scope = crate::parse_scope_id(bounded_text(&arguments, "scope", MAX_SCOPE_BYTES)?)
        .map_err(|error| invalid(error.to_string()))?;
    let session = mneme_api::LocalSession::load(session_path)?;
    session.authorize(&scope)?;
    Ok(Envelope {
        request_id,
        scope,
        session,
        arguments,
    })
}

/// One caller-lowerable ceiling: absent takes the default, and a value outside
/// the hard bounds is refused rather than clamped.
pub(super) fn bounded(
    arguments: &serde_json::Map<String, serde_json::Value>,
    name: &str,
    bounds: Bounds,
) -> Result<u32, mneme_api::ApiError> {
    let Some(value) = arguments.get(name) else {
        return Ok(bounds.default);
    };
    let number = value
        .as_u64()
        .ok_or_else(|| invalid(format!("{name} must be a non-negative integer")))?;
    if number < u64::from(bounds.min) {
        return Err(invalid(format!("{name} must be at least {}", bounds.min)));
    }
    if number > u64::from(bounds.max) {
        return Err(mneme_api::ApiError::new(
            mneme_api::ApiErrorCode::Limit,
            format!("{name} exceeds the hard MCP ceiling {}", bounds.max),
        ));
    }
    u32::try_from(number).map_err(|_| invalid(format!("{name} is out of range")))
}

/// One non-blank text argument of at most `max_bytes` bytes.
pub(super) fn bounded_text<'a>(
    arguments: &'a serde_json::Map<String, serde_json::Value>,
    name: &str,
    max_bytes: usize,
) -> Result<&'a str, mneme_api::ApiError> {
    let text = arguments
        .get(name)
        .and_then(serde_json::Value::as_str)
        .ok_or_else(|| invalid(format!("{name} must be a string")))?;
    if text.trim().is_empty() || text.len() > max_bytes {
        return Err(invalid(format!(
            "{name} must hold 1 to {max_bytes} bytes of text"
        )));
    }
    Ok(text)
}

/// The explicit RFC 3339 instant, or the current time when it is absent.
pub(super) fn timestamp(
    arguments: &serde_json::Map<String, serde_json::Value>,
    name: &str,
) -> Result<mneme_core::Timestamp, mneme_api::ApiError> {
    match arguments.get(name) {
        Some(value) => {
            let text = value
                .as_str()
                .ok_or_else(|| invalid(format!("{name} must be an RFC 3339 string")))?;
            mneme_core::Timestamp::parse(text).map_err(|message| invalid(message.to_owned()))
        }
        None => crate::now_timestamp().map_err(|error| invalid(error.to_string())),
    }
}

/// Pin the current revision at its eligibility generation through a strictly
/// read-only handle, with a view holding only the records of `scope`.
pub(super) fn pin(
    session: &mneme_api::LocalSession,
    cache: &mneme_store::SharedRecordCache,
    scope: &mneme_core::ScopeId,
) -> Result<Pinned, mneme_api::ApiError> {
    let workspace = mneme_store::Workspace::open_read_only_with_cache(
        &session.workspace_root,
        crate::workspace_config(),
        cache.clone(),
    )
    .map_err(mneme_api::ApiError::from_store)?;
    let generation = workspace
        .eligibility_generation()
        .map_err(mneme_api::ApiError::from_store)?;
    let revision = workspace
        .current_revision()
        .map_err(mneme_api::ApiError::from_store)?;
    let mut snapshot = workspace
        .snapshot_at(revision, Some(generation))
        .map_err(mneme_api::ApiError::from_store)?;
    // Records are filtered before any evaluation or count, so a foreign record
    // or endpoint is indistinguishable from an absent one everywhere below.
    snapshot.records.retain(|record| record.scope == *scope);
    let context = mneme_memory::view_context(&workspace, &snapshot)
        .map_err(mneme_api::ApiError::from_memory)?;
    let suppressions = workspace
        .active_suppressions()
        .map_err(mneme_api::ApiError::from_store)?;
    let view = mneme_memory::View::with_retention(
        snapshot,
        workspace.root(),
        context.history,
        context.revision_sequences,
        suppressions,
    )
    .with_access(mneme_memory::Access::scopes([scope.clone()]));
    Ok(Pinned {
        workspace,
        view,
        generation,
    })
}

impl Pinned {
    /// Whether `record` is present in the scope-filtered view.
    pub(super) fn has_record(&self, record: mneme_core::RecordId) -> bool {
        self.view.record(record).is_ok()
    }

    /// Frame one result and hand its fence to the transport, which holds it
    /// until the frame is written and flushed. A result computed before an
    /// erasure barrier advanced the generation is discarded, never released.
    pub(super) fn release(
        &self,
        server: &super::Server<'_>,
        text: &str,
    ) -> Result<serde_json::Value, mneme_api::ApiError> {
        let fence = self.fence()?;
        *server.fence.borrow_mut() = Some(fence);
        Ok(super::tool_result(text, false))
    }

    /// Take the shared commit lock, then re-read the generation through a
    /// fresh read-only handle: the pinned handle may serve an immutable
    /// snapshot of the ledger that never observes a later barrier.
    fn fence(&self) -> Result<Fence, mneme_api::ApiError> {
        let root = self.workspace.root();
        let lock = std::fs::File::open(root.join(mneme_store::coordinator::LOCK_FILE))
            .map_err(|_| fence_unavailable())?;
        lock.lock_shared().map_err(|_| fence_unavailable())?;
        let current = mneme_store::Workspace::open_read_only(root, crate::workspace_config())
            .and_then(|fresh| fresh.eligibility_generation())
            .map_err(mneme_api::ApiError::from_store)?;
        if current != self.generation {
            return Err(stale());
        }
        Ok(Fence { _lock: lock })
    }
}

/// The snapshot moved between the pinned reads of one call.
pub(super) fn stale() -> mneme_api::ApiError {
    mneme_api::ApiError::new(
        mneme_api::ApiErrorCode::Conflict,
        "the pinned snapshot changed during the call; retry",
    )
}

fn fence_unavailable() -> mneme_api::ApiError {
    mneme_api::ApiError::new(
        mneme_api::ApiErrorCode::Unavailable,
        "the workspace publication fence is unavailable",
    )
}

fn invalid(message: impl Into<String>) -> mneme_api::ApiError {
    mneme_api::ApiError::invalid(message)
}
