//! Read-only JSONL export of labeled `(hypothesis, bridge, verdict)` tuples
//! (`mneme memory export-oracle-verdicts`, schema `mneme.oracle-verdict-export.v1`).
//!
//! The export reads one scope of one committed snapshot pinned to the
//! workspace's eligibility generation. Retention eligibility is decided from
//! authoritative provenance, not from the historical content filter: every
//! `artifact_source` edge visible in the pinned revision *or* in the current
//! workspace state must resolve to a present, in-scope `source-revision` record
//! that the retention/suppression ledger has not touched. `--revision` and
//! `--as-of` therefore only select which bridges and records are rendered; they
//! can never hide a citation that a later revision added, so a forget still
//! withholds a label exported from before its citation existed.
//!
//! The pinned snapshot API has no scope parameter (and no scope-constrained
//! revision read exists in the pinned store), so the store loads the whole
//! committed record set; this module drops every record outside the requested
//! scope before validating anything. Nothing out of scope is retained by
//! [`Graph`] or [`Provenance`], and withheld diagnostics name only records
//! present in the requested view.
//!
//! Between the pinned reads and publication the exporter holds the workspace
//! handle, builds the output privately, and rechecks the eligibility generation
//! (and current revision) immediately before publishing. `--output` is staged
//! in a temporary file in the destination directory *before* that fence and
//! published afterwards with one atomic no-clobber hard link; stdout receives
//! no bytes before the fence passes. A bridge is one `verifies`, `falsifies` or `inconclusive_for`
//! relation from an `oracle_verdict` entity to a `hypothesis` entity (see
//! `docs/oracle-verdicts.md`). A verdict that fails the convention, or whose
//! cited `artifact_source` cannot be resolved to an eligible source record, is
//! withheld and reported, never exported.

use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, BTreeSet};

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
const BRIDGE_TYPES: [(&str, &str); 3] = [
    ("verifies", "verified"),
    ("falsifies", "falsified"),
    ("inconclusive_for", "inconclusive"),
];

/// CLI options for `mneme memory export-oracle-verdicts`.
#[derive(clap::Args)]
pub(crate) struct OracleExportArgs {
    root: std::path::PathBuf,
    /// The one scope to export, as class:local; other scopes are never read.
    #[arg(long)]
    scope: String,
    /// New JSONL file to write; an existing file is refused. Omitted writes
    /// the tuples to stdout and the summary to stderr.
    #[arg(long)]
    output: Option<std::path::PathBuf>,
    /// Most tuples to export, in sorted order.
    #[arg(long, default_value_t = DEFAULT_LIMIT)]
    limit: usize,
    /// Workspace revision to pin; defaults to the current head.
    #[arg(long)]
    revision: Option<String>,
    /// Only consider records recorded at or before this RFC 3339 instant.
    #[arg(long)]
    as_of: Option<String>,
}

/// Execute one export.
pub(crate) fn run(args: OracleExportArgs) -> Result<std::process::ExitCode, crate::CliError> {
    if args.limit == 0 || args.limit > MAX_LIMIT {
        return Err(crate::CliError::Message(format!(
            "--limit must be between 1 and {MAX_LIMIT}"
        )));
    }
    let scope = crate::parse_scope_id(&args.scope)?;
    let as_of = args
        .as_of
        .as_deref()
        .map(|text| {
            mneme_core::Timestamp::parse(text)
                .map_err(|message| crate::CliError::Message(format!("--as-of: {message}")))
        })
        .transpose()?;
    let workspace = mneme_store::Workspace::open_read_only(&args.root, crate::workspace_config())
        .map_err(store_error)?;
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
    let provenance = Provenance::new(&authoritative, &scope, suppressions);
    let graph = Graph::new(&historical, &scope, as_of);
    let export = graph.export(&provenance, &historical, &scope, args.limit)?;
    let summary = summary_json(&historical, &scope, &export, &args, export.lines.len());
    let text = rendered_lines(&export.lines);

    // Publication fence: private preparation happens before it, and only the
    // atomic no-clobber link follows it, so little work remains once the
    // authoritative state has been rechecked.
    if let Some(path) = args.output.as_ref() {
        let staged = stage_new_file(path, text.as_bytes())?;
        check_publication(&workspace, &authoritative)?;
        staged.publish(path)?;
        crate::print_json(&summary)?;
    } else {
        check_publication(&workspace, &authoritative)?;
        crate::write_stdout(&text)?;
        eprintln!("{summary}");
    }
    Ok(std::process::ExitCode::SUCCESS)
}

fn store_error(error: mneme_store::Failure) -> crate::CliError {
    crate::CliError::Message(error.to_string())
}

