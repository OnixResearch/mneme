//! Read-only JSONL export of labeled `(hypothesis, bridge, verdict)` tuples
//! (`mneme memory export-oracle-verdicts`, schema `mneme.oracle-verdict-export.v1`).
//!
//! The export reads one scope of one committed snapshot pinned to the
//! workspace's eligibility generation. Retention eligibility is decided from
//! authoritative provenance, not from the historical content filter: every
//! `artifact_source` edge visible in the pinned revision *or* in the current
//! workspace state must resolve to a present, in-scope `source-revision` record
//! that the retention/suppression ledger has not touched. Relation endpoints
//! are decoded with the core typed reference decoder, so a revision-pinned
//! (`pinned-ref`) citation is checked against the revisions the current
//! workspace still knows instead of being discarded: an endpoint that is
//! external, unresolved, undecodable, or pinned to an unknown revision
//! withholds the tuple with a diagnostic. A bridge endpoint pinned to a
//! revision other than the one this export renders also withholds, because the
//! rendered values would otherwise be attributed to a different receipt. An
//! `artifact_source` relation whose `from` is an identifiable unresolved
//! reference still names its verdict: it is indexed for withholding, never
//! treated as a resolved graph link. `--revision` and `--as-of` therefore only
//! select which bridges and records are rendered; they can never hide a
//! citation that a later revision added, so a forget still withholds a label
//! exported from before its citation existed.
//!
//! The pinned snapshot API has no scope parameter (and no scope-constrained
//! past-snapshot read exists in the pinned store; that is a mneme-core
//! limitation queued for Wave 2), so the exporter loads the complete
//! authoritative snapshot, and the complete historical snapshot when one is
//! requested, and filters by scope afterwards. Nothing out of scope is
//! retained by [`Graph`] or [`Provenance`], and withheld diagnostics name only
//! records present in the requested view, but an unreadable payload anywhere
//! in the workspace still fails the store read as an integrity failure before
//! this module sees a record.
//!
//! Between the pinned reads and publication the exporter holds the workspace
//! handle read-write, prepares the output privately, and takes the store's
//! shared commit lock through [`mneme_store::Workspace::eligibility_guard`]
//! immediately before publishing. A retention barrier (every forget) takes the
//! exclusive workspace lock, so it either waits for the guarded publication or
//! advances the generation first and makes the guard acquisition fail; the
//! current revision is rechecked while the guard is held. `--output` is staged
//! in a private staging location in the destination directory *before* that
//! fence - an unnamed `O_TMPFILE` inode where the platform supports it,
//! otherwise a private `0700` directory holding one `0600` file - and
//! published afterwards by linking the held inode with one atomic no-clobber
//! link. The staging location owns its cleanup from the moment it exists, so a
//! refused fence, a failed write, or a failed publication removes it, and
//! publication never reopens a name another process could have replaced.
//! Stdout receives no bytes before the fence passes, and its publication is
//! complete only once every byte is written and flushed while the guard is
//! held; bytes a downstream reader has already consumed cannot be recalled,
//! because stdout is a stream rather than an atomic publish.
//!
//! A bridge is one `verifies`, `falsifies` or `inconclusive_for` relation from
//! an `oracle_verdict` entity to a `hypothesis` entity (see
//! `docs/oracle-verdicts.md`). A verdict that fails the convention, or whose
//! cited `artifact_source` cannot be resolved to an eligible source record, is
//! withheld and reported, never exported.

pub(crate) const EXPORT_SCHEMA: &str = "mneme.oracle-verdict-export.v1";
const DEFAULT_LIMIT: usize = 10_000;
const MAX_LIMIT: usize = 100_000;
const MAX_WITHHELD_DETAILS: usize = 1_000;
const MAX_ORACLE_KIND_LEN: usize = 64;
const DIGEST_HEX_LEN: usize = 64;
const ARTIFACT_SOURCE: &str = "artifact_source";
const FORGOTTEN_SOURCE_REASON: &str =
    "verdict artifact source is no longer present (forgotten or erased)";
const WITHDRAWN_SOURCE_REASON: &str = "verdict artifact source was withdrawn by retention";
const NOT_SOURCE_REASON: &str =
    "verdict artifact source is not a source-revision record in the export scope";
const NOT_PRESENT_REASON: &str = "verdict artifact source is not present in the export scope";
const UNRESOLVED_PROVENANCE_REASON: &str =
    "verdict provenance cannot be resolved in the current workspace state";
const UNRESOLVED_EDGE_REASON: &str =
    "verdict artifact source relation names the verdict through an unresolved reference";
const UNRESOLVED_SOURCE_REASON: &str =
    "verdict artifact source is not a resolvable local or pinned reference";
const UNKNOWN_SOURCE_REVISION_REASON: &str =
    "verdict artifact source revision is not present in the current workspace state";
const UNRESOLVED_BRIDGE_REASON: &str =
    "bridge reference is not a resolvable local or pinned record";
const UNKNOWN_BRIDGE_REVISION_REASON: &str =
    "bridge reference revision is not present in the current workspace state";
const PINNED_BRIDGE_REVISION_REASON: &str =
    "bridge pins a revision other than the revision this export reads";
const VERDICT_FORGOTTEN_REASON: &str = "verdict was forgotten by retention";
const VERDICT_WITHDRAWN_REASON: &str = "verdict was withdrawn by retention";
const HYPOTHESIS_FORGOTTEN_REASON: &str = "hypothesis was forgotten by retention";
const HYPOTHESIS_WITHDRAWN_REASON: &str = "hypothesis was withdrawn by retention";
const EDGE_FORGOTTEN_REASON: &str = "verdict artifact source relation was forgotten by retention";
const EDGE_WITHDRAWN_REASON: &str = "verdict artifact source relation was withdrawn by retention";
const BRIDGE_TYPES: [(&str, &str); 3] = [
    ("verifies", "verified"),
    ("falsifies", "falsified"),
    ("inconclusive_for", "inconclusive"),
];

/// CLI options for `mneme memory export-oracle-verdicts`.
#[derive(clap::Args)]
pub(crate) struct OracleExportArgs {
    root: std::path::PathBuf,
    /// The one scope to export, as class:local; records of other scopes are
    /// dropped before validation. The complete snapshot is loaded first, so
    /// an unreadable payload in another scope can still fail the export
    /// (scope-limited past-snapshot reads are a mneme-core Wave 2 limitation).
    #[arg(long)]
    scope: String,
    /// New JSONL file to write; an existing file is refused and the published
    /// file keeps the private 0600 mode of its staging inode. Omitted writes
    /// the tuples to stdout and the summary to stderr.
    #[arg(long)]
    output: Option<std::path::PathBuf>,
    /// Most tuples to export, in sorted order.
    #[arg(long = "limit", default_value_t = DEFAULT_LIMIT)]
    max_tuples: usize,
    /// Workspace revision to pin; defaults to the current head.
    #[arg(long)]
    revision: Option<String>,
    /// Only consider records recorded at or before this RFC 3339 instant.
    #[arg(long)]
    as_of: Option<String>,
}

/// Execute one export.
pub(crate) fn run(args: OracleExportArgs) -> Result<std::process::ExitCode, crate::CliError> {
    if args.max_tuples == 0 || args.max_tuples > MAX_LIMIT {
        return Err(crate::CliError::Message(format!(
            "--limit must be between 1 and {MAX_LIMIT}"
        )));
    }
    debug_assert!((1..=MAX_LIMIT).contains(&args.max_tuples));
    let scope = crate::parse_scope_id(&args.scope)?;
    let as_of = args
        .as_of
        .as_deref()
        .map(|text| {
            mneme_core::Timestamp::parse(text)
                .map_err(|message| crate::CliError::Message(format!("--as-of: {message}")))
        })
        .transpose()?;
    // Publication must be serialized with retention: a forget commits under
    // the store's exclusive workspace lock, so only a writable handle can take
    // the shared commit lock that makes the final check and the publish one
    // section. A workspace this process cannot open read-write is refused
    // rather than published without the fence.
    let workspace =
        mneme_store::Workspace::open(&args.root, crate::workspace_config()).map_err(|error| {
            crate::CliError::Message(format!(
                "export-oracle-verdicts requires a writable workspace handle to hold the \
                 retention fence: {error}"
            ))
        })?;
    let generation = workspace.eligibility_generation().map_err(store_error)?;
    let current = workspace.current_revision().map_err(store_error)?;
    let revision = match args.revision.as_deref() {
        Some(text) => mneme_core::WorkspaceRevisionId::from_hex(text).map_err(|message| {
            crate::CliError::Message(format!("--revision {text:?}: {message}"))
        })?,
        None => current,
    };
    let authoritative = workspace
        .snapshot_at(current, Some(generation))
        .map_err(store_error)?;
    let historical = if revision == current {
        authoritative.clone()
    } else {
        workspace
            .snapshot_at(revision, Some(generation))
            .map_err(store_error)?
    };
    let suppressions = workspace.active_suppressions().map_err(store_error)?;
    let graph = Graph::new(&historical, &scope, as_of);
    let provenance = Provenance::new(&authoritative, &graph, &scope, suppressions);
    let export = graph.export(&provenance, &historical, &scope, args.max_tuples)?;
    debug_assert!(export.lines.len() <= args.max_tuples);
    let summary = summary_json(&historical, &scope, &export, &args, export.lines.len());
    let text = rendered_lines(&export.lines);

    // Publication fence: private preparation happens before it, and only the
    // atomic no-clobber link (or the final stdout write) follows it while the
    // shared commit lock is held, so no retention barrier can interleave.
    if let Some(path) = args.output.as_ref() {
        let staged = stage_new_file(path, text.as_bytes())?;
        let guard = publication_guard(&workspace, &authoritative)?;
        staged.publish(path)?;
        drop(guard);
        crate::print_json(&summary)?;
    } else {
        let guard = publication_guard(&workspace, &authoritative)?;
        crate::write_stdout(&text)?;
        drop(guard);
        eprintln!("{summary}");
    }
    Ok(std::process::ExitCode::SUCCESS)
}

fn store_error(error: mneme_store::Failure) -> crate::CliError {
    crate::CliError::Message(error.to_string())
}

/// Hold the shared commit lock across publication, refusing a stale generation
/// or a moved authoritative revision.
///
/// A retention barrier takes the exclusive workspace lock before it advances
/// the generation, so while this guard is held no forget can commit between the
/// check and the publish. Ordinary commits share the lock, so the current
/// revision is rechecked once under it.
fn publication_guard(
    workspace: &mneme_store::Workspace,
    pinned: &mneme_store::Snapshot,
) -> Result<mneme_store::coordinator::CommitGuard, crate::CliError> {
    let guard = workspace
        .eligibility_guard(pinned.eligibility_generation)
        .map_err(store_error)?;
    let current = workspace.current_revision().map_err(store_error)?;
    if current != pinned.revision {
        return Err(crate::CliError::Message(format!(
            "workspace revision moved during export ({} -> {}); retry",
            pinned.revision.to_hex(),
            current.to_hex()
        )));
    }
    Ok(guard)
}

fn rendered_lines(lines: &[String]) -> String {
    let mut text = lines.join("\n");
    if !text.is_empty() {
        text.push('\n');
    }
    text
}

fn summary_json(
    snapshot: &mneme_store::Snapshot,
    scope: &mneme_core::ScopeId,
    export: &Export,
    args: &OracleExportArgs,
    exported: usize,
) -> serde_json::Value {
    serde_json::json!({
        "schema": EXPORT_SCHEMA,
        "scope": scope.to_string(),
        "workspaceRevision": snapshot.revision.to_hex(),
        "eligibilityGeneration": snapshot.eligibility_generation,
        "asOf": args.as_of,
        "output": args.output.as_ref().map(|path| path.display().to_string()),
        "tuples": exported,
        "truncated": export.admitted > exported,
        "withheld": export.withheld,
        "withheldCount": export.withheld_count,
    })
}

