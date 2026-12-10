//! Read-only bitemporal time travel and support/blast-radius exploration.
//!
//! A scrubbed view reads an exact past revision, but always under the CURRENT
//! eligibility generation and suppressions: the snapshot is loaded pinned to
//! the generation read first, every record a current forget suppresses is
//! withheld (whatever revision the suppression names), and the candidate is
//! assembled completely before its custody is checked again on a handle
//! opened after the read ([`recheck`]). Scrubbing back to a revision from
//! before a source was forgotten therefore never shows that source again.
//!
//! The custody a view is served under ([`Custody`]) binds it to its
//! workspace (the genesis revision and the exact revision at the head
//! sequence it read), to the reader's authorized scope, and to the retention
//! state: erasure generation, active-suppression digest, the scope's key
//! puncture barriers, the key-tree directory (`keys`: removing or replacing
//! a scope's key tree makes its content unreadable without any ledger change)
//! and whether a restore is pending. A recheck through a reader of another
//! workspace or scope fails, so two vaults that happen to share a generation
//! and sequence never vouch for each other. Custody is opaque: its `Debug`
//! output is redacted, and a refusal names what moved, never a generation,
//! sequence or digest.
//!
//! Every refusal this module returns is one of its own bounded reasons
//! ([`public`]): an engine failure is classified before anything formats it,
//! so neither the returned error nor a banner built from it carries a vault
//! path, a ledger layout version or any other engine detail.
//!
//! Every handle is opened strictly read-only
//! ([`mneme_store::Workspace::open_read_only_with_cache`]): no migration, no
//! participant registration, no lock-file creation. Under the pinned engine
//! (`mneme-core@aab5be1`), [`mneme_store::Workspace::custody_guard`] opens
//! the existing lock file read-only and holds the shared workspace lock while
//! reading live custody state from disk, ordering restore markers
//! (`open_restored`), portable retention merges, key punctures and
//! eligibility barriers after the guard drops. Both [`explore_within`] and
//! [`recheck_guarded`] run under this read-only custody guard; the shell
//! holds the returned guard across installing a view and rechecks again once
//! it drops, withdrawing the view on any mismatch.
//!
//! The timeline lists only revisions that changed a record of the reader's
//! scope, walking back from the head until it holds [`MAX_STOPS`] of them or
//! its commit bound or genesis is reached, so another scope's commits never
//! push a quiet scope's stops out of the window. Nothing a view returns
//! names the workspace head, its sequence or how many commits it holds: a
//! live view reads the head but reports only the scope's own stops, numbered
//! 1, 2, … oldest first on the scope's own timeline, so commits other scopes
//! made between two of them leave no gap.
//!
//! Nothing here writes: the counterfactual retraction preview runs on the
//! returned in-memory graph ([`mneme_notes::direction::epistemics::support`]),
//! so asking "what if retracted?" never advances the workspace revision.
//!
//! [`MAX_STOPS`]: mneme_notes::direction::epistemics::timeline::MAX_STOPS

mod collect;
mod keys;
pub mod v2;

/// Default bound on the scope's records one view admits, and so on the
/// record histories it reads.
const MAX_RECORDS: u32 = 4096;
/// Default bound on commits one timeline scan examines.
const MAX_COMMITS: u32 = 1024;
/// Most `(record, removing sequence)` pairs one timeline scan holds while it
/// waits to attribute them to the scope.
const MAX_PENDING_REMOVALS: u32 = 4096;

/// Which revision and valid-time instant to read.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Request {
    /// The exact stop to read, in transport spelling; `None` reads live.
    pub recorded: Option<String>,
    /// Instant claims must be valid at, in Unix nanoseconds.
    pub valid_at: Option<i64>,
}

/// The bounds one read is admitted under.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Budget {
    /// Bounds on the support graph's nodes, justifications and their width.
    pub limits: mneme_notes::direction::epistemics::support::Limits,
    /// The scope's records admitted into the view, and so the histories read.
    pub records: u32,
    /// Commits the timeline scan examines.
    pub commits: u32,
}

impl Default for Budget {
    fn default() -> Self {
        Budget {
            limits: mneme_notes::direction::epistemics::support::Limits::STANDARD,
            records: MAX_RECORDS,
            commits: MAX_COMMITS,
        }
    }
}