/// Refuse publication when retention or the authoritative revision moved.
fn check_publication(
    workspace: &mneme_store::Workspace,
    pinned: &mneme_store::Snapshot,
) -> Result<(), crate::CliError> {
    workspace.recheck(pinned).map_err(store_error)?;
    let current = workspace.current_revision().map_err(store_error)?;
    if current != pinned.revision {
        return Err(crate::CliError::Message(format!(
            "workspace revision moved during export ({} -> {}); retry",
            pinned.revision.to_hex(),
            current.to_hex()
        )));
    }
    Ok(())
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
    properties: BTreeMap<String, Property>,
}

/// One binary relation of the exported scope.
struct Relation {
    record: mneme_core::RecordId,
    revision: mneme_core::RevisionId,
    relation_type: String,
    from: mneme_core::RecordId,
    to: mneme_core::RecordId,
    status: Option<String>,
}

/// The scope's entities and relations, indexed for the convention walk.
struct Graph {
    entities: BTreeMap<mneme_core::RecordId, Entity>,
    relations: Vec<Relation>,
    /// Every record of the scope present in the pinned snapshot.
    present: BTreeSet<mneme_core::RecordId>,
    /// The record kind of every record present in the requested view.
    kinds: BTreeMap<mneme_core::RecordId, mneme_core::RecordKind>,
    /// Edge indexes by `(from, relation-type)` and `(to, relation-type)`.
    from_edges: BTreeMap<mneme_core::RecordId, BTreeMap<String, Vec<usize>>>,
    to_edges: BTreeMap<mneme_core::RecordId, BTreeMap<String, Vec<usize>>>,
}

/// Authoritative provenance and retention state, independent of `--revision`
/// and `--as-of`, restricted to the requested scope.
struct Provenance {
    graph: Graph,
    suppressed: BTreeMap<mneme_core::RecordId, mneme_store::SuppressionMode>,
}

/// One authoritative `artifact_source` edge of a verdict.
struct ArtifactSource {
    target: mneme_core::RecordId,
    edge: mneme_core::RecordId,
    revision: mneme_core::RevisionId,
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
struct Citations(BTreeMap<mneme_core::RecordId, mneme_core::RevisionId>);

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
    verdict: &'a Entity,
    hypothesis: &'a Entity,
    oracle_kind: &'a str,
    artifact_digest: &'a str,
    boundary_conditions: &'a str,
    artifact_sources: Vec<ArtifactSource>,
}

/// A typed `properties` entry; only strings and symbols are text.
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
        scope: &mneme_core::ScopeId,
        suppressions: Vec<mneme_store::RetentionSuppression>,
    ) -> Self {
        let mut suppressed = BTreeMap::new();
        for suppression in suppressions {
            match suppressed.entry(suppression.target) {
                Entry::Vacant(slot) => {
                    slot.insert(suppression.mode);
                }
                Entry::Occupied(mut slot) => {
                    // Forgotten outranks withdrawn when both target one record.
                    if suppression.mode == mneme_store::SuppressionMode::Forgotten {
                        slot.insert(suppression.mode);
                    }
                }
            }
        }
        Self {
            graph: Graph::new(snapshot, scope, None),
            suppressed,
        }
    }

    /// Resolve a verdict's authoritative `artifact_source` edges.
    fn resolve(&self, verdict: mneme_core::RecordId) -> Result<Vec<ArtifactSource>, &'static str> {
        match self.suppression(verdict) {
            None => {}
            Some(mneme_store::SuppressionMode::Forgotten) => {
                return Err("verdict was forgotten by retention");
            }
            Some(mneme_store::SuppressionMode::Withdrawn) => {
                return Err("verdict was withdrawn by retention");
            }
        }
        if self
            .graph
            .entities
            .get(&verdict)
            .filter(|entity| entity.entity_type == "oracle_verdict")
            .is_none()
        {
            return Err(UNRESOLVED_PROVENANCE_REASON);
        }
        let mut sources = Vec::new();
        let mut seen = BTreeSet::new();
        for edge in self.graph.relations_from(verdict, ARTIFACT_SOURCE) {
            self.check_edge_suppression(edge.record)?;
            self.eligible_source(edge.to)?;
            if seen.insert(edge.to) {
                sources.push(ArtifactSource {
                    target: edge.to,
                    edge: edge.record,
                    revision: edge.revision,
                });
            }
        }
        Ok(sources)
    }

    /// Require one cited target to be a present, in-scope source revision.
    fn eligible_source(&self, target: mneme_core::RecordId) -> Result<(), &'static str> {
        match self.suppression(target) {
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

    fn check_edge_suppression(&self, record: mneme_core::RecordId) -> Result<(), &'static str> {
        match self.suppression(record) {
            None => Ok(()),
            Some(mneme_store::SuppressionMode::Forgotten) => {
                Err("verdict artifact source relation was forgotten by retention")
            }
            Some(mneme_store::SuppressionMode::Withdrawn) => {
                Err("verdict artifact source relation was withdrawn by retention")
            }
        }
    }

    fn suppression(&self, record: mneme_core::RecordId) -> Option<mneme_store::SuppressionMode> {
        self.suppressed.get(&record).copied()
    }
}