/// One entity of the exported scope.
struct Entity {
    revision: mneme_core::RevisionId,
    entity_type: String,
    label: String,
    properties: std::collections::BTreeMap<String, Property>,
}

/// One binary relation of the exported scope.
struct Relation {
    record: mneme_core::RecordId,
    revision: mneme_core::RevisionId,
    relation_type: String,
    from: Endpoint,
    to: Endpoint,
    status: Option<String>,
}

/// One relation endpoint, decoded with the core typed reference decoder.
///
/// Keeping an undecodable endpoint as [`Endpoint::Malformed`] is deliberate: a
/// bridge whose citation cannot be read must withhold that verdict, not vanish
/// from the walk as if the verdict carried no citation.
#[derive(Clone, Debug)]
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
enum Endpoint {
    Typed(mneme_core::Reference),
    Malformed,
}

impl Endpoint {
    fn decode(value: &mneme_core::Value) -> Self {
        match mneme_core::Reference::from_value(value, &mneme_core::Path::root()) {
            Ok(reference) => Endpoint::Typed(reference),
            Err(_diagnostic) => Endpoint::Malformed,
        }
    }

    /// The referenced identity, when the reference names one.
    ///
    /// An unresolved reference still names the identity retention tracks, so it
    /// is used for diagnostics and for fail-closed withholding; it is never
    /// used for resolution.
    fn target(&self) -> Option<mneme_core::RecordId> {
        self.typed().and_then(mneme_core::Reference::target)
    }

    /// The identity this endpoint can resolve, if any.
    fn resolved_target(&self) -> Option<mneme_core::RecordId> {
        match self.typed()? {
            mneme_core::Reference::Local { target, .. }
            | mneme_core::Reference::Pinned { target, .. } => Some(*target),
            mneme_core::Reference::External { .. } | mneme_core::Reference::Unresolved { .. } => {
                None
            }
        }
    }

    fn typed(&self) -> Option<&mneme_core::Reference> {
        match self {
            Endpoint::Typed(reference) => Some(reference),
            Endpoint::Malformed => None,
        }
    }
}

/// The scope's entities and relations, indexed for the convention walk.
struct Graph {
    entities: std::collections::BTreeMap<mneme_core::RecordId, Entity>,
    relations: Vec<Relation>,
    /// Every record of the scope present in the pinned snapshot.
    present: std::collections::BTreeSet<mneme_core::RecordId>,
    /// The record kind of every record present in the requested view.
    kinds: std::collections::BTreeMap<mneme_core::RecordId, mneme_core::RecordKind>,
    /// The revision of every record present in the requested view.
    revisions: std::collections::BTreeMap<mneme_core::RecordId, mneme_core::RevisionId>,
    /// Edge indexes by `(from, relation-type)` and `(to, relation-type)`.
    from_edges: std::collections::BTreeMap<
        mneme_core::RecordId,
        std::collections::BTreeMap<String, Vec<usize>>,
    >,
    to_edges: std::collections::BTreeMap<
        mneme_core::RecordId,
        std::collections::BTreeMap<String, Vec<usize>>,
    >,
    /// Edge indexes of relations whose `from` endpoint names a record through
    /// a typed unresolved reference: identifiable, but never a graph link.
    unresolved_from: std::collections::BTreeMap<
        mneme_core::RecordId,
        std::collections::BTreeMap<String, Vec<usize>>,
    >,
}

/// Authoritative provenance and retention state, independent of `--revision`
/// and `--as-of`, restricted to the requested scope.
struct Provenance {
    graph: Graph,
    suppressions: Suppressions,
    /// Every `(record, revision)` pin reference in either view that the
    /// authoritative snapshot index still knows.
    known_revisions: std::collections::BTreeSet<(mneme_core::RecordId, mneme_core::RevisionId)>,
}

/// The retention suppression ledger, keeping revision-scoped entries distinct
/// from identity-wide ones.
#[derive(Default)]
struct Suppressions {
    identities: std::collections::BTreeMap<mneme_core::RecordId, mneme_store::SuppressionMode>,
    revisions: std::collections::BTreeMap<
        (mneme_core::RecordId, mneme_core::RevisionId),
        mneme_store::SuppressionMode,
    >,
}

impl Suppressions {
    fn new(entries: Vec<mneme_store::RetentionSuppression>) -> Self {
        let mut suppressions = Self::default();
        for suppression in entries {
            suppressions.absorb(suppression);
        }
        suppressions
    }

    /// Record one suppression under the revision or identity it targets.
    fn absorb(&mut self, suppression: mneme_store::RetentionSuppression) {
        match suppression.revision {
            Some(revision) => insert_suppression(
                &mut self.revisions,
                (suppression.target, revision),
                suppression.mode,
            ),
            None => insert_suppression(&mut self.identities, suppression.target, suppression.mode),
        }
    }

    /// The strongest suppression covering `record`, at `revision` when given.
    ///
    /// Forgotten outranks withdrawn; an identity-wide suppression covers every
    /// revision of the record.
    fn mode(
        &self,
        record: mneme_core::RecordId,
        revision: Option<mneme_core::RevisionId>,
    ) -> Option<mneme_store::SuppressionMode> {
        let identity = self.identities.get(&record).copied();
        let revision =
            revision.and_then(|revision| self.revisions.get(&(record, revision)).copied());
        match (identity, revision) {
            (Some(mneme_store::SuppressionMode::Forgotten), _)
            | (_, Some(mneme_store::SuppressionMode::Forgotten)) => {
                Some(mneme_store::SuppressionMode::Forgotten)
            }
            (Some(mneme_store::SuppressionMode::Withdrawn), _)
            | (_, Some(mneme_store::SuppressionMode::Withdrawn)) => {
                Some(mneme_store::SuppressionMode::Withdrawn)
            }
            _ => None,
        }
    }
}

/// Record one suppression, keeping the stronger mode when several target the
/// same identity or revision.
fn insert_suppression<K: Ord>(
    map: &mut std::collections::BTreeMap<K, mneme_store::SuppressionMode>,
    key: K,
    mode: mneme_store::SuppressionMode,
) {
    match map.get_mut(&key) {
        Some(existing) => {
            if mode == mneme_store::SuppressionMode::Forgotten {
                *existing = mode;
            }
        }
        None => {
            map.insert(key, mode);
        }
    }
}

/// One authoritative `artifact_source` edge of a verdict.
#[derive(Debug, PartialEq, Eq)]
struct ArtifactSource {
    target: mneme_core::RecordId,
    edge: mneme_core::RecordId,
    revision: mneme_core::RevisionId,
}

/// The first admitted bridge that closed a hypothesis, in export order.
#[derive(Clone, Copy)]
struct Closure {
    bridge: mneme_core::RecordId,
    bridge_revision: mneme_core::RevisionId,
    verdict: mneme_core::RecordId,
    verdict_revision: mneme_core::RevisionId,
}

/// Whether an admitted bridge is rendered, or only counted and remembered as
/// closure evidence.
#[derive(Clone, Copy, PartialEq, Eq)]
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
enum BridgeDetail {
    Full,
    Summary,
}

/// The tuples to emit and the bridge diagnostics withheld from them.
struct Export {
    lines: Vec<String>,
    /// Bridges admitted by the convention and retention checks, before
    /// `--limit` truncation.
    admitted: usize,
    withheld: Vec<serde_json::Value>,
    withheld_count: usize,
}

/// The records one tuple cites, with the revision each was read at.
#[derive(Default)]
struct Citations(std::collections::BTreeMap<mneme_core::RecordId, mneme_core::RevisionId>);

impl Citations {
    fn cite(&mut self, record: mneme_core::RecordId, revision: mneme_core::RevisionId) {
        self.0.insert(record, revision);
    }

    fn json(&self) -> serde_json::Value {
        serde_json::json!({
            "record_ids": self.0.keys().map(|id| id.to_hex()).collect::<Vec<_>>(),
            "revision_ids": self.0.values().map(|id| id.to_hex()).collect::<Vec<_>>(),
        })
    }
}

/// A validated verdict bridge: the typed `oracle_verdict` convention.
struct Bridge<'a> {
    relation: &'a Relation,
    label: &'static str,
    verdict_id: mneme_core::RecordId,
    hypothesis_id: mneme_core::RecordId,
    verdict: &'a Entity,
    hypothesis: &'a Entity,
    oracle_kind: &'a str,
    artifact_digest: &'a str,
    boundary_conditions: &'a str,
    artifact_sources: Vec<ArtifactSource>,
}

/// Which side of a bridge one endpoint occupies.
#[derive(Clone, Copy)]
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
enum BridgeSide {
    Verdict,
    Hypothesis,
}

impl BridgeSide {
    fn expected_type(self) -> &'static str {
        match self {
            BridgeSide::Verdict => "oracle_verdict",
            BridgeSide::Hypothesis => "hypothesis",
        }
    }

    fn missing_reason(self) -> &'static str {
        match self {
            BridgeSide::Verdict => "bridge does not start at a present oracle_verdict entity",
            BridgeSide::Hypothesis => "bridge does not end at a present hypothesis entity",
        }
    }

    fn forgotten_reason(self) -> &'static str {
        match self {
            BridgeSide::Verdict => VERDICT_FORGOTTEN_REASON,
            BridgeSide::Hypothesis => HYPOTHESIS_FORGOTTEN_REASON,
        }
    }

    fn withdrawn_reason(self) -> &'static str {
        match self {
            BridgeSide::Verdict => VERDICT_WITHDRAWN_REASON,
            BridgeSide::Hypothesis => HYPOTHESIS_WITHDRAWN_REASON,
        }
    }
}

/// A typed `properties` entry; only strings and symbols are text.
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
enum Property {
    Text(String),
    Other,
}

impl Property {
    fn text(&self) -> Option<&str> {
        match self {
            Property::Text(text) => Some(text.as_str()),
            Property::Other => None,
        }
    }

    fn into_text(self) -> Option<String> {
        match self {
            Property::Text(text) => Some(text),
            Property::Other => None,
        }
    }
}

impl Provenance {
    fn new(
        snapshot: &mneme_store::Snapshot,
        historical: &Graph,
        scope: &mneme_core::ScopeId,
        suppressions: Vec<mneme_store::RetentionSuppression>,
    ) -> Self {
        let graph = Graph::new(snapshot, scope, None);
        // A pin names a (record, revision) pair. The authoritative index knows
        // every revision of a record this snapshot contains except revisions a
        // forget removed, so it answers whether the citation is still readable.
        let mut known_revisions = std::collections::BTreeSet::new();
        for reference in graph.pins().chain(historical.pins()) {
            if let mneme_core::Reference::Pinned {
                target, revision, ..
            } = reference
                && snapshot.index.knows_revision(target, revision)
            {
                known_revisions.insert((*target, *revision));
            }
        }
        Self {
            graph,
            suppressions: Suppressions::new(suppressions),
            known_revisions,
        }
    }

