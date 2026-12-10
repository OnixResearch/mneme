//! Assembly of one candidate view: the scope's records at the viewed
//! revision, admitted under the read's bounds, collected into the support
//! graph the retention engine would ground them in.
//!
//! Support is read as the engine grounds it: one conjunctive justification
//! per excerpt, per derivation and per episode with dependencies. An excerpt
//! always requires its own exact source revision, whether or not it declares
//! ancestry; with ancestry it is credited with the ancestors' corroboration
//! only (`mneme-retention` registers source and ancestry as one hyperedge;
//! `mneme-memory` roots a restating citation at its ancestors). Each exact
//! `(source, revision)` pin is its own node with its own eligibility, and
//! pins of one content share an observation identity so corroboration counts
//! that content once. Premise eligibility is the engine's wherever a premise
//! is reached: a claim transmits support only when accepted, backed by an
//! accepting decision and not withdrawn, whether a derivation names it, an
//! excerpt's ancestry does or an episode relates it. An episode requires its
//! source and every related record, as `mneme-retention` registers them as
//! one hyperedge, but is credited only with its source's corroboration, or
//! is its own observation when it names no source (`contraction.rs` root
//! accounting): a related record is a requirement, never an observation.
//! Withdrawn, retracted or incomplete records are shown but never support
//! anything. Withdrawal is exact: a suppression naming one revision of a
//! source withdraws that pin only.
//!
//! A record of the scope with several concurrent heads (a synced, disputed
//! frontier) is never collapsed to one of them: a disputed source shows
//! each exact pin, and any other disputed record is withheld and counted
//! ([`super::Exploration::disputed`]), so no head is silently dropped. A
//! disputed decision authorizes nothing: no head of it backs a claim's
//! acceptance, whichever one the engine's lookup would pick.
//!
//! Every bound this module owns is applied before the work it bounds: the
//! scope's records are admitted up to the record bound (one record of
//! lookahead tells whether more were left, and a record whose heads the
//! bound would split is withheld whole) before their histories are read,
//! and a roster, premise list or episode wider than the graph's bounds is cut
//! before it is copied, expanded or scanned; an episode's width is read from
//! its borrowed payload at admission, so an over-wide one is described there
//! and never moved into the view. Admitted records are moved out of the
//! snapshot, never cloned. When the collection was cut, a record could not
//! be read or a disputed record was withheld, an omitted
//! record could support any conclusion, so no conclusion is ever reported as
//! collapsing: every supported node is left partial.
//!
//! These are bounds on what the view admits and discloses (output and
//! collection caps), not on engine I/O. Under the pinned engine
//! (`mneme-core@aab5be1`), the store's on-demand `SnapshotHandle` membership
//! carries no scope, so scoped collection still uses `snapshot_at` (which
//! loads and decodes every record of the snapshot before returning) and
//! `record_histories_of` (which loads every retained revision of each admitted
//! record before checking their total).

/// Longest node label shown, in UTF-8 bytes, the ellipsis included.
const LABEL_BYTES: usize = 160;
const ELLIPSIS: &str = "…";
/// Longest source derivation chain followed from one source.
const MAX_ANCESTRY: u32 = 64;

/// Assemble the whole candidate view under `custody` before anything checks
/// whether it may be served.
pub(super) fn assemble(
    workspace: &mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
    request: &super::Request,
    budget: &super::Budget,
    custody: super::Custody,
) -> Result<super::Exploration, crate::model::UiError> {
    let head = custody.head.ok_or_else(|| {
        crate::model::UiError::Conflict("a restore is pending: the view is withheld".to_owned())
    })?;
    let suppressions = workspace.active_suppressions()?;
    let withheld = super::Withheld::of(&suppressions);
    let window = super::Window {
        scope,
        generation: custody.generation,
        withheld: &withheld,
    };
    let at = (custody.head_sequence, head);
    let (stops, stops_truncated) = super::timeline_stops(workspace, &window, at, budget.commits)?;
    let viewed = viewed_stop(&stops, request)?;
    let revision = match &viewed {
        Some(stop) => parse_revision(&stop.revision)?,
        None => head,
    };
    let snapshot = workspace.snapshot_at(revision, Some(custody.generation))?;
    let reading = Admission {
        valid_at: request.valid_at,
        budget,
    };
    let collected = read_view(workspace, snapshot, suppressions, &window, &reading)?;
    debug_assert!(collected.node_count <= budget.limits.nodes);
    debug_assert!(viewed.is_none() == request.recorded.is_none());
    Ok(collected.into_exploration(request, viewed, (stops, stops_truncated), custody))
}

/// The exact stop `request` names, or `None` for live.
fn viewed_stop(
    stops: &[mneme_notes::direction::epistemics::timeline::Stop],
    request: &super::Request,
) -> Result<Option<mneme_notes::direction::epistemics::timeline::Stop>, crate::model::UiError> {
    let Some(recorded) = request.recorded.as_deref() else {
        return Ok(None);
    };
    match stops.iter().find(|stop| stop.revision == recorded) {
        Some(stop) => Ok(Some(stop.clone())),
        None => Err(crate::model::UiError::State(
            "the scrubbed revision is outside the timeline window".to_owned(),
        )),
    }
}

fn parse_revision(hex: &str) -> Result<mneme_core::WorkspaceRevisionId, crate::model::UiError> {
    mneme_core::WorkspaceRevisionId::from_hex(hex).map_err(|_| {
        crate::model::UiError::State("the scrubbed revision is not a revision identity".to_owned())
    })
}

/// The per-read parameters a collection runs under.
struct Admission<'a> {
    valid_at: Option<i64>,
    budget: &'a super::Budget,
}

/// The scope's visible records admitted under the record bound, decided on
/// the borrowed snapshot before anything is copied. Every concurrent head of
/// a record counts against the bound, and a record is admitted with all of
/// its heads or not at all. A record one head of which is an episode naming
/// more dependencies than the dependency bound is admitted only as a bounded
/// description ([`CutEpisode`]): none of its heads is moved into the view,
/// so its related set is never copied.
struct Admitted {
    /// The records whose heads are moved into the view.
    ids: std::collections::BTreeSet<mneme_core::RecordId>,
    cut: std::collections::BTreeMap<mneme_core::RecordId, CutEpisode>,
    is_cut: bool,
}

/// What a view shows of a record admitted with an over-wide episode head,
/// read from its borrowed payload.
struct CutEpisode {
    /// The episode's node; `None` when the record has several concurrent
    /// heads and is withheld as disputed.
    node: Option<mneme_notes::direction::epistemics::support::Node>,
}