impl Graph {
    fn new(
        snapshot: &mneme_store::Snapshot,
        scope: &mneme_core::ScopeId,
        as_of: Option<mneme_core::Timestamp>,
    ) -> Self {
        let mut graph = Self {
            entities: BTreeMap::new(),
            relations: Vec::new(),
            present: BTreeSet::new(),
            kinds: BTreeMap::new(),
            from_edges: BTreeMap::new(),
            to_edges: BTreeMap::new(),
        };
        let visible = snapshot.records.iter().filter(|record| {
            &record.scope == scope && as_of.is_none_or(|limit| record.recorded.at() <= limit)
        });
        for record in visible {
            graph.present.insert(record.record_id);
            graph.kinds.insert(record.record_id, record.kind);
            match record.kind {
                mneme_core::RecordKind::Entity => {
                    graph.entities.insert(record.record_id, entity(record));
                }
                mneme_core::RecordKind::Relation => {
                    if let Some(relation) = relation(record) {
                        graph.relations.push(relation);
                    }
                }
                _ => {}
            }
        }
        graph.relations.sort_by_key(|relation| relation.record);
        for (index, relation) in graph.relations.iter().enumerate() {
            graph
                .from_edges
                .entry(relation.from)
                .or_default()
                .entry(relation.relation_type.clone())
                .or_default()
                .push(index);
            graph
                .to_edges
                .entry(relation.to)
                .or_default()
                .entry(relation.relation_type.clone())
                .or_default()
                .push(index);
        }
        graph
    }