    /// The verdict entity of this view's graph, present and not suppressed.
    ///
    /// Both [`Self::resolve`] and [`Self::check_sources`] need this same
    /// authoritative gate before they read a verdict's citations.
    fn eligible_verdict(&self, verdict: mneme_core::RecordId) -> Result<&Entity, &'static str> {
        let entity = self
            .graph
            .entities
            .get(&verdict)
            .filter(|entity| entity.entity_type == "oracle_verdict")
            .ok_or(UNRESOLVED_PROVENANCE_REASON)?;
        match self.suppressions.mode(verdict, Some(entity.revision)) {
            None => {}
            Some(mneme_store::SuppressionMode::Forgotten) => {
                return Err(VERDICT_FORGOTTEN_REASON);
            }
            Some(mneme_store::SuppressionMode::Withdrawn) => {
                return Err(VERDICT_WITHDRAWN_REASON);
            }
        }
        Ok(entity)
    }

    /// Resolve a verdict's authoritative `artifact_source` edges.
    fn resolve(&self, verdict: mneme_core::RecordId) -> Result<Vec<ArtifactSource>, &'static str> {
        self.eligible_verdict(verdict)?;
        // A relation that names this verdict through an unresolved reference
        // is an identifiable citation the exporter cannot resolve: withhold
        // instead of exporting as if the verdict were uncited.
        if self.graph.unresolved_citation(verdict, ARTIFACT_SOURCE) {
            return Err(UNRESOLVED_EDGE_REASON);
        }
        let max_sources = self.graph.edge_count(verdict, ARTIFACT_SOURCE);
        let mut sources = Vec::with_capacity(max_sources);
        let mut seen = std::collections::BTreeSet::new();
        for edge in self.graph.relations_from(verdict, ARTIFACT_SOURCE) {
            self.check_edge_suppression(edge)?;
            let target = self.eligible_source(&edge.to)?;
            if seen.insert(target) {
                sources.push(ArtifactSource {
                    target,
                    edge: edge.record,
                    revision: edge.revision,
                });
            }
        }
        debug_assert_eq!(sources.len(), seen.len());
        debug_assert!(sources.len() <= max_sources);
        Ok(sources)
    }

    /// Check every authoritative `artifact_source` edge of a verdict without
    /// collecting the sources a tuple `--limit` will not render.
    fn check_sources(&self, verdict: mneme_core::RecordId) -> Result<(), &'static str> {
        self.eligible_verdict(verdict)?;
        if self.graph.unresolved_citation(verdict, ARTIFACT_SOURCE) {
            return Err(UNRESOLVED_EDGE_REASON);
        }
        for edge in self.graph.relations_from(verdict, ARTIFACT_SOURCE) {
            self.check_edge_suppression(edge)?;
            self.eligible_source(&edge.to)?;
        }
        Ok(())
    }

    /// Require one cited endpoint to resolve to a present, in-scope source
    /// revision that retention has not touched.
    fn eligible_source(&self, endpoint: &Endpoint) -> Result<mneme_core::RecordId, &'static str> {
        let reference = endpoint.typed().ok_or(UNRESOLVED_SOURCE_REASON)?;
        if reference.kind() != mneme_core::RecordKind::SourceRevision {
            return Err(NOT_SOURCE_REASON);
        }
        debug_assert_eq!(reference.kind(), mneme_core::RecordKind::SourceRevision);
        let (target, revision) = match reference {
            mneme_core::Reference::Local { target, .. } => (*target, None),
            mneme_core::Reference::Pinned {
                target, revision, ..
            } => (*target, Some(*revision)),
            mneme_core::Reference::External { .. } | mneme_core::Reference::Unresolved { .. } => {
                return Err(UNRESOLVED_SOURCE_REASON);
            }
        };
        self.check_source(target, revision)?;
        debug_assert!(matches!(
            self.graph.kinds.get(&target),
            Some(mneme_core::RecordKind::SourceRevision)
        ));
        if let Some(revision) = revision
            && !self.known_revisions.contains(&(target, revision))
        {
            return Err(UNKNOWN_SOURCE_REVISION_REASON);
        }
        Ok(target)
    }

    /// Require the cited identity to be a present, in-scope source revision at
    /// the pinned revision when one is named, or at its visible revision.
    fn check_source(
        &self,
        target: mneme_core::RecordId,
        pinned_revision: Option<mneme_core::RevisionId>,
    ) -> Result<(), &'static str> {
        let revision = pinned_revision.or_else(|| self.graph.revisions.get(&target).copied());
        match self.suppressions.mode(target, revision) {
            None => {}
            Some(mneme_store::SuppressionMode::Forgotten) => {
                return Err(FORGOTTEN_SOURCE_REASON);
            }
            Some(mneme_store::SuppressionMode::Withdrawn) => {
                return Err(WITHDRAWN_SOURCE_REASON);
            }
        }
        match self.graph.kinds.get(&target) {
            Some(mneme_core::RecordKind::SourceRevision) => Ok(()),
            Some(_) => Err(NOT_SOURCE_REASON),
            None => Err(NOT_PRESENT_REASON),
        }
    }

    fn check_edge_suppression(&self, edge: &Relation) -> Result<(), &'static str> {
        match self.suppressions.mode(edge.record, Some(edge.revision)) {
            None => Ok(()),
            Some(mneme_store::SuppressionMode::Forgotten) => Err(EDGE_FORGOTTEN_REASON),
            Some(mneme_store::SuppressionMode::Withdrawn) => Err(EDGE_WITHDRAWN_REASON),
        }?;
        self.check_edge_pin(&edge.from)
    }

    /// An edge that pins the verdict revision it cites is only attributable
    /// while that revision is one the current workspace still knows.
    fn check_edge_pin(&self, from: &Endpoint) -> Result<(), &'static str> {
        let Some(mneme_core::Reference::Pinned {
            target, revision, ..
        }) = from.typed()
        else {
            return Ok(());
        };
        self.check_pinned_attribution(target, revision)
    }

    /// Require a pinned `(record, revision)` citation to stay attributable:
    /// retention has not touched it and the current workspace still knows it.
    fn check_pinned_attribution(
        &self,
        target: &mneme_core::RecordId,
        revision: &mneme_core::RevisionId,
    ) -> Result<(), &'static str> {
        match self.suppressions.mode(*target, Some(*revision)) {
            None => {}
            Some(mneme_store::SuppressionMode::Forgotten) => {
                return Err(VERDICT_FORGOTTEN_REASON);
            }
            Some(mneme_store::SuppressionMode::Withdrawn) => {
                return Err(VERDICT_WITHDRAWN_REASON);
            }
        }
        if !self.known_revisions.contains(&(*target, *revision)) {
            return Err(UNRESOLVED_PROVENANCE_REASON);
        }
        Ok(())
    }

    fn knows_revision(
        &self,
        target: mneme_core::RecordId,
        revision: mneme_core::RevisionId,
    ) -> bool {
        self.known_revisions.contains(&(target, revision))
    }
}

impl Graph {
    fn new(
        snapshot: &mneme_store::Snapshot,
        scope: &mneme_core::ScopeId,
        as_of: Option<mneme_core::Timestamp>,
    ) -> Self {
        let mut graph = Self {
            entities: std::collections::BTreeMap::new(),
            relations: Vec::new(),
            present: std::collections::BTreeSet::new(),
            kinds: std::collections::BTreeMap::new(),
            revisions: std::collections::BTreeMap::new(),
            from_edges: std::collections::BTreeMap::new(),
            to_edges: std::collections::BTreeMap::new(),
            unresolved_from: std::collections::BTreeMap::new(),
        };
        let visible = snapshot.records.iter().filter(|record| {
            &record.scope == scope && as_of.is_none_or(|limit| record.recorded.at() <= limit)
        });
        for record in visible {
            graph.index_record(record);
        }
        debug_assert_eq!(graph.present.len(), graph.kinds.len());
        debug_assert_eq!(graph.present.len(), graph.revisions.len());
        graph.relations.sort_by_key(|relation| relation.record);
        for (index, relation) in graph.relations.iter().enumerate() {
            if let Some(from) = relation.from.resolved_target() {
                graph
                    .from_edges
                    .entry(from)
                    .or_default()
                    .entry(relation.relation_type.clone())
                    .or_default()
                    .push(index);
            } else if let Some(from) = relation.from.target() {
                // A typed unresolved reference still names the record it
                // cites. It never becomes a graph link, but the verdict it
                // names must withhold instead of appearing uncited.
                graph
                    .unresolved_from
                    .entry(from)
                    .or_default()
                    .entry(relation.relation_type.clone())
                    .or_default()
                    .push(index);
            }
            if let Some(to) = relation.to.resolved_target() {
                graph
                    .to_edges
                    .entry(to)
                    .or_default()
                    .entry(relation.relation_type.clone())
                    .or_default()
                    .push(index);
            }
        }
        graph
    }

    /// Index one visible record and the graph data its kind contributes.
    ///
    /// Only `Entity` and `Relation` records contribute data this export can
    /// render. Every other declared kind (documents, source revisions,
    /// episodes, assertions, evidence, derivations, checkpoints, proposals,
    /// decisions, retention directives, document bindings, document anchors,
    /// comments, recognition runs, recognition segments) is present in the
    /// scope but contributes no graph data; every kind stays indexed by
    /// identity for retention and presence checks.
    fn index_record(&mut self, record: &mneme_core::RecordEnvelope) {
        self.present.insert(record.record_id);
        self.kinds.insert(record.record_id, record.kind);
        self.revisions.insert(record.record_id, record.revision_id);
        if record.kind == mneme_core::RecordKind::Entity {
            self.entities.insert(record.record_id, entity(record));
        }
        if record.kind == mneme_core::RecordKind::Relation
            && let Some(relation) = relation(record)
        {
            self.relations.push(relation);
        }
    }

    /// Whether a relation of `relation_type` names `from` through a typed
    /// unresolved reference.
    ///
    /// Such a citation is identifiable but cannot resolve, so the record it
    /// names withholds rather than exporting as if the citation were absent.
    fn unresolved_citation(&self, from: mneme_core::RecordId, relation_type: &str) -> bool {
        self.unresolved_from
            .get(&from)
            .and_then(|types| types.get(relation_type))
            .is_some_and(|indexes| !indexes.is_empty())
    }

    /// Every revision-pinned reference named by any relation of this view.
    fn pins(&self) -> impl Iterator<Item = &mneme_core::Reference> {
        self.relations
            .iter()
            .flat_map(|relation| [&relation.from, &relation.to])
            .filter_map(Endpoint::typed)
            .filter(|reference| matches!(reference, mneme_core::Reference::Pinned { .. }))
    }

    /// Traverse bridge relations in output sort order, constructing only the
    /// tuples `--limit` admits.
    fn export(
        &self,
        provenance: &Provenance,
        snapshot: &mneme_store::Snapshot,
        scope: &mneme_core::ScopeId,
        max_tuples: usize,
    ) -> Result<Export, crate::CliError> {
        let mut bridges = self
            .relations
            .iter()
            .filter(|relation| bridge_label(&relation.relation_type).is_some())
            .collect::<Vec<_>>();
        bridges.sort_by_key(|relation| {
            (
                relation.to.target(),
                relation.from.target(),
                relation.record,
            )
        });

        let mut detailed = Vec::with_capacity(bridges.len().min(max_tuples));
        let mut withheld = Vec::new();
        let mut withheld_count = 0_usize;
        let mut admitted = 0_usize;
        let mut closed: std::collections::BTreeMap<mneme_core::RecordId, Closure> =
            std::collections::BTreeMap::new();
        for relation in bridges {
            let Some(label) = bridge_label(&relation.relation_type) else {
                continue;
            };
            let detail = if admitted < max_tuples {
                BridgeDetail::Full
            } else {
                BridgeDetail::Summary
            };
            match self.bridge(relation, label, provenance, detail) {
                Ok(bridge) => {
                    admitted = admitted.saturating_add(1);
                    if label == "verified" || label == "falsified" {
                        closed.entry(bridge.hypothesis_id).or_insert(Closure {
                            bridge: bridge.relation.record,
                            bridge_revision: bridge.relation.revision,
                            verdict: bridge.verdict_id,
                            verdict_revision: bridge.verdict.revision,
                        });
                    }
                    // Only the tuples `--limit` renders keep the detailed
                    // bridge (and its source vector); every other admitted
                    // bridge leaves only its count and closure evidence.
                    if detail == BridgeDetail::Full {
                        detailed.push(bridge);
                    }
                }
                Err(reason) => {
                    withheld_count = withheld_count.saturating_add(1);
                    if withheld.len() < MAX_WITHHELD_DETAILS {
                        withheld.push(self.withheld(relation, reason));
                    }
                }
            }
        }

        let mut lines = Vec::with_capacity(detailed.len());
        for bridge in &detailed {
            let tuple = self.tuple(bridge, &closed, snapshot, scope);
            lines.push(
                serde_json::to_string(&tuple)
                    .map_err(|error| crate::CliError::Message(format!("encode tuple: {error}")))?,
            );
        }
        debug_assert!(detailed.len() <= max_tuples);
        debug_assert!(admitted >= detailed.len());
        Ok(Export {
            lines,
            admitted,
            withheld,
            withheld_count,
        })
    }