/// One bounded epistemic view of the authorized scope.
///
/// Every public field is scope-authorized: the stops are the scope's own
/// commits, and nothing names the workspace head or its commit count.
#[derive(Clone, Debug)]
pub struct Exploration {
    /// The request this view answers: the applied recorded and valid time.
    pub request: Request,
    /// The exact stop the view shows; `None` when it reads live.
    pub viewed: Option<mneme_notes::direction::epistemics::timeline::Stop>,
    /// The newest revisions that changed this scope, oldest first; the
    /// viewed stop has counts.
    pub stops: Vec<mneme_notes::direction::epistemics::timeline::Stop>,
    /// Older revisions were not examined: the window is full, or the scan
    /// reached its commit bound before the workspace's first revision.
    pub stops_truncated: bool,
    pub graph: mneme_notes::direction::epistemics::support::Graph,
    /// Records of each kind in the graph.
    pub counts: mneme_notes::direction::epistemics::timeline::Counts,
    /// Claims the valid-time filter left out, including claims whose valid
    /// time is unknown.
    pub outside_valid_time: u32,
    /// Records in view that could not be parsed. They are missing from the
    /// graph, and justifications naming them leave their conclusions unknown.
    pub unreadable: u32,
    /// Dependencies (a source's parent, an excerpt's source) whose read
    /// failed, and accepting-decision reads that failed. The nodes resting
    /// on them are shown as not fully supported.
    pub unresolved: u32,
    /// Dependencies this view cannot disclose: outside the scope, not
    /// admitted, or of a kind support never rests on. The nodes resting on
    /// them are shown as not fully supported; no foreign identity is named.
    pub undisclosed: u32,
    /// Records of the scope with more than one concurrent head (disputed).
    /// A disputed source shows every exact pin; any other disputed record is
    /// withheld until the dispute is resolved, and could support anything.
    pub disputed: u32,
    /// A record, node, justification, width or ancestry-depth bound cut the
    /// collection short.
    pub truncated: bool,
    /// Wave 16 Epistemic Engine 2.0 read-only indicators (regime drift,
    /// epistemic debt / SPOF `HardCore`, calibrated producer trust, and
    /// quantitative bound attacks).
    pub signals: v2::EpistemicSignals,
    custody: Custody,
}

impl Exploration {
    /// Whether the view shows an exact past stop rather than live.
    pub fn is_historical(&self) -> bool {
        self.request.recorded.is_some()
    }

    /// Whether every record and dependency in view is in the graph.
    pub fn is_complete(&self) -> bool {
        let is_read = self.unreadable == 0 && self.unresolved == 0;
        let is_disclosed = self.undisclosed == 0 && self.disputed == 0;
        let is_whole = !self.truncated && !self.graph.is_truncated();
        is_read && is_disclosed && is_whole
    }

    /// The custody this view was read under.
    pub fn custody(&self) -> &Custody {
        &self.custody
    }
}

/// The workspace, scope and retention state a view is served under. Opaque:
/// it is compared, never shown, and its `Debug` output is redacted.
#[derive(Clone, PartialEq, Eq)]
pub struct Custody {
    genesis: mneme_core::WorkspaceRevisionId,
    scope: mneme_core::ScopeId,
    head_sequence: u64,
    /// The revision at `head_sequence`; `None` while a restore is pending.
    head: Option<mneme_core::WorkspaceRevisionId>,
    generation: u64,
    suppressions: mneme_core::ContentDigest,
    punctures: Vec<mneme_store::KeyPunctureBarrier>,
    keys: keys::KeyTree,
    engine: mneme_store::CustodyState,
    is_restore_pending: bool,
}

impl std::fmt::Debug for Custody {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("Custody(<redacted>)")
    }
}

impl Custody {
    /// Whether this custody was read under erasure generation `generation`.
    pub fn is_generation(&self, generation: u64) -> bool {
        self.generation == generation
    }

