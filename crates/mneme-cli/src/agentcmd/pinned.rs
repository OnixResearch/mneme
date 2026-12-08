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
//! suppression state digest, the scope's key-puncture barriers, whether the
//! engine encrypts the scope, and the file manifest of the `keytree/`
//! directory holding every scope's decryption keys. An encrypted scope is
//! served only while its own key file is present. Matching manifests at the
//! two ends of a read do not prove the key material stayed the same in
//! between, so the pin also arms an inotify [`notify::Witness`] over the
//! `keytree/` entry and the scope's key file before the workspace is
//! opened, and the fence refuses publication once it reports any change, or
//! cannot vouch for continuity: a tree swapped out and restored, or created
//! and removed again, during the read is never mistaken for one that stayed
//! as it was. Retention barriers take the lock exclusively, so while the
//! server holds the fence through writing the response frame, no forget
//! can commit.
//!
//! Engine boundary (`mneme-core@0819287`): the store's on-demand
//! `SnapshotHandle` reads records by identity, kind or identity range, but
//! its membership carries no scope, so a scoped pin still uses
//! `snapshot_at`, which loads and verifies every record envelope of the
//! revision before the scope filter runs, in one noninterruptible engine
//! call; an unavailable foreign payload can therefore fail a scoped pin.
//! Work is charged only for scoped records, so foreign record counts never
//! spend a caller's budget, but the wall-clock deadline still covers that
//! load. Everything after it is host-bounded: each scoped record, and every
//! value node the withholding walk visits, is charged before it is read.

mod notify;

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
pub(super) struct Snapshot {
    pub(super) workspace: mneme_store::Workspace,
    pub(super) view: mneme_memory::View,
    pub(super) generation: u64,
    /// In-scope assertions withheld from the view because their value names a
    /// record the scoped view does not hold.
    pub(super) withheld: std::collections::BTreeSet<mneme_core::RecordId>,
    scope: mneme_core::ScopeId,
    custody: Custody,
    witness: notify::Witness,
}

/// Every observable condition whose change revokes the right to serve a
/// pinned result.
#[derive(PartialEq, Eq)]
struct Custody {
    generation: u64,
    suppression: mneme_core::ContentDigest,
    punctures: Vec<mneme_store::KeyPunctureBarrier>,
    /// Whether the engine encrypts the scope's payloads
    /// (`mneme_store::keytree::is_scope_encrypted`).
    encrypted: bool,
    keys: KeyTree,
}

/// The `keytree/` directory as one custody observation. A result decrypted
/// under these keys is released only while the observation is unchanged and
/// the pin's [`notify::Witness`] saw no change in between.
#[derive(PartialEq, Eq)]
enum KeyTree {
    /// No `keytree/` directory. Whether it stayed absent between two
    /// observations is the witness's to vouch for.
    Absent,
    /// The directory's own `(device, inode)` identity and every regular file
    /// directly under `keytree/` in name order, including any SQLite sidecar
    /// (`-wal` or `-shm`). Any file appearing, disappearing or changing
    /// between the pin and the fence — including a `-shm` shared-memory index
    /// created by a read over a non-empty `-wal` — mismatches the manifest
    /// and triggers fail-closed `Denied` ([`keys_withheld`]). Normal reads of
    /// a quiescent key tree open `immutable=1` and create no sidecars, while
    /// [`notify::Witness`] catches transient changes undone before the fence.
    Present {
        identity: (u64, u64),
        files: Vec<(std::ffi::OsString, FileStamp)>,
    },
}

/// The identity, length and change stamps of one regular key file.
#[derive(PartialEq, Eq)]
struct FileStamp {
    device: u64,
    inode: u64,
    length_bytes: u64,
    modified: (i64, i64),
    changed: (i64, i64),
}

/// A shared hold of the workspace commit lock proving the pinned custody is
/// current. The server keeps it until the response frame is written, or
/// until the session that abandoned it has ended; dropping it releases the
/// lock.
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
/// Most entries the `keytree/` directory may hold before publication is
/// refused rather than its manifest read.
const MAX_KEY_TREE_ENTRIES: usize = 4_096;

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
    debug_assert!(arguments.contains_key("request_id"));
    debug_assert!(!request_id.trim().is_empty());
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
) -> Result<Snapshot, mneme_api::ApiError> {
    // Armed before anything is read, so every change to the key material
    // while the result is computed is reported to the fence.
    let witness = notify::Witness::arm(&session.workspace_root, scope)?;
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
    let withheld = withheld_assertions(&snapshot.records, budget)?;
    snapshot
        .records
        .retain(|record| !withheld.contains(&record.record_id));
    // Only the caller's scope, and none of its withheld assertions, is read.
    debug_assert!(snapshot.records.iter().all(|record| record.scope == *scope));
    debug_assert!(
        snapshot
            .records
            .iter()
            .all(|record| !withheld.contains(&record.record_id))
    );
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
    Ok(Snapshot {
        workspace,
        view,
        generation,
        withheld,
        scope: scope.clone(),
        custody,
        witness,
    })
}