    fn withheld(&self, relation: &Relation, reason: &'static str) -> serde_json::Value {
        let mut item = serde_json::json!({
            "bridge": relation.record.to_hex(),
            "reason": reason,
        });
        if let Some(object) = item.as_object_mut() {
            if let Some(from) = relation.from.target()
                && self.present.contains(&from)
            {
                object.insert("verdict".to_owned(), from.to_hex().into());
            }
            if let Some(to) = relation.to.target()
                && self.present.contains(&to)
            {
                object.insert("hypothesis".to_owned(), to.to_hex().into());
            }
        }
        item
    }

    /// Validate one bridge relation against the `oracle_verdict` convention
    /// and authoritative retention eligibility.
    fn bridge<'a>(
        &'a self,
        relation: &'a Relation,
        label: &'static str,
        provenance: &Provenance,
        detail: BridgeDetail,
    ) -> Result<Bridge<'a>, &'static str> {
        let verdict_id =
            self.resolve_bridge_endpoint(&relation.from, BridgeSide::Verdict, provenance)?;
        let hypothesis_id =
            self.resolve_bridge_endpoint(&relation.to, BridgeSide::Hypothesis, provenance)?;
        let verdict = self
            .entities
            .get(&verdict_id)
            .filter(|entity| entity.entity_type == "oracle_verdict")
            .ok_or(BridgeSide::Verdict.missing_reason())?;
        let hypothesis = self
            .entities
            .get(&hypothesis_id)
            .filter(|entity| entity.entity_type == "hypothesis")
            .ok_or(BridgeSide::Hypothesis.missing_reason())?;
        let oracle_kind = match verdict.properties.get("oracle_kind") {
            Some(Property::Text(value)) => value.as_str(),
            Some(Property::Other) => return Err("verdict oracle_kind is not text"),
            None => return Err("verdict has no oracle_kind"),
        };
        if !valid_oracle_kind(oracle_kind) {
            return Err("verdict oracle_kind has invalid syntax");
        }
        debug_assert!(valid_oracle_kind(oracle_kind));
        let artifact_digest = match verdict.properties.get("artifact_digest") {
            Some(Property::Text(value)) => value.as_str(),
            Some(Property::Other) => return Err("verdict artifact_digest is not text"),
            None => return Err("verdict has no artifact_digest"),
        };
        if !valid_artifact_digest(artifact_digest) {
            return Err(
                "verdict artifact_digest is not sha256:<64 lowercase hex> or blake3:<64 lowercase hex>",
            );
        }
        debug_assert!(valid_artifact_digest(artifact_digest));
        let outcome = match verdict.properties.get("outcome") {
            Some(Property::Text(value)) => value.as_str(),
            Some(Property::Other) => return Err("verdict outcome is not text"),
            None => return Err("verdict has no outcome"),
        };
        if outcome != label {
            return Err("verdict outcome disagrees with its bridge relation type");
        }
        let boundary_conditions = match verdict.properties.get("boundary_conditions") {
            Some(Property::Text(value)) => value.as_str(),
            Some(Property::Other) => return Err("verdict boundary_conditions is not text"),
            None => "",
        };
        let artifact_sources = match detail {
            BridgeDetail::Full => provenance.resolve(verdict_id)?,
            BridgeDetail::Summary => {
                provenance.check_sources(verdict_id)?;
                Vec::new()
            }
        };
        self.check_citation_binding(verdict_id, provenance)?;
        Ok(Bridge {
            relation,
            label,
            verdict_id,
            hypothesis_id,
            verdict,
            hypothesis,
            oracle_kind,
            artifact_digest,
            boundary_conditions,
            artifact_sources,
        })
    }

    /// Require every citation of a verdict in either view to be binding.
    ///
    /// A citation visible in the historical view is equally binding: it may
    /// not name a target the authoritative state cannot resolve.
    fn check_citation_binding(
        &self,
        verdict: mneme_core::RecordId,
        provenance: &Provenance,
    ) -> Result<(), &'static str> {
        if self.unresolved_citation(verdict, ARTIFACT_SOURCE) {
            return Err(UNRESOLVED_EDGE_REASON);
        }
        for edge in self.relations_from(verdict, ARTIFACT_SOURCE) {
            provenance.check_edge_suppression(edge)?;
            provenance.eligible_source(&edge.to)?;
        }
        Ok(())
    }

    /// Resolve one bridge endpoint to a present entity of the expected type,
    /// verifying a pinned revision against the authoritative index.
    ///
    /// The exporter renders the values of exactly one revision of an entity:
    /// the revision this view holds. A bridge that pins any other revision
    /// would attribute the rendered values to a different receipt, so it
    /// withholds instead of resolving to the visible record.
    fn resolve_bridge_endpoint(
        &self,
        endpoint: &Endpoint,
        side: BridgeSide,
        provenance: &Provenance,
    ) -> Result<mneme_core::RecordId, &'static str> {
        let reference = endpoint.typed().ok_or(UNRESOLVED_BRIDGE_REASON)?;
        let target = reference.target().ok_or(UNRESOLVED_BRIDGE_REASON)?;
        let revision = match reference {
            mneme_core::Reference::Local { .. } => self.revisions.get(&target).copied(),
            mneme_core::Reference::Pinned { revision, .. } => Some(*revision),
            mneme_core::Reference::External { .. } | mneme_core::Reference::Unresolved { .. } => {
                return Err(UNRESOLVED_BRIDGE_REASON);
            }
        };
        if reference.kind() != mneme_core::RecordKind::Entity {
            return Err(UNRESOLVED_BRIDGE_REASON);
        }
        debug_assert_eq!(reference.kind(), mneme_core::RecordKind::Entity);
        if let mneme_core::Reference::Pinned { revision, .. } = reference
            && let Some(visible) = self.revisions.get(&target)
            && visible != revision
        {
            return Err(PINNED_BRIDGE_REVISION_REASON);
        }
        match provenance.suppressions.mode(target, revision) {
            None => {}
            Some(mneme_store::SuppressionMode::Forgotten) => return Err(side.forgotten_reason()),
            Some(mneme_store::SuppressionMode::Withdrawn) => return Err(side.withdrawn_reason()),
        }
        if let mneme_core::Reference::Pinned { revision, .. } = reference
            && !provenance.knows_revision(target, *revision)
        {
            return Err(UNKNOWN_BRIDGE_REVISION_REASON);
        }
        let entity = self
            .entities
            .get(&target)
            .filter(|entity| entity.entity_type == side.expected_type())
            .ok_or(side.missing_reason())?;
        debug_assert_eq!(entity.entity_type, side.expected_type());
        Ok(target)
    }

    /// Number of relations of one type leaving `from`.
    fn edge_count(&self, from: mneme_core::RecordId, relation_type: &str) -> usize {
        self.from_edges
            .get(&from)
            .and_then(|types| types.get(relation_type))
            .map_or(0, Vec::len)
    }

    /// All relations of one type leaving `from`, whether or not their target is
    /// present in this view.
    fn relations_from<'a>(
        &'a self,
        from: mneme_core::RecordId,
        relation_type: &str,
    ) -> impl Iterator<Item = &'a Relation> + 'a {
        self.from_edges
            .get(&from)
            .and_then(|types| types.get(relation_type))
            .into_iter()
            .flatten()
            .filter_map(move |index| self.relations.get(*index))
    }

    /// Present targets of `from`'s relations of one type.
    fn targets(
        &self,
        from: mneme_core::RecordId,
        relation_type: &str,
    ) -> Vec<mneme_core::RecordId> {
        self.relations_from(from, relation_type)
            .filter_map(|edge| edge.to.resolved_target())
            .filter(|to| self.present.contains(to))
            .collect()
    }

    /// Present sources of relations of one type into `to`, sorted.
    fn sources(&self, to: mneme_core::RecordId, relation_type: &str) -> Vec<mneme_core::RecordId> {
        self.to_edges
            .get(&to)
            .and_then(|types| types.get(relation_type))
            .into_iter()
            .flatten()
            .filter_map(|index| self.relations.get(*index))
            .filter_map(|edge| edge.from.resolved_target())
            .filter(|from| self.present.contains(from))
            .collect()
    }

    /// Cite every relation of one type between two given endpoints.
    fn cite_edges(
        &self,
        citations: &mut Citations,
        relation_type: &str,
        from: mneme_core::RecordId,
        to: mneme_core::RecordId,
    ) {
        for edge in self.relations_from(from, relation_type) {
            if edge.to.resolved_target() == Some(to) {
                citations.cite(edge.record, edge.revision);
            }
        }
    }

    fn reference(&self, id: mneme_core::RecordId, citations: &mut Citations) -> serde_json::Value {
        let entity = self.entities.get(&id);
        if let Some(entity) = entity {
            citations.cite(id, entity.revision);
        }
        serde_json::json!({
            "id": id.to_hex(),
            "label": entity.map(|entity| entity.label.as_str()),
        })
    }

    fn tuple(
        &self,
        bridge: &Bridge<'_>,
        closed: &std::collections::BTreeMap<mneme_core::RecordId, Closure>,
        snapshot: &mneme_store::Snapshot,
        scope: &mneme_core::ScopeId,
    ) -> serde_json::Value {
        let mut citations = Citations::default();
        let hypothesis_id = bridge.hypothesis_id;
        let verdict_id = bridge.verdict_id;
        citations.cite(bridge.relation.record, bridge.relation.revision);
        let closure = closed.get(&hypothesis_id);
        let closed_by = Self::closure_json(closure, &mut citations);
        let hypothesis = self.reference(hypothesis_id, &mut citations);
        let verdict_ref = self.reference(verdict_id, &mut citations);
        let boundary = self.linked(verdict_id, "boundary_condition", &mut citations);
        let causal = self.causal_skeleton(hypothesis_id, &mut citations);
        let retested = self.targets(hypothesis_id, "retested_with");
        let retested_json = self.retested_refs(hypothesis_id, &retested, &mut citations);
        debug_assert_eq!(retested_json.len(), retested.len());
        let (denied, mitigates, candidates) =
            self.blockers(hypothesis_id, &retested, &mut citations);
        let artifact_sources = Self::artifact_source_ids(bridge, &mut citations);
        debug_assert_eq!(artifact_sources.len(), bridge.artifact_sources.len());
        let falsified_under = if bridge.label == "falsified" {
            boundary.clone()
        } else {
            Vec::new()
        };
        let mut provenance = citations.json();
        if let Some(object) = provenance.as_object_mut() {
            object.insert("artifact_sources".to_owned(), artifact_sources.into());
        }
        serde_json::json!({
            "schema": EXPORT_SCHEMA,
            "scope": scope.to_string(),
            "workspace_revision": snapshot.revision.to_hex(),
            "eligibility_generation": snapshot.eligibility_generation,
            "label": bridge.label,
            "hypothesis": hypothesis,
            "bridge": {
                "id": bridge.relation.record.to_hex(),
                "revision": bridge.relation.revision.to_hex(),
                "relation_type": bridge.relation.relation_type,
                "status": review_status(bridge.relation.status.as_deref()),
            },
            "verdict": {
                "id": verdict_id.to_hex(),
                "revision": bridge.verdict.revision.to_hex(),
                "label": verdict_ref.get("label"),
                "oracle_kind": bridge.oracle_kind,
                "artifact_digest": bridge.artifact_digest,
                "outcome": bridge.label,
                "boundary_conditions": bridge.boundary_conditions,
                "status": review_status(bridge.verdict.properties.get("status").and_then(Property::text)),
            },
            "hypothesis_revision": bridge.hypothesis.revision.to_hex(),
            "boundary_condition": boundary,
            "precondition": causal.preconditions,
            "failure_mode": causal.failure_modes,
            "mitigation": causal.mitigations,
            "denied_because": denied,
            "mitigates": mitigates,
            "retested_with": retested_json,
            "derived": {
                "falsified_under": falsified_under,
                "open_hypothesis": closure.is_none(),
                "closed_by": closed_by,
                "unblocked_retest_candidate": candidates,
            },
            "provenance": provenance,
        })
    }

    /// The recorded closure of a hypothesis, cited; empty while it stays open.
    fn closure_json(
        closure: Option<&Closure>,
        citations: &mut Citations,
    ) -> Vec<serde_json::Value> {
        closure
            .map(|closure| {
                citations.cite(closure.bridge, closure.bridge_revision);
                citations.cite(closure.verdict, closure.verdict_revision);
                serde_json::json!({
                    "bridge": closure.bridge.to_hex(),
                    "bridge_revision": closure.bridge_revision.to_hex(),
                    "verdict": closure.verdict.to_hex(),
                    "verdict_revision": closure.verdict_revision.to_hex(),
                })
            })
            .into_iter()
            .collect()
    }

    /// Cite every retest target of a hypothesis and render its reference.
    fn retested_refs(
        &self,
        hypothesis: mneme_core::RecordId,
        retested: &[mneme_core::RecordId],
        citations: &mut Citations,
    ) -> Vec<serde_json::Value> {
        retested
            .iter()
            .map(|id| {
                self.cite_edges(citations, "retested_with", hypothesis, *id);
                self.reference(*id, citations)
            })
            .collect()
    }

    /// Cite the artifact sources of a bridge and render their identities.
    fn artifact_source_ids(bridge: &Bridge<'_>, citations: &mut Citations) -> Vec<String> {
        bridge
            .artifact_sources
            .iter()
            .map(|source| {
                citations.cite(source.edge, source.revision);
                source.target.to_hex()
            })
            .collect()
    }

    /// References to `from`'s present relation targets of one type, cited.
    fn linked(
        &self,
        from: mneme_core::RecordId,
        relation_type: &str,
        citations: &mut Citations,
    ) -> Vec<serde_json::Value> {
        self.targets(from, relation_type)
            .into_iter()
            .map(|to| {
                self.cite_edges(citations, relation_type, from, to);
                self.reference(to, citations)
            })
            .collect()
    }

    /// `implements(H, M)` mechanisms with their preconditions, failure modes
    /// (`failure_mode` or `causes_failure`) and failure-mode mitigations.
    fn causal_skeleton(
        &self,
        hypothesis: mneme_core::RecordId,
        citations: &mut Citations,
    ) -> CausalSkeleton {
        let mut skeleton = CausalSkeleton::default();
        for mechanism in self.targets(hypothesis, "implements") {
            self.cite_edges(citations, "implements", hypothesis, mechanism);
            let mechanism_ref = self.reference(mechanism, citations);
            for context in self.linked(mechanism, "precondition", citations) {
                skeleton.preconditions.push(serde_json::json!({
                    "mechanism": mechanism_ref, "context": context,
                }));
            }
            let mut failure_modes = self.targets(mechanism, "failure_mode");
            failure_modes.extend(self.targets(mechanism, "causes_failure"));
            failure_modes.sort();
            failure_modes.dedup();
            debug_assert!(failure_modes.is_sorted());
            debug_assert!(failure_modes.windows(2).all(|pair| pair[0] != pair[1]));
            for failure in failure_modes {
                self.cite_edges(citations, "failure_mode", mechanism, failure);
                self.cite_edges(citations, "causes_failure", mechanism, failure);
                let failure_ref = self.reference(failure, citations);
                for unblocker in self.linked(failure, "mitigation", citations) {
                    skeleton.mitigations.push(serde_json::json!({
                        "failure_mode": failure_ref, "unblocker": unblocker,
                    }));
                }
                skeleton.failure_modes.push(serde_json::json!({
                    "mechanism": mechanism_ref, "failure_mode": failure_ref,
                }));
            }
        }
        skeleton
    }

    /// Blockers behind the hypothesis, their mitigations, and the retest
    /// candidates no `retested_with` relation has run yet.
    fn blockers(
        &self,
        hypothesis: mneme_core::RecordId,
        retested: &[mneme_core::RecordId],
        citations: &mut Citations,
    ) -> (
        Vec<serde_json::Value>,
        Vec<serde_json::Value>,
        Vec<serde_json::Value>,
    ) {
        let blockers = self.targets(hypothesis, "denied_because");
        let unblocker_ids = blockers
            .iter()
            .map(|blocker| self.sources(*blocker, "mitigates"))
            .collect::<Vec<_>>();
        let max_mitigations = unblocker_ids.iter().map(Vec::len).sum::<usize>();
        let mut denied = Vec::with_capacity(blockers.len());
        let mut mitigates = Vec::with_capacity(max_mitigations);
        let mut candidates = Vec::with_capacity(max_mitigations);
        for (blocker, blocker_unblockers) in blockers.iter().zip(&unblocker_ids) {
            self.cite_edges(citations, "denied_because", hypothesis, *blocker);
            let blocker_ref = self.reference(*blocker, citations);
            denied.push(blocker_ref.clone());
            for unblocker in blocker_unblockers {
                self.cite_edges(citations, "mitigates", *unblocker, *blocker);
                let unblocker_ref = self.reference(*unblocker, citations);
                if !retested.contains(unblocker) {
                    candidates.push(serde_json::json!({
                        "blocker": blocker_ref, "unblocker": unblocker_ref,
                    }));
                }
                mitigates.push(serde_json::json!({
                    "unblocker": unblocker_ref, "blocker": blocker_ref,
                }));
            }
        }
        debug_assert_eq!(denied.len(), blockers.len());
        debug_assert_eq!(mitigates.len(), max_mitigations);
        (denied, mitigates, candidates)
    }
}