    /// Traverse bridge relations in output sort order, constructing only the
    /// tuples `--limit` admits.
    fn export(
        &self,
        provenance: &Provenance,
        snapshot: &mneme_store::Snapshot,
        scope: &mneme_core::ScopeId,
        limit: usize,
    ) -> Result<Export, crate::CliError> {
        let mut bridges = self
            .relations
            .iter()
            .filter(|relation| bridge_label(&relation.relation_type).is_some())
            .collect::<Vec<_>>();
        bridges.sort_by_key(|relation| (relation.to, relation.from, relation.record));

        let mut admitted = Vec::new();
        let mut withheld = Vec::new();
        let mut withheld_count = 0_usize;
        let mut closed = BTreeSet::new();
        for relation in bridges {
            let Some(label) = bridge_label(&relation.relation_type) else {
                continue;
            };
            match self.bridge(relation, label, provenance) {
                Ok(bridge) => {
                    if label == "verified" || label == "falsified" {
                        closed.insert(bridge.relation.to);
                    }
                    admitted.push(bridge);
                }
                Err(reason) => {
                    withheld_count = withheld_count.saturating_add(1);
                    if withheld.len() < MAX_WITHHELD_DETAILS {
                        withheld.push(self.withheld(relation, reason));
                    }
                }
            }
        }

        let admitted_count = admitted.len();
        let mut lines = Vec::with_capacity(admitted_count.min(limit));
        for bridge in admitted.iter().take(limit) {
            let tuple = self.tuple(bridge, &closed, snapshot, scope);
            lines.push(
                serde_json::to_string(&tuple)
                    .map_err(|error| crate::CliError::Message(format!("encode tuple: {error}")))?,
            );
        }
        Ok(Export {
            lines,
            admitted: admitted_count,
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
            if self.present.contains(&relation.from) {
                object.insert("verdict".to_owned(), relation.from.to_hex().into());
            }
            if self.present.contains(&relation.to) {
                object.insert("hypothesis".to_owned(), relation.to.to_hex().into());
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
    ) -> Result<Bridge<'a>, &'static str> {
        let verdict = self
            .entities
            .get(&relation.from)
            .filter(|entity| entity.entity_type == "oracle_verdict")
            .ok_or("bridge does not start at a present oracle_verdict entity")?;
        let hypothesis = self
            .entities
            .get(&relation.to)
            .filter(|entity| entity.entity_type == "hypothesis")
            .ok_or("bridge does not end at a present hypothesis entity")?;
        let oracle_kind = match verdict.properties.get("oracle_kind") {
            Some(Property::Text(value)) => value.as_str(),
            Some(Property::Other) => return Err("verdict oracle_kind is not text"),
            None => return Err("verdict has no oracle_kind"),
        };
        if !valid_oracle_kind(oracle_kind) {
            return Err("verdict oracle_kind has invalid syntax");
        }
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
        let artifact_sources = provenance.resolve(relation.from)?;
        // A citation visible in the historical view is equally binding: it may
        // not name a target the authoritative state cannot resolve.
        for edge in self.relations_from(relation.from, ARTIFACT_SOURCE) {
            provenance.check_edge_suppression(edge.record)?;
            provenance.eligible_source(edge.to)?;
        }
        Ok(Bridge {
            relation,
            label,
            verdict,
            hypothesis,
            oracle_kind,
            artifact_digest,
            boundary_conditions,
            artifact_sources,
        })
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
            .filter(|edge| self.present.contains(&edge.from) && self.present.contains(&edge.to))
            .map(|edge| edge.to)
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
            .filter(|edge| self.present.contains(&edge.from) && self.present.contains(&edge.to))
            .map(|edge| edge.from)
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
            if edge.to == to {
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
        closed: &BTreeSet<mneme_core::RecordId>,
        snapshot: &mneme_store::Snapshot,
        scope: &mneme_core::ScopeId,
    ) -> serde_json::Value {
        let mut citations = Citations::default();
        let hypothesis_id = bridge.relation.to;
        let verdict_id = bridge.relation.from;
        citations.cite(bridge.relation.record, bridge.relation.revision);
        let hypothesis = self.reference(hypothesis_id, &mut citations);
        let verdict_ref = self.reference(verdict_id, &mut citations);
        let boundary = self.linked(verdict_id, "boundary_condition", &mut citations);
        let causal = self.causal_skeleton(hypothesis_id, &mut citations);
        let retested = self.targets(hypothesis_id, "retested_with");
        let retested_json = retested
            .iter()
            .map(|id| {
                self.cite_edges(&mut citations, "retested_with", hypothesis_id, *id);
                self.reference(*id, &mut citations)
            })
            .collect::<Vec<_>>();
        let (denied, mitigates, candidates) =
            self.blockers(hypothesis_id, &retested, &mut citations);
        let artifact_sources = bridge
            .artifact_sources
            .iter()
            .map(|source| {
                citations.cite(source.edge, source.revision);
                source.target.to_hex()
            })
            .collect::<Vec<_>>();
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
                "open_hypothesis": !closed.contains(&hypothesis_id),
                "unblocked_retest_candidate": candidates,
            },
            "provenance": provenance,
        })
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
        let mut denied = Vec::new();
        let mut mitigates = Vec::new();
        let mut candidates = Vec::new();
        for blocker in self.targets(hypothesis, "denied_because") {
            self.cite_edges(citations, "denied_because", hypothesis, blocker);
            let blocker_ref = self.reference(blocker, citations);
            denied.push(blocker_ref.clone());
            for unblocker in self.sources(blocker, "mitigates") {
                self.cite_edges(citations, "mitigates", unblocker, blocker);
                let unblocker_ref = self.reference(unblocker, citations);
                if !retested.contains(&unblocker) {
                    candidates.push(serde_json::json!({
                        "blocker": blocker_ref, "unblocker": unblocker_ref,
                    }));
                }
                mitigates.push(serde_json::json!({
                    "unblocker": unblocker_ref, "blocker": blocker_ref,
                }));
            }
        }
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
    Some(Relation {
        record: record.record_id,
        revision: record.revision_id,
        relation_type: payload_text(record, "relation-type")?,
        from: local_ref(record.payload.get("from")?)?,
        to: local_ref(record.payload.get("to")?)?,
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
fn properties(record: &mneme_core::RecordEnvelope) -> BTreeMap<String, Property> {
    let Some(entries) = record
        .payload
        .get("properties")
        .and_then(mneme_core::Value::as_dictionary)
    else {
        return BTreeMap::new();
    };
    entries
        .iter()
        .filter_map(|(key, value)| {
            let key = value_text(key)?;
            let property = match value_text(value) {
                Some(text) => Property::Text(text),
                None => Property::Other,
            };
            Some((key, property))
        })
        .collect()
}

/// The record identity of a `<local-ref <record-id "…"> kind>` endpoint.
fn local_ref(value: &mneme_core::Value) -> Option<mneme_core::RecordId> {
    let outer = value.as_record()?;
    if outer.label().as_symbol()?.as_str() != "local-ref" {
        return None;
    }
    let id = outer.fields().first()?.as_record()?;
    if id.label().as_symbol()?.as_str() != "record-id" {
        return None;
    }
    mneme_core::RecordId::from_hex(id.fields().first()?.as_string()?).ok()
}

/// Bytes staged privately beside their destination, not yet visible.
///
/// Dropping the stage removes the temporary file, so a refused fence or a
/// failed publication leaves no partial output behind.
struct StagedFile {
    temporary: std::path::PathBuf,
}

impl StagedFile {
    /// Publish with one atomic no-clobber hard link.
    fn publish(self, destination: &std::path::Path) -> Result<(), crate::CliError> {
        let failure = |error: std::io::Error| {
            crate::CliError::Message(format!("{}: {error}", destination.display()))
        };
        match std::fs::hard_link(&self.temporary, destination) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                Err(crate::CliError::Message(format!(
                    "{}: output already exists",
                    destination.display()
                )))
            }
            Err(error) => Err(failure(error)),
        }
    }
}

impl Drop for StagedFile {
    fn drop(&mut self) {
        let _cleanup = std::fs::remove_file(&self.temporary);
    }
}

/// Write `payload` to a temporary file in `path`'s directory and sync it.
///
/// Nothing is linked into place here: the caller publishes only after the
/// eligibility fence passes.
fn stage_new_file(path: &std::path::Path, payload: &[u8]) -> Result<StagedFile, crate::CliError> {
    use std::io::Write as _;
    let failure =
        |error: std::io::Error| crate::CliError::Message(format!("{}: {error}", path.display()));
    let directory = match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent,
        _ => std::path::Path::new("."),
    };
    let name = path
        .file_name()
        .ok_or_else(|| crate::CliError::Message(format!("{}: not a file path", path.display())))?
        .to_string_lossy();
    let mut opened = None;
    for attempt in 0_u32..100_u32 {
        let candidate = directory.join(format!(".{name}.{}.{attempt}.tmp", std::process::id()));
        match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&candidate)
        {
            Ok(file) => {
                opened = Some((candidate, file));
                break;
            }
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(failure(error)),
        }
    }
    let (temporary, mut file) = opened.ok_or_else(|| {
        crate::CliError::Message(format!(
            "{}: could not stage a temporary file",
            path.display()
        ))
    })?;
    let staged = StagedFile { temporary };
    file.write_all(payload)
        .and_then(|()| file.sync_all())
        .map_err(failure)?;
    Ok(staged)
}

#[cfg(test)]
mod tests {
    use super::{check_publication, stage_new_file};