impl Admitted {
    /// Admit up to the budget's record bound of envelopes, reading exactly
    /// one more only to tell whether any were left out, and cut every record
    /// with an episode head naming more than its dependency bound. The
    /// engine lists a snapshot's records by identity, so a record's heads
    /// are adjacent: when the envelope past the bound is another head of a
    /// record already admitted, that record is withheld whole, since the
    /// heads admitted could not speak for the one left out.
    fn of(
        snapshot: &mneme_store::Snapshot,
        window: &super::Window<'_>,
        budget: &super::Budget,
    ) -> Self {
        let mut visible = visible(snapshot, window);
        let mut heads: std::collections::BTreeMap<_, Vec<&mneme_core::RecordEnvelope>> =
            std::collections::BTreeMap::new();
        for record in (0..budget.records).map_while(|_| visible.next()) {
            heads.entry(record.record_id).or_default().push(record);
        }
        let next = visible.next();
        if let Some(boundary) = next {
            heads.remove(&boundary.record_id);
        }
        let (cut, whole): (std::collections::BTreeMap<_, _>, _) =
            heads.into_iter().partition(|(_, heads)| {
                heads
                    .iter()
                    .any(|record| is_over_wide(record, budget.limits.dependencies))
            });
        let cut: std::collections::BTreeMap<_, _> = cut
            .into_iter()
            .map(|(id, heads)| (id, CutEpisode::of(&heads, window.withheld)))
            .collect();
        let ids: std::collections::BTreeSet<_> = whole.into_keys().collect();
        debug_assert!(fits_within(ids.len(), budget.records));
        debug_assert!(cut.keys().all(|id| !ids.contains(id)));
        Admitted {
            ids,
            cut,
            is_cut: next.is_some(),
        }
    }

    /// Move the admitted records' heads out of `snapshot`, dropping the
    /// rest; nothing is cloned.
    fn take(
        &self,
        snapshot: &mut mneme_store::Snapshot,
        scope: &mneme_core::ScopeId,
    ) -> Vec<mneme_core::RecordEnvelope> {
        let records: Vec<mneme_core::RecordEnvelope> = std::mem::take(&mut snapshot.records)
            .into_iter()
            .filter(|record| record.scope == *scope && self.ids.contains(&record.record_id))
            .collect();
        debug_assert!(records.iter().all(|record| record.scope == *scope));
        debug_assert!(self.ids.len() <= records.len());
        records
    }
}

/// The scope's records `window` lets a view see, in snapshot order.
fn visible<'a>(
    snapshot: &'a mneme_store::Snapshot,
    window: &'a super::Window<'_>,
) -> impl Iterator<Item = &'a mneme_core::RecordEnvelope> {
    snapshot
        .records
        .iter()
        .filter(|record| record.scope == *window.scope)
        .filter(|record| !window.withheld.is_forgotten(record.record_id))
}

/// Whether `record` is an episode naming more than `dependencies`
/// dependencies, read from its borrowed payload.
fn is_over_wide(record: &mneme_core::RecordEnvelope, dependencies: u32) -> bool {
    record.kind == mneme_core::RecordKind::Episode
        && !fits_within(episode_width(record), dependencies)
}

impl CutEpisode {
    /// The bounded description of the record with these `heads`, built
    /// from the borrowed payload of its one head; a disputed record is
    /// described by nothing but its dispute.
    fn of(heads: &[&mneme_core::RecordEnvelope], withheld: &super::Withheld) -> Self {
        let [record] = heads else {
            debug_assert!(heads.len() > 1);
            return CutEpisode { node: None };
        };
        let id = node_id(record.record_id);
        let label = match record
            .payload
            .get("summary")
            .and_then(mneme_core::Value::as_string)
        {
            Some(summary) => format!("episode: {summary}"),
            None => format!("episode {}", short(record.record_id)),
        };
        let grounding = if record.payload.get("source").is_some() {
            mneme_notes::direction::epistemics::support::Grounding::Supported
        } else {
            mneme_notes::direction::epistemics::support::Grounding::Observation
        };
        let kind = mneme_notes::direction::epistemics::support::NodeKind::Episode;
        let node = mneme_notes::direction::epistemics::support::Node {
            grounding,
            eligible: !withheld.is_withdrawn(record),
            ..supported(kind, &id, label)
        };
        debug_assert!(node.label.len() <= LABEL_BYTES);
        CutEpisode { node: Some(node) }
    }
}

/// Build the memory view of the admitted records of `snapshot` and collect
/// its bounded graph. Histories are read for the admitted records only; the
/// pinned engine reads each one's whole retained history (see the module
/// note), so the record bound is what bounds that I/O here.
fn read_view(
    workspace: &mneme_store::Workspace,
    mut snapshot: mneme_store::Snapshot,
    suppressions: Vec<mneme_store::RetentionSuppression>,
    window: &super::Window<'_>,
    admission: &Admission<'_>,
) -> Result<Collector, crate::model::UiError> {
    let budget = admission.budget;
    let admitted = Admitted::of(&snapshot, window, budget);
    let history: std::collections::BTreeMap<_, _> = workspace
        .record_histories_of(&snapshot, &admitted.ids)?
        .into_values()
        .flatten()
        .map(|record| ((record.record_id, record.revision_id), record))
        .collect();
    let records = admitted.take(&mut snapshot, window.scope);
    debug_assert!(
        records
            .iter()
            .all(|record| !admitted.cut.contains_key(&record.record_id))
    );
    let wanted = wanted_revisions(snapshot.revision, records.iter().chain(history.values()));
    let sequences = workspace.revision_sequences_for(&wanted)?;
    let scoped = mneme_store::Snapshot {
        records,
        ..snapshot
    };
    let view = mneme_memory::View::with_retention(
        scoped,
        workspace.root(),
        history,
        sequences.clone(),
        suppressions,
    )
    .with_access(mneme_memory::Access::scopes([window.scope.clone()]));
    let reading = Reading::new(&view, window, &sequences, admission.valid_at, &admitted.cut);
    let mut collected = reading.collect(budget.limits);
    collected.signals = super::v2::project(&view);
    debug_assert!(collected.node_count <= budget.limits.nodes);
    Ok(collected.cut_if(admitted.is_cut).finish())
}

/// The revisions a view over these records looks up: the viewed revision,
/// each decision's input revision and each derivation's evaluation revision.
fn wanted_revisions<'a>(
    viewed: mneme_core::WorkspaceRevisionId,
    records: impl Iterator<Item = &'a mneme_core::RecordEnvelope>,
) -> std::collections::BTreeSet<mneme_core::WorkspaceRevisionId> {
    std::iter::once(viewed)
        .chain(records.filter_map(named_revision))
        .collect()
}

/// The revision a decision or derivation names, which a view looks up.
fn named_revision(record: &mneme_core::RecordEnvelope) -> Option<mneme_core::WorkspaceRevisionId> {
    if record.kind == mneme_core::RecordKind::Decision {
        let decision = mneme_memory::DecisionView::parse(record.clone()).ok()?;
        return Some(decision.input_revision);
    }
    if record.kind == mneme_core::RecordKind::Derivation {
        let derivation = mneme_memory::DerivationView::parse(record.clone()).ok()?;
        return Some(derivation.evaluation_revision);
    }
    None
}