#[derive(Default)]
struct CausalSkeleton {
    preconditions: Vec<serde_json::Value>,
    failure_modes: Vec<serde_json::Value>,
    mitigations: Vec<serde_json::Value>,
}

fn bridge_label(relation_type: &str) -> Option<&'static str> {
    BRIDGE_TYPES
        .iter()
        .find(|(name, _)| *name == relation_type)
        .map(|(_, label)| *label)
}

/// Unmarked records are unreviewed, never implicitly accepted.
fn review_status(status: Option<&str>) -> &str {
    status.unwrap_or("unreviewed")
}

/// Accepted `oracle_kind` syntax: `[a-z0-9][a-z0-9_.-]{0,63}`.
fn valid_oracle_kind(value: &str) -> bool {
    if value.is_empty() || value.len() > MAX_ORACLE_KIND_LEN {
        return false;
    }
    let mut bytes = value.bytes();
    let Some(first) = bytes.next() else {
        return false;
    };
    if !first.is_ascii_lowercase() && !first.is_ascii_digit() {
        return false;
    }
    bytes.all(|byte| {
        byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'_' | b'.' | b'-')
    })
}

/// Accepted digests: `sha256:` or `blake3:` plus exactly 64 lowercase hex digits.
fn valid_artifact_digest(value: &str) -> bool {
    let Some((algorithm, digits)) = value.split_once(':') else {
        return false;
    };
    if !matches!(algorithm, "sha256" | "blake3") {
        return false;
    }
    digits.len() == DIGEST_HEX_LEN
        && digits
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

fn entity(record: &mneme_core::RecordEnvelope) -> Entity {
    Entity {
        revision: record.revision_id,
        entity_type: payload_text(record, "entity-type").unwrap_or_default(),
        label: payload_text(record, "label").unwrap_or_default(),
        properties: properties(record),
    }
}

fn relation(record: &mneme_core::RecordEnvelope) -> Option<Relation> {
    let endpoint = |field: &str| {
        record
            .payload
            .get(field)
            .map_or(Endpoint::Malformed, Endpoint::decode)
    };
    Some(Relation {
        record: record.record_id,
        revision: record.revision_id,
        relation_type: payload_text(record, "relation-type")?,
        from: endpoint("from"),
        to: endpoint("to"),
        status: properties(record)
            .remove("status")
            .and_then(Property::into_text),
    })
}

fn payload_text(record: &mneme_core::RecordEnvelope, field: &str) -> Option<String> {
    value_text(record.payload.get(field)?)
}

/// Text is a string or symbol; every other value keeps its typed identity.
fn value_text(value: &mneme_core::Value) -> Option<String> {
    value
        .as_string()
        .map(str::to_owned)
        .or_else(|| value.as_symbol().map(|symbol| symbol.as_str().to_owned()))
}

/// `properties` entries keyed by text; a non-text value is `Property::Other`.
fn properties(record: &mneme_core::RecordEnvelope) -> std::collections::BTreeMap<String, Property> {
    let Some(entries) = record
        .payload
        .get("properties")
        .and_then(mneme_core::Value::as_dictionary)
    else {
        return std::collections::BTreeMap::new();
    };
    entries
        .iter()
        .filter_map(|(key, value)| property_entry(key, value))
        .collect()
}

/// One `properties` entry, when its key is text; a non-text value is
/// [`Property::Other`].
fn property_entry(
    key: &mneme_core::Value,
    value: &mneme_core::Value,
) -> Option<(String, Property)> {
    let key = value_text(key)?;
    let property = match value_text(value) {
        Some(text) => Property::Text(text),
        None => Property::Other,
    };
    Some((key, property))
}

/// Bytes staged privately beside their destination, not yet published.
///
/// The stage is an unnamed `O_TMPFILE` inode where the platform supports one,
/// otherwise a private `0700` directory beside the destination holding one
/// `0600` file. Publication links the held inode, never a name that another
/// process could have replaced, and the stage owns its cleanup from the moment
/// it exists, so a refused fence, a failed write, or a failed publication
/// removes it.
struct StagedFile {
    file: std::fs::File,
    /// The private staging directory of a fallback stage.
    named: Option<NamedStage>,
}

/// A private `0700` staging directory holding one `0600` file.
///
/// The directory is created `create_new` and opened `O_NOFOLLOW`; every later
/// operation on it or on the file inside uses the held descriptors. Dropping
/// it removes only what this stage created and still names: the staged file
/// is unlinked only while the entry is the inode this stage created
/// exclusively, and the directory is removed only while its path still names
/// the directory this stage created. A replaced entry or directory belongs to
/// whoever replaced it and is left in place.
struct NamedStage {
    directory: std::fs::File,
    path: std::path::PathBuf,
    /// The staging directory this stage created, read through its held handle.
    created_directory: rustix::fs::Stat,
    /// The [`STAGE_FILE`] inode this stage created (`O_EXCL`), once it exists.
    created_payload: Option<rustix::fs::Stat>,
}

/// The one file a fallback stage holds inside its private directory.
const STAGE_FILE: &str = "payload";

impl Drop for NamedStage {
    fn drop(&mut self) {
        // Unlink relative to the held directory handle, and only while the
        // entry is still the inode this stage created: a replacement written
        // into the stage is not this export's to delete.
        if let Some(created) = self.created_payload.as_ref() {
            let current = rustix::fs::statat(
                &self.directory,
                STAGE_FILE,
                rustix::fs::AtFlags::SYMLINK_NOFOLLOW,
            );
            if current.is_ok_and(|entry| same_inode(created, &entry)) {
                let _unlinked =
                    rustix::fs::unlinkat(&self.directory, STAGE_FILE, rustix::fs::AtFlags::empty());
            }
        }
        // Remove the directory only while its path still names the directory
        // this stage created; a directory substituted under the name is left.
        let current = rustix::fs::lstat(&self.path);
        if current.is_ok_and(|entry| same_inode(&self.created_directory, &entry)) {
            let _removed =
                rustix::fs::unlinkat(rustix::fs::CWD, &self.path, rustix::fs::AtFlags::REMOVEDIR);
        }
    }
}

impl StagedFile {
    /// Publish with one atomic no-clobber hard link of the held inode.
    fn publish(self, destination: &std::path::Path) -> Result<(), crate::CliError> {
        let failure = |error: std::io::Error| {
            crate::CliError::Message(format!("{}: {error}", destination.display()))
        };
        let failure_errno = |error: rustix::io::Errno| failure(std::io::Error::from(error));
        let held = rustix::fs::fstat(&self.file).map_err(failure_errno)?;
        if !rustix::fs::FileType::from_raw_mode(held.st_mode).is_file() {
            return Err(crate::CliError::Message(format!(
                "{}: staged output is not a regular file",
                destination.display()
            )));
        }
        let linked = match self.named.as_ref() {
            Some(stage) => {
                // Verify the staging name against the held inode before
                // linking, and link from the descriptor: even a name another
                // process replaced cannot publish a different object.
                let entry = rustix::fs::statat(
                    &stage.directory,
                    STAGE_FILE,
                    rustix::fs::AtFlags::SYMLINK_NOFOLLOW,
                )
                .map_err(failure_errno)?;
                if !rustix::fs::FileType::from_raw_mode(entry.st_mode).is_file()
                    || !same_inode(&held, &entry)
                {
                    return Err(crate::CliError::Message(format!(
                        "{}: staging entry is not the staged inode",
                        destination.display()
                    )));
                }
                debug_assert!(same_inode(&held, &entry));
                link_named(&self.file, stage, destination)
            }
            None => link_unnamed(&self.file, destination),
        };
        match linked {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                return Err(already_exists(destination));
            }
            Err(error) => return Err(failure(error)),
        }
        // The link names the held inode by construction; a mismatch means
        // another writer replaced the name after publication. That entry is
        // theirs, not this export's: it is reported, never removed.
        let published = rustix::fs::lstat(destination).map_err(failure_errno)?;
        if !same_inode(&held, &published) {
            return Err(crate::CliError::Message(format!(
                "{}: published file is not the staged inode (another writer replaced it; it was left in place)",
                destination.display()
            )));
        }
        debug_assert!(rustix::fs::FileType::from_raw_mode(published.st_mode).is_file());
        Ok(())
    }
}