/// The in-scope assertions of `records` (the records of one scope) whose
/// value names, anywhere inside it, a typed record identity `records` does not
/// hold: a foreign and an absent record alike, so withholding never tells
/// them apart. Withholding is closed: a value naming a withheld assertion is
/// withheld too, found by one reverse-edge worklist that expands every
/// withheld assertion once. Every value node is charged to `budget` before
/// it is visited.
pub(super) fn withheld_assertions(
    records: &[mneme_core::RecordEnvelope],
    budget: &mut Budget,
) -> Result<std::collections::BTreeSet<mneme_core::RecordId>, mneme_api::ApiError> {
    let present = records
        .iter()
        .map(|record| record.record_id)
        .collect::<std::collections::BTreeSet<_>>();
    let mut withheld = std::collections::BTreeSet::new();
    let mut pending = Vec::with_capacity(records.len());
    // The assertions naming each in-scope record: the reverse edges.
    let mut namers = std::collections::BTreeMap::<_, Vec<_>>::new();
    for record in records
        .iter()
        .filter(|record| record.kind == mneme_core::RecordKind::Assertion)
    {
        let Some(value) = record.payload.get("value") else {
            continue;
        };
        // A value naming more identities than the bound is withheld.
        let targets = nested_record_ids(value, budget)?;
        let is_unresolved = targets
            .as_ref()
            .is_none_or(|targets| targets.iter().any(|target| !present.contains(target)));
        if is_unresolved {
            withheld.insert(record.record_id);
            pending.push(record.record_id);
            continue;
        }
        for target in targets.into_iter().flatten() {
            namers.entry(target).or_default().push(record.record_id);
        }
    }
    // Every assertion enters the worklist at most once.
    for _ in 0..=records.len() {
        let Some(id) = pending.pop() else {
            break;
        };
        for namer in namers.remove(&id).into_iter().flatten() {
            if withheld.insert(namer) {
                pending.push(namer);
            }
        }
    }
    debug_assert!(pending.is_empty());
    debug_assert!(withheld.len() <= records.len());
    Ok(withheld)
}

/// Every typed record identity nested anywhere in `value` (inside local,
/// pinned and unresolved references, records, sequences, sets, dictionaries
/// and embedded values), found with an explicit worklist rather than
/// recursion; `None` once more than `MAX_NESTED_REFERENCES` are named. Every
/// node is charged to `budget` before it is visited.
fn nested_record_ids(
    value: &mneme_core::Value,
    budget: &mut Budget,
) -> Result<Option<Vec<mneme_core::RecordId>>, mneme_api::ApiError> {
    // Every node is paid for when it is scheduled: the root here, each
    // container's children before any of them is enqueued, so a container
    // wider than the budget is refused before its worklist is built, and no
    // popped node is charged twice.
    if !budget.charge(1) {
        return Err(budget.exhausted());
    }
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
                        return Ok(None);
                    }
                    found.push(id);
                    continue;
                }
                // The label and every field.
                let width = record.fields().len().saturating_add(1);
                let children = std::iter::once(record.label()).chain(record.fields());
                schedule(budget, &mut pending, width, children)?;
            }
            mneme_core::Value::Sequence(items) => {
                schedule(budget, &mut pending, items.len(), items)?;
            }
            mneme_core::Value::Set(items) => {
                schedule(budget, &mut pending, items.len(), items)?;
            }
            mneme_core::Value::Dictionary(entries) => {
                // One key and one value per entry.
                let width = entries.len().saturating_mul(2);
                let children = entries.iter().flat_map(|(key, entry)| [key, entry]);
                schedule(budget, &mut pending, width, children)?;
            }
            mneme_core::Value::Embedded(inner) => {
                schedule(budget, &mut pending, 1, std::iter::once(&**inner))?;
            }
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
    Ok(Some(found))
}