/// What one collection reads.
struct Reading<'a> {
    view: &'a mneme_memory::View,
    scope: &'a mneme_core::ScopeId,
    withheld: &'a super::Withheld,
    sequences: &'a std::collections::BTreeMap<mneme_core::WorkspaceRevisionId, u64>,
    valid_at: Option<i64>,
    /// The scope's admitted records with one head, by identity: what a
    /// dependency naming a record resolves to.
    records: std::collections::BTreeMap<mneme_core::RecordId, &'a mneme_core::RecordEnvelope>,
    /// Every admitted head of the scope's records, by identity; a disputed
    /// record has more than one.
    heads: std::collections::BTreeMap<mneme_core::RecordId, Vec<&'a mneme_core::RecordEnvelope>>,
    /// The records admitted only as a bounded description, by identity.
    cut: &'a std::collections::BTreeMap<mneme_core::RecordId, CutEpisode>,
}

/// The bounded nodes and justifications one view discloses, collected under
/// the graph bounds as they are found.
struct Collector {
    limits: mneme_notes::direction::epistemics::support::Limits,
    nodes: Vec<mneme_notes::direction::epistemics::support::Node>,
    present: std::collections::BTreeSet<String>,
    justifications: Vec<mneme_notes::direction::epistemics::support::Justification>,
    node_count: u32,
    justification_count: u32,
    /// Nodes some support of which could not be disclosed.
    partial: std::collections::BTreeSet<String>,
    /// Nodes left out on purpose (outside the valid time): a justification
    /// resting on one is not complete at this instant, so it is dropped.
    excluded: std::collections::BTreeSet<String>,
    counts: mneme_notes::direction::epistemics::timeline::Counts,
    outside_valid_time: u32,
    unreadable: u32,
    unresolved: u32,
    undisclosed: u32,
    disputed: u32,
    truncated: bool,
    signals: super::v2::EpistemicSignals,
}

impl Collector {
    fn new(limits: mneme_notes::direction::epistemics::support::Limits) -> Self {
        Collector {
            limits,
            nodes: Vec::new(),
            present: std::collections::BTreeSet::new(),
            justifications: Vec::new(),
            node_count: 0,
            justification_count: 0,
            partial: std::collections::BTreeSet::new(),
            excluded: std::collections::BTreeSet::new(),
            counts: mneme_notes::direction::epistemics::timeline::Counts {
                sources: 0,
                claims: 0,
                decisions: 0,
                summaries: 0,
            },
            outside_valid_time: 0,
            unreadable: 0,
            unresolved: 0,
            undisclosed: 0,
            disputed: 0,
            truncated: false,
            signals: super::v2::EpistemicSignals::default(),
        }
    }

    /// Add `node` unless the node bound is reached; whether it is present.
    fn add(&mut self, node: mneme_notes::direction::epistemics::support::Node) -> bool {
        if self.present.contains(&node.id) {
            return true;
        }
        if self.is_full() {
            self.truncated = true;
            return false;
        }
        self.node_count = self.node_count.saturating_add(1);
        self.present.insert(node.id.clone());
        self.nodes.push(node);
        true
    }

    fn is_full(&self) -> bool {
        self.node_count >= self.limits.nodes
    }

    /// Justifications that still fit under the bound.
    fn room(&self) -> u32 {
        self.limits
            .justifications
            .saturating_sub(self.justification_count)
    }

    /// Add one justification unless the bound is reached, which leaves its
    /// conclusion partial.
    fn justify(
        &mut self,
        dependencies: Dependencies,
        conclusion: &str,
        kind: mneme_notes::direction::epistemics::support::EdgeKind,
    ) {
        if self.room() == 0 {
            self.truncated = true;
            self.partial.insert(conclusion.to_owned());
            return;
        }
        self.justification_count = self.justification_count.saturating_add(1);
        self.justifications
            .push(mneme_notes::direction::epistemics::support::Justification {
                premises: dependencies.premises,
                requires: dependencies.requires,
                conclusion: conclusion.to_owned(),
                kind,
            });
    }

    /// `premise` corroborates `conclusion` on its own.
    fn corroborate(&mut self, premise: String, conclusion: &str) {
        let edge = mneme_notes::direction::epistemics::support::EdgeKind::CorroboratedBy;
        self.justify(Dependencies::premise(premise), conclusion, edge);
    }

    /// Record what `plan` says `id` rests on.
    fn apply(&mut self, plan: Plan, id: &str) {
        match plan.justification {
            Some((dependencies, kind)) => self.justify(dependencies, id, kind),
            None if plan.is_disclosed => {}
            None => {
                self.partial.insert(id.to_owned());
            }
        }
    }

    /// Count how a source's parent resolved.
    fn note(&mut self, parent: &Parent) {
        match parent {
            Parent::Failed => self.unresolved = self.unresolved.saturating_add(1),
            Parent::Fenced => self.undisclose(),
            Parent::Cut => self.truncated = true,
            Parent::Original | Parent::Found(_) | Parent::Forgotten => {}
        }
    }

    /// Count one dependency this view cannot disclose.
    fn undisclose(&mut self) {
        self.undisclosed = self.undisclosed.saturating_add(1);
    }

    fn cut_if(mut self, is_cut: bool) -> Self {
        self.truncated = self.truncated || is_cut;
        self
    }

    /// Apply partial groundings and drop justifications resting on excluded
    /// nodes. A collection that was cut, met an unreadable record or
    /// withheld a disputed one may have left out support for anything, so
    /// every supported node is partial.
    fn finish(mut self) -> Self {
        let is_open = self.truncated || self.unreadable > 0 || self.disputed > 0;
        let partial = std::mem::take(&mut self.partial);
        let grounding = |node: &mneme_notes::direction::epistemics::support::Node| {
            let is_partial = is_open || partial.contains(&node.id);
            match node.grounding {
                mneme_notes::direction::epistemics::support::Grounding::Supported
                | mneme_notes::direction::epistemics::support::Grounding::Observation
                    if is_partial =>
                {
                    mneme_notes::direction::epistemics::support::Grounding::Partial
                }
                other => other,
            }
        };
        self.nodes = std::mem::take(&mut self.nodes)
            .into_iter()
            .map(|node| mneme_notes::direction::epistemics::support::Node {
                grounding: grounding(&node),
                ..node
            })
            .collect();
        let excluded = std::mem::take(&mut self.excluded);
        self.justifications.retain(|justification| {
            !justification
                .premises
                .iter()
                .chain(&justification.requires)
                .any(|id| excluded.contains(id))
        });
        debug_assert!(self.partial.is_empty());
        debug_assert!(self.nodes.len() == self.present.len());
        self
    }

    fn into_exploration(
        self,
        request: &super::Request,
        viewed: Option<mneme_notes::direction::epistemics::timeline::Stop>,
        window: (
            Vec<mneme_notes::direction::epistemics::timeline::Stop>,
            bool,
        ),
        custody: super::Custody,
    ) -> super::Exploration {
        debug_assert!(self.excluded.is_empty());
        debug_assert!(self.node_count <= self.limits.nodes);
        let counts = Some(self.counts);
        let viewed = viewed
            .map(|stop| mneme_notes::direction::epistemics::timeline::Stop { counts, ..stop });
        let (stops, stops_truncated) = window;
        let stops = stops
            .into_iter()
            .map(|stop| match &viewed {
                Some(shown) if shown.revision == stop.revision => shown.clone(),
                Some(_) | None => stop,
            })
            .collect();
        super::Exploration {
            request: request.clone(),
            viewed,
            stops,
            stops_truncated,
            graph: mneme_notes::direction::epistemics::support::Graph::new(
                self.nodes,
                self.justifications,
                self.limits,
            ),
            counts: self.counts,
            outside_valid_time: self.outside_valid_time,
            unreadable: self.unreadable,
            unresolved: self.unresolved,
            undisclosed: self.undisclosed,
            disputed: self.disputed,
            truncated: self.truncated,
            signals: self.signals,
            custody,
        }
    }
}