    /// Read the custody `workspace` serves `scope` under, with the revision
    /// at `sequence` read through the engine's restore gate and the live
    /// engine `CustodyState` observed under [`mneme_store::Workspace::custody_guard`].
    fn read(
        workspace: &mneme_store::Workspace,
        scope: &mneme_core::ScopeId,
        sequence: u64,
        engine: mneme_store::CustodyState,
    ) -> Result<Self, super::super::UiError> {
        let (head, is_restore_pending) = match workspace.revision_at_sequence(sequence) {
            Ok(head) => (head, false),
            Err(mneme_store::Failure::MissingRetentionState { .. }) => (None, true),
            Err(failure) => return Err(failure.into()),
        };
        Ok(Custody {
            genesis: workspace.genesis_revision()?,
            scope: scope.clone(),
            head_sequence: sequence,
            head,
            generation: workspace.eligibility_generation()?,
            suppressions: workspace.suppression_state_digest()?,
            punctures: workspace.key_puncture_barriers(scope)?,
            keys: keys::read(workspace.root())?,
            engine,
            is_restore_pending,
        })
    }

    /// Why `current`, read now, no longer serves this custody, if it does
    /// not. The reason names what moved, never its values. A move of the
    /// workspace, retention or key state is a withholding refusal, and so is
    /// a key tree now seen to be invalid where a valid one (or none) was. A
    /// key tree read the same both times while only the workspace directory
    /// holding it changed between, with nothing else moved, is not: no key
    /// was seen to change, but the view's key custody cannot be confirmed,
    /// so the view itself is refused and nothing else.
    fn moved_to(&self, current: &Custody) -> Option<super::super::UiError> {
        if current == self {
            return None;
        }
        let conflict = |reason: &str| Some(super::super::UiError::Conflict(reason.to_owned()));
        if current.genesis != self.genesis || current.head != self.head {
            return conflict(if current.is_restore_pending {
                "a restore was marked pending since the time-travel view was read"
            } else {
                "the time-travel view was read from another workspace"
            });
        }
        if current.generation != self.generation {
            return conflict(GENERATION_MOVED);
        }
        let is_retained = current.scope == self.scope
            && current.head_sequence == self.head_sequence
            && current.suppressions == self.suppressions
            && current.punctures == self.punctures
            && current.is_restore_pending == self.is_restore_pending
            && current.engine.is_restore_pending == self.engine.is_restore_pending
            && current.engine.suppression_digest == self.engine.suppression_digest
            && current.engine.puncture_digest == self.engine.puncture_digest
            && current.engine.invalidation_epoch == self.engine.invalidation_epoch;
        if !is_retained {
            return conflict("the retention state changed since the time-travel view was read");
        }
        if keys::is_unconfirmed(&self.keys, &current.keys)
            && current.engine.keytree_digest == self.engine.keytree_digest
        {
            return Some(super::super::UiError::State(KEYS_UNCONFIRMED.to_owned()));
        }
        debug_assert!(
            current.keys != self.keys
                || current.engine.keytree_digest != self.engine.keytree_digest
        );
        conflict("the encryption key tree changed since the time-travel view was read")
    }
}

/// The refusal when the erasure generation moved under a view.
const GENERATION_MOVED: &str = "the erasure generation moved since the time-travel view was read";
/// The refusal when the key tree read the same at both reads but the
/// workspace directory that holds it changed between them.
const KEYS_UNCONFIRMED: &str = "the workspace directory changed around its encryption key tree, \
                                so the time-travel view's key custody cannot be confirmed";
/// The refusal for any other failure the engine means as withholding.
const WITHHELD: &str = "the workspace withheld the time-travel view";
/// The refusal when the ledger cannot be opened as a workspace this reader
/// serves: it is missing, hidden or of another layout.
const UNREADABLE_LEDGER: &str =
    "the workspace ledger is missing or has a layout this reader does not support";
/// The refusal for any other failed read.
const READ_FAILED: &str = "the workspace could not be read";

/// Node identity of a record that is not a source revision.
pub fn node_id(record: mneme_core::RecordId) -> String {
    record.to_hex()
}

/// Node identity of one exact source revision. Each pin is its own node with
/// its own eligibility; pins of one content share an observation identity.
pub fn source_node_id(source: mneme_core::RecordId, revision: mneme_core::RevisionId) -> String {
    format!("source:{}@{}", source.to_hex(), revision.to_hex())
}