/// Charge a container's `width` children to `budget` before any of them is
/// enqueued on `pending`; refused, nothing is enqueued.
fn schedule<'v>(
    budget: &mut Budget,
    pending: &mut Vec<&'v mneme_core::Value>,
    width: usize,
    children: impl IntoIterator<Item = &'v mneme_core::Value>,
) -> Result<(), mneme_api::ApiError> {
    if !budget.charge_len(width) {
        return Err(budget.exhausted());
    }
    let before = pending.len();
    pending.extend(children);
    debug_assert_eq!(pending.len().saturating_sub(before), width);
    Ok(())
}

fn is_record_id(record: &mneme_core::Record) -> bool {
    record
        .label()
        .as_symbol()
        .is_some_and(|label| label.as_str() == RECORD_ID_LABEL)
}

impl Snapshot {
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
        // Lock boundary. In the pinned `mneme-core@0819287` the engine
        // writers that revoke a result take this lock exclusively: erasure
        // barriers (forget, retention commits), `Workspace::open_restored()`
        // writing its restore marker, `apply_key_puncture_barrier()` from
        // before the key tree changes until its barrier row commits, and the
        // portable retention merge. None of them can land while the fence is
        // held, and every condition they change (restore pending,
        // generation, suppression digest, the scope's key punctures, the key
        // files) is checked here, under the shared lock, before any byte is
        // written.
        //
        // `Workspace::custody_guard` is not used in place of these checks:
        // it waits for the lock without a deadline, refuses a scope with any
        // recorded puncture (where a pin serves the scope's remaining records
        // while its punctures are unchanged), and does not compare the
        // suppression digest, the puncture list or the key-tree manifest
        // with the pin's, all of which `require_custody` does.
        //
        // Key availability is bound separately: a key tree removed or
        // rewritten after the pin, even with an unchanged ledger, withholds
        // the result already decrypted under it, an encrypted scope is never
        // served without its key file, and the witness drained last refuses
        // any change to the `keytree/` entry, the scope's key file or its
        // `-wal` since the pin, however it was undone. Two windows remain
        // outside the engine's lock: a process that edits the key files
        // directly, not through the engine, after this drain while the fence
        // is held, and a scope the engine no longer reports encrypted
        // because its key file was deleted outside the engine before the
        // pin: the pinned ledger records no per-scope encryption state.
        require_custody(root, &self.scope, &self.custody)?;
        self.witness.require_quiet(root)?;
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
            // Read after the manifest: a key file created in between makes
            // the scope encrypted without its key in the manifest, which the
            // fence refuses.
            keys: key_tree(workspace.root())?,
            encrypted: mneme_store::keytree::is_scope_encrypted(workspace.root(), scope),
        })
    }
}

/// The manifest of the `keytree/` directory under `root`: its absence, or
/// its identity and that of every regular file directly under it (including
/// any `-wal` or `-shm` sidecar, so sidecar creation between pin and fence
/// fails closed with `Denied`). A symlink, a special file, an overfull
/// directory, a name listed twice or any read error refuses publication.
fn key_tree(root: &std::path::Path) -> Result<KeyTree, mneme_api::ApiError> {
    let directory = root.join(mneme_store::keytree::KEYTREE_DIRECTORY);
    let metadata = match std::fs::symlink_metadata(&directory) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok(KeyTree::Absent);
        }
        Err(_) => return Err(keys_withheld()),
    };
    if !metadata.file_type().is_dir() {
        return Err(keys_withheld());
    }
    let entries = std::fs::read_dir(&directory).map_err(|_| keys_withheld())?;
    let mut files = Vec::new();
    for entry in entries.take(MAX_KEY_TREE_ENTRIES.saturating_add(1)) {
        let entry = entry.map_err(|_| keys_withheld())?;
        // `DirEntry::metadata` does not follow a symlink.
        let file = entry.metadata().map_err(|_| keys_withheld())?;
        if !file.file_type().is_file() || files.len() >= MAX_KEY_TREE_ENTRIES {
            return Err(keys_withheld());
        }
        files.push((entry.file_name(), FileStamp::of(&file)));
    }
    files.sort_by(|left, right| left.0.cmp(&right.0));
    // A directory listing is not a snapshot: under concurrent renames one
    // name can be listed twice, and such a manifest proves nothing.
    let is_unique = files.windows(2).all(|pair| pair[0].0 < pair[1].0);
    if !is_unique {
        return Err(keys_withheld());
    }
    debug_assert!(files.len() <= MAX_KEY_TREE_ENTRIES);
    debug_assert!(files.windows(2).all(|pair| pair[0].0 < pair[1].0));
    let identity = (
        std::os::unix::fs::MetadataExt::dev(&metadata),
        std::os::unix::fs::MetadataExt::ino(&metadata),
    );
    Ok(KeyTree::Present { identity, files })
}