/// The dependencies of one justification.
struct Dependencies {
    /// What the conclusion rests on and is credited with.
    premises: Vec<String>,
    /// What the conclusion needs but is not credited with.
    requires: Vec<String>,
}

impl Dependencies {
    fn premise(premise: String) -> Self {
        Dependencies {
            premises: vec![premise],
            requires: Vec::new(),
        }
    }
}

/// How one source's derivation parent resolves.
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
enum Parent {
    /// An original source.
    Original,
    /// The exact parent revision, readable in this scope.
    Found(Box<mneme_memory::SourceView>),
    /// The parent was forgotten: the source grounds nothing.
    Forgotten,
    /// The parent is outside the scope.
    Fenced,
    /// Reading the parent failed.
    Failed,
    /// The parent is past the ancestry bound.
    Cut,
}

/// How one dependency of a record resolves.
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
enum Dependency {
    /// A node that may transmit support.
    Shown(String),
    /// A node shown but not eligible to transmit support, such as an
    /// unaccepted claim.
    Ineligible(String),
    /// Forgotten: it can never hold again.
    Forgotten,
    /// Outside the scope, past a bound or not admitted.
    Fenced,
}

impl Dependency {
    fn id(&self) -> Option<String> {
        match self {
            Dependency::Shown(id) | Dependency::Ineligible(id) => Some(id.clone()),
            Dependency::Forgotten | Dependency::Fenced => None,
        }
    }
}

/// The one justification a record rests on, as far as it can be disclosed.
struct Plan {
    justification: Option<(
        Dependencies,
        mneme_notes::direction::epistemics::support::EdgeKind,
    )>,
    /// False when the record's support exists but cannot be shown.
    is_disclosed: bool,
    /// False when a dependency may not transmit support or was forgotten.
    is_eligible: bool,
    /// A bound cut the dependency list before any dependency was read.
    is_cut: bool,
}

impl Plan {
    fn of(
        premises: &[Dependency],
        requires: &[Dependency],
        kind: mneme_notes::direction::epistemics::support::EdgeKind,
    ) -> Self {
        let all = || premises.iter().chain(requires);
        if all().any(|dependency| matches!(dependency, Dependency::Forgotten)) {
            return Plan::forgotten();
        }
        let is_eligible = !all().any(|dependency| matches!(dependency, Dependency::Ineligible(_)));
        let ids = |list: &[Dependency]| list.iter().map(Dependency::id).collect::<Option<Vec<_>>>();
        let justification = ids(premises)
            .zip(ids(requires))
            .map(|(premises, requires)| (Dependencies { premises, requires }, kind));
        Plan {
            is_disclosed: justification.is_some(),
            justification,
            is_eligible,
            is_cut: false,
        }
    }

    /// A forgotten dependency: the record grounds nothing.
    fn forgotten() -> Self {
        Plan {
            justification: None,
            is_disclosed: true,
            is_eligible: false,
            is_cut: false,
        }
    }

    /// A dependency list wider than its bound, cut before it was read: the
    /// record's support exists but cannot be shown.
    fn cut() -> Self {
        Plan {
            justification: None,
            is_disclosed: false,
            is_eligible: true,
            is_cut: true,
        }
    }
}

#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
enum Roster {
    Supports,
    Ignored,
    Undisclosed,
}

impl<'a> Reading<'a> {
    fn new(
        view: &'a mneme_memory::View,
        window: &'a super::Window<'a>,
        sequences: &'a std::collections::BTreeMap<mneme_core::WorkspaceRevisionId, u64>,
        valid_at: Option<i64>,
        cut: &'a std::collections::BTreeMap<mneme_core::RecordId, CutEpisode>,
    ) -> Self {
        let mut heads: std::collections::BTreeMap<_, Vec<_>> = std::collections::BTreeMap::new();
        let visible = view
            .snapshot()
            .records
            .iter()
            .filter(|record| record.scope == *window.scope)
            .filter(|record| !window.withheld.is_forgotten(record.record_id));
        for record in visible {
            heads.entry(record.record_id).or_default().push(record);
        }
        let records: std::collections::BTreeMap<_, _> = heads
            .iter()
            .filter_map(|(id, heads)| match heads.as_slice() {
                [head] => Some((*id, *head)),
                _ => None,
            })
            .collect();
        debug_assert!(records.len() <= heads.len());
        debug_assert!(heads.values().all(|heads| !heads.is_empty()));
        Reading {
            view,
            scope: window.scope,
            withheld: window.withheld,
            sequences,
            valid_at,
            records,
            heads,
            cut,
        }
    }

    /// Collect in record order, stopping once the node bound is reached. A
    /// record with several concurrent heads is collected by
    /// [`Reading::add_disputed`], never as one of its heads, and a record
    /// admitted only as a bounded description by [`add_cut`].
    fn collect(&self, limits: mneme_notes::direction::epistemics::support::Limits) -> Collector {
        let mut out = Collector::new(limits);
        let ids: std::collections::BTreeSet<mneme_core::RecordId> =
            self.heads.keys().chain(self.cut.keys()).copied().collect();
        for id in ids {
            let heads = self.heads.get(&id).map_or(&[][..], Vec::as_slice);
            let cut = self.cut.get(&id);
            let is_epistemic_record =
                cut.is_some() || heads.iter().any(|record| is_epistemic(record.kind));
            if out.is_full() && is_epistemic_record {
                out.truncated = true;
                break;
            }
            match (cut, heads) {
                (Some(cut), _) => add_cut(&mut out, cut),
                (None, [record]) => self.add_record(&mut out, record),
                (None, disputed) => self.add_disputed(&mut out, disputed),
            }
        }
        debug_assert!(out.node_count <= limits.nodes);
        debug_assert!(out.nodes.len() == out.present.len());
        out
    }

    /// Every exact pin of a disputed source; any other disputed record is
    /// withheld and counted, since no single head speaks for it.
    fn add_disputed(&self, out: &mut Collector, heads: &[&mneme_core::RecordEnvelope]) {
        debug_assert!(heads.len() > 1);
        let is_source = |record: &&mneme_core::RecordEnvelope| {
            record.kind == mneme_core::RecordKind::SourceRevision
        };
        if heads.iter().all(is_source) {
            for head in heads {
                self.add_source_record(out, head);
            }
        } else if heads.iter().any(|record| is_epistemic(record.kind)) {
            out.disputed = out.disputed.saturating_add(1);
        }
        debug_assert!(out.node_count <= out.limits.nodes);
    }