fn already_exists(destination: &std::path::Path) -> crate::CliError {
    crate::CliError::Message(format!("{}: output already exists", destination.display()))
}

/// Write `payload` to a private stage beside `path` and sync it.
///
/// Nothing is linked into place here: the caller publishes only after the
/// eligibility fence passes.
fn stage_new_file(path: &std::path::Path, payload: &[u8]) -> Result<StagedFile, crate::CliError> {
    let failure =
        |error: std::io::Error| crate::CliError::Message(format!("{}: {error}", path.display()));
    let directory = destination_directory(path);
    if let Some(file) = open_unnamed(directory) {
        let staged = StagedFile { file, named: None };
        write_stage(&staged.file, payload).map_err(failure)?;
        return Ok(staged);
    }
    stage_named_file(path, payload)
}

/// The directory an output path is staged and published in.
fn destination_directory(path: &std::path::Path) -> &std::path::Path {
    match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent,
        Some(_) | None => std::path::Path::new("."),
    }
}

/// The named fallback: a private directory holding the staged file.
///
/// The stage owns cleanup before the first byte is written, so a failed write
/// or sync cannot leak the staging file.
fn stage_named_file(path: &std::path::Path, payload: &[u8]) -> Result<StagedFile, crate::CliError> {
    let failure =
        |error: std::io::Error| crate::CliError::Message(format!("{}: {error}", path.display()));
    let (stage, file) = create_named_stage(path)?;
    let staged = StagedFile {
        file,
        named: Some(stage),
    };
    write_stage(&staged.file, payload).map_err(failure)?;
    Ok(staged)
}

/// Create the private staging directory and the file inside it.
///
/// The directory is created `create_new` and verified through its held
/// descriptor (a directory with no group or other permission bits); the file
/// is created `O_EXCL|O_NOFOLLOW` and verified the same way. Every error after
/// the directory is verified drops the stage, which removes what it created; a
/// name that fails verification is not provably this stage's and is left.
fn create_named_stage(
    path: &std::path::Path,
) -> Result<(NamedStage, std::fs::File), crate::CliError> {
    let directory = destination_directory(path);
    for attempt in 0_u32..100_u32 {
        debug_assert!(attempt < 100_u32);
        let candidate = directory.join(staging_name(attempt)?);
        debug_assert_eq!(candidate.parent(), Some(directory));
        match rustix::fs::mkdirat(
            rustix::fs::CWD,
            &candidate,
            rustix::fs::Mode::from_raw_mode(0o700),
        ) {
            Ok(()) => {}
            Err(rustix::io::Errno::EXIST) => continue,
            Err(error) => {
                return Err(crate::CliError::Message(format!(
                    "{}: {error}",
                    path.display()
                )));
            }
        }
        return open_named_stage(&candidate);
    }
    Err(crate::CliError::Message(format!(
        "{}: could not stage a private temporary directory",
        path.display()
    )))
}

fn open_named_stage(
    entry: &std::path::Path,
) -> Result<(NamedStage, std::fs::File), crate::CliError> {
    let failure = |error: rustix::io::Errno| {
        crate::CliError::Message(format!("{}: {error}", entry.display()))
    };
    let directory = rustix::fs::openat(
        rustix::fs::CWD,
        entry,
        rustix::fs::OFlags::RDONLY
            | rustix::fs::OFlags::DIRECTORY
            | rustix::fs::OFlags::NOFOLLOW
            | rustix::fs::OFlags::CLOEXEC,
        rustix::fs::Mode::empty(),
    )
    .map(std::fs::File::from)
    .map_err(failure)?;
    let directory_meta = rustix::fs::fstat(&directory).map_err(failure)?;
    // `mkdirat` created the name as a `0700` directory of our effective owner;
    // anything else under it was substituted and is not this stage's to own.
    if !rustix::fs::FileType::from_raw_mode(directory_meta.st_mode).is_dir()
        || directory_meta.st_mode & 0o077 != 0
        || directory_meta.st_uid != rustix::process::geteuid().as_raw()
    {
        return Err(crate::CliError::Message(format!(
            "{}: staging directory is not private",
            entry.display()
        )));
    }
    debug_assert_eq!(directory_meta.st_mode & 0o077, 0);
    // Verified as the created directory: from here drop owns its removal.
    let mut stage = NamedStage {
        directory,
        path: entry.to_path_buf(),
        created_directory: directory_meta,
        created_payload: None,
    };
    let file = rustix::fs::openat(
        &stage.directory,
        STAGE_FILE,
        rustix::fs::OFlags::CREATE
            | rustix::fs::OFlags::EXCL
            | rustix::fs::OFlags::WRONLY
            | rustix::fs::OFlags::NOFOLLOW
            | rustix::fs::OFlags::CLOEXEC,
        rustix::fs::Mode::from_raw_mode(0o600),
    )
    .map(std::fs::File::from)
    .map_err(failure)?;
    let file_meta = rustix::fs::fstat(&file).map_err(failure)?;
    // Created exclusively by this call: from here the stage owns this inode,
    // and drop removes the entry only while it still names it.
    stage.created_payload = Some(file_meta);
    debug_assert!(stage.created_payload.is_some());
    // The file is created by this call, so it carries our effective owner; a
    // staging directory that does not share that owner was substituted under
    // the created name and is refused.
    if !rustix::fs::FileType::from_raw_mode(file_meta.st_mode).is_file()
        || file_meta.st_mode & 0o077 != 0
        || file_meta.st_uid != directory_meta.st_uid
    {
        return Err(crate::CliError::Message(format!(
            "{}: staging file is not private",
            entry.display()
        )));
    }
    debug_assert_eq!(file_meta.st_mode & 0o077, 0);
    debug_assert_eq!(file_meta.st_uid, directory_meta.st_uid);
    Ok((stage, file))
}

fn write_stage(file: &std::fs::File, payload: &[u8]) -> std::io::Result<()> {
    use std::io::Write as _;
    let mut handle = file;
    handle.write_all(payload)?;
    file.sync_all()
}

/// A random private staging directory name; `attempt` separates retries.
#[allow(unknown_lints, ambient_random)] // an unguessable name keeps another process from pre-creating the stage
fn staging_name(attempt: u32) -> Result<String, crate::CliError> {
    let mut bytes = [0_u8; 16];
    getrandom::fill(&mut bytes)
        .map_err(|error| crate::CliError::Message(format!("stage name: {error}")))?;
    Ok(format!(
        ".mneme-oracle-export.{}.{attempt}.stage",
        mneme_core::RecordId::from_bytes(bytes).to_hex()
    ))
}

/// Open an unnamed `O_TMPFILE` inode where the platform supports it.
///
/// `None` means the caller must fall back to a private named stage; the failure
/// itself is not reported because the fallback produces the actionable error.
#[cfg(target_os = "linux")]
fn open_unnamed(directory: &std::path::Path) -> Option<std::fs::File> {
    match rustix::fs::open(
        directory,
        rustix::fs::OFlags::TMPFILE | rustix::fs::OFlags::RDWR | rustix::fs::OFlags::CLOEXEC,
        rustix::fs::Mode::from_raw_mode(0o600),
    ) {
        Ok(fd) => Some(std::fs::File::from(fd)),
        Err(_unsupported) => None,
    }
}

#[cfg(not(target_os = "linux"))]
fn open_unnamed(_directory: &std::path::Path) -> Option<std::fs::File> {
    None
}

/// Link the held inode under `destination`, refusing an existing name.
#[cfg(target_os = "linux")]
fn link_unnamed(file: &std::fs::File, destination: &std::path::Path) -> Result<(), std::io::Error> {
    link_held_inode(file, destination)
}

/// Link the held descriptor's inode under `destination`, refusing an existing
/// name, with an empty-path link that needs no `/proc` name.
#[cfg(target_os = "linux")]
fn link_held_inode(
    file: &std::fs::File,
    destination: &std::path::Path,
) -> Result<(), std::io::Error> {
    rustix::fs::linkat(
        file,
        "",
        rustix::fs::CWD,
        destination,
        rustix::fs::AtFlags::EMPTY_PATH,
    )
    .map_err(std::io::Error::from)
}

#[cfg(not(target_os = "linux"))]
fn link_unnamed(
    _file: &std::fs::File,
    _destination: &std::path::Path,
) -> Result<(), std::io::Error> {
    Err(std::io::Error::from(std::io::ErrorKind::Unsupported))
}

/// Link a named fallback stage under `destination`, refusing an existing name.
///
/// The link is made from the held descriptor, so a staging name another
/// process replaced after verification cannot be published.
#[cfg(target_os = "linux")]
fn link_named(
    file: &std::fs::File,
    _stage: &NamedStage,
    destination: &std::path::Path,
) -> Result<(), std::io::Error> {
    use std::os::fd::AsRawFd as _;
    let descriptor = format!("/proc/self/fd/{}", file.as_raw_fd());
    match rustix::fs::linkat(
        rustix::fs::CWD,
        descriptor.as_str(),
        rustix::fs::CWD,
        destination,
        rustix::fs::AtFlags::SYMLINK_FOLLOW,
    ) {
        Ok(()) => Ok(()),
        // A proc-less environment cannot name the held descriptor; an
        // empty-path link links the same held inode without `/proc`.
        Err(_proc_unavailable) => link_held_inode(file, destination),
    }
}

/// Link a named fallback stage under `destination`, refusing an existing name.
///
/// The entry lives in the private `0700` directory and is linked relative to
/// its held descriptor, so an unprivileged process cannot replace it.
#[cfg(not(target_os = "linux"))]
fn link_named(
    _file: &std::fs::File,
    stage: &NamedStage,
    destination: &std::path::Path,
) -> Result<(), std::io::Error> {
    rustix::fs::linkat(
        &stage.directory,
        STAGE_FILE,
        rustix::fs::CWD,
        destination,
        rustix::fs::AtFlags::empty(),
    )
    .map_err(std::io::Error::from)
}

