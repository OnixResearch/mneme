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
//! puncture barriers and whether a restore is pending. A recheck through a
//! reader of another workspace or scope fails, so two vaults that happen to
//! share a generation and sequence never vouch for each other.
//!
//! Every handle is opened strictly read-only
//! ([`mneme_store::Workspace::open_read_only_with_cache`]): no migration, no
//! participant registration, no lock file. The engine's
//! [`mneme_store::Workspace::eligibility_guard`] takes the shared commit lock,
//! which only a writable handle may hold, so this reader does not hold it.
//! The pinned engine (`mneme-core@50aa72f`) offers no read-only fence that
//! also orders a restore marker, portable retention merge or key puncture
//! after a read, so the window between the last recheck and the moment a
//! caller shows the view cannot be closed here; the shell rechecks right
//! before and right after it installs a view and withdraws it on mismatch,
//! as the note catalog does with its cached index (`notes::catalog`). A
//! read-only custody fence is tracked for Wave 3 in `mneme-core`.
//!
//! The timeline lists only revisions that changed a record of the reader's
//! scope, walking back from the head until it holds [`MAX_STOPS`] of them or
//! its commit bound or genesis is reached, so another scope's commits never
//! push a quiet scope's stops out of the window. Nothing a view returns
//! names the workspace head, its sequence or how many commits it holds: a
//! live view reads the head but reports only the scope's own stops.
//!
//! Nothing here writes: the counterfactual retraction preview runs on the
//! returned in-memory graph ([`mneme_notes::direction::epistemics::support`]),
//! so asking "what if retracted?" never advances the workspace revision.
//!
//! [`MAX_STOPS`]: mneme_notes::direction::epistemics::timeline::MAX_STOPS

mod collect;

/// Default bound on the scope's records one view admits, and so on the
/// record histories it reads.
const MAX_RECORDS: u32 = 4096;
/// Default bound on commits one timeline scan examines.
const MAX_COMMITS: u32 = 1024;
/// Most removed records one timeline scan waits to attribute to the scope.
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
    /// failed. The nodes resting on them are shown as not fully supported.
    pub unresolved: u32,
    /// A record, node, justification, width or ancestry-depth bound cut the
    /// collection short.
    pub truncated: bool,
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
        is_read && !self.truncated && !self.graph.is_truncated()
    }

    /// The custody this view was read under.
    pub fn custody(&self) -> &Custody {
        &self.custody
    }
}

/// The workspace, scope and retention state a view is served under.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Custody {
    genesis: mneme_core::WorkspaceRevisionId,
    scope: mneme_core::ScopeId,
    head_sequence: u64,
    /// The revision at `head_sequence`; `None` while a restore is pending.
    head: Option<mneme_core::WorkspaceRevisionId>,
    generation: u64,
    suppressions: mneme_core::ContentDigest,
    punctures: Vec<mneme_store::KeyPunctureBarrier>,
    is_restore_pending: bool,
}

impl Custody {
    /// Whether this custody was read under erasure generation `generation`.
    pub fn is_generation(&self, generation: u64) -> bool {
        self.generation == generation
    }

    /// Read the custody `workspace` serves `scope` under, with the revision
    /// at `sequence` read through the engine's restore gate.
    fn read(
        workspace: &mneme_store::Workspace,
        scope: &mneme_core::ScopeId,
        sequence: u64,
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
            is_restore_pending,
        })
    }

    /// Why `current`, read now, no longer serves this custody, if it does not.
    fn moved_to(&self, current: &Custody) -> Option<String> {
        if current.genesis != self.genesis || current.head != self.head {
            return Some(if current.is_restore_pending {
                "a restore was marked pending while the time-travel view was read".to_owned()
            } else {
                "the time-travel view was read from another workspace".to_owned()
            });
        }
        if current.generation != self.generation {
            return Some(format!(
                "the erasure generation moved from {} to {} while the time-travel view was read",
                self.generation, current.generation
            ));
        }
        (current != self)
            .then(|| "the retention state changed while the time-travel view was read".to_owned())
    }
}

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
    let workspace = reader.read_only_handle()?;
    let custody = Custody::read(&workspace, &reader.scope, workspace.current_sequence()?)?;
    if custody.is_restore_pending {
        return Err(super::super::UiError::Conflict(
            "a restore is pending: the time-travel view is withheld until it is applied".to_owned(),
        ));
    }
    let candidate = collect::assemble(&workspace, &reader.scope, request, budget, custody)?;
    recheck(reader, &candidate.custody)?;
    Ok(candidate)
}