    fn add_record(&self, out: &mut Collector, record: &mneme_core::RecordEnvelope) {
        match record.kind {
            mneme_core::RecordKind::SourceRevision => self.add_source_record(out, record),
            mneme_core::RecordKind::Evidence => self.add_evidence(out, record),
            mneme_core::RecordKind::Assertion => self.add_claim(out, record),
            mneme_core::RecordKind::Derivation => self.add_summary(out, record),
            mneme_core::RecordKind::Decision => self.add_decision(out, record),
            mneme_core::RecordKind::Episode => self.add_episode(out, record),
            mneme_core::RecordKind::Entity
            | mneme_core::RecordKind::Relation
            | mneme_core::RecordKind::Document
            | mneme_core::RecordKind::Checkpoint
            | mneme_core::RecordKind::Proposal
            | mneme_core::RecordKind::RetentionDirective
            | mneme_core::RecordKind::DocumentBinding
            | mneme_core::RecordKind::DocumentAnchor
            | mneme_core::RecordKind::Comment
            | mneme_core::RecordKind::RecognitionRun
            | mneme_core::RecordKind::RecognitionSegment
            | mneme_core::RecordKind::OracleVerdict => {}
        }
    }

    fn add_source_record(&self, out: &mut Collector, record: &mneme_core::RecordEnvelope) {
        match mneme_memory::SourceView::parse(record.clone()) {
            Ok(source) => {
                self.add_source_chain(out, source);
            }
            Err(_) => out.unreadable = out.unreadable.saturating_add(1),
        }
    }

    /// Add the exact pin `source` and its derivation ancestry; its node id
    /// when it is in the graph.
    fn add_source_chain(
        &self,
        out: &mut Collector,
        source: mneme_memory::SourceView,
    ) -> Option<String> {
        let first = pin_id(&source);
        let mut current = source;
        let mut child: Option<String> = None;
        for depth in 0..=MAX_ANCESTRY {
            let id = pin_id(&current);
            if out.present.contains(&id) {
                if let Some(child) = child.take() {
                    out.justify(Dependencies::premise(id), &child, derived());
                }
                break;
            }
            let parent = self.parent_of(&current, depth);
            out.note(&parent);
            if !out.add(source_node(&current, &id, &parent, self.withheld)) {
                if let Some(child) = child {
                    out.partial.insert(child);
                }
                break;
            }
            out.counts.sources = out.counts.sources.saturating_add(1);
            if let Some(child) = child.take() {
                out.justify(Dependencies::premise(id.clone()), &child, derived());
            }
            let Parent::Found(parent) = parent else {
                break;
            };
            child = Some(id);
            current = *parent;
        }
        debug_assert!(out.node_count <= out.limits.nodes);
        debug_assert!(out.present.len() == out.nodes.len());
        out.present.contains(&first).then_some(first)
    }

    fn parent_of(&self, source: &mneme_memory::SourceView, depth: u32) -> Parent {
        let Some(pin) = source.derived_from else {
            return Parent::Original;
        };
        if self.withheld.is_forgotten(pin.source()) {
            return Parent::Forgotten;
        }
        if depth >= MAX_ANCESTRY {
            return Parent::Cut;
        }
        match self.view.source_at(pin.source(), pin.revision()) {
            Ok(parent) if parent.record.scope == *self.scope => Parent::Found(Box::new(parent)),
            Ok(_) => Parent::Fenced,
            Err(_) => Parent::Failed,
        }
    }

    fn add_evidence(&self, out: &mut Collector, record: &mneme_core::RecordEnvelope) {
        let Ok(evidence) = mneme_memory::EvidenceView::parse(record.clone()) else {
            out.unreadable = out.unreadable.saturating_add(1);
            return;
        };
        if evidence.relation != mneme_memory::SupportRelation::Supports {
            return;
        }
        let id = node_id(record.record_id);
        let plan = self.excerpt_plan(out, &evidence);
        let label = format!("supporting excerpt {}", short(record.record_id));
        let node = mneme_notes::direction::epistemics::support::Node {
            eligible: plan.is_eligible && !self.withheld.is_withdrawn(record),
            ..supported(
                mneme_notes::direction::epistemics::support::NodeKind::Evidence,
                &id,
                label,
            )
        };
        if out.add(node) {
            out.apply(plan, &id);
        }
        debug_assert!(out.node_count <= out.limits.nodes);
        debug_assert!(out.justification_count <= out.limits.justifications);
    }

    /// The one justification of an excerpt. It always requires its own
    /// exact source; with no declared ancestry it rests on that source as
    /// an observation, otherwise it rests on its ancestors and only requires
    /// the source, so a citation that restates other observations is never
    /// counted as one more observation of its own.
    fn excerpt_plan(&self, out: &mut Collector, evidence: &mneme_memory::EvidenceView) -> Plan {
        if self.withheld.is_forgotten(evidence.source) {
            return Plan::forgotten();
        }
        let width = evidence.ancestry.len().saturating_add(1);
        if !fits_within(width, out.limits.dependencies) {
            out.truncated = true;
            return Plan::cut();
        }
        let (source, kind) = self.excerpt_source(out, evidence);
        if evidence.ancestry.is_empty() {
            return Plan::of(&[source], &[], kind);
        }
        let ancestors: Vec<Dependency> = evidence
            .ancestry
            .iter()
            .map(|ancestor| self.dependency(out, *ancestor))
            .collect();
        debug_assert!(ancestors.len() == evidence.ancestry.len());
        debug_assert!(fits_within(width, out.limits.dependencies));
        Plan::of(&ancestors, &[source], derived())
    }

    /// The excerpt's exact source revision, and how it attests.
    fn excerpt_source(
        &self,
        out: &mut Collector,
        evidence: &mneme_memory::EvidenceView,
    ) -> (
        Dependency,
        mneme_notes::direction::epistemics::support::EdgeKind,
    ) {
        debug_assert!(out.node_count <= out.limits.nodes);
        debug_assert!(out.justification_count <= out.limits.justifications);
        let corroborated = mneme_notes::direction::epistemics::support::EdgeKind::CorroboratedBy;
        match self.view.evidence_source(evidence) {
            Ok(source) if source.record.scope == *self.scope => {
                let kind = if source.derived_from.is_none() {
                    mneme_notes::direction::epistemics::support::EdgeKind::IndependentRoot
                } else {
                    corroborated
                };
                let shown = self.add_source_chain(out, source);
                (shown.map_or(Dependency::Fenced, Dependency::Shown), kind)
            }
            Ok(_) => {
                out.undisclose();
                (Dependency::Fenced, corroborated)
            }
            Err(_) => {
                out.unresolved = out.unresolved.saturating_add(1);
                (Dependency::Fenced, corroborated)
            }
        }
    }

    /// How one record a justification depends on resolves, under the
    /// engine's premise eligibility wherever it is reached. A record this
    /// view does not hold (another scope's, one not admitted, or a disputed
    /// one with no single head) is counted as undisclosed.
    fn dependency(&self, out: &mut Collector, record: mneme_core::RecordId) -> Dependency {
        if self.withheld.is_forgotten(record) {
            return Dependency::Forgotten;
        }
        match (self.records.get(&record), self.cut.get(&record)) {
            (Some(envelope), _) => self.dependency_on(out, envelope),
            (None, Some(CutEpisode { node: Some(node) })) => Dependency::Shown(node.id.clone()),
            (None, Some(CutEpisode { node: None }) | None) => {
                out.undisclose();
                Dependency::Fenced
            }
        }
    }