/// Read the timeline window and the support graph at the requested position.
pub fn explore(
    reader: &super::runtime::ViewReader,
    request: &Request,
) -> Result<Exploration, super::super::UiError> {
    explore_within(reader, request, &Budget::default())
}

/// [`explore`] under explicit bounds.
///
/// The whole candidate (stops, viewed revision and graph) is assembled
/// first; only then is its custody checked again on a fresh read-only
/// handle, so a handle opened before a restore was marked pending, or before
/// a suppression, puncture or barrier landed, never serves its view.
pub fn explore_within(
    reader: &super::runtime::ViewReader,
    request: &Request,
    budget: &Budget,
) -> Result<Exploration, super::super::UiError> {
    explored(reader, request, budget).map_err(public)
}

#[cfg(test)]
thread_local! {
    /// Work a test runs while [`explored`] holds its read-only custody guard.
    static DURING_COLLECTION: std::cell::RefCell<Option<Box<dyn FnOnce()>>> =
        std::cell::RefCell::new(None);
}

fn during_collection() {
    #[cfg(test)]
    if let Some(work) = DURING_COLLECTION.with(|hook| hook.borrow_mut().take()) {
        work();
    }
}

fn explored(
    reader: &super::runtime::ViewReader,
    request: &Request,
    budget: &Budget,
) -> Result<Exploration, super::super::UiError> {
    let workspace = reader.read_only_handle()?;
    let continuity = keys::watch::Continuity::arm(workspace.root())?;
    let generation = workspace.eligibility_generation()?;
    let guard = workspace.custody_guard(generation, None)?;
    let custody = Custody::read(
        &workspace,
        &reader.scope,
        workspace.current_sequence()?,
        guard.custody(),
    )?;
    if let Some(refusal) = custody.keys.invalid() {
        return Err(refusal);
    }
    if custody.is_restore_pending {
        return Err(super::super::UiError::Conflict(
            "a restore is pending: the time-travel view is withheld until it is applied".to_owned(),
        ));
    }
    let candidate = collect::assemble(&workspace, &reader.scope, request, budget, custody)?;
    during_collection();
    let fresh = reader.read_only_handle()?;
    verify_custody(&fresh, &reader.scope, &candidate.custody, guard.custody())?;
    continuity.require_quiet(workspace.root())?;
    drop(guard);
    Ok(candidate)
}

/// The refusal a caller may show for `error`, classified before anything
/// formats it. This module's own refusals (`Conflict`, `State`, `Io`) are
/// written from fixed reasons and an I/O error kind, so they pass as they
/// are; an engine failure never does, since its text may name the vault's
/// path, a ledger layout version, generations or records. A failure the
/// engine means as withholding stays a withholding refusal
/// ([`crate::notes::catalog::withholds_index`]); anything else, including
/// any variant added later, is a failed read.
fn public(error: super::super::UiError) -> super::super::UiError {
    match error {
        super::super::UiError::Conflict(_)
        | super::super::UiError::State(_)
        | super::super::UiError::Io(_)
        | super::super::UiError::Denied => error,
        super::super::UiError::Store(mneme_store::Failure::BarrierAdvanced { .. }) => {
            super::super::UiError::Conflict(GENERATION_MOVED.to_owned())
        }
        withheld if crate::notes::catalog::withholds_index(&withheld) => {
            super::super::UiError::Conflict(WITHHELD.to_owned())
        }
        super::super::UiError::Store(mneme_store::Failure::UnsupportedLayout(_)) => {
            super::super::UiError::State(UNREADABLE_LEDGER.to_owned())
        }
        _ => super::super::UiError::State(READ_FAILED.to_owned()),
    }
}

/// Check, under [`mneme_store::Workspace::custody_guard`] on a handle opened
/// now through `reader`, that a view read under `custody` may still be shown,
/// returning the live guard so the caller may hold it while installing the
/// view before exclusive restore or retention writers can land.
pub fn recheck_guarded(
    reader: &super::runtime::ViewReader,
    custody: &Custody,
) -> Result<mneme_store::CustodyGuard, super::super::UiError> {
    rechecked(reader, custody).map_err(public)
}

