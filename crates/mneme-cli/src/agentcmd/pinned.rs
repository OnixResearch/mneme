//! The authorized envelope, the scope-fenced read-only snapshot pin and the
//! publication fence every bounded typed tool shares (#175).
//!
//! A pin opens the workspace strictly read-only (no migration, no DDL) and
//! builds its memory view from the records of exactly the one authorized
//! scope: a record or endpoint held in any other scope is absent from the
//! view, so an inaccessible reference reads exactly like a missing one. An
//! in-scope assertion whose value names, anywhere inside it, a typed record
//! identity the scoped view lacks is withheld from the view too, before any
//! index, evaluation or rendering reads it.
//!
//! A result is released only under a [`Fence`]: a shared hold of the
//! workspace commit lock, taken (with a bounded wait) before a fresh
//! read-only handle re-reads every observable condition that revokes the
//! right to serve: a pending restore, the eligibility generation, the
//! suppression state digest and the scope's key-puncture barriers. Retention
//! barriers take the lock exclusively, so while the server holds the fence
//! through writing and flushing the response frame, no forget can commit.
//!
//! Engine boundary (`mneme-core@50aa72f`): the store offers no scoped
//! snapshot or membership query, so `snapshot_at` loads and verifies every
//! record envelope of the revision before the scope filter runs; an
//! unavailable foreign payload can therefore fail a scoped pin. Work is
//! charged only for scoped records, so foreign record counts never spend a
//! caller's budget, but the wall-clock deadline still covers that load.
//! Scoped membership before payload loads is tracked for Wave 3 `mneme-core`.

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
    /// In-scope assertions withheld from the view because their value names a
    /// record the scoped view does not hold.
    pub(super) withheld: std::collections::BTreeSet<mneme_core::RecordId>,
    scope: mneme_core::ScopeId,
    custody: Custody,
}

/// Every observable condition whose change revokes the right to serve a
/// pinned result.
#[derive(PartialEq, Eq)]
struct Custody {
    generation: u64,
    suppression: mneme_core::ContentDigest,
    punctures: Vec<mneme_store::KeyPunctureBarrier>,
}

/// A shared hold of the workspace commit lock proving the pinned custody is
/// current. The server keeps it until the response frame is written and
/// flushed, or abandoned; dropping it releases the lock.
pub(super) struct Fence {
    _lock: std::fs::File,
}

/// One call's common host-work and wall-clock budget. Every unit is charged
/// before the work it pays for, and an expired deadline spends the budget.
pub(super) struct Budget {
    max_work: u64,
    used_work: u64,
    expired: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
}

const CONTRACT_VERSION: u64 = 1;
const MAX_REQUEST_ID_BYTES: u32 = 256;
const MAX_SCOPE_BYTES: u32 = 4096;
/// One-millisecond waits for the shared commit lock before the fence is
/// reported unavailable.
const FENCE_LOCK_WAITS: u32 = 2_000;
const RECORD_ID_LABEL: &str = "record-id";
/// Most typed record identities one assertion value may name before the
/// assertion is withheld without inspecting the rest.
const MAX_NESTED_REFERENCES: usize = 4_096;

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
    // The member name is caller text of unbounded length: it is never echoed.
    if arguments
        .keys()
        .any(|name| !allowed.contains(&name.as_str()))
    {
        return Err(invalid("tool arguments hold an unsupported member"));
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
    max_bytes: u32,
) -> Result<&'a str, mneme_api::ApiError> {
    let text = arguments
        .get(name)
        .and_then(serde_json::Value::as_str)
        .ok_or_else(|| invalid(format!("{name} must be a string")))?;
    let is_within = u64::try_from(text.len()).is_ok_and(|length| length <= u64::from(max_bytes));
    if text.trim().is_empty() || !is_within {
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
/// read-only handle, with a view holding only the records of `scope` and none
/// of its withheld assertions. The scoped records are charged to `budget`
/// before the view is built from them.
pub(super) fn pin(
    session: &mneme_api::LocalSession,
    cache: &mneme_store::SharedRecordCache,
    scope: &mneme_core::ScopeId,
    budget: &mut Budget,
) -> Result<Pinned, mneme_api::ApiError> {
    let workspace = mneme_store::Workspace::open_read_only_with_cache(
        &session.workspace_root,
        crate::workspace_config(),
        cache.clone(),
    )
    .map_err(mneme_api::ApiError::from_store)?;
    let custody = Custody::read(&workspace, scope)?;
    let generation = custody.generation;
    let revision = workspace
        .current_revision()
        .map_err(mneme_api::ApiError::from_store)?;
    let mut snapshot = workspace
        .snapshot_at(revision, Some(generation))
        .map_err(mneme_api::ApiError::from_store)?;
    if !budget.charge(0) {
        return Err(budget.exhausted());
    }
    // Records are filtered before any evaluation or count, so a foreign record
    // or endpoint is indistinguishable from an absent one everywhere below.
    snapshot.records.retain(|record| record.scope == *scope);
    if !budget.charge_len(snapshot.records.len()) {
        return Err(budget.exhausted());
    }
    let withheld = withheld_assertions(&snapshot.records);
    snapshot
        .records
        .retain(|record| !withheld.contains(&record.record_id));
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
        withheld,
        scope: scope.clone(),
        custody,
    })
}