/// Whether two metadata reads name the same inode on one device.
fn same_inode(left: &rustix::fs::Stat, right: &rustix::fs::Stat) -> bool {
    left.st_dev == right.st_dev && left.st_ino == right.st_ino
}

#[cfg(test)]
mod tests {
    fn workspace_config() -> mneme_store::WorkspaceConfig {
        mneme_store::WorkspaceConfig::new(
            Box::new(mneme_store::SystemClock),
            Box::new(mneme_store::NoFaults),
        )
    }

    /// M8: a generation sampled before a forget must be refused when the guard
    /// is acquired, so publication never starts on stale retention state.
    #[test]
    fn publication_guard_refuses_a_stale_generation() -> Result<(), Box<dyn std::error::Error>> {
        let temp = tempfile::tempdir()?;
        let mut workspace = mneme_store::Workspace::create(temp.path(), workspace_config())?;
        let pinned = workspace.snapshot()?;
        let guard =
            super::publication_guard(&workspace, &pinned).map_err(|error| error.to_string())?;
        drop(guard);
        workspace.advance_eligibility_barrier()?;
        match super::publication_guard(&workspace, &pinned) {
            Ok(_guard) => Err("a moved eligibility generation must refuse publication".into()),
            Err(error) => {
                assert!(
                    error.to_string().contains("generation"),
                    "unexpected fence error: {error}"
                );
                Ok(())
            }
        }
    }

    /// M8: a barrier commit (every forget) cannot interleave between the final
    /// check and publication while the guard is held.
    #[test]
    fn publication_guard_excludes_a_barrier_commit() -> Result<(), Box<dyn std::error::Error>> {
        let temp = tempfile::tempdir()?;
        let workspace = mneme_store::Workspace::create(temp.path(), workspace_config())?;
        let pinned = workspace.snapshot()?;
        let guard =
            super::publication_guard(&workspace, &pinned).map_err(|error| error.to_string())?;
        let root = temp.path().to_path_buf();
        let (sender, receiver) = std::sync::mpsc::sync_channel(1);
        let barrier = std::thread::spawn(move || -> Result<u64, String> {
            let mut other = mneme_store::Workspace::open(&root, workspace_config())
                .map_err(|error| error.to_string())?;
            let advanced = other
                .advance_eligibility_barrier()
                .map_err(|error| error.to_string())?;
            let _sent = sender.send(advanced);
            Ok(advanced)
        });
        match receiver.recv_timeout(std::time::Duration::from_millis(250)) {
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
            Err(error) => return Err(error.into()),
            Ok(advanced) => {
                return Err(
                    format!("a barrier advanced to {advanced} while the guard was held").into(),
                );
            }
        }
        drop(guard);
        let advanced = receiver.recv_timeout(std::time::Duration::from_secs(10))?;
        assert_eq!(advanced, pinned.eligibility_generation.saturating_add(1));
        barrier
            .join()
            .map_err(|_panic| "barrier thread panicked")??;
        Ok(())
    }

    #[test]
    fn refused_fence_leaves_no_staged_output() -> Result<(), Box<dyn std::error::Error>> {
        let temp = tempfile::tempdir()?;
        let mut workspace = mneme_store::Workspace::create(temp.path(), workspace_config())?;
        let pinned = workspace.snapshot()?;
        let output_dir = temp.path().join("out");
        std::fs::create_dir(&output_dir)?;
        let path = output_dir.join("verdicts.jsonl");
        let staged =
            super::stage_new_file(&path, b"tuples\n").map_err(|error| error.to_string())?;
        workspace.advance_eligibility_barrier()?;
        match super::publication_guard(&workspace, &pinned) {
            Ok(_guard) => return Err("a moved generation must refuse publication".into()),
            Err(_error) => {}
        }
        drop(staged);
        assert!(!path.exists(), "a refused fence published output");
        let entries = std::fs::read_dir(&output_dir)?.collect::<Result<Vec<_>, _>>()?;
        assert_eq!(entries.len(), 0, "a refused fence left a temporary file");
        Ok(())
    }