    fn dependency_on(
        &self,
        out: &mut Collector,
        envelope: &mneme_core::RecordEnvelope,
    ) -> Dependency {
        match envelope.kind {
            mneme_core::RecordKind::SourceRevision => self.source_dependency(out, envelope),
            mneme_core::RecordKind::Assertion if self.claim_transmits(out, envelope) => {
                Dependency::Shown(node_id(envelope.record_id))
            }
            mneme_core::RecordKind::Assertion => {
                Dependency::Ineligible(node_id(envelope.record_id))
            }
            mneme_core::RecordKind::Evidence => evidence_dependency(out, envelope),
            mneme_core::RecordKind::Derivation
            | mneme_core::RecordKind::Episode
            | mneme_core::RecordKind::Decision => Dependency::Shown(node_id(envelope.record_id)),
            mneme_core::RecordKind::Entity
            | mneme_core::RecordKind::Relation
            | mneme_core::RecordKind::Document
            | mneme_core::RecordKind::Checkpoint
            | mneme_core::RecordKind::Proposal
            | mneme_core::RecordKind::RetentionDirective
            | mneme_core::RecordKind::DocumentBinding
            | mneme_core::RecordKind::DocumentAnchor
            | mneme_core::RecordKind::Comment
            | mneme_core::RecordKind::RecognitionRun
            | mneme_core::RecordKind::RecognitionSegment
            | mneme_core::RecordKind::OracleVerdict => {
                out.undisclose();
                Dependency::Fenced
            }
        }
    }

    fn source_dependency(
        &self,
        out: &mut Collector,
        envelope: &mneme_core::RecordEnvelope,
    ) -> Dependency {
        match mneme_memory::SourceView::parse(envelope.clone()) {
            Ok(source) => self
                .add_source_chain(out, source)
                .map_or(Dependency::Fenced, Dependency::Shown),
            Err(_) => {
                out.unresolved = out.unresolved.saturating_add(1);
                Dependency::Fenced
            }
        }
    }

    /// The engine's premise eligibility for a claim: accepted, backed by an
    /// accepting decision, and not withdrawn. The cited decision must be one
    /// this view may stand on ([`Reading::decides`]) before the engine is
    /// asked whether it accepts. A decision read that fails transmits
    /// nothing and is counted as unresolved.
    fn claim_transmits(&self, out: &mut Collector, envelope: &mneme_core::RecordEnvelope) -> bool {
        debug_assert!(envelope.kind == mneme_core::RecordKind::Assertion);
        if self.withheld.is_withdrawn(envelope) {
            return false;
        }
        let Ok(claim) = mneme_memory::AssertionView::parse(envelope.clone()) else {
            return false;
        };
        debug_assert!(claim.record.record_id == envelope.record_id);
        if claim.lifecycle != mneme_core::Lifecycle::Accepted {
            return false;
        }
        if claim
            .decision
            .is_some_and(|decision| !self.decides(decision))
        {
            return false;
        }
        match self.view.accepted_decision(&claim) {
            Ok(is_accepted) => is_accepted,
            Err(_) => {
                out.unresolved = out.unresolved.saturating_add(1);
                false
            }
        }
    }

    /// Whether `decision`, as this view holds it, may back a claim: one
    /// admitted head, not withdrawn. A decision with concurrent heads is
    /// withheld as disputed, so none of its heads backs anything, whichever
    /// one the engine's one-head-per-identity lookup would read. One the
    /// view does not hold is left to that lookup, which fails and is counted
    /// as unresolved.
    fn decides(&self, decision: mneme_core::RecordId) -> bool {
        match self.heads.get(&decision).map(Vec::as_slice) {
            Some([head]) => !self.withheld.is_withdrawn(head),
            Some(_) => false,
            None => true,
        }
    }

    fn add_claim(&self, out: &mut Collector, record: &mneme_core::RecordEnvelope) {
        let Ok(claim) = mneme_memory::AssertionView::parse(record.clone()) else {
            out.unreadable = out.unreadable.saturating_add(1);
            return;
        };
        let id = node_id(record.record_id);
        if let Some(at) = self.valid_at
            && !holds_at(claim.valid_time, at)
        {
            out.outside_valid_time = out.outside_valid_time.saturating_add(1);
            out.excluded.insert(id);
            return;
        }
        let is_withdrawn = self.withheld.is_withdrawn(record);
        let label = claim_label(&claim, is_withdrawn);
        let node = mneme_notes::direction::epistemics::support::Node {
            eligible: !is_withdrawn && claim.lifecycle != mneme_core::Lifecycle::Retracted,
            ..supported(
                mneme_notes::direction::epistemics::support::NodeKind::Claim,
                &id,
                label,
            )
        };
        if out.add(node) {
            out.counts.claims = out.counts.claims.saturating_add(1);
            self.add_roster(out, &claim, &id);
        }
        debug_assert!(out.node_count <= out.limits.nodes);
        debug_assert!(out.justification_count <= out.limits.justifications);
    }

    /// One justification per excerpt on a claim's evidence roster, up to the
    /// room left under the justification bound.
    fn add_roster(&self, out: &mut Collector, claim: &mneme_memory::AssertionView, id: &str) {
        let room = out.room();
        let is_cut = !fits_within(claim.evidence.len(), room);
        let mut is_undisclosed = is_cut;
        for (excerpt, _) in claim.evidence.iter().zip(0..room) {
            match self.roster_entry(*excerpt, claim.record.record_id) {
                Roster::Supports => out.corroborate(node_id(*excerpt), id),
                Roster::Ignored => {}
                Roster::Undisclosed => {
                    out.undisclose();
                    is_undisclosed = true;
                }
            }
        }
        out.truncated = out.truncated || is_cut;
        if is_undisclosed {
            out.partial.insert(id.to_owned());
        }
    }

    /// What one excerpt on a claim's evidence roster contributes.
    fn roster_entry(&self, excerpt: mneme_core::RecordId, claim: mneme_core::RecordId) -> Roster {
        if self.withheld.is_forgotten(excerpt) {
            return Roster::Ignored;
        }
        match self.records.get(&excerpt) {
            Some(record) => excerpt_role(record, claim),
            None => Roster::Undisclosed,
        }
    }

    fn add_summary(&self, out: &mut Collector, record: &mneme_core::RecordEnvelope) {
        let Ok(summary) = mneme_memory::DerivationView::parse(record.clone()) else {
            out.unreadable = out.unreadable.saturating_add(1);
            return;
        };
        let id = node_id(record.record_id);
        let plan = self.derivation_plan(out, &summary);
        let is_eligible = plan.is_eligible && self.derivation_eligible(&summary, plan.is_cut);
        let label = summary_label(&summary, is_eligible);
        let node = mneme_notes::direction::epistemics::support::Node {
            eligible: is_eligible,
            ..supported(
                mneme_notes::direction::epistemics::support::NodeKind::Summary,
                &id,
                label,
            )
        };
        if !out.add(node) {
            return;
        }
        out.counts.summaries = out.counts.summaries.saturating_add(1);
        out.apply(plan, &id);
        if !self.withheld.is_forgotten(summary.conclusion) {
            let conclusion = node_id(summary.conclusion);
            out.justify(Dependencies::premise(id), &conclusion, derived());
        }
        debug_assert!(out.node_count <= out.limits.nodes);
        debug_assert!(out.justification_count <= out.limits.justifications);
    }

