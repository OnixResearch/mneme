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
//! The exporter reads both the authoritative snapshot and any requested
//! historical snapshot through scope-limited reads
//! ([`mneme_memory::scoped_view_at_for_scope`], backed by
//! [`mneme_store::Workspace::snapshot_at_for_scope`]), materializing only
//! records and retained source payloads belonging to the requested scope while
//! still enforcing global retention/erasure barriers. Nothing out of scope is
//! opened or retained by [`Graph`] or [`Provenance`], so an unreadable or
//! corrupt payload in an unrelated scope cannot block exporting the target
//! scope.
//!
//! Between the pinned reads and publication the exporter holds the workspace
//! handle read-write, prepares the output privately, and takes the store's
//! shared commit lock through [`mneme_store::Workspace::eligibility_guard`]
//! immediately before publishing. A retention barrier (every forget) takes the
//! exclusive workspace lock, so it either waits for the guarded publication or
//! advances the generation first and makes the guard acquisition fail; the
//! current revision is rechecked while the guard is held. `--output` is
//! prepared *before* that fence without ever naming a staging entry - an
//! unnamed `O_TMPFILE` inode in the destination directory where the platform
//! supports it, published afterwards with one atomic no-clobber link of the
//! held inode; otherwise the bounded export stays in memory and is written,
//! only after the fence passes, into a destination created
//! `O_CREAT|O_EXCL|O_NOFOLLOW`. No path unlinks or removes anything, so a
//! refused fence or failed publication can never delete another writer's file
//! or directory, and an existing file or symlink is never replaced or followed.
//! Stdout receives no bytes before the fence passes, and its publication is
//! complete only once every byte is written and flushed while the guard is
//! held; bytes a downstream reader has already consumed cannot be recalled,
//! because stdout is a stream rather than an atomic publish.
//!
//! A verdict is either a first-class schema v7 `oracle-verdict` record
//! (`RecordKind::OracleVerdict`) carrying its outcome, hypothesis reference,
//! embedded `artifact-sources`, optional `ReproducibilityReceipt`, and
//! lifecycle `status`, or a legacy `verifies` / `falsifies` / `inconclusive_for`
//! relation from an `oracle_verdict` entity to a `hypothesis` entity (see
//! `docs/oracle-verdicts.md`). A verdict that fails validation, is inactive
//! (`retracted`, `rejected`, or `superseded`), or whose cited artifact source
//! cannot be resolved to an eligible source record, is withheld and reported,
//! never exported.

pub(crate) const EXPORT_SCHEMA: &str = "mneme.oracle-verdict-export.v1";
const DEFAULT_LIMIT: usize = 10_000;
const MAX_LIMIT: usize = 100_000;
const MAX_WITHHELD_DETAILS: usize = 1_000;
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
const VERDICT_RETRACTED_REASON: &str = "verdict was retracted";
const VERDICT_REJECTED_REASON: &str = "verdict was rejected";
const VERDICT_SUPERSEDED_REASON: &str = "verdict was superseded";
const INVALID_TYPED_VERDICT_REASON: &str = "typed oracle-verdict payload is invalid";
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
    /// The one scope to export, as class:local; loaded through scope-limited
    /// snapshot reads so unreadable payloads in unrelated scopes do not block
    /// export.
    #[arg(long)]
    scope: String,
    /// New JSONL file to write; an existing file or symlink is refused and the
    /// published file is created with the private 0600 mode. Omitted writes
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
    let access = mneme_memory::Access::Scopes(std::collections::BTreeSet::from([scope.clone()]));
    let authoritative_view = mneme_memory::scoped_view_at_for_scope(
        &workspace,
        current,
        &scope,
        Some(generation),
        &access,
    )
    .map_err(memory_error)?;
    let historical_view = if revision == current {
        None
    } else {
        Some(
            mneme_memory::scoped_view_at_for_scope(
                &workspace,
                revision,
                &scope,
                Some(generation),
                &access,
            )
            .map_err(memory_error)?,
        )
    };
    let authoritative = authoritative_view.snapshot();
    let historical = historical_view
        .as_ref()
        .map_or(authoritative, mneme_memory::View::snapshot);
    let suppressions = workspace.active_suppressions().map_err(store_error)?;
    let graph = Graph::new(historical, &scope, as_of);
    let provenance = Provenance::new(authoritative, &graph, &scope, suppressions);
    let export = graph.export(&provenance, historical, &scope, args.max_tuples)?;
    debug_assert!(export.lines.len() <= args.max_tuples);
    let summary = summary_json(historical, &scope, &export, &args, export.lines.len());
    let text = rendered_lines(&export.lines);

    // Publication fence: private preparation happens before it, and only the
    // no-clobber publication (or the final stdout write) follows it while the
    // shared commit lock is held, so no retention barrier can interleave.
    if let Some(path) = args.output.as_ref() {
        let staged = stage_new_file(path, text.as_bytes())?;
        publish_output(&workspace, authoritative, staged, path)?;
        crate::print_json(&summary)?;
    } else {
        let guard = publication_guard(&workspace, authoritative)?;
        crate::write_stdout(&text)?;
        drop(guard);
        eprintln!("{summary}");
    }
    Ok(std::process::ExitCode::SUCCESS)
}

fn store_error(error: mneme_store::Failure) -> crate::CliError {
    crate::CliError::Message(error.to_string())
}