    fn workspace_config() -> mneme_store::WorkspaceConfig {
        mneme_store::WorkspaceConfig::new(
            Box::new(mneme_store::SystemClock),
            Box::new(mneme_store::NoFaults),
        )
    }

    #[test]
    fn publication_fence_refuses_an_advanced_generation() -> Result<(), Box<dyn std::error::Error>>
    {
        let temp = tempfile::tempdir()?;
        let mut workspace = mneme_store::Workspace::create(temp.path(), workspace_config())?;
        let pinned = workspace.snapshot()?;
        check_publication(&workspace, &pinned).map_err(|error| error.to_string())?;
        workspace.advance_eligibility_barrier()?;
        match check_publication(&workspace, &pinned) {
            Ok(()) => Err("a moved eligibility generation must refuse publication".into()),
            Err(error) => {
                assert!(
                    error.to_string().contains("generation"),
                    "unexpected fence error: {error}"
                );
                Ok(())
            }
        }
    }

    #[test]
    fn refused_fence_leaves_no_staged_output() -> Result<(), Box<dyn std::error::Error>> {
        let temp = tempfile::tempdir()?;
        let mut workspace = mneme_store::Workspace::create(temp.path(), workspace_config())?;
        let pinned = workspace.snapshot()?;
        let output_dir = temp.path().join("out");
        std::fs::create_dir(&output_dir)?;
        let path = output_dir.join("verdicts.jsonl");
        let staged = stage_new_file(&path, b"tuples\n").map_err(|error| error.to_string())?;
        workspace.advance_eligibility_barrier()?;
        match check_publication(&workspace, &pinned) {
            Ok(()) => return Err("a moved generation must refuse publication".into()),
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
        let first = stage_new_file(&path, b"first\n").map_err(|error| error.to_string())?;
        first.publish(&path).map_err(|error| error.to_string())?;
        assert_eq!(std::fs::read(&path)?, b"first\n");
        let second = stage_new_file(&path, b"second\n").map_err(|error| error.to_string())?;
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
}