/// The in-scope assertions of `records` (the records of one scope) whose
/// value names, anywhere inside it, a typed record identity `records` does not
/// hold: a foreign and an absent record alike, so withholding never tells
/// them apart. Withholding is closed: a value naming a withheld assertion is
/// withheld too.
pub(super) fn withheld_assertions(
    records: &[mneme_core::RecordEnvelope],
) -> std::collections::BTreeSet<mneme_core::RecordId> {
    let present = records
        .iter()
        .map(|record| record.record_id)
        .collect::<std::collections::BTreeSet<_>>();
    let named = records
        .iter()
        .filter(|record| record.kind == mneme_core::RecordKind::Assertion)
        .filter_map(|record| {
            let value = record.payload.get("value")?;
            Some((record.record_id, nested_record_ids(value)))
        })
        .filter(|(_, targets)| targets.as_ref().is_none_or(|targets| !targets.is_empty()))
        .collect::<Vec<_>>();
    debug_assert!(named.len() <= records.len());
    let mut withheld = std::collections::BTreeSet::new();
    // Each pass withholds at least one more assertion or reaches the fixpoint.
    for _ in 0..=named.len() {
        let before = withheld.len();
        for (id, targets) in &named {
            // A value naming more identities than the bound is withheld.
            let is_unresolved = targets.as_ref().is_none_or(|targets| {
                targets
                    .iter()
                    .any(|target| !present.contains(target) || withheld.contains(target))
            });
            if is_unresolved {
                withheld.insert(*id);
            }
        }
        if withheld.len() == before {
            break;
        }
    }
    debug_assert!(withheld.len() <= named.len());
    withheld
}

/// Every typed record identity nested anywhere in `value` (inside local,
/// pinned and unresolved references, records, sequences, sets, dictionaries
/// and embedded values), found with an explicit worklist rather than
/// recursion; `None` once more than `MAX_NESTED_REFERENCES` are named.
fn nested_record_ids(value: &mneme_core::Value) -> Option<Vec<mneme_core::RecordId>> {
    let mut found = Vec::new();
    let mut pending = vec![value];
    while let Some(current) = pending.pop() {
        match current {
            mneme_core::Value::Record(record) => {
                if is_record_id(record)
                    && let Ok(id) =
                        mneme_core::RecordId::from_value(current, &mneme_core::Path::root())
                {
                    if found.len() >= MAX_NESTED_REFERENCES {
                        return None;
                    }
                    found.push(id);
                    continue;
                }
                pending.push(record.label());
                pending.extend(record.fields());
            }
            mneme_core::Value::Sequence(items) => pending.extend(items),
            mneme_core::Value::Set(items) => pending.extend(items),
            mneme_core::Value::Dictionary(entries) => {
                for (key, entry) in entries {
                    pending.push(key);
                    pending.push(entry);
                }
            }
            mneme_core::Value::Embedded(inner) => pending.push(inner),
            mneme_core::Value::Boolean(_)
            | mneme_core::Value::Double(_)
            | mneme_core::Value::SignedInteger(_)
            | mneme_core::Value::String(_)
            | mneme_core::Value::ByteString(_)
            | mneme_core::Value::Symbol(_) => {}
        }
    }
    debug_assert!(pending.is_empty());
    debug_assert!(found.len() <= MAX_NESTED_REFERENCES);
    Some(found)
}

fn is_record_id(record: &mneme_core::Record) -> bool {
    record
        .label()
        .as_symbol()
        .is_some_and(|label| label.as_str() == RECORD_ID_LABEL)
}

