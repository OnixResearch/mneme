//! Read-only JSONL export of labeled `(hypothesis, bridge, verdict)` tuples
//! (`mneme memory export-oracle-verdicts`, schema `mneme.oracle-verdict-export.v1`).
//!
//! The export reads one scope of one committed snapshot pinned to the
//! workspace's eligibility generation, so a forget that lands mid-read refuses
//! the export instead of mixing generations, and nothing suppressed by a
//! retention barrier is ever visible to it. A bridge is one `verifies`,
//! `falsifies` or `inconclusive_for` relation from an `oracle_verdict` entity
//! to a `hypothesis` entity (see `docs/oracle-verdicts.md`). A verdict that
//! fails the convention, or whose cited `artifact_source` record is no longer
//! present (forgotten or erased), is withheld and reported, never exported.

pub(crate) const EXPORT_SCHEMA: &str = "mneme.oracle-verdict-export.v1";
const DEFAULT_LIMIT: usize = 10_000;
const MAX_LIMIT: usize = 100_000;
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
    let snapshot = pinned_snapshot(&args.root, args.revision.as_deref())?;
    let graph = Graph::new(&snapshot, &scope, as_of);
    let export = graph.export(&snapshot, &scope);
    let lines = export
        .tuples
        .iter()
        .take(args.limit)
        .map(serde_json::to_string)
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| crate::CliError::Message(format!("encode tuple: {error}")))?;
    let summary = summary_json(&snapshot, &scope, &export, &args, lines.len());
    match &args.output {
        Some(path) => {
            write_new_file(path, &lines)?;
            crate::print_json(&summary)?;
        }
        None => {
            let mut text = lines.join("\n");
            if !text.is_empty() {
                text.push('\n');
            }
            crate::write_stdout(&text)?;
            eprintln!("{summary}");
        }
    }
    Ok(std::process::ExitCode::SUCCESS)
}

/// One committed snapshot pinned to the generation observed before reading.
fn pinned_snapshot(
    root: &std::path::Path,
    revision: Option<&str>,
) -> Result<mneme_store::Snapshot, crate::CliError> {
    let workspace = mneme_store::Workspace::open_read_only(root, crate::workspace_config())
        .map_err(store_error)?;
    let generation = workspace.eligibility_generation().map_err(store_error)?;
    let revision = match revision {
        Some(text) => mneme_core::WorkspaceRevisionId::from_hex(text).map_err(|message| {
            crate::CliError::Message(format!("--revision {text:?}: {message}"))
        })?,
        None => workspace.current_revision().map_err(store_error)?,
    };
    workspace
        .snapshot_at(revision, Some(generation))
        .map_err(store_error)
}

fn store_error(error: mneme_store::Failure) -> crate::CliError {
    crate::CliError::Message(error.to_string())
}

fn write_new_file(path: &std::path::Path, lines: &[String]) -> Result<(), crate::CliError> {
    use std::io::Write as _;
    let failure =
        |error: std::io::Error| crate::CliError::Message(format!("{}: {error}", path.display()));
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(failure)?;
    for line in lines {
        file.write_all(line.as_bytes()).map_err(failure)?;
        file.write_all(b"\n").map_err(failure)?;
    }
    file.sync_all().map_err(failure)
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
        "truncated": export.tuples.len() > exported,
        "withheld": export.withheld,
    })
}

/// One entity of the exported scope.
struct Entity {
    revision: mneme_core::RevisionId,
    entity_type: String,
    label: String,
    properties: std::collections::BTreeMap<String, String>,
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
    entities: std::collections::BTreeMap<mneme_core::RecordId, Entity>,
    relations: Vec<Relation>,
    /// Every record of the scope present in the pinned snapshot.
    present: std::collections::BTreeSet<mneme_core::RecordId>,
}