/// Check, on a handle opened now through `reader`, that a view read under
/// `custody` may still be shown: the reader is for the same scope of the
/// same workspace, no restore is pending, and the erasure generation,
/// suppressions and key punctures are the ones it was read under.
pub fn recheck(
    reader: &super::runtime::ViewReader,
    custody: &Custody,
) -> Result<(), super::super::UiError> {
    recheck_guarded(reader, custody).map(|_guard| ())
}

fn rechecked(
    reader: &super::runtime::ViewReader,
    custody: &Custody,
) -> Result<mneme_store::CustodyGuard, super::super::UiError> {
    if reader.scope != custody.scope {
        return Err(super::super::UiError::Conflict(
            "the time-travel view was read for another scope".to_owned(),
        ));
    }
    let fresh = reader.read_only_handle()?;
    let guard = fresh.custody_guard(custody.generation, None)?;
    verify_custody(&fresh, &reader.scope, custody, guard.custody())?;
    Ok(guard)
}

fn verify_custody(
    fresh: &mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
    custody: &Custody,
    engine: mneme_store::CustodyState,
) -> Result<(), super::super::UiError> {
    let mut current = Custody::read(fresh, scope, custody.head_sequence, engine)?;
    current.keys = keys::settled(fresh.root(), &custody.keys, current.keys)?;
    match custody.moved_to(&current) {
        Some(refusal) => Err(refusal),
        None => Ok(()),
    }
}

/// What bounds one timeline read.
struct Window<'a> {
    scope: &'a mneme_core::ScopeId,
    generation: u64,
    withheld: &'a Withheld,
}

/// The revisions that changed a record of the scope, newest first, until
/// [`MAX_STOPS`] are found or `commits` commits are examined; oldest first,
/// and whether older revisions were left unexamined.
///
/// A revision counts when it adds a visible record of the scope, or removes
/// one the scan later sees added in the scope. A revision whose only change
/// removes records the scan never sees added is left out: its scope cannot
/// be told without reading other scopes' records, so it is fenced.
///
/// [`MAX_STOPS`]: mneme_notes::direction::epistemics::timeline::MAX_STOPS
fn timeline_stops(
    workspace: &mneme_store::Workspace,
    window: &Window<'_>,
    head: (u64, mneme_core::WorkspaceRevisionId),
    commits: u32,
) -> Result<
    (
        Vec<mneme_notes::direction::epistemics::timeline::Stop>,
        bool,
    ),
    super::super::UiError,
> {
    let (head_sequence, head_revision) = head;
    let floor = head_sequence.saturating_sub(u64::from(commits));
    let mut scan = Scan::default();
    let (mut sequence, mut newer) = (head_sequence, head_revision);
    while sequence > floor && scan.is_open() {
        let older_sequence = sequence.saturating_sub(1);
        let older = revision_at(workspace, older_sequence)?;
        let delta = workspace.revision_delta(older, newer, Some(window.generation))?;
        scan = scan.observe((sequence, newer), &delta, window);
        (sequence, newer) = (older_sequence, older);
    }
    let (touching, is_trimmed) = scan.newest();
    debug_assert!(sequence <= head_sequence);
    debug_assert!(touching.keys().all(|stop| *stop <= head_sequence));
    let stops = stamped(workspace, touching)?;
    Ok((stops, is_trimmed || sequence > 0))
}

/// The stops with their recorded time, numbered 1, 2, … oldest first on the
/// scope's own timeline: the workspace sequences that found them are dropped.
fn stamped(
    workspace: &mneme_store::Workspace,
    touching: std::collections::BTreeMap<u64, mneme_core::WorkspaceRevisionId>,
) -> Result<Vec<mneme_notes::direction::epistemics::timeline::Stop>, super::super::UiError> {
    let named = touching.values().copied().collect();
    let commits = workspace.revision_commits_for(&named)?;
    let stops: Vec<mneme_notes::direction::epistemics::timeline::Stop> = touching
        .into_values()
        .zip(1_u64..)
        .map(
            |(revision, ordinal)| mneme_notes::direction::epistemics::timeline::Stop {
                revision: revision.to_hex(),
                ordinal,
                recorded_at: commits
                    .get(&revision)
                    .map_or(0, |commit| commit.committed_at_ns),
                counts: None,
            },
        )
        .collect();
    debug_assert!(
        stops
            .iter()
            .zip(1_u64..)
            .all(|(stop, at)| stop.ordinal == at)
    );
    debug_assert!(fits_stops(stops.len()));
    Ok(stops)
}