/// Check, on a handle opened now through `reader`, that a view read under
/// `custody` may still be shown: the reader is for the same scope of the
/// same workspace, no restore is pending, and the erasure generation,
/// suppressions and key punctures are the ones it was read under.
pub fn recheck(
    reader: &super::runtime::ViewReader,
    custody: &Custody,
) -> Result<(), super::super::UiError> {
    if reader.scope != custody.scope {
        return Err(super::super::UiError::Conflict(
            "the time-travel view was read for another scope".to_owned(),
        ));
    }
    let fresh = reader.read_only_handle()?;
    let current = Custody::read(&fresh, &reader.scope, custody.head_sequence)?;
    match custody.moved_to(&current) {
        Some(reason) => Err(super::super::UiError::Conflict(reason)),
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

/// The stops with their recorded time.
fn stamped(
    workspace: &mneme_store::Workspace,
    touching: std::collections::BTreeMap<u64, mneme_core::WorkspaceRevisionId>,
) -> Result<Vec<mneme_notes::direction::epistemics::timeline::Stop>, super::super::UiError> {
    let named = touching.values().copied().collect();
    let commits = workspace.revision_commits_for(&named)?;
    Ok(touching
        .into_iter()
        .map(
            |(sequence, revision)| mneme_notes::direction::epistemics::timeline::Stop {
                revision: revision.to_hex(),
                sequence,
                recorded_at: commits
                    .get(&revision)
                    .map_or(0, |commit| commit.committed_at_ns),
                counts: None,
            },
        )
        .collect())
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

    /// Count every waiting removal of a record the scope `added` here.
    fn attribute(mut self, added: &[mneme_core::RecordId]) -> Self {
        for record in added {
            let removing = self.pending.remove(record).unwrap_or_default();
            let attributed = removing
                .into_iter()
                .filter_map(|sequence| Some((sequence, *self.removals.get(&sequence)?)));
            self.stops.extend(attributed);
        }
        self
    }

    /// Wait to attribute the records the commit `at` removed, within bound.
    fn remember(
        mut self,
        at: (u64, mneme_core::WorkspaceRevisionId),
        delta: &mneme_store::RevisionDelta,
    ) -> Self {
        let has_room =
            u32::try_from(self.pending.len()).is_ok_and(|waiting| waiting < MAX_PENDING_REMOVALS);
        if has_room && !delta.removed.is_empty() {
            self.removals.insert(at.0, at.1);
            for record in &delta.removed {
                self.pending
                    .entry(record.record_id)
                    .or_default()
                    .insert(at.0);
            }
        }
        self
    }

    /// The newest [`MAX_STOPS`] stops found, and whether older ones were cut.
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
        let is_trimmed = kept.len() < self.stops.len();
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

/// Record identities a current suppression withholds from support.
struct Withheld {
    /// Forgotten identities: never shown, at any revision.
    forgotten: std::collections::BTreeSet<mneme_core::RecordId>,
    /// Withdrawn identities: shown, but never supporting anything.
    withdrawn: std::collections::BTreeSet<mneme_core::RecordId>,
}

impl Withheld {
    fn of(suppressions: &[mneme_store::RetentionSuppression]) -> Self {
        let of = |mode: mneme_store::SuppressionMode| {
            suppressions
                .iter()
                .filter(|suppression| suppression.mode == mode)
                .map(|suppression| suppression.target)
                .collect()
        };
        Withheld {
            forgotten: of(mneme_store::SuppressionMode::Forgotten),
            withdrawn: of(mneme_store::SuppressionMode::Withdrawn),
        }
    }

    fn is_forgotten(&self, id: mneme_core::RecordId) -> bool {
        self.forgotten.contains(&id)
    }

    fn is_withdrawn(&self, id: mneme_core::RecordId) -> bool {
        self.withdrawn.contains(&id)
    }
}