    /// The one justification of a derivation: all of its premises, under the
    /// same premise eligibility an excerpt's ancestry gets. A premise list
    /// wider than the bound is cut before any premise is read.
    fn derivation_plan(&self, out: &mut Collector, summary: &mneme_memory::DerivationView) -> Plan {
        if !fits_within(summary.premises.len(), out.limits.dependencies) {
            out.truncated = true;
            return Plan::cut();
        }
        let premises: Vec<Dependency> = summary
            .premises
            .iter()
            .map(|premise| self.dependency(out, *premise))
            .collect();
        Plan::of(&premises, &[], derived())
    }

    /// The engine's eligibility for a derivation: not withdrawn, declared
    /// complete, evaluated no later than the viewed revision, and every
    /// premise of an admissible kind. A derivation whose premise list was
    /// cut is never scanned: its premises' kinds are left unread, and it is
    /// shown partial on the record-level checks alone.
    fn derivation_eligible(&self, summary: &mneme_memory::DerivationView, is_cut: bool) -> bool {
        let viewed = self.view.snapshot().sequence;
        let is_evaluated = self
            .sequences
            .get(&summary.evaluation_revision)
            .is_some_and(|sequence| *sequence <= viewed);
        let is_whole = summary.is_complete() && !summary.premises.is_empty();
        let is_withdrawn = self.withheld.is_withdrawn(&summary.record);
        if is_withdrawn || !is_whole || !is_evaluated {
            return false;
        }
        is_cut
            || summary
                .premises
                .iter()
                .all(|premise| self.is_admissible(*premise))
    }

    /// Whether a premise is of a kind a derivation may rest on; one this
    /// view does not show is left to its own grounding.
    fn is_admissible(&self, premise: mneme_core::RecordId) -> bool {
        self.records.get(&premise).is_none_or(|record| {
            matches!(
                record.kind,
                mneme_core::RecordKind::Assertion
                    | mneme_core::RecordKind::Derivation
                    | mneme_core::RecordKind::Episode
            )
        })
    }

    /// An episode is an original observation when it names no dependency.
    /// Otherwise it requires its source and every related record and stands
    /// only on all of them: with a source it is credited with the source's
    /// corroboration, without one it is its own observation once its related
    /// records stand. Any dependency that may not transmit support (such as
    /// an unaccepted claim) leaves it ineligible. Its width is read from the
    /// borrowed payload at admission: one wider than the bound never reaches
    /// here, and is shown from its admitted description ([`add_cut`]).
    fn add_episode(&self, out: &mut Collector, record: &mneme_core::RecordEnvelope) {
        debug_assert!(!is_over_wide(record, out.limits.dependencies));
        let Ok(episode) = mneme_memory::EpisodeView::parse(record.clone()) else {
            out.unreadable = out.unreadable.saturating_add(1);
            return;
        };
        let id = node_id(record.record_id);
        let plan = self.episode_plan(out, &episode);
        let is_transmitting = plan.as_ref().is_none_or(|plan| plan.is_eligible);
        let label = format!("episode: {}", episode.summary);
        let kind = mneme_notes::direction::epistemics::support::NodeKind::Episode;
        let node = mneme_notes::direction::epistemics::support::Node {
            grounding: episode_grounding(&episode),
            eligible: is_transmitting && !self.withheld.is_withdrawn(record),
            ..supported(kind, &id, label)
        };
        if out.add(node)
            && let Some(plan) = plan
        {
            out.apply(plan, &id);
        }
        debug_assert!(out.node_count <= out.limits.nodes);
        debug_assert!(out.justification_count <= out.limits.justifications);
    }

    /// The one justification of an episode with dependencies, if it has
    /// any: its source as the premise it is credited through, its related
    /// records as requirements. Its width was checked on the borrowed
    /// payload at admission; the parsed width is never wider.
    fn episode_plan(
        &self,
        out: &mut Collector,
        episode: &mneme_memory::EpisodeView,
    ) -> Option<Plan> {
        let width = episode
            .related
            .len()
            .saturating_add(usize::from(episode.source.is_some()));
        if width == 0 {
            return None;
        }
        debug_assert!(width <= episode_width(&episode.record));
        let source: Vec<Dependency> = episode
            .source
            .iter()
            .map(|source| self.dependency(out, *source))
            .collect();
        let related: Vec<Dependency> = episode
            .related
            .iter()
            .map(|related| self.dependency(out, *related))
            .collect();
        debug_assert!(source.len().saturating_add(related.len()) == width);
        debug_assert!(fits_within(width, out.limits.dependencies));
        let corroborated = mneme_notes::direction::epistemics::support::EdgeKind::CorroboratedBy;
        Some(Plan::of(&source, &related, corroborated))
    }

    /// A decision is recorded outside support: retraction never collapses
    /// it, and no excerpt is scanned for it.
    fn add_decision(&self, out: &mut Collector, record: &mneme_core::RecordEnvelope) {
        let Ok(decision) = mneme_memory::DecisionView::parse(record.clone()) else {
            out.unreadable = out.unreadable.saturating_add(1);
            return;
        };
        let id = node_id(record.record_id);
        let label = format!("{}: {}", decision.decision_kind.name(), decision.outcome);
        let kind = mneme_notes::direction::epistemics::support::NodeKind::Decision;
        let node = mneme_notes::direction::epistemics::support::Node {
            grounding: mneme_notes::direction::epistemics::support::Grounding::Detached,
            eligible: !self.withheld.is_withdrawn(record),
            ..supported(kind, &id, label)
        };
        if out.add(node) {
            out.counts.decisions = out.counts.decisions.saturating_add(1);
        }
    }
}

/// A record admitted only as a bounded description: an over-wide episode,
/// whose support exists but cannot be shown, so it is partial and no
/// dependency of it is read; or a disputed record holding one, withheld.
fn add_cut(out: &mut Collector, cut: &CutEpisode) {
    let Some(node) = &cut.node else {
        out.disputed = out.disputed.saturating_add(1);
        return;
    };
    out.truncated = true;
    if out.add(node.clone()) {
        out.apply(Plan::cut(), &node.id);
    }
    debug_assert!(out.node_count <= out.limits.nodes);
}

/// What `record`, listed on `claim`'s evidence roster, contributes.
fn excerpt_role(record: &mneme_core::RecordEnvelope, claim: mneme_core::RecordId) -> Roster {
    if record.kind != mneme_core::RecordKind::Evidence {
        return Roster::Ignored;
    }
    let Ok(evidence) = mneme_memory::EvidenceView::parse(record.clone()) else {
        return Roster::Undisclosed;
    };
    let is_supporting =
        evidence.assertion == claim && evidence.relation == mneme_memory::SupportRelation::Supports;
    if is_supporting {
        Roster::Supports
    } else {
        Roster::Ignored
    }
}