impl KeyTree {
    /// Whether the manifest holds the key file of `scope` under `root`.
    fn holds_key_of(&self, root: &std::path::Path, scope: &mneme_core::ScopeId) -> bool {
        let KeyTree::Present { files, .. } = self else {
            return false;
        };
        let path = mneme_store::keytree::db_path(root, scope);
        path.file_name().is_some_and(|name| {
            files
                .binary_search_by(|(file, _)| file.as_os_str().cmp(name))
                .is_ok()
        })
    }
}

impl FileStamp {
    fn of(metadata: &std::fs::Metadata) -> Self {
        FileStamp {
            device: std::os::unix::fs::MetadataExt::dev(metadata),
            inode: std::os::unix::fs::MetadataExt::ino(metadata),
            length_bytes: metadata.len(),
            modified: (
                std::os::unix::fs::MetadataExt::mtime(metadata),
                std::os::unix::fs::MetadataExt::mtime_nsec(metadata),
            ),
            changed: (
                std::os::unix::fs::MetadataExt::ctime(metadata),
                std::os::unix::fs::MetadataExt::ctime_nsec(metadata),
            ),
        }
    }
}

/// Refuse unless the workspace at `root`, read through a fresh read-only
/// handle, still has exactly the `pinned` custody for `scope`. A changed
/// ledger is a stale pin. An encrypted scope without its key file, and any
/// change to the key-tree observation, withhold the result as erased: the
/// app cannot prove the result was computed without key material that is
/// no longer the same. Changes undone before this read are the witness's.
fn require_custody(
    root: &std::path::Path,
    scope: &mneme_core::ScopeId,
    pinned: &Custody,
) -> Result<(), mneme_api::ApiError> {
    let fresh = mneme_store::Workspace::open_read_only(root, crate::workspace_config())
        .map_err(mneme_api::ApiError::from_store)?;
    let current = Custody::read(&fresh, scope)?;
    let ledger = (current.generation, &current.suppression, &current.punctures);
    if ledger != (pinned.generation, &pinned.suppression, &pinned.punctures) {
        return Err(stale());
    }
    // Missing key evidence never authorizes an encrypted scope: an absence
    // observed at both reads is not proof that no key was used between them.
    let is_encrypted = current.encrypted || pinned.encrypted;
    let is_key_missing = is_encrypted && !current.keys.holds_key_of(root, scope);
    if is_key_missing {
        return Err(keys_withheld());
    }
    if (&current.keys, current.encrypted) != (&pinned.keys, pinned.encrypted) {
        return Err(keys_withheld());
    }
    debug_assert!(current == *pinned);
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

    /// Charge one unit per item of a collection of `items` items, converted
    /// to the fixed-width work counter with a checked conversion; a count it
    /// cannot hold spends the whole budget.
    pub(super) fn charge_len(&mut self, items: impl TryInto<u64>) -> bool {
        match items.try_into() {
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

/// The key material a result was decrypted under is no longer the same, or
/// cannot be read: the result is withheld as erased.
fn keys_withheld() -> mneme_api::ApiError {
    mneme_api::ApiError::new(
        mneme_api::ApiErrorCode::Denied,
        "the result was withheld: the scope's key material changed or is unreadable",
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
        let found = super::nested_record_ids(&nested, &mut super::Budget::unmetered()).ok();
        assert_eq!(found, Some(Some(vec![target])));
    }

    /// M4: every value node is charged before it is visited, so a budget
    /// smaller than the value refuses the walk instead of finishing it.
    #[test]
    fn nested_reference_walk_charges_every_value_node() {
        let items = (0..8).map(mneme_core::Value::integer).collect::<Vec<_>>();
        let value = mneme_core::Value::sequence(items);
        let expired = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let mut enough = super::Budget::new(9, std::sync::Arc::clone(&expired));
        assert_eq!(
            super::nested_record_ids(&value, &mut enough).ok(),
            Some(Some(Vec::new()))
        );
        let mut short = super::Budget::new(8, expired);
        assert!(super::nested_record_ids(&value, &mut short).is_err());
    }

    /// M4: a container's children are charged before any is enqueued, so a
    /// wide container on a nearly spent budget is refused at its width
    /// charge: no child is scheduled or visited, and none is charged alone.
    #[test]
    fn a_wide_container_is_refused_before_its_children_are_scheduled() {
        let items = (0..1_000)
            .map(mneme_core::Value::integer)
            .collect::<Vec<_>>();
        let value = mneme_core::Value::sequence(items);
        let expired = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let mut budget = super::Budget::new(2, expired);
        assert!(super::nested_record_ids(&value, &mut budget).is_err());
        // The root, then the whole width in one charge, and nothing after.
        assert_eq!(budget.used(), 1_001);
        let mut pending = Vec::new();
        let mut spent = super::Budget::new(1, std::sync::Arc::default());
        assert!(super::schedule(&mut spent, &mut pending, 2, [&value, &value]).is_err());
        assert!(pending.is_empty(), "a refused width enqueues nothing");
    }

    /// B1: a scope whose key tree disappears between the pin and the fence
    /// is withheld as erased, although its ledger custody is unchanged; a
    /// key read that leaves the tree as it was does not refuse.
    #[test]
    fn removing_the_key_tree_after_the_pin_withholds_the_result() -> TestResult {
        let temp = tempfile::tempdir()?;
        let root = temp.path().join("workspace");
        drop(mneme_store::Workspace::create(
            &root,
            crate::workspace_config(),
        )?);
        let scope = mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "confidential")?;
        drop(mneme_store::keytree::PuncturableTree::open_or_init(
            &root, &scope,
        )?);
        assert!(mneme_store::keytree::is_scope_encrypted(&root, &scope));
        let reader = mneme_store::Workspace::open_read_only(&root, crate::workspace_config())?;
        let custody = super::Custody::read(&reader, &scope)?;
        drop(mneme_store::keytree::PuncturableTree::open_existing(
            &root, &scope,
        )?);
        super::require_custody(&root, &scope, &custody)?;
        std::fs::remove_dir_all(root.join(mneme_store::keytree::KEYTREE_DIRECTORY))?;
        let refused = super::require_custody(&root, &scope, &custody)
            .err()
            .map(|error| error.code);
        assert_eq!(refused, Some(mneme_api::ApiErrorCode::Denied));
        Ok(())
    }

    /// B1: an encrypted scope is never served while its key tree is absent,
    /// even when it was absent at the pin too.
    #[test]
    fn an_encrypted_scope_without_its_key_tree_is_withheld() -> TestResult {
        let temp = tempfile::tempdir()?;
        let root = temp.path().join("workspace");
        drop(mneme_store::Workspace::create(
            &root,
            crate::workspace_config(),
        )?);
        let scope = mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "confidential")?;
        let reader = mneme_store::Workspace::open_read_only(&root, crate::workspace_config())?;
        let custody = super::Custody::read(&reader, &scope)?;
        assert!(custody.encrypted);
        assert!(matches!(custody.keys, super::KeyTree::Absent));
        let refused = super::require_custody(&root, &scope, &custody)
            .err()
            .map(|error| error.code);
        assert_eq!(refused, Some(mneme_api::ApiErrorCode::Denied));
        Ok(())
    }

    /// Strict fail-closed manifest contract: a `-shm` sidecar appearing inside
    /// `keytree/` after the pin mismatches [`super::KeyTree::Present`] and
    /// withholds the result with `Denied`.
    #[test]
    fn adding_a_shm_sidecar_after_the_pin_withholds_the_result() -> TestResult {
        let temp = tempfile::tempdir()?;
        let root = temp.path().join("workspace");
        drop(mneme_store::Workspace::create(
            &root,
            crate::workspace_config(),
        )?);
        let scope = mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "confidential")?;
        drop(mneme_store::keytree::PuncturableTree::open_or_init(
            &root, &scope,
        )?);
        let reader = mneme_store::Workspace::open_read_only(&root, crate::workspace_config())?;
        let custody = super::Custody::read(&reader, &scope)?;
        let key_path = mneme_store::keytree::db_path(&root, &scope);
        let mut shm_name = key_path.file_name().ok_or("key file name")?.to_os_string();
        shm_name.push("-shm");
        std::fs::write(
            root.join(mneme_store::keytree::KEYTREE_DIRECTORY)
                .join(shm_name),
            b"shm-index",
        )?;
        let refused = super::require_custody(&root, &scope, &custody)
            .err()
            .map(|error| error.code);
        assert_eq!(refused, Some(mneme_api::ApiErrorCode::Denied));
        Ok(())
    }
}