impl Pinned {
    /// Whether `record` is present in the scope-filtered view.
    pub(super) fn has_record(&self, record: mneme_core::RecordId) -> bool {
        self.view.record(record).is_ok()
    }

    /// Frame one result and hand its fence to the transport, which holds it
    /// until the frame is written and flushed or abandoned. A result whose
    /// custody changed before the fence was taken is discarded, never
    /// released.
    pub(super) fn release(
        &self,
        server: &super::Server<'_>,
        text: &str,
    ) -> Result<serde_json::Value, mneme_api::ApiError> {
        let fence = self.fence()?;
        *server.fence.borrow_mut() = Some(fence);
        Ok(super::tool_result(text, false))
    }

    /// Take the shared commit lock, then re-read the full custody through a
    /// fresh read-only handle: the pinned handle may serve an immutable
    /// snapshot of the ledger that never observes a later barrier.
    fn fence(&self) -> Result<Fence, mneme_api::ApiError> {
        let root = self.workspace.root();
        let lock = std::fs::File::open(root.join(mneme_store::coordinator::LOCK_FILE))
            .map_err(|_| fence_unavailable())?;
        acquire_shared(&lock)?;
        // Lock boundary. Erasure barriers (forget, retention commits) take
        // this lock exclusively, so none can commit while the fence is held.
        // Pinned `mneme-core@50aa72f` `Workspace::open_restored()` and direct
        // `apply_key_puncture_barrier()` do not yet acquire the exclusive
        // publication lock (tracked for Wave 3 `mneme-core`); every condition
        // they change (restore pending, generation, suppression digest, the
        // scope's key punctures) is checked here, under the shared lock,
        // before any byte is written.
        require_custody(root, &self.scope, &self.custody)?;
        Ok(Fence { _lock: lock })
    }
}

impl Custody {
    /// Read the custody through `workspace`. A restored workspace awaiting its
    /// suppression ledger refuses the ledger read, so it is never served.
    fn read(
        workspace: &mneme_store::Workspace,
        scope: &mneme_core::ScopeId,
    ) -> Result<Self, mneme_api::ApiError> {
        workspace
            .revision_commits_for(&std::collections::BTreeSet::new())
            .map_err(mneme_api::ApiError::from_store)?;
        Ok(Custody {
            generation: workspace
                .eligibility_generation()
                .map_err(mneme_api::ApiError::from_store)?,
            suppression: workspace
                .suppression_state_digest()
                .map_err(mneme_api::ApiError::from_store)?,
            punctures: workspace
                .key_puncture_barriers(scope)
                .map_err(mneme_api::ApiError::from_store)?,
        })
    }
}

/// Refuse unless the workspace at `root`, read through a fresh read-only
/// handle, still has exactly the `pinned` custody for `scope`.
fn require_custody(
    root: &std::path::Path,
    scope: &mneme_core::ScopeId,
    pinned: &Custody,
) -> Result<(), mneme_api::ApiError> {
    let fresh = mneme_store::Workspace::open_read_only(root, crate::workspace_config())
        .map_err(mneme_api::ApiError::from_store)?;
    if Custody::read(&fresh, scope)? != *pinned {
        return Err(stale());
    }
    Ok(())
}