/// The sorted tuples and the verdict bridges withheld from them.
struct Export {
    tuples: Vec<serde_json::Value>,
    withheld: Vec<serde_json::Value>,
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
    verdict: &'a Entity,
    hypothesis: &'a Entity,
    oracle_kind: &'a str,
    artifact_digest: &'a str,
    boundary_conditions: &'a str,
    artifact_sources: Vec<mneme_core::RecordId>,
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
        };
        let visible = snapshot.records.iter().filter(|record| {
            &record.scope == scope && as_of.is_none_or(|limit| record.recorded.at() <= limit)
        });
        for record in visible {
            graph.present.insert(record.record_id);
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
        graph
    }

    fn export(&self, snapshot: &mneme_store::Snapshot, scope: &mneme_core::ScopeId) -> Export {
        let mut tuples = Vec::new();
        let mut withheld = Vec::new();
        for relation in &self.relations {
            let Some(label) = bridge_label(&relation.relation_type) else {
                continue;
            };
            match self.bridge(relation, label) {
                Ok(bridge) => tuples.push(self.tuple(&bridge, snapshot, scope)),
                Err(reason) => withheld.push(serde_json::json!({
                    "bridge": relation.record.to_hex(),
                    "verdict": relation.from.to_hex(),
                    "hypothesis": relation.to.to_hex(),
                    "reason": reason,
                })),
            }
        }
        tuples.sort_by_cached_key(sort_key);
        Export { tuples, withheld }
    }

    /// Validate one bridge relation against the `oracle_verdict` convention.
    fn bridge<'a>(
        &'a self,
        relation: &'a Relation,
        label: &'static str,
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
        let property = |name| {
            verdict
                .properties
                .get(name)
                .map(String::as_str)
                .filter(|value| !value.trim().is_empty())
        };
        let oracle_kind = property("oracle_kind").ok_or("verdict has no oracle_kind")?;
        let artifact_digest =
            property("artifact_digest").ok_or("verdict has no artifact_digest")?;
        let outcome = property("outcome").ok_or("verdict has no outcome")?;
        if outcome != label {
            return Err("verdict outcome disagrees with its bridge relation type");
        }
        let artifact_sources = self.targets(relation.from, "artifact_source");
        let forgotten = self.relations.iter().any(|edge| {
            edge.from == relation.from
                && edge.relation_type == "artifact_source"
                && !self.present.contains(&edge.to)
        });
        if forgotten {
            return Err("verdict artifact source is no longer present (forgotten or erased)");
        }
        Ok(Bridge {
            relation,
            label,
            verdict,
            hypothesis,
            oracle_kind,
            artifact_digest,
            boundary_conditions: property("boundary_conditions").unwrap_or_default(),
            artifact_sources,
        })
    }

    /// Present targets of `from`'s relations of one type, sorted.
    fn targets(
        &self,
        from: mneme_core::RecordId,
        relation_type: &str,
    ) -> Vec<mneme_core::RecordId> {
        self.edges(|edge| edge.from == from && edge.relation_type == relation_type)
            .map(|edge| edge.to)
            .collect()
    }

    /// Present sources of relations of one type into `to`, sorted.
    fn sources(&self, to: mneme_core::RecordId, relation_type: &str) -> Vec<mneme_core::RecordId> {
        self.edges(|edge| edge.to == to && edge.relation_type == relation_type)
            .map(|edge| edge.from)
            .collect()
    }

    /// Relations matching `keep` whose both endpoints are present.
    fn edges<'a>(
        &'a self,
        keep: impl Fn(&Relation) -> bool + 'a,
    ) -> impl Iterator<Item = &'a Relation> + 'a {
        self.relations.iter().filter(move |edge| {
            keep(edge) && self.present.contains(&edge.from) && self.present.contains(&edge.to)
        })
    }

    /// Cite every relation of one type between two given endpoints.
    fn cite_edges(
        &self,
        citations: &mut Citations,
        relation_type: &str,
        from: mneme_core::RecordId,
        to: mneme_core::RecordId,
    ) {
        for edge in self
            .edges(|edge| edge.relation_type == relation_type && edge.from == from && edge.to == to)
        {
            citations.cite(edge.record, edge.revision);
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
            .map(|id| {
                self.cite_edges(&mut citations, "artifact_source", verdict_id, *id);
                id.to_hex()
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
                "status": review_status(bridge.verdict.properties.get("status").map(String::as_str)),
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
                "open_hypothesis": self.is_open(hypothesis_id),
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

    /// No `verifies` or `falsifies` relation decides the hypothesis.
    fn is_open(&self, hypothesis: mneme_core::RecordId) -> bool {
        self.sources(hypothesis, "verifies").is_empty()
            && self.sources(hypothesis, "falsifies").is_empty()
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

fn sort_key(tuple: &serde_json::Value) -> (String, String, String) {
    let text = |path: &str| {
        tuple
            .pointer(path)
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default()
            .to_owned()
    };
    (
        text("/hypothesis/id"),
        text("/verdict/id"),
        text("/bridge/id"),
    )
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
        status: properties(record).remove("status"),
    })
}

fn payload_text(record: &mneme_core::RecordEnvelope, field: &str) -> Option<String> {
    value_text(record.payload.get(field)?)
}

fn value_text(value: &mneme_core::Value) -> Option<String> {
    value
        .as_string()
        .map(str::to_owned)
        .or_else(|| value.as_symbol().map(|symbol| symbol.as_str().to_owned()))
}

/// Text-valued `properties`; other property values are rendered canonically.
fn properties(record: &mneme_core::RecordEnvelope) -> std::collections::BTreeMap<String, String> {
    let Some(entries) = record
        .payload
        .get("properties")
        .and_then(mneme_core::Value::as_dictionary)
    else {
        return std::collections::BTreeMap::new();
    };
    entries
        .iter()
        .filter_map(|(key, value)| {
            let key = value_text(key)?;
            let text = value_text(value).unwrap_or_else(|| mneme_core::text::render(value));
            Some((key, text))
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