    #[test]
    fn publication_never_replaces_an_existing_file() -> Result<(), Box<dyn std::error::Error>> {
        let temp = tempfile::tempdir()?;
        let path = temp.path().join("verdicts.jsonl");
        let first = super::stage_new_file(&path, b"first\n").map_err(|error| error.to_string())?;
        first.publish(&path).map_err(|error| error.to_string())?;
        assert_eq!(std::fs::read(&path)?, b"first\n");
        // The published file is linked from the private staging inode, so no
        // group or other permission bit can expose it.
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let mode = std::fs::metadata(&path)?.permissions().mode();
            assert_eq!(mode & 0o077, 0, "published output is not private: {mode:o}");
        }
        let second =
            super::stage_new_file(&path, b"second\n").map_err(|error| error.to_string())?;
        match second.publish(&path) {
            Ok(()) => return Err("an existing output must be refused".into()),
            Err(error) => assert!(
                error.to_string().contains("already exists"),
                "unexpected publication error: {error}"
            ),
        }
        assert_eq!(std::fs::read(&path)?, b"first\n");
        let entries = std::fs::read_dir(temp.path())?.collect::<Result<Vec<_>, _>>()?;
        assert_eq!(entries.len(), 1, "a temporary file was left behind");
        Ok(())
    }

    /// The named fallback publishes the held inode, never the staging name: a
    /// replaced entry is refused before the link, nothing is published, and
    /// the replacement is not this export's to delete, so it survives.
    #[test]
    fn named_stage_never_publishes_a_replaced_entry() -> Result<(), Box<dyn std::error::Error>> {
        let temp = tempfile::tempdir()?;
        let output = temp.path().join("out");
        std::fs::create_dir(&output)?;
        let path = output.join("verdicts.jsonl");
        let staged =
            super::stage_named_file(&path, b"tuple\n").map_err(|error| error.to_string())?;
        let stage = staged.named.as_ref().ok_or("named stage")?;
        let directory = stage.path.clone();
        let entry = directory.join(super::STAGE_FILE);
        assert_eq!(std::fs::read(&entry)?, b"tuple\n");
        std::fs::remove_file(&entry)?;
        std::fs::write(&entry, b"replacement\n")?;
        match staged.publish(&path) {
            Ok(()) => return Err("a replaced staging entry was published".into()),
            Err(error) => assert!(
                error.to_string().contains("not the staged inode"),
                "unexpected publication error: {error}"
            ),
        }
        assert!(!path.exists(), "a refused publication left output");
        assert_eq!(
            std::fs::read(&entry)?,
            b"replacement\n",
            "a refused publication deleted a replacement it does not own"
        );
        let entries = std::fs::read_dir(&output)?.collect::<Result<Vec<_>, _>>()?;
        let names = entries
            .iter()
            .map(std::fs::DirEntry::path)
            .collect::<Vec<_>>();
        assert_eq!(
            names,
            [directory],
            "only the stage holding the replacement remains"
        );
        Ok(())
    }

    /// A staging directory substituted under the stage's name after creation
    /// is not the stage's to remove: dropping the stage leaves it in place.
    #[test]
    fn named_stage_drop_leaves_a_replaced_directory() -> Result<(), Box<dyn std::error::Error>> {
        let temp = tempfile::tempdir()?;
        let output = temp.path().join("out");
        std::fs::create_dir(&output)?;
        let path = output.join("verdicts.jsonl");
        let staged =
            super::stage_named_file(&path, b"tuple\n").map_err(|error| error.to_string())?;
        let directory = staged.named.as_ref().ok_or("named stage")?.path.clone();
        let moved = temp.path().join("moved-stage");
        std::fs::rename(&directory, &moved)?;
        std::fs::create_dir(&directory)?;
        drop(staged);
        assert!(
            directory.is_dir(),
            "drop removed a directory substituted under the stage name"
        );
        // The created payload is still unlinked through the held handle.
        let moved_entries = std::fs::read_dir(&moved)?.collect::<Result<Vec<_>, _>>()?;
        assert_eq!(moved_entries.len(), 0, "the created payload was left");
        Ok(())
    }

    /// The named fallback stages privately and owns cleanup from creation, so
    /// dropping an unpublished stage removes the file and its directory.
    #[test]
    fn named_stage_drop_removes_the_private_directory() -> Result<(), Box<dyn std::error::Error>> {
        let temp = tempfile::tempdir()?;
        let output = temp.path().join("out");
        std::fs::create_dir(&output)?;
        let path = output.join("verdicts.jsonl");
        let staged =
            super::stage_named_file(&path, b"tuple\n").map_err(|error| error.to_string())?;
        let directory = staged.named.as_ref().ok_or("named stage")?.path.clone();
        assert!(directory.is_dir());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let mode = std::fs::metadata(&directory)?.permissions().mode();
            assert_eq!(
                mode & 0o077,
                0,
                "staging directory is not private: {mode:o}"
            );
        }
        drop(staged);
        assert!(!directory.exists(), "the staging directory survived");
        let entries = std::fs::read_dir(&output)?.collect::<Result<Vec<_>, _>>()?;
        assert_eq!(entries.len(), 0, "the staging directory was left behind");
        Ok(())
    }

    /// A stage that did not create its payload entry never removes it: an
    /// entry already present (another writer's) survives the refused stage.
    #[test]
    fn named_stage_never_removes_a_payload_it_did_not_create()
    -> Result<(), Box<dyn std::error::Error>> {
        let temp = tempfile::tempdir()?;
        let candidate = temp.path().join("stage");
        std::fs::create_dir(&candidate)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            std::fs::set_permissions(&candidate, std::fs::Permissions::from_mode(0o700))?;
        }
        let foreign = candidate.join(super::STAGE_FILE);
        std::fs::write(&foreign, b"another writer\n")?;
        match super::open_named_stage(&candidate) {
            Ok(_) => return Err("an existing payload entry was adopted".into()),
            Err(error) => assert!(
                error.to_string().contains("exists"),
                "unexpected staging error: {error}"
            ),
        }
        assert_eq!(std::fs::read(&foreign)?, b"another writer\n");
        Ok(())
    }

    /// The named fallback publishes the held inode through its descriptor and
    /// removes the staging directory afterwards.
    #[test]
    fn named_stage_publishes_the_held_inode() -> Result<(), Box<dyn std::error::Error>> {
        let temp = tempfile::tempdir()?;
        let output = temp.path().join("out");
        std::fs::create_dir(&output)?;
        let path = output.join("verdicts.jsonl");
        let staged =
            super::stage_named_file(&path, b"tuple\n").map_err(|error| error.to_string())?;
        staged.publish(&path).map_err(|error| error.to_string())?;
        assert_eq!(std::fs::read(&path)?, b"tuple\n");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let mode = std::fs::metadata(&path)?.permissions().mode();
            assert_eq!(mode & 0o077, 0, "published output is not private: {mode:o}");
        }
        let entries = std::fs::read_dir(&output)?.collect::<Result<Vec<_>, _>>()?;
        assert_eq!(entries.len(), 1, "a staging entry was left behind");
        Ok(())
    }

    fn scope() -> Result<mneme_core::ScopeId, &'static str> {
        mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "oracle-lab")
    }

    fn record(
        kind: mneme_core::RecordKind,
        number: u8,
        scope: &mneme_core::ScopeId,
        payload: mneme_core::Payload,
    ) -> mneme_core::RecordEnvelope {
        mneme_core::RecordEnvelope {
            schema_version: 1,
            kind,
            record_id: mneme_core::RecordId::from_bytes([number; 16]),
            revision_id: mneme_core::RevisionId::from_bytes([number; 16]),
            predecessor: None,
            scope: scope.clone(),
            recorded: mneme_core::RecordedTime::new(mneme_core::Timestamp::from_nanos(1), 1),
            payload,
        }
    }

    fn snapshot(
        records: Vec<mneme_core::RecordEnvelope>,
        index: mneme_core::SnapshotIndex,
    ) -> mneme_store::Snapshot {
        mneme_store::Snapshot {
            revision: mneme_core::WorkspaceRevisionId::from_bytes([0; 16]),
            sequence: 0,
            parent: None,
            manifest_digest: mneme_core::ContentDigest::of_source_bytes(b"oracle-export-test"),
            eligibility_generation: 1,
            records,
            index,
        }
    }

    fn source_edge(from: mneme_core::RecordId, to: mneme_core::Value) -> mneme_core::Payload {
        let mut payload = mneme_core::Payload::new([]);
        payload.insert(
            "relation-type",
            mneme_core::Value::symbol(super::ARTIFACT_SOURCE),
        );
        payload.insert(
            "from",
            mneme_core::Reference::local(from, mneme_core::RecordKind::Entity).to_value(),
        );
        payload.insert("to", to);
        payload
    }

    fn entity_payload(entity_type: &str, label: String) -> mneme_core::Payload {
        let mut payload = mneme_core::Payload::new([]);
        payload.insert("entity-type", mneme_core::Value::symbol(entity_type));
        payload.insert("label", mneme_core::Value::string(label));
        payload.insert("properties", mneme_core::Payload::new([]).to_value());
        payload
    }

    fn verdict_entity(properties: mneme_core::Payload) -> mneme_core::Payload {
        let mut payload = entity_payload("oracle_verdict", "Pinned verdict".to_owned());
        payload.insert("properties", properties.to_value());
        payload
    }

    fn verdict_properties(outcome: &str) -> mneme_core::Payload {
        let mut payload = mneme_core::Payload::new([]);
        payload.insert("oracle_kind", mneme_core::Value::symbol("model-check"));
        payload.insert(
            "artifact_digest",
            mneme_core::Value::string(format!("sha256:{}", "a".repeat(64))),
        );
        payload.insert("outcome", mneme_core::Value::symbol(outcome));
        payload
    }

    fn bridge_payload(
        from: mneme_core::RecordId,
        to: mneme_core::RecordId,
        relation_type: &str,
    ) -> mneme_core::Payload {
        let mut payload = mneme_core::Payload::new([]);
        payload.insert("relation-type", mneme_core::Value::symbol(relation_type));
        payload.insert(
            "from",
            mneme_core::Reference::local(from, mneme_core::RecordKind::Entity).to_value(),
        );
        payload.insert(
            "to",
            mneme_core::Reference::local(to, mneme_core::RecordKind::Entity).to_value(),
        );
        payload
    }

    fn unresolved_source_edge(
        from: mneme_core::RecordId,
        to: mneme_core::RecordId,
    ) -> Result<mneme_core::Payload, &'static str> {
        let mut payload = mneme_core::Payload::new([]);
        payload.insert(
            "relation-type",
            mneme_core::Value::symbol(super::ARTIFACT_SOURCE),
        );
        let unresolved = mneme_core::Reference::unresolved(
            from,
            mneme_core::RecordKind::Entity,
            "archive reference cannot be resolved",
        )?;
        payload.insert("from", unresolved.to_value());
        payload.insert(
            "to",
            mneme_core::Reference::local(to, mneme_core::RecordKind::SourceRevision).to_value(),
        );
        Ok(payload)
    }

    /// B3: a pin to a revision the authoritative index does not know withholds
    /// the verdict, while a pin to a retained revision resolves.
    #[test]
    fn unknown_pinned_source_revision_is_refused() -> Result<(), Box<dyn std::error::Error>> {
        let scope = scope()?;
        let unknown_verdict = mneme_core::RecordId::from_bytes([1; 16]);
        let known_verdict = mneme_core::RecordId::from_bytes([2; 16]);
        let source = mneme_core::RecordId::from_bytes([3; 16]);
        let unknown_revision = mneme_core::RevisionId::from_bytes([4; 16]);
        let known_revision = mneme_core::RevisionId::from_bytes([5; 16]);
        let unknown_edge = source_edge(
            unknown_verdict,
            mneme_core::Reference::pinned(
                source,
                unknown_revision,
                mneme_core::RecordKind::SourceRevision,
            )
            .to_value(),
        );
        let known_edge = source_edge(
            known_verdict,
            mneme_core::Reference::pinned(
                source,
                known_revision,
                mneme_core::RecordKind::SourceRevision,
            )
            .to_value(),
        );
        let records = vec![
            record(
                mneme_core::RecordKind::Entity,
                1,
                &scope,
                verdict_entity(mneme_core::Payload::new([])),
            ),
            record(
                mneme_core::RecordKind::Entity,
                2,
                &scope,
                verdict_entity(mneme_core::Payload::new([])),
            ),
            record(
                mneme_core::RecordKind::SourceRevision,
                3,
                &scope,
                mneme_core::Payload::new([]),
            ),
            record(mneme_core::RecordKind::Relation, 4, &scope, unknown_edge),
            record(mneme_core::RecordKind::Relation, 5, &scope, known_edge),
        ];
        let mut index = mneme_core::SnapshotIndex::new();
        assert!(index.insert(
            source,
            mneme_core::RecordKind::SourceRevision,
            known_revision
        ));
        let snapshot = snapshot(records, index);
        let graph = super::Graph::new(&snapshot, &scope, None);
        let provenance = super::Provenance::new(&snapshot, &graph, &scope, Vec::new());
        assert_eq!(
            provenance.resolve(unknown_verdict),
            Err(super::UNKNOWN_SOURCE_REVISION_REASON)
        );
        let sources = provenance.resolve(known_verdict)?;
        assert_eq!(sources.len(), 1);
        assert_eq!(sources.first().map(|source| source.target), Some(source));
        Ok(())
    }

    /// B3: an `artifact_source` whose `from` names the verdict through an
    /// identifiable unresolved reference withholds that verdict; it is never
    /// treated as an uncited verdict or as a resolved graph link.
    #[test]
    fn unresolved_provenance_citation_withholds() -> Result<(), Box<dyn std::error::Error>> {
        let scope = scope()?;
        let cited = mneme_core::RecordId::from_bytes([0x71; 16]);
        let uncited = mneme_core::RecordId::from_bytes([0x72; 16]);
        let source = mneme_core::RecordId::from_bytes([0x73; 16]);
        let records = vec![
            record(
                mneme_core::RecordKind::Entity,
                0x71,
                &scope,
                verdict_entity(mneme_core::Payload::new([])),
            ),
            record(
                mneme_core::RecordKind::Entity,
                0x72,
                &scope,
                verdict_entity(mneme_core::Payload::new([])),
            ),
            record(
                mneme_core::RecordKind::SourceRevision,
                0x73,
                &scope,
                mneme_core::Payload::new([]),
            ),
            record(
                mneme_core::RecordKind::Relation,
                0x74,
                &scope,
                unresolved_source_edge(cited, source)?,
            ),
        ];
        let snapshot = snapshot(records, mneme_core::SnapshotIndex::new());
        let graph = super::Graph::new(&snapshot, &scope, None);
        let provenance = super::Provenance::new(&snapshot, &graph, &scope, Vec::new());
        assert!(graph.unresolved_citation(cited, super::ARTIFACT_SOURCE));
        assert!(
            graph
                .relations_from(cited, super::ARTIFACT_SOURCE)
                .next()
                .is_none(),
            "an unresolved citation became a resolved graph link"
        );
        assert_eq!(
            provenance.resolve(cited),
            Err(super::UNRESOLVED_EDGE_REASON)
        );
        assert_eq!(
            provenance.check_sources(cited),
            Err(super::UNRESOLVED_EDGE_REASON)
        );
        assert_eq!(provenance.resolve(uncited), Ok(Vec::new()));
        Ok(())
    }

    /// B3: a citation visible only in the historical view withholds the bridge
    /// as well, so a stale view cannot hide an unresolved citation.
    #[test]
    fn unresolved_historical_citation_withholds() -> Result<(), Box<dyn std::error::Error>> {
        let scope = scope()?;
        let hypothesis = mneme_core::RecordId::from_bytes([0x75; 16]);
        let verdict = mneme_core::RecordId::from_bytes([0x76; 16]);
        let source = mneme_core::RecordId::from_bytes([0x77; 16]);
        let bridge = mneme_core::RecordId::from_bytes([0x78; 16]);
        let authoritative = snapshot(
            vec![
                record(
                    mneme_core::RecordKind::Entity,
                    0x75,
                    &scope,
                    entity_payload("hypothesis", "Unresolved historical hypothesis".to_owned()),
                ),
                record(
                    mneme_core::RecordKind::Entity,
                    0x76,
                    &scope,
                    verdict_entity(verdict_properties("verified")),
                ),
                record(
                    mneme_core::RecordKind::SourceRevision,
                    0x77,
                    &scope,
                    mneme_core::Payload::new([]),
                ),
            ],
            mneme_core::SnapshotIndex::new(),
        );
        let historical = snapshot(
            vec![
                record(
                    mneme_core::RecordKind::Entity,
                    0x75,
                    &scope,
                    entity_payload("hypothesis", "Unresolved historical hypothesis".to_owned()),
                ),
                record(
                    mneme_core::RecordKind::Entity,
                    0x76,
                    &scope,
                    verdict_entity(verdict_properties("verified")),
                ),
                record(
                    mneme_core::RecordKind::SourceRevision,
                    0x77,
                    &scope,
                    mneme_core::Payload::new([]),
                ),
                record(
                    mneme_core::RecordKind::Relation,
                    0x78,
                    &scope,
                    bridge_payload(verdict, hypothesis, "verifies"),
                ),
                record(
                    mneme_core::RecordKind::Relation,
                    0x79,
                    &scope,
                    unresolved_source_edge(verdict, source)?,
                ),
            ],
            mneme_core::SnapshotIndex::new(),
        );
        let graph = super::Graph::new(&historical, &scope, None);
        let provenance = super::Provenance::new(&authoritative, &graph, &scope, Vec::new());
        let export = graph
            .export(&provenance, &historical, &scope, 10)
            .map_err(|error| error.to_string())?;
        assert!(
            export.lines.is_empty(),
            "an unresolved historical citation was exported"
        );
        assert_eq!(export.withheld_count, 1);
        assert_eq!(export.withheld[0]["bridge"], bridge.to_hex());
        assert_eq!(export.withheld[0]["reason"], super::UNRESOLVED_EDGE_REASON);
        Ok(())
    }

    /// B3: external and undecodable endpoints are withheld, never discarded.
    #[test]
    fn unresolvable_endpoints_are_withheld() -> Result<(), Box<dyn std::error::Error>> {
        let scope = scope()?;
        let snapshot = snapshot(Vec::new(), mneme_core::SnapshotIndex::new());
        let graph = super::Graph::new(&snapshot, &scope, None);
        let provenance = super::Provenance::new(&snapshot, &graph, &scope, Vec::new());
        let external_source = mneme_core::Reference::external(
            "https://example.invalid/oracle",
            mneme_core::RecordKind::SourceRevision,
        )?;
        assert_eq!(
            provenance.eligible_source(&super::Endpoint::Typed(external_source)),
            Err(super::UNRESOLVED_SOURCE_REASON)
        );
        assert_eq!(
            provenance.eligible_source(&super::Endpoint::Malformed),
            Err(super::UNRESOLVED_SOURCE_REASON)
        );
        let external_verdict = mneme_core::Reference::external(
            "https://example.invalid/verdict",
            mneme_core::RecordKind::Entity,
        )?;
        assert_eq!(
            graph.resolve_bridge_endpoint(
                &super::Endpoint::Typed(external_verdict),
                super::BridgeSide::Verdict,
                &provenance,
            ),
            Err(super::UNRESOLVED_BRIDGE_REASON)
        );
        Ok(())
    }
}