/// How a dependency on an excerpt resolves. Only a supporting excerpt is a
/// node ([`Reading::add_evidence`]); any other relation is left out of the
/// graph on purpose, so a dependency on it is counted as undisclosed rather
/// than pointing at a node that is not there, and one that cannot be read
/// is counted as unresolved.
fn evidence_dependency(out: &mut Collector, envelope: &mneme_core::RecordEnvelope) -> Dependency {
    match mneme_memory::EvidenceView::parse(envelope.clone()) {
        Ok(evidence) if evidence.relation == mneme_memory::SupportRelation::Supports => {
            Dependency::Shown(node_id(envelope.record_id))
        }
        Ok(_) => {
            out.undisclose();
            Dependency::Fenced
        }
        Err(_) => {
            out.unresolved = out.unresolved.saturating_add(1);
            Dependency::Fenced
        }
    }
}

/// How many dependencies an episode names, read from its borrowed payload
/// before anything is copied or parsed: the width of its related set, and
/// one more for a source. Every member of the set counts, readable or not;
/// a related value that is not a set counts nothing here and fails the
/// parse.
fn episode_width(record: &mneme_core::RecordEnvelope) -> usize {
    let related = record
        .payload
        .get("related")
        .and_then(mneme_core::Value::as_set)
        .map_or(0, std::collections::BTreeSet::len);
    related.saturating_add(usize::from(record.payload.get("source").is_some()))
}

fn derived() -> mneme_notes::direction::epistemics::support::EdgeKind {
    mneme_notes::direction::epistemics::support::EdgeKind::DerivedFrom
}

/// An eligible node of `kind` that stands only through a listed
/// justification, labelled within the label bound.
fn supported(
    kind: mneme_notes::direction::epistemics::support::NodeKind,
    id: &str,
    label: String,
) -> mneme_notes::direction::epistemics::support::Node {
    mneme_notes::direction::epistemics::support::Node {
        id: id.to_owned(),
        kind,
        label: bounded(&label),
        grounding: mneme_notes::direction::epistemics::support::Grounding::Supported,
        eligible: true,
        observation: None,
    }
}

/// How an episode may stand: an original observation when it names no
/// dependency; one that also needs its related records when it names no
/// source; otherwise supported through its source.
fn episode_grounding(
    episode: &mneme_memory::EpisodeView,
) -> mneme_notes::direction::epistemics::support::Grounding {
    match (episode.source, episode.related.is_empty()) {
        (None, true) => mneme_notes::direction::epistemics::support::Grounding::Root,
        (None, false) => mneme_notes::direction::epistemics::support::Grounding::Observation,
        (Some(_), _) => mneme_notes::direction::epistemics::support::Grounding::Supported,
    }
}

fn node_id(record: mneme_core::RecordId) -> String {
    super::node_id(record)
}

/// Whether records of `kind` become graph nodes.
fn is_epistemic(kind: mneme_core::RecordKind) -> bool {
    matches!(
        kind,
        mneme_core::RecordKind::SourceRevision
            | mneme_core::RecordKind::Evidence
            | mneme_core::RecordKind::Assertion
            | mneme_core::RecordKind::Derivation
            | mneme_core::RecordKind::Decision
            | mneme_core::RecordKind::Episode
    )
}

/// Whether `len` items fit under `bound`.
fn fits_within(len: usize, bound: u32) -> bool {
    u32::try_from(len).is_ok_and(|len| len <= bound)
}

/// The node identity of a source's exact pin.
fn pin_id(source: &mneme_memory::SourceView) -> String {
    super::source_node_id(source.record.record_id, source.record.revision_id)
}

fn source_node(
    source: &mneme_memory::SourceView,
    id: &str,
    parent: &Parent,
    withheld: &super::Withheld,
) -> mneme_notes::direction::epistemics::support::Node {
    let is_grounded = !matches!(parent, Parent::Forgotten);
    debug_assert!(id == pin_id(source));
    debug_assert!(matches!(parent, Parent::Original) == source.derived_from.is_none());
    let name = source
        .path_hint
        .clone()
        .unwrap_or_else(|| format!("source {}", short(source.record.record_id)));
    mneme_notes::direction::epistemics::support::Node {
        grounding: pin_grounding(parent),
        eligible: is_grounded && !withheld.is_withdrawn(&source.record),
        observation: source
            .digest()
            .or(source.prior_digest)
            .map(|digest| format!("content:{}", digest.to_hex())),
        ..supported(
            mneme_notes::direction::epistemics::support::NodeKind::Source,
            id,
            name,
        )
    }
}

/// How a source pin stands, given how its parent resolved.
fn pin_grounding(parent: &Parent) -> mneme_notes::direction::epistemics::support::Grounding {
    match parent {
        Parent::Original => mneme_notes::direction::epistemics::support::Grounding::Root,
        Parent::Found(_) | Parent::Forgotten => {
            mneme_notes::direction::epistemics::support::Grounding::Supported
        }
        Parent::Fenced | Parent::Failed | Parent::Cut => {
            mneme_notes::direction::epistemics::support::Grounding::Partial
        }
    }
}

fn claim_label(claim: &mneme_memory::AssertionView, is_withdrawn: bool) -> String {
    let withdrawn = if is_withdrawn { " · withdrawn" } else { "" };
    format!(
        "{} = {} · {}{withdrawn}",
        claim.predicate,
        mneme_core::text::render(&claim.value),
        claim.lifecycle.symbol()
    )
}

fn summary_label(summary: &mneme_memory::DerivationView, is_eligible: bool) -> String {
    let standing = if is_eligible { "" } else { " · ineligible" };
    format!(
        "{} v{} · {}{standing}",
        summary.rule_id, summary.rule_version, summary.completeness
    )
}

/// Whether a claim's valid time contains `at`. Valid time is half-open,
/// `[start, end)`, as the kernel and the engine read it; an unknown period
/// holds at no particular instant, so a valid-time filter leaves it out.
fn holds_at(valid: mneme_core::ValidTime, at: i64) -> bool {
    match valid {
        mneme_core::ValidTime::Unknown => false,
        mneme_core::ValidTime::Bounded { start, end } => {
            start.is_none_or(|start| start.nanos() <= at) && end.is_none_or(|end| at < end.nanos())
        }
    }
}

fn short(id: mneme_core::RecordId) -> String {
    id.to_hex().chars().take(8).collect()
}

/// `label` in at most [`LABEL_BYTES`] UTF-8 bytes, the ellipsis included.
fn bounded(label: &str) -> String {
    if label.len() <= LABEL_BYTES {
        return label.to_owned();
    }
    let mut end = LABEL_BYTES.saturating_sub(ELLIPSIS.len());
    while !label.is_char_boundary(end) {
        end = end.saturating_sub(1);
    }
    format!("{}{ELLIPSIS}", label.get(..end).unwrap_or_default())
}

#[cfg(test)]
mod tests;