/// Whether `count` stops fit in one timeline window.
fn fits_stops(count: usize) -> bool {
    u32::try_from(count)
        .is_ok_and(|count| count <= mneme_notes::direction::epistemics::timeline::MAX_STOPS)
}

/// What one backwards timeline scan has found so far.
#[derive(Default)]
struct Scan {
    /// The scope's revisions found, by sequence.
    stops: std::collections::BTreeMap<u64, mneme_core::WorkspaceRevisionId>,
    /// Revisions that removed records not yet attributed, by sequence.
    removals: std::collections::BTreeMap<u64, mneme_core::WorkspaceRevisionId>,
    /// Removed records waiting for the commit that added them, with the
    /// sequences that removed them.
    pending: std::collections::BTreeMap<mneme_core::RecordId, std::collections::BTreeSet<u64>>,
    /// `(record, removing sequence)` pairs held in `pending`: what the
    /// removal bound charges, so one record removed by many commits is
    /// charged once per commit.
    waiting: u32,
    /// A removal was left unattributed because the pending bound was
    /// reached, so an older stop may be missing.
    is_overflowed: bool,
}

impl Scan {
    fn is_open(&self) -> bool {
        u32::try_from(self.stops.len())
            .is_ok_and(|found| found < mneme_notes::direction::epistemics::timeline::MAX_STOPS)
    }

    /// Account for the commit `at` made, from `delta`.
    fn observe(
        self,
        at: (u64, mneme_core::WorkspaceRevisionId),
        delta: &mneme_store::RevisionDelta,
        window: &Window<'_>,
    ) -> Self {
        let added: Vec<mneme_core::RecordId> = delta
            .added
            .iter()
            .filter(|record| record.scope == *window.scope)
            .filter(|record| !window.withheld.is_forgotten(record.record_id))
            .map(|record| record.record_id)
            .collect();
        let mut scan = self.attribute(&added);
        if !added.is_empty() {
            scan.stops.insert(at.0, at.1);
        }
        scan.remember(at, delta)
    }

    /// Count every waiting removal of a record the scope `added` here, and
    /// release the pairs it held.
    fn attribute(mut self, added: &[mneme_core::RecordId]) -> Self {
        for record in added {
            let removing = self.pending.remove(record).unwrap_or_default();
            debug_assert!(fits_waiting(removing.len(), self.waiting));
            self.waiting = removing
                .iter()
                .fold(self.waiting, |waiting, _| waiting.saturating_sub(1));
            let attributed = removing
                .into_iter()
                .filter_map(|sequence| Some((sequence, *self.removals.get(&sequence)?)));
            self.stops.extend(attributed);
        }
        self
    }

    /// Wait to attribute the records the commit `at` removed. The bound is
    /// charged per `(record, sequence)` pair and checked before every new
    /// pair, whether or not the record already waits for an older removal:
    /// a commit removing more records than the room left is remembered up
    /// to the bound and marks the scan overflowed.
    fn remember(
        mut self,
        at: (u64, mneme_core::WorkspaceRevisionId),
        delta: &mneme_store::RevisionDelta,
    ) -> Self {
        let mut has_remembered = false;
        for record in &delta.removed {
            let is_held = self
                .pending
                .get(&record.record_id)
                .is_some_and(|removing| removing.contains(&at.0));
            if is_held {
                continue;
            }
            if !self.has_room() {
                self.is_overflowed = true;
                break;
            }
            self.pending
                .entry(record.record_id)
                .or_default()
                .insert(at.0);
            self.waiting = self.waiting.saturating_add(1);
            has_remembered = true;
        }
        if has_remembered {
            self.removals.insert(at.0, at.1);
        }
        debug_assert!(self.pending_fits());
        debug_assert!(self.pending.values().all(|removing| !removing.is_empty()));
        self
    }