fn memory_error(error: mneme_memory::EvidenceError) -> crate::CliError {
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

/// One first-class schema v7 `oracle-verdict` record of the exported scope.
struct TypedVerdict {
    record: mneme_core::RecordId,
    revision: mneme_core::RevisionId,
    label: Option<String>,
    hypothesis: Endpoint,
    artifact_sources: Vec<Endpoint>,
    payload: Result<mneme_core::OracleVerdictPayload, &'static str>,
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

/// The scope's entities, relations, and typed `oracle-verdict` records,
/// indexed for export.
struct Graph {
    entities: std::collections::BTreeMap<mneme_core::RecordId, Entity>,
    relations: Vec<Relation>,
    verdicts: std::collections::BTreeMap<mneme_core::RecordId, TypedVerdict>,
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

/// One authoritative artifact source of a verdict (either an `artifact_source`
/// relation edge for a legacy verdict or an embedded `artifact-sources`
/// reference for a schema v7 `oracle-verdict`).
#[derive(Debug, PartialEq, Eq)]
struct ArtifactSource {
    target: mneme_core::RecordId,
    cited_record: mneme_core::RecordId,
    cited_revision: mneme_core::RevisionId,
}

/// One resolved `source-revision` endpoint with the revision it cites.
struct SourceResolution {
    target: mneme_core::RecordId,
    revision: mneme_core::RevisionId,
}

/// One candidate verdict entry to validate and export in deterministic order.
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
enum Candidate<'a> {
    Legacy(&'a Relation, &'static str),
    Typed(&'a TypedVerdict),
}

impl Candidate<'_> {
    fn sort_key(
        &self,
    ) -> (
        Option<mneme_core::RecordId>,
        Option<mneme_core::RecordId>,
        mneme_core::RecordId,
    ) {
        match self {
            Candidate::Legacy(relation, _) => (
                relation.to.target(),
                relation.from.target(),
                relation.record,
            ),
            Candidate::Typed(verdict) => (
                verdict.hypothesis.target(),
                Some(verdict.record),
                verdict.record,
            ),
        }
    }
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

/// A validated verdict bridge: either a first-class schema v7 `oracle-verdict`
/// record or the legacy `oracle_verdict` entity + bridge relation convention.
struct Bridge<'a> {
    bridge_record: mneme_core::RecordId,
    bridge_revision: mneme_core::RevisionId,
    bridge_relation_type: &'a str,
    bridge_status: &'a str,
    label: &'static str,
    verdict_id: mneme_core::RecordId,
    verdict_revision: mneme_core::RevisionId,
    verdict_label: Option<&'a str>,
    verdict_status: &'a str,
    hypothesis_id: mneme_core::RecordId,
    hypothesis: &'a Entity,
    oracle_kind: &'a str,
    artifact_digest: &'a str,
    boundary_conditions: &'a str,
    receipt: Option<&'a mneme_core::ReproducibilityReceipt>,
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
                    cited_record: edge.record,
                    cited_revision: edge.revision,
                });
            }
        }
        debug_assert_eq!(sources.len(), seen.len());
        debug_assert!(sources.len() <= max_sources);
        Ok(sources)
    }

    /// The authoritative schema v7 `oracle-verdict` record, present, active,
    /// and not suppressed in the retention ledger.
    fn eligible_typed_verdict(
        &self,
        verdict: mneme_core::RecordId,
        visible_revision: mneme_core::RevisionId,
    ) -> Result<&TypedVerdict, &'static str> {
        self.check_verdict_suppression(verdict, visible_revision)?;
        let current = self
            .graph
            .verdicts
            .get(&verdict)
            .ok_or(UNRESOLVED_PROVENANCE_REASON)?;
        self.check_verdict_suppression(verdict, current.revision)?;
        let payload = current.payload.as_ref().map_err(|reason| *reason)?;
        active_verdict_status(payload.status)?;
        Ok(current)
    }

    fn check_verdict_suppression(
        &self,
        verdict: mneme_core::RecordId,
        revision: mneme_core::RevisionId,
    ) -> Result<(), &'static str> {
        match self.suppressions.mode(verdict, Some(revision)) {
            None => Ok(()),
            Some(mneme_store::SuppressionMode::Forgotten) => Err(VERDICT_FORGOTTEN_REASON),
            Some(mneme_store::SuppressionMode::Withdrawn) => Err(VERDICT_WITHDRAWN_REASON),
        }
    }

    /// Resolve a schema v7 `oracle-verdict`'s authoritative embedded
    /// `artifact-sources` and any `artifact_source` edges.
    fn resolve_typed(
        &self,
        verdict: mneme_core::RecordId,
        visible_revision: mneme_core::RevisionId,
    ) -> Result<Vec<ArtifactSource>, &'static str> {
        let current = self.eligible_typed_verdict(verdict, visible_revision)?;
        if self.graph.unresolved_citation(verdict, ARTIFACT_SOURCE) {
            return Err(UNRESOLVED_EDGE_REASON);
        }
        let max_sources = current
            .artifact_sources
            .len()
            .saturating_add(self.graph.edge_count(verdict, ARTIFACT_SOURCE));
        let mut sources = Vec::with_capacity(max_sources);
        let mut seen = std::collections::BTreeSet::new();
        for endpoint in &current.artifact_sources {
            let resolved = self.eligible_source_revision(endpoint)?;
            if seen.insert(resolved.target) {
                sources.push(ArtifactSource {
                    target: resolved.target,
                    cited_record: resolved.target,
                    cited_revision: resolved.revision,
                });
            }
        }
        for edge in self.graph.relations_from(verdict, ARTIFACT_SOURCE) {
            self.check_edge_suppression(edge)?;
            let target = self.eligible_source(&edge.to)?;
            if seen.insert(target) {
                sources.push(ArtifactSource {
                    target,
                    cited_record: edge.record,
                    cited_revision: edge.revision,
                });
            }
        }
        sources.sort_by_key(|source| source.target);
        debug_assert_eq!(sources.len(), seen.len());
        debug_assert!(sources.len() <= max_sources);
        Ok(sources)
    }

    /// Check every authoritative artifact source of a schema v7 `oracle-verdict`
    /// without collecting sources a tuple `--limit` will not render.
    fn check_typed_sources(
        &self,
        verdict: mneme_core::RecordId,
        visible_revision: mneme_core::RevisionId,
    ) -> Result<(), &'static str> {
        let current = self.eligible_typed_verdict(verdict, visible_revision)?;
        if self.graph.unresolved_citation(verdict, ARTIFACT_SOURCE) {
            return Err(UNRESOLVED_EDGE_REASON);
        }
        for endpoint in &current.artifact_sources {
            self.eligible_source(endpoint)?;
        }
        for edge in self.graph.relations_from(verdict, ARTIFACT_SOURCE) {
            self.check_edge_suppression(edge)?;
            self.eligible_source(&edge.to)?;
        }
        Ok(())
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
        self.eligible_source_revision(endpoint)
            .map(|resolved| resolved.target)
    }

    /// Resolve one cited source endpoint to its `(record, revision)` pair,
    /// verifying presence, scope, retention, and revision pin validity.
    fn eligible_source_revision(
        &self,
        endpoint: &Endpoint,
    ) -> Result<SourceResolution, &'static str> {
        let reference = endpoint.typed().ok_or(UNRESOLVED_SOURCE_REASON)?;
        if reference.kind() != mneme_core::RecordKind::SourceRevision {
            return Err(NOT_SOURCE_REASON);
        }
        debug_assert_eq!(reference.kind(), mneme_core::RecordKind::SourceRevision);
        let (target, pinned_revision) = match reference {
            mneme_core::Reference::Local { target, .. } => (*target, None),
            mneme_core::Reference::Pinned {
                target, revision, ..
            } => (*target, Some(*revision)),
            mneme_core::Reference::External { .. } | mneme_core::Reference::Unresolved { .. } => {
                return Err(UNRESOLVED_SOURCE_REASON);
            }
        };
        self.check_source(target, pinned_revision)?;
        debug_assert!(matches!(
            self.graph.kinds.get(&target),
            Some(mneme_core::RecordKind::SourceRevision)
        ));
        if let Some(revision) = pinned_revision
            && !self.known_revisions.contains(&(target, revision))
        {
            return Err(UNKNOWN_SOURCE_REVISION_REASON);
        }
        let revision = pinned_revision
            .or_else(|| self.graph.revisions.get(&target).copied())
            .ok_or(NOT_PRESENT_REASON)?;
        Ok(SourceResolution { target, revision })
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
            verdicts: std::collections::BTreeMap::new(),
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
    /// `Entity`, `Relation`, and first-class schema v7 `OracleVerdict` records
    /// contribute data this export renders; every other declared kind stays
    /// indexed by identity for retention and presence checks.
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
        if record.kind == mneme_core::RecordKind::OracleVerdict {
            self.verdicts
                .insert(record.record_id, typed_verdict(record));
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

    /// Every revision-pinned reference named by any relation or typed
    /// `oracle-verdict` record of this view.
    fn pins(&self) -> impl Iterator<Item = &mneme_core::Reference> {
        let relation_pins = self
            .relations
            .iter()
            .flat_map(|relation| [&relation.from, &relation.to]);
        let verdict_pins = self.verdicts.values().flat_map(|verdict| {
            std::iter::once(&verdict.hypothesis).chain(verdict.artifact_sources.iter())
        });
        relation_pins
            .chain(verdict_pins)
            .filter_map(Endpoint::typed)
            .filter(|reference| matches!(reference, mneme_core::Reference::Pinned { .. }))
    }

    /// Traverse legacy bridge relations and first-class schema v7
    /// `oracle-verdict` records in output sort order, constructing only the
    /// tuples `--limit` admits.
    fn export(
        &self,
        provenance: &Provenance,
        snapshot: &mneme_store::Snapshot,
        scope: &mneme_core::ScopeId,
        max_tuples: usize,
    ) -> Result<Export, crate::CliError> {
        let mut candidates =
            Vec::with_capacity(self.relations.len().saturating_add(self.verdicts.len()));
        for relation in &self.relations {
            if let Some(label) = bridge_label(&relation.relation_type) {
                candidates.push(Candidate::Legacy(relation, label));
            }
        }
        for verdict in self.verdicts.values() {
            candidates.push(Candidate::Typed(verdict));
        }
        candidates.sort_by_key(Candidate::sort_key);

        let mut detailed = Vec::with_capacity(candidates.len().min(max_tuples));
        let mut withheld = Vec::new();
        let mut withheld_count = 0_usize;
        let mut admitted = 0_usize;
        let mut closed: std::collections::BTreeMap<mneme_core::RecordId, Closure> =
            std::collections::BTreeMap::new();
        for candidate in &candidates {
            let detail = if admitted < max_tuples {
                BridgeDetail::Full
            } else {
                BridgeDetail::Summary
            };
            match self.evaluate_candidate(candidate, provenance, detail) {
                Ok(bridge) => {
                    admitted = admitted.saturating_add(1);
                    if bridge.label == "verified" || bridge.label == "falsified" {
                        closed.entry(bridge.hypothesis_id).or_insert(Closure {
                            bridge: bridge.bridge_record,
                            bridge_revision: bridge.bridge_revision,
                            verdict: bridge.verdict_id,
                            verdict_revision: bridge.verdict_revision,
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
                        withheld.push(self.withheld_candidate(candidate, reason));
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

    fn evaluate_candidate<'a>(
        &'a self,
        candidate: &Candidate<'a>,
        provenance: &Provenance,
        detail: BridgeDetail,
    ) -> Result<Bridge<'a>, &'static str> {
        match candidate {
            Candidate::Legacy(relation, label) => self.bridge(relation, label, provenance, detail),
            Candidate::Typed(verdict) => self.typed_bridge(verdict, provenance, detail),
        }
    }

    fn withheld_candidate(
        &self,
        candidate: &Candidate<'_>,
        reason: &'static str,
    ) -> serde_json::Value {
        match candidate {
            Candidate::Legacy(relation, _) => self.withheld(relation, reason),
            Candidate::Typed(verdict) => self.withheld_typed(verdict, reason),
        }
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

    fn withheld_typed(&self, verdict: &TypedVerdict, reason: &'static str) -> serde_json::Value {
        let mut item = serde_json::json!({
            "bridge": verdict.record.to_hex(),
            "verdict": verdict.record.to_hex(),
            "reason": reason,
        });
        if let Some(object) = item.as_object_mut()
            && let Some(hypothesis) = verdict.hypothesis.target()
            && self.present.contains(&hypothesis)
        {
            object.insert("hypothesis".to_owned(), hypothesis.to_hex().into());
        }
        item
    }

    /// Validate one first-class schema v7 `oracle-verdict` record against
    /// lifecycle status, hypothesis resolution, and authoritative retention
    /// eligibility.
    fn typed_bridge<'a>(
        &'a self,
        verdict: &'a TypedVerdict,
        provenance: &Provenance,
        detail: BridgeDetail,
    ) -> Result<Bridge<'a>, &'static str> {
        provenance.check_verdict_suppression(verdict.record, verdict.revision)?;
        let payload = verdict.payload.as_ref().map_err(|reason| *reason)?;
        active_verdict_status(payload.status)?;
        let hypothesis_id =
            self.resolve_bridge_endpoint(&verdict.hypothesis, BridgeSide::Hypothesis, provenance)?;
        let hypothesis = self
            .entities
            .get(&hypothesis_id)
            .filter(|entity| entity.entity_type == "hypothesis")
            .ok_or(BridgeSide::Hypothesis.missing_reason())?;
        let artifact_sources = match detail {
            BridgeDetail::Full => provenance.resolve_typed(verdict.record, verdict.revision)?,
            BridgeDetail::Summary => {
                provenance.check_typed_sources(verdict.record, verdict.revision)?;
                Vec::new()
            }
        };
        for endpoint in &verdict.artifact_sources {
            provenance.eligible_source(endpoint)?;
        }
        self.check_citation_binding(verdict.record, provenance)?;
        debug_assert!(mneme_core::is_valid_oracle_kind(&payload.oracle_kind));
        debug_assert!(mneme_core::is_valid_artifact_digest(
            &payload.artifact_digest
        ));
        Ok(Bridge {
            bridge_record: verdict.record,
            bridge_revision: verdict.revision,
            bridge_relation_type: payload.outcome.bridge_relation_type(),
            bridge_status: payload.status.symbol(),
            label: payload.outcome.symbol(),
            verdict_id: verdict.record,
            verdict_revision: verdict.revision,
            verdict_label: verdict.label.as_deref(),
            verdict_status: payload.status.symbol(),
            hypothesis_id,
            hypothesis,
            oracle_kind: payload.oracle_kind.as_str(),
            artifact_digest: payload.artifact_digest.as_str(),
            boundary_conditions: payload.boundary_conditions.as_deref().unwrap_or(""),
            receipt: payload.receipt.as_ref(),
            artifact_sources,
        })
    }

    /// Validate one legacy bridge relation against the `oracle_verdict`
    /// convention and authoritative retention eligibility.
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
        if !mneme_core::is_valid_oracle_kind(oracle_kind) {
            return Err("verdict oracle_kind has invalid syntax");
        }
        debug_assert!(mneme_core::is_valid_oracle_kind(oracle_kind));
        let artifact_digest = match verdict.properties.get("artifact_digest") {
            Some(Property::Text(value)) => value.as_str(),
            Some(Property::Other) => return Err("verdict artifact_digest is not text"),
            None => return Err("verdict has no artifact_digest"),
        };
        if !mneme_core::is_valid_artifact_digest(artifact_digest) {
            return Err(
                "verdict artifact_digest is not sha256:<64 lowercase hex> or blake3:<64 lowercase hex>",
            );
        }
        debug_assert!(mneme_core::is_valid_artifact_digest(artifact_digest));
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
            bridge_record: relation.record,
            bridge_revision: relation.revision,
            bridge_relation_type: relation.relation_type.as_str(),
            bridge_status: review_status(relation.status.as_deref()),
            label,
            verdict_id,
            verdict_revision: verdict.revision,
            verdict_label: Some(verdict.label.as_str()),
            verdict_status: review_status(
                verdict.properties.get("status").and_then(Property::text),
            ),
            hypothesis_id,
            hypothesis,
            oracle_kind,
            artifact_digest,
            boundary_conditions,
            receipt: None,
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
        citations.cite(bridge.bridge_record, bridge.bridge_revision);
        citations.cite(verdict_id, bridge.verdict_revision);
        let closure = closed.get(&hypothesis_id);
        let closed_by = Self::closure_json(closure, &mut citations);
        let hypothesis = self.reference(hypothesis_id, &mut citations);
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
        let mut verdict_json = serde_json::json!({
            "id": verdict_id.to_hex(),
            "revision": bridge.verdict_revision.to_hex(),
            "label": bridge.verdict_label,
            "oracle_kind": bridge.oracle_kind,
            "artifact_digest": bridge.artifact_digest,
            "outcome": bridge.label,
            "boundary_conditions": bridge.boundary_conditions,
            "status": bridge.verdict_status,
        });
        if let Some(receipt) = bridge.receipt
            && let Some(object) = verdict_json.as_object_mut()
        {
            object.insert("receipt".to_owned(), receipt_json(receipt));
        }
        serde_json::json!({
            "schema": EXPORT_SCHEMA,
            "scope": scope.to_string(),
            "workspace_revision": snapshot.revision.to_hex(),
            "eligibility_generation": snapshot.eligibility_generation,
            "label": bridge.label,
            "hypothesis": hypothesis,
            "bridge": {
                "id": bridge.bridge_record.to_hex(),
                "revision": bridge.bridge_revision.to_hex(),
                "relation_type": bridge.bridge_relation_type,
                "status": bridge.bridge_status,
            },
            "verdict": verdict_json,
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
                citations.cite(source.cited_record, source.cited_revision);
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

/// Require a schema v7 `oracle-verdict` lifecycle status to be active
/// (`proposed` or `accepted`), withholding inactive verdicts.
fn active_verdict_status(status: mneme_core::OracleVerdictStatus) -> Result<(), &'static str> {
    match status {
        mneme_core::OracleVerdictStatus::Proposed | mneme_core::OracleVerdictStatus::Accepted => {
            Ok(())
        }
        mneme_core::OracleVerdictStatus::Retracted => Err(VERDICT_RETRACTED_REASON),
        mneme_core::OracleVerdictStatus::Rejected => Err(VERDICT_REJECTED_REASON),
        mneme_core::OracleVerdictStatus::Superseded => Err(VERDICT_SUPERSEDED_REASON),
    }
}

fn typed_verdict(record: &mneme_core::RecordEnvelope) -> TypedVerdict {
    let hypothesis = record
        .payload
        .get("hypothesis")
        .map_or(Endpoint::Malformed, Endpoint::decode);
    let artifact_sources = record
        .payload
        .get("artifact-sources")
        .and_then(mneme_core::Value::as_set)
        .map(|items| items.iter().map(Endpoint::decode).collect())
        .unwrap_or_default();
    let payload = mneme_core::OracleVerdictPayload::from_envelope(record)
        .map_err(|_diagnostic| INVALID_TYPED_VERDICT_REASON);
    TypedVerdict {
        record: record.record_id,
        revision: record.revision_id,
        label: payload_text(record, "label"),
        hypothesis,
        artifact_sources,
        payload,
    }
}

fn receipt_json(receipt: &mneme_core::ReproducibilityReceipt) -> serde_json::Value {
    serde_json::json!({
        "subject_digest": receipt.subject_digest,
        "git_rev": receipt.git_rev,
        "flake_lock_digest": receipt.flake_lock_digest,
        "command_spec_digest": receipt.command_spec_digest,
        "seed_class": receipt.seed_class,
        "boundary_conditions": receipt.boundary_conditions,
        "outcome": receipt.outcome,
        "metrics_digest": receipt.metrics_digest,
    })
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

/// `--output` bytes prepared before the publication fence, not yet published.
///
/// Neither form ever names a staging entry, so nothing is unlinked or removed
/// on any path: an unpublished stage is either an unnamed inode the kernel
/// frees when its descriptor closes, or memory. Whatever the output directory
/// holds - including another writer's file under any name - is never touched.
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
enum StagedFile<'payload> {
    /// An unnamed `O_TMPFILE` inode in the destination directory, written and
    /// synced; published with one atomic no-clobber link of the held inode.
    Unnamed(std::fs::File),
    /// The bounded export held in memory where `O_TMPFILE` is unavailable
    /// (another platform, or a filesystem without it); published by creating
    /// the destination `O_CREAT|O_EXCL|O_NOFOLLOW` after the fence passes.
    Buffered(&'payload [u8]),
}

impl StagedFile<'_> {
    /// Publish without ever replacing, following, or removing a name.
    fn publish(self, destination: &std::path::Path) -> Result<(), crate::CliError> {
        match self {
            Self::Unnamed(file) => publish_unnamed(&file, destination),
            Self::Buffered(payload) => publish_buffered(payload, destination),
        }
    }
}

/// Take the publication fence, then publish `staged` while it is held.
///
/// A refused fence returns before `staged` reaches the output directory, so a
/// refusal creates nothing there and, like every other path, removes nothing.
fn publish_output(
    workspace: &mneme_store::Workspace,
    pinned: &mneme_store::Snapshot,
    staged: StagedFile<'_>,
    destination: &std::path::Path,
) -> Result<(), crate::CliError> {
    let guard = publication_guard(workspace, pinned)?;
    staged.publish(destination)?;
    drop(guard);
    Ok(())
}

/// Publish an unnamed stage with one atomic no-clobber hard link of the held
/// inode, then confirm the destination names that inode.
fn publish_unnamed(
    file: &std::fs::File,
    destination: &std::path::Path,
) -> Result<(), crate::CliError> {
    let failure = |error: std::io::Error| {
        crate::CliError::Message(format!("{}: {error}", destination.display()))
    };
    let failure_errno = |error: rustix::io::Errno| failure(std::io::Error::from(error));
    let held = rustix::fs::fstat(file).map_err(failure_errno)?;
    if !rustix::fs::FileType::from_raw_mode(held.st_mode).is_file() {
        return Err(crate::CliError::Message(format!(
            "{}: staged output is not a regular file",
            destination.display()
        )));
    }
    debug_assert!(rustix::fs::FileType::from_raw_mode(held.st_mode).is_file());
    match link_unnamed(file, destination) {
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

/// Publish buffered bytes into a destination this call creates.
///
/// `O_CREAT|O_EXCL|O_NOFOLLOW` creates the name atomically or refuses it: an
/// existing file or a symlink (dangling or not) is never opened, followed, or
/// truncated. The new `0600` file is this export's alone, yet a failed write or
/// sync still leaves it in place and reports it, because removing a name is a
/// second, separate step that could delete whatever another writer put there.
fn publish_buffered(payload: &[u8], destination: &std::path::Path) -> Result<(), crate::CliError> {
    let file = match rustix::fs::open(
        destination,
        rustix::fs::OFlags::CREATE
            | rustix::fs::OFlags::EXCL
            | rustix::fs::OFlags::WRONLY
            | rustix::fs::OFlags::NOFOLLOW
            | rustix::fs::OFlags::CLOEXEC,
        rustix::fs::Mode::from_raw_mode(0o600),
    ) {
        Ok(descriptor) => std::fs::File::from(descriptor),
        Err(rustix::io::Errno::EXIST) => return Err(already_exists(destination)),
        Err(error) => {
            return Err(crate::CliError::Message(format!(
                "{}: {error}",
                destination.display()
            )));
        }
    };
    // Created by this call: a fresh regular file whose mode the umask can only
    // narrow from `0600`.
    debug_assert!(rustix::fs::fstat(&file).is_ok_and(|created| {
        rustix::fs::FileType::from_raw_mode(created.st_mode).is_file()
            && created.st_mode & 0o077 == 0
    }));
    write_stage(&file, payload).map_err(|error| {
        crate::CliError::Message(format!(
            "{}: {error} (the incomplete output was left in place)",
            destination.display()
        ))
    })?;
    debug_assert!(
        file.metadata()
            .is_ok_and(|written| u64::try_from(payload.len()).ok() == Some(written.len()))
    );
    Ok(())
}

fn already_exists(destination: &std::path::Path) -> crate::CliError {
    crate::CliError::Message(format!("{}: output already exists", destination.display()))
}

/// Prepare `payload` for publication at `path` without naming anything.
///
/// Where an unnamed `O_TMPFILE` inode is available in the destination
/// directory the bytes are written and synced there; otherwise the bounded
/// export stays in memory. Nothing reaches the output directory here: the
/// caller publishes only after the eligibility fence passes.
fn stage_new_file<'payload>(
    path: &std::path::Path,
    payload: &'payload [u8],
) -> Result<StagedFile<'payload>, crate::CliError> {
    let Some(file) = open_unnamed(destination_directory(path)) else {
        return Ok(StagedFile::Buffered(payload));
    };
    write_stage(&file, payload)
        .map_err(|error| crate::CliError::Message(format!("{}: {error}", path.display())))?;
    Ok(StagedFile::Unnamed(file))
}

/// The directory an output path is staged and published in.
fn destination_directory(path: &std::path::Path) -> &std::path::Path {
    match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent,
        Some(_) | None => std::path::Path::new("."),
    }
}

fn write_stage(file: &std::fs::File, payload: &[u8]) -> std::io::Result<()> {
    use std::io::Write as _;
    let mut handle = file;
    handle.write_all(payload)?;
    file.sync_all()
}

/// Open an unnamed `O_TMPFILE` inode where the platform supports it.
///
/// `None` means the caller keeps the bounded export in memory and creates the
/// destination exclusively after the fence; the failure itself is not
/// reported because that publication produces the actionable error.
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

    /// Each entry name of a directory with its bytes (or symlink target).
    type DirectoryState = Vec<(std::ffi::OsString, Vec<u8>)>;

    /// Every entry of `directory` with its bytes (or symlink target), sorted.
    fn directory_state(
        directory: &std::path::Path,
    ) -> Result<DirectoryState, Box<dyn std::error::Error>> {
        let mut state = std::fs::read_dir(directory)?
            .map(|entry| -> Result<_, Box<dyn std::error::Error>> {
                let entry = entry?;
                let bytes = if entry.file_type()?.is_symlink() {
                    std::fs::read_link(entry.path())?
                        .into_os_string()
                        .into_encoded_bytes()
                } else {
                    std::fs::read(entry.path())?
                };
                Ok((entry.file_name(), bytes))
            })
            .collect::<Result<DirectoryState, _>>()?;
        state.sort();
        Ok(state)
    }

    /// The in-memory fallback publishes the exact JSONL bytes under the
    /// eligibility guard into one private file it created exclusively, and
    /// leaves nothing else in the output directory.
    #[test]
    fn buffered_fallback_publishes_exact_bytes_under_the_guard()
    -> Result<(), Box<dyn std::error::Error>> {
        let temp = tempfile::tempdir()?;
        let workspace = mneme_store::Workspace::create(temp.path(), workspace_config())?;
        let pinned = workspace.snapshot()?;
        let output = temp.path().join("out");
        std::fs::create_dir(&output)?;
        let path = output.join("verdicts.jsonl");
        let payload = b"{\"tuple\":1}\n{\"tuple\":2}\n";
        let staged = super::StagedFile::Buffered(payload);
        super::publish_output(&workspace, &pinned, staged, &path)
            .map_err(|error| error.to_string())?;
        assert_eq!(std::fs::read(&path)?, payload);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let mode = std::fs::metadata(&path)?.permissions().mode();
            assert_eq!(mode & 0o077, 0, "published output is not private: {mode:o}");
        }
        assert_eq!(
            directory_state(&output)?,
            [(std::ffi::OsString::from("verdicts.jsonl"), payload.to_vec())],
            "the fallback left something besides its output"
        );
        Ok(())
    }

    /// The fallback never opens an existing name: an existing file and a
    /// symlink are both refused with their bytes and the symlink's target
    /// untouched.
    #[cfg(unix)]
    #[test]
    fn buffered_fallback_refuses_an_existing_file_or_symlink()
    -> Result<(), Box<dyn std::error::Error>> {
        let temp = tempfile::tempdir()?;
        let output = temp.path().join("out");
        std::fs::create_dir(&output)?;
        let existing = output.join("existing.jsonl");
        std::fs::write(&existing, b"another writer\n")?;
        let target = temp.path().join("target.jsonl");
        std::fs::write(&target, b"symlink target\n")?;
        let link = output.join("link.jsonl");
        std::os::unix::fs::symlink(&target, &link)?;
        let dangling = output.join("dangling.jsonl");
        std::os::unix::fs::symlink(temp.path().join("absent.jsonl"), &dangling)?;
        let before = directory_state(&output)?;
        for destination in [&existing, &link, &dangling] {
            match super::StagedFile::Buffered(b"tuple\n").publish(destination) {
                Ok(()) => {
                    return Err(format!("{} was overwritten", destination.display()).into());
                }
                Err(error) => assert!(
                    error.to_string().contains("already exists"),
                    "unexpected publication error: {error}"
                ),
            }
        }
        assert_eq!(directory_state(&output)?, before);
        assert_eq!(std::fs::read(&target)?, b"symlink target\n");
        assert!(!temp.path().join("absent.jsonl").exists());
        Ok(())
    }

    /// A fallback refused at the eligibility guard (a barrier advanced the
    /// generation) creates no output and deletes nothing already present.
    #[test]
    fn buffered_fallback_refused_by_a_barrier_creates_and_deletes_nothing()
    -> Result<(), Box<dyn std::error::Error>> {
        let temp = tempfile::tempdir()?;
        let mut workspace = mneme_store::Workspace::create(temp.path(), workspace_config())?;
        let pinned = workspace.snapshot()?;
        let output = temp.path().join("out");
        std::fs::create_dir(&output)?;
        std::fs::write(output.join("another-writer.jsonl"), b"keep\n")?;
        std::fs::create_dir(output.join("another-writer.d"))?;
        let before = std::fs::read_dir(&output)?
            .map(|entry| entry.map(|entry| entry.file_name()))
            .collect::<Result<std::collections::BTreeSet<_>, _>>()?;
        let path = output.join("verdicts.jsonl");
        workspace.advance_eligibility_barrier()?;
        let staged = super::StagedFile::Buffered(b"tuple\n");
        match super::publish_output(&workspace, &pinned, staged, &path) {
            Ok(()) => return Err("a moved generation must refuse publication".into()),
            Err(error) => assert!(
                error.to_string().contains("generation"),
                "unexpected fence error: {error}"
            ),
        }
        assert!(!path.exists(), "a refused fence published output");
        let after = std::fs::read_dir(&output)?
            .map(|entry| entry.map(|entry| entry.file_name()))
            .collect::<Result<std::collections::BTreeSet<_>, _>>()?;
        assert_eq!(
            after, before,
            "a refused fence changed the output directory"
        );
        assert_eq!(
            std::fs::read(output.join("another-writer.jsonl"))?,
            b"keep\n"
        );
        assert!(output.join("another-writer.d").is_dir());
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

    fn draft_to_envelope(draft: mneme_store::RecordDraft) -> mneme_core::RecordEnvelope {
        mneme_core::RecordEnvelope {
            schema_version: draft.schema_version,
            kind: draft.kind,
            record_id: draft.record_id,
            revision_id: draft.revision_id,
            predecessor: draft.predecessor,
            scope: draft.scope,
            recorded: mneme_core::RecordedTime::new(mneme_core::Timestamp::from_nanos(1), 1),
            payload: draft.payload,
        }
    }

    /// Schema v7 `oracle-verdict` records export directly with embedded pinned
    /// `artifact-sources` and optional `ReproducibilityReceipt`, and withhold
    /// when retracted, suppressed, or pinning an unknown source revision.
    #[test]
    fn typed_v7_oracle_verdict_exports_and_respects_retraction_and_pins()
    -> Result<(), Box<dyn std::error::Error>> {
        let scope = scope()?;
        let hypothesis = mneme_core::RecordId::from_bytes([0x81; 16]);
        let source = mneme_core::RecordId::from_bytes([0x82; 16]);
        let known_src_rev = mneme_core::RevisionId::from_bytes([0x83; 16]);
        let unknown_src_rev = mneme_core::RevisionId::from_bytes([0x84; 16]);
        let verdict_id = mneme_core::RecordId::from_bytes([0x85; 16]);
        let verdict_rev1 = mneme_core::RevisionId::from_bytes([0x86; 16]);
        let verdict_rev2 = mneme_core::RevisionId::from_bytes([0x87; 16]);
        let bad_pin_verdict = mneme_core::RecordId::from_bytes([0x88; 16]);
        let bad_pin_rev = mneme_core::RevisionId::from_bytes([0x89; 16]);
        let digest = mneme_core::format_artifact_digest(
            mneme_core::ContentDigest::of_source_bytes(b"typed-v7-artifact"),
        );
        let receipt = mneme_core::ReproducibilityReceipt {
            subject_digest: digest.clone(),
            git_rev: "96f0815".to_owned(),
            flake_lock_digest: format!("blake3:{}", "bb".repeat(32)),
            command_spec_digest: format!("blake3:{}", "cc".repeat(32)),
            seed_class: "deterministic".to_owned(),
            boundary_conditions: vec!["no-std".to_owned()],
            outcome: "verified".to_owned(),
            metrics_digest: format!("blake3:{}", "dd".repeat(32)),
        };

        let accepted_env = draft_to_envelope(mneme_memory::build_oracle_verdict(
            mneme_memory::OracleVerdictOptions {
                record_id: verdict_id,
                revision_id: verdict_rev1,
                scope: &scope,
                oracle_kind: "just-proofs",
                artifact_digest: &digest,
                outcome: mneme_core::OracleVerdictOutcome::Verified,
                hypothesis: mneme_core::Reference::local(
                    hypothesis,
                    mneme_core::RecordKind::Entity,
                ),
                boundary_conditions: Some("no-std"),
                artifact_sources: vec![mneme_core::Reference::pinned(
                    source,
                    known_src_rev,
                    mneme_core::RecordKind::SourceRevision,
                )],
                receipt: Some(receipt),
                status: mneme_core::OracleVerdictStatus::Accepted,
            },
        ));
        let bad_pin_env = draft_to_envelope(mneme_memory::build_oracle_verdict(
            mneme_memory::OracleVerdictOptions {
                record_id: bad_pin_verdict,
                revision_id: bad_pin_rev,
                scope: &scope,
                oracle_kind: "just-proofs",
                artifact_digest: &digest,
                outcome: mneme_core::OracleVerdictOutcome::Falsified,
                hypothesis: mneme_core::Reference::local(
                    hypothesis,
                    mneme_core::RecordKind::Entity,
                ),
                boundary_conditions: None,
                artifact_sources: vec![mneme_core::Reference::pinned(
                    source,
                    unknown_src_rev,
                    mneme_core::RecordKind::SourceRevision,
                )],
                receipt: None,
                status: mneme_core::OracleVerdictStatus::Proposed,
            },
        ));

        let mut index = mneme_core::SnapshotIndex::new();
        assert!(index.insert(
            source,
            mneme_core::RecordKind::SourceRevision,
            known_src_rev
        ));
        let live_snapshot = snapshot(
            vec![
                record(
                    mneme_core::RecordKind::Entity,
                    0x81,
                    &scope,
                    entity_payload("hypothesis", "Typed v7 hypothesis".to_owned()),
                ),
                record(
                    mneme_core::RecordKind::SourceRevision,
                    0x82,
                    &scope,
                    mneme_core::Payload::new([]),
                ),
                accepted_env.clone(),
                bad_pin_env,
            ],
            index.clone(),
        );
        let graph = super::Graph::new(&live_snapshot, &scope, None);
        let provenance = super::Provenance::new(&live_snapshot, &graph, &scope, Vec::new());
        let export = graph
            .export(&provenance, &live_snapshot, &scope, 10)
            .map_err(|error| error.to_string())?;
        assert_eq!(export.lines.len(), 1);
        assert_eq!(export.withheld_count, 1);
        assert_eq!(export.withheld[0]["bridge"], bad_pin_verdict.to_hex());
        assert_eq!(
            export.withheld[0]["reason"],
            super::UNKNOWN_SOURCE_REVISION_REASON
        );
        let tuple: serde_json::Value = serde_json::from_str(&export.lines[0])?;
        assert_eq!(tuple["label"], "verified");
        assert_eq!(tuple["verdict"]["id"], verdict_id.to_hex());
        assert_eq!(tuple["verdict"]["status"], "accepted");
        assert_eq!(tuple["verdict"]["receipt"]["git_rev"], "96f0815");
        assert_eq!(
            tuple["provenance"]["artifact_sources"],
            serde_json::json!([source.to_hex()])
        );

        // Retracting via replacement revision withholds even historical exports.
        let retracted_env = draft_to_envelope(mneme_memory::build_oracle_verdict_revision(
            &accepted_env,
            verdict_rev2,
            mneme_core::OracleVerdictStatus::Retracted,
        )?);
        let retracted_snapshot = snapshot(
            vec![
                record(
                    mneme_core::RecordKind::Entity,
                    0x81,
                    &scope,
                    entity_payload("hypothesis", "Typed v7 hypothesis".to_owned()),
                ),
                record(
                    mneme_core::RecordKind::SourceRevision,
                    0x82,
                    &scope,
                    mneme_core::Payload::new([]),
                ),
                retracted_env,
            ],
            index,
        );
        let auth_provenance =
            super::Provenance::new(&retracted_snapshot, &graph, &scope, Vec::new());
        let hist_export = graph
            .export(&auth_provenance, &live_snapshot, &scope, 10)
            .map_err(|error| error.to_string())?;
        assert!(hist_export.lines.is_empty());
        assert_eq!(hist_export.withheld_count, 2);
        assert_eq!(hist_export.withheld[0]["bridge"], verdict_id.to_hex());
        assert_eq!(
            hist_export.withheld[0]["reason"],
            super::VERDICT_RETRACTED_REASON
        );
        Ok(())
    }
}