/// Take the shared commit lock, waiting at most `FENCE_LOCK_WAITS`
/// milliseconds for an exclusive holder to finish.
fn acquire_shared(lock: &std::fs::File) -> Result<(), mneme_api::ApiError> {
    for _ in 0..FENCE_LOCK_WAITS {
        match lock.try_lock_shared() {
            Ok(()) => return Ok(()),
            Err(std::fs::TryLockError::WouldBlock) => {
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
            Err(std::fs::TryLockError::Error(_)) => return Err(fence_unavailable()),
        }
    }
    Err(fence_unavailable())
}

impl Budget {
    /// A budget of `max_work` work units that `expired` spends when it is
    /// raised.
    pub(super) fn new(
        max_work: u32,
        expired: std::sync::Arc<std::sync::atomic::AtomicBool>,
    ) -> Self {
        Budget {
            max_work: u64::from(max_work),
            used_work: 0,
            expired: Some(expired),
        }
    }

    /// No work or time limit: the context compiler is bounded by its output
    /// budget and its engines' own ceilings.
    pub(super) fn unmetered() -> Self {
        Budget {
            max_work: u64::MAX,
            used_work: 0,
            expired: None,
        }
    }

    /// Charge `units` before the work they pay for; false once the work or
    /// the time limit is spent.
    pub(super) fn charge(&mut self, units: u64) -> bool {
        self.used_work = self.used_work.saturating_add(units);
        !(self.is_work_spent() || self.is_time_spent())
    }

    /// Charge one unit per item of a collection of `items` items; a count no
    /// work counter can hold spends the whole budget.
    pub(super) fn charge_len(&mut self, items: usize) -> bool {
        match u64::try_from(items) {
            Ok(units) => self.charge(units),
            Err(_) => {
                self.used_work = self.max_work.saturating_add(1);
                false
            }
        }
    }

    pub(super) fn is_work_spent(&self) -> bool {
        self.used_work > self.max_work
    }

    pub(super) fn is_time_spent(&self) -> bool {
        self.expired
            .as_ref()
            .is_some_and(|flag| flag.load(std::sync::atomic::Ordering::Acquire))
    }

    pub(super) fn used(&self) -> u64 {
        self.used_work
    }

    /// The work units still unspent.
    pub(super) fn remaining(&self) -> u64 {
        self.max_work.saturating_sub(self.used_work)
    }

    /// The refusal for a budget spent before evaluation could start.
    pub(super) fn exhausted(&self) -> mneme_api::ApiError {
        let message = if self.is_time_spent() {
            "max_time_ms was exhausted before evaluation"
        } else {
            "the work limit was exhausted before evaluation"
        };
        mneme_api::ApiError::new(mneme_api::ApiErrorCode::Limit, message)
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

#[cfg(test)]
mod tests {
    type TestResult = Result<(), Box<dyn std::error::Error>>;

    /// One created workspace and the custody a pin would record for `scope`.
    fn custody_at_pin(
        root: &std::path::Path,
    ) -> Result<(mneme_core::ScopeId, super::Custody), Box<dyn std::error::Error>> {
        drop(mneme_store::Workspace::create(
            root,
            crate::workspace_config(),
        )?);
        let scope = mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "cedar")?;
        let reader = mneme_store::Workspace::open_read_only(root, crate::workspace_config())?;
        let custody = super::Custody::read(&reader, &scope)?;
        Ok((scope, custody))
    }

    /// B1: entering restore-pending after the pin refuses publication.
    #[test]
    fn restore_pending_after_the_pin_refuses_publication() -> TestResult {
        let temp = tempfile::tempdir()?;
        let root = temp.path().join("workspace");
        let (scope, custody) = custody_at_pin(&root)?;
        super::require_custody(&root, &scope, &custody)?;
        drop(mneme_store::Workspace::open_restored(
            &root,
            crate::workspace_config(),
        )?);
        let refused = super::require_custody(&root, &scope, &custody);
        assert!(
            refused.is_err(),
            "a restore-pending workspace is never served"
        );
        Ok(())
    }

    /// B1: puncturing the scope's key after the pin refuses publication.
    #[test]
    fn scope_key_puncture_after_the_pin_refuses_publication() -> TestResult {
        let temp = tempfile::tempdir()?;
        let root = temp.path().join("workspace");
        let (scope, custody) = custody_at_pin(&root)?;
        let mut writer = mneme_store::Workspace::open(&root, crate::workspace_config())?;
        writer.apply_key_puncture_barrier(&mneme_store::KeyPunctureBarrier {
            scope: scope.clone(),
            key_slot: 0,
            generation: 1,
            digest: None,
            signer_key_id: None,
            signature_hex: None,
        })?;
        drop(writer);
        let refused = super::require_custody(&root, &scope, &custody)
            .err()
            .map(|error| error.code);
        assert_eq!(refused, Some(mneme_api::ApiErrorCode::Conflict));
        Ok(())
    }

    /// B2: a typed reference nested inside a value withholds the assertion
    /// whether its target is foreign or absent.
    #[test]
    fn nested_typed_references_are_found_without_recursion() {
        let target = mneme_core::RecordId::from_bytes([0x13; 16]);
        let revision = mneme_core::RevisionId::from_bytes([0x13; 16]);
        let pinned =
            mneme_core::Reference::pinned(target, revision, mneme_core::RecordKind::SourceRevision)
                .to_value();
        let nested = mneme_core::Value::sequence(vec![mneme_core::Value::symbol_dictionary([(
            mneme_core::Symbol::from("cites"),
            mneme_core::Value::set([pinned]),
        )])]);
        assert_eq!(super::nested_record_ids(&nested), Some(vec![target]));
    }
}