    /// Whether one more `(record, sequence)` pair may wait.
    fn has_room(&self) -> bool {
        self.waiting < MAX_PENDING_REMOVALS
    }

    fn pending_fits(&self) -> bool {
        fits_waiting(self.pending.len(), self.waiting) && self.waiting <= MAX_PENDING_REMOVALS
    }

    /// The newest [`MAX_STOPS`] stops found, and whether older ones were cut
    /// or may be missing.
    ///
    /// [`MAX_STOPS`]: mneme_notes::direction::epistemics::timeline::MAX_STOPS
    fn newest(
        self,
    ) -> (
        std::collections::BTreeMap<u64, mneme_core::WorkspaceRevisionId>,
        bool,
    ) {
        let kept: std::collections::BTreeMap<_, _> = self
            .stops
            .iter()
            .rev()
            .zip(0..mneme_notes::direction::epistemics::timeline::MAX_STOPS)
            .map(|((sequence, revision), _)| (*sequence, *revision))
            .collect();
        let is_trimmed = kept.len() < self.stops.len() || self.is_overflowed;
        (kept, is_trimmed)
    }
}

fn revision_at(
    workspace: &mneme_store::Workspace,
    sequence: u64,
) -> Result<mneme_core::WorkspaceRevisionId, super::super::UiError> {
    workspace.revision_at_sequence(sequence)?.ok_or_else(|| {
        super::super::UiError::State("a committed revision is missing from the ledger".to_owned())
    })
}

/// Whether `pairs` pairs are at most the `waiting` ones charged.
fn fits_waiting(pairs: usize, waiting: u32) -> bool {
    u32::try_from(pairs).is_ok_and(|pairs| pairs <= waiting)
}

/// Records a current suppression withholds from support.
///
/// Forgetting is withheld by identity, whatever revision it names: the
/// forgotten content may be any of them. Withdrawal is exact, as the engine
/// reads it (`mneme_memory::View::suppression_for`): one naming a revision
/// withdraws that revision only, one naming none withdraws them all.
struct Withheld {
    /// Forgotten identities: never shown, at any revision.
    forgotten: std::collections::BTreeSet<mneme_core::RecordId>,
    /// Withdrawn records, shown but never supporting anything: every
    /// revision (`None`) or the exact revisions named.
    withdrawn: std::collections::BTreeMap<
        mneme_core::RecordId,
        Option<std::collections::BTreeSet<mneme_core::RevisionId>>,
    >,
}

impl Withheld {
    fn of(suppressions: &[mneme_store::RetentionSuppression]) -> Self {
        let mut withheld = Withheld {
            forgotten: std::collections::BTreeSet::new(),
            withdrawn: std::collections::BTreeMap::new(),
        };
        for suppression in suppressions {
            if suppression.mode == mneme_store::SuppressionMode::Forgotten {
                withheld.forgotten.insert(suppression.target);
            } else {
                withheld.withdraw(suppression.target, suppression.revision);
            }
        }
        debug_assert!(withheld.forgotten.len() <= suppressions.len());
        debug_assert!(withheld.withdrawn.len() <= suppressions.len());
        withheld
    }

    /// Withdraw `revision` of `target`, or every revision when `None`.
    fn withdraw(&mut self, target: mneme_core::RecordId, revision: Option<mneme_core::RevisionId>) {
        let entry = self
            .withdrawn
            .entry(target)
            .or_insert_with(|| Some(std::collections::BTreeSet::new()));
        match (revision, entry) {
            (None, entry) => *entry = None,
            (Some(revision), Some(revisions)) => {
                revisions.insert(revision);
            }
            (Some(_), None) => {}
        }
    }

    fn is_forgotten(&self, id: mneme_core::RecordId) -> bool {
        self.forgotten.contains(&id)
    }

    /// Whether this exact revision of the record is withdrawn.
    fn is_withdrawn(&self, record: &mneme_core::RecordEnvelope) -> bool {
        self.withdrawn
            .get(&record.record_id)
            .is_some_and(|revisions| {
                revisions
                    .as_ref()
                    .is_none_or(|revisions| revisions.contains(&record.revision_id))
            })
    }
}

#[cfg(test)]
mod tests;
