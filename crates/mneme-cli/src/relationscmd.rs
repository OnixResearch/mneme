//! Automatic deterministic relation discovery + optional Datalog closure
//! (`mneme memory discover-relations`).
//!
//! Commits every discovered entity and relation strictly as `proposed` records
//! with exact source-document and byte-span provenance. Never auto-promotes
//! beliefs or modifies existing accepted assertions. Attached vaults (`--attach`)
//! are opened strictly read-only and are never mutated.

pub(crate) mod extract;

use std::collections::{BTreeMap, BTreeSet};

const MAX_SHARED_TERMS: usize = 5;
const MIN_MENTION_LEN: usize = 4;

const CROSS_VAULT_STOP_WORDS: &[&str] = &[
    "about", "actually", "after", "again", "against", "also", "been", "before", "being", "below",
    "between", "both", "build", "built", "could", "does", "doing", "down", "during", "each",
    "even", "every", "first", "from", "good", "have", "here", "http", "https", "into", "just",
    "know", "last", "like", "link", "made", "make", "many", "media", "more", "most", "much",
    "need", "only", "other", "over", "photo", "really", "same", "should", "some", "status",
    "still", "such", "than", "that", "their", "them", "then", "there", "these", "they", "think",
    "this", "those", "thread", "through", "time", "today", "twitter", "under", "used", "using",
    "very", "video", "want", "were", "what", "when", "where", "which", "while", "will", "with",
    "work", "working", "works", "would", "year", "years", "your",
];

const RESERVED_GITHUB_OWNERS: &[&str] = &[
    "about",
    "explore",
    "features",
    "login",
    "marketplace",
    "orgs",
    "pricing",
    "search",
    "settings",
    "signup",
    "sponsors",
    "topics",
    "users",
];

/// CLI options for `mneme memory discover-relations`.
#[derive(Debug, clap::Args)]
pub(crate) struct DiscoverOptions {
    #[arg(long)]
    pub(crate) scope: String,
    #[arg(long, default_value = "local-operator")]
    pub(crate) actor: String,
    #[arg(long)]
    pub(crate) idempotency_key: Option<String>,
    /// Minimum TF-IDF cosine similarity for `lexically_similar` candidate pairs.
    #[arg(long, default_value_t = 0.25)]
    pub(crate) min_cosine: f64,
    /// Maximum lexical neighbors proposed per document.
    #[arg(long, default_value_t = 3)]
    pub(crate) top_k: usize,
    /// Preview discovered entities and relations without committing.
    #[arg(long)]
    pub(crate) dry_run: bool,
    /// Run the built-in Datalog closure query (`shared_artifact`, `co_author`) after discovery.
    #[arg(long)]
    pub(crate) run_datalog: bool,
    /// Attach a read-only secondary vault as `<VAULT_ROOT>:<SCOPE>` for cross-vault discovery.
    /// Repeat the option to attach multiple vaults.
    #[arg(long = "attach", value_name = "VAULT_ROOT:SCOPE")]
    pub(crate) attach: Vec<String>,
}

struct CollectedEntities {
    inputs: Vec<extract::EntityInput>,
    by_external_id: BTreeMap<String, mneme_core::RecordId>,
}

struct CollectedDocuments {
    inputs: Vec<extract::DocumentInput>,
    fallback_entity_documents: usize,
    document_endpoint_ids: BTreeSet<mneme_core::RecordId>,
}

struct AttachedVault {
    root_display: String,
    scope: mneme_core::ScopeId,
    revision: mneme_core::WorkspaceRevisionId,
    entities: CollectedEntities,
    documents: CollectedDocuments,
}

type BridgeProperties = BTreeMap<&'static str, String>;

struct CrossVaultEntity {
    record_id: mneme_core::RecordId,
    revision_id: mneme_core::RevisionId,
    entity_type: String,
    label: String,
    properties: BridgeProperties,
}

struct CrossVaultRelation {
    record_id: mneme_core::RecordId,
    revision_id: mneme_core::RevisionId,
    relation_type: String,
    from: mneme_core::RecordId,
    from_kind: mneme_core::RecordKind,
    to: mneme_core::RecordId,
    properties: BridgeProperties,
}

#[derive(Default)]
struct CrossVaultPlan {
    entities: Vec<CrossVaultEntity>,
    relations: Vec<CrossVaultRelation>,
}

#[derive(Default)]
struct DocIdentifiers {
    arxiv: BTreeSet<String>,
    doi: BTreeSet<String>,
    repos: BTreeSet<String>,
}

#[derive(Clone, Copy)]
struct AttachedTarget<'a> {
    record_id: mneme_core::RecordId,
    entity_type: &'static str,
    label: &'a str,
    document_id: Option<mneme_core::RecordId>,
}

impl<'a> AttachedTarget<'a> {
    fn document(doc: &'a extract::DocumentInput) -> Self {
        Self {
            record_id: doc.entity_id,
            entity_type: "external_document",
            label: &doc.title,
            document_id: Some(doc.document_id),
        }
    }

    fn entity(entity: &'a extract::EntityInput) -> Self {
        Self {
            record_id: entity.entity_id,
            entity_type: "external_entity",
            label: &entity.label,
            document_id: None,
        }
    }
}

#[derive(Default)]
struct CrossVaultAccumulator {
    entities: BTreeMap<mneme_core::RecordId, CrossVaultEntity>,
    relations: BTreeMap<mneme_core::RecordId, CrossVaultRelation>,
}

/// Execute `mneme memory discover-relations`.
pub(crate) fn run(
    root: std::path::PathBuf,
    options: DiscoverOptions,
    limits: &crate::DatalogLimits,
) -> Result<std::process::ExitCode, crate::CliError> {
    validate_min_cosine(options.min_cosine)?;
    let scope = crate::parse_scope_id(&options.scope)?;
    let attached_vaults = load_attached_vaults(&options.attach)?;

    let mut workspace = if options.dry_run {
        mneme_store::Workspace::open_read_only(&root, crate::workspace_config())
            .map_err(|error| crate::CliError::Message(error.to_string()))?
    } else {
        crate::open_workspace(&root)?
    };
    let base_revision = workspace
        .current_revision()
        .map_err(|error| crate::CliError::Message(error.to_string()))?;

    let existing_entities = collect_entities_indexed(&workspace, &scope)?;
    let documents =
        collect_documents_indexed(&workspace, &scope, &existing_entities.by_external_id)?;

    let config = extract::DiscoveryConfig {
        min_cosine: options.min_cosine,
        top_k: options.top_k,
        max_documents: 4096,
    };
    let plan = extract::discover_relations(&documents.inputs, &existing_entities.inputs, &config);
    let cross_vault =
        discover_cross_vault_relations(&documents, &existing_entities, &attached_vaults, &config);

    let pending = PendingDiscoveries::collect(&workspace, &plan, &cross_vault)?;
    let (committed_revision, committed) = maybe_commit_discoveries(
        &mut workspace,
        &options,
        &pending,
        CommitContext {
            scope: &scope,
            base_revision,
            document_endpoint_ids: &documents.document_endpoint_ids,
            attached_vaults: &attached_vaults,
        },
    )?;

    let datalog_summary = if options.run_datalog {
        Some(run_builtin_datalog(
            &mut workspace,
            &scope,
            committed_revision,
            limits,
        )?)
    } else {
        None
    };

    let output = build_report_json(ReportInputs {
        scope: &scope,
        base_revision,
        committed_revision,
        dry_run: options.dry_run,
        committed,
        documents: &documents,
        plan: &plan,
        attached_vaults: &attached_vaults,
        cross_vault: &cross_vault,
        pending: &pending,
        datalog_summary,
    });
    crate::print_json(&output)?;
    Ok(std::process::ExitCode::SUCCESS)
}

fn validate_min_cosine(value: f64) -> Result<(), crate::CliError> {
    if !value.is_finite() || !(0.0..=1.0).contains(&value) {
        return Err(crate::CliError::Message(
            "--min-cosine must be a finite number in [0.0, 1.0]".to_owned(),
        ));
    }
    Ok(())
}

struct ReportInputs<'a> {
    scope: &'a mneme_core::ScopeId,
    base_revision: mneme_core::WorkspaceRevisionId,
    committed_revision: mneme_core::WorkspaceRevisionId,
    dry_run: bool,
    committed: bool,
    documents: &'a CollectedDocuments,
    plan: &'a extract::DiscoveryPlan,
    attached_vaults: &'a [AttachedVault],
    cross_vault: &'a CrossVaultPlan,
    pending: &'a PendingDiscoveries<'a>,
    datalog_summary: Option<serde_json::Value>,
}

struct CommitContext<'a> {
    scope: &'a mneme_core::ScopeId,
    base_revision: mneme_core::WorkspaceRevisionId,
    document_endpoint_ids: &'a BTreeSet<mneme_core::RecordId>,
    attached_vaults: &'a [AttachedVault],
}

struct PendingDiscoveries<'a> {
    entities: Vec<&'a extract::ProposedEntity>,
    relations: Vec<&'a extract::ProposedRelation>,
    external_entities: Vec<&'a CrossVaultEntity>,
    external_relations: Vec<&'a CrossVaultRelation>,
}

impl<'a> PendingDiscoveries<'a> {
    fn collect(
        workspace: &mneme_store::Workspace,
        local: &'a extract::DiscoveryPlan,
        external: &'a CrossVaultPlan,
    ) -> Result<Self, crate::CliError> {
        Ok(Self {
            entities: filter_fresh(workspace, &local.entities, |entry| entry.record_id)?,
            relations: filter_fresh(workspace, &local.relations, |entry| entry.record_id)?,
            external_entities: filter_fresh(workspace, &external.entities, |entry| {
                entry.record_id
            })?,
            external_relations: filter_fresh(workspace, &external.relations, |entry| {
                entry.record_id
            })?,
        })
    }

    fn entity_count(&self) -> usize {
        self.entities
            .len()
            .saturating_add(self.external_entities.len())
    }

    fn relation_count(&self) -> usize {
        self.relations
            .len()
            .saturating_add(self.external_relations.len())
    }

    fn drafts(&self, context: &CommitContext<'_>) -> Vec<mneme_store::RecordDraft> {
        let scope = context.scope;
        self.entities
            .iter()
            .map(|entry| build_entity_draft(entry, scope))
            .chain(
                self.external_entities
                    .iter()
                    .map(|entry| build_cross_vault_entity_draft(entry, scope)),
            )
            .chain(
                self.relations
                    .iter()
                    .map(|entry| build_relation_draft(entry, scope, context.document_endpoint_ids)),
            )
            .chain(
                self.external_relations
                    .iter()
                    .map(|entry| build_cross_vault_relation_draft(entry, scope)),
            )
            .collect()
    }
}

fn maybe_commit_discoveries(
    workspace: &mut mneme_store::Workspace,
    options: &DiscoverOptions,
    pending: &PendingDiscoveries<'_>,
    context: CommitContext<'_>,
) -> Result<(mneme_core::WorkspaceRevisionId, bool), crate::CliError> {
    if options.dry_run || (pending.entity_count() == 0 && pending.relation_count() == 0) {
        return Ok((context.base_revision, false));
    }
    let drafts = pending.drafts(&context);
    let key = options.idempotency_key.clone().unwrap_or_else(|| {
        default_idempotency_key(
            context.scope,
            context.base_revision,
            context.attached_vaults,
        )
    });
    let outcome = workspace
        .commit(mneme_store::CommitCommand {
            base: context.base_revision,
            actor: options.actor.clone(),
            scope: context.scope.clone(),
            idempotency_key: key,
            records: drafts,
            source_blobs: Vec::new(),
            publications: Vec::new(),
            import_candidates: Vec::new(),
            retention: None,
        })
        .map_err(|error| crate::CliError::Message(error.to_string()))?;
    Ok((outcome.revision, true))
}

fn default_idempotency_key(
    scope: &mneme_core::ScopeId,
    base_revision: mneme_core::WorkspaceRevisionId,
    attached_vaults: &[AttachedVault],
) -> String {
    if attached_vaults.is_empty() {
        return format!("discover-relations-{}-{}", scope, base_revision.to_hex());
    }
    let attached_tag: String = attached_vaults
        .iter()
        .map(|vault| format!("{}-{}", vault.scope, vault.revision.to_hex()))
        .collect::<Vec<_>>()
        .join(",");
    let suffix = extract::deterministic_record_id(&attached_tag).to_hex();
    format!(
        "discover-relations-{}-{}-{}",
        scope,
        base_revision.to_hex(),
        suffix
    )
}

fn build_report_json(inputs: ReportInputs<'_>) -> serde_json::Value {
    let relation_types = inputs
        .pending
        .relations
        .iter()
        .map(|entry| entry.relation_type.as_str())
        .chain(
            inputs
                .pending
                .external_relations
                .iter()
                .map(|entry| entry.relation_type.as_str()),
        );
    let mut counts_by_type = BTreeMap::new();
    for relation_type in relation_types {
        increment(&mut counts_by_type, relation_type);
    }
    let attached_json: Vec<serde_json::Value> = inputs
        .attached_vaults
        .iter()
        .map(|vault| {
            serde_json::json!({
                "root": vault.root_display,
                "scope": vault.scope.to_string(),
                "revision": vault.revision.to_hex(),
                "documentsScanned": vault.documents.inputs.len(),
                "fallbackEntityDocuments": vault.documents.fallback_entity_documents,
            })
        })
        .collect();
    serde_json::json!({
        "scope": inputs.scope.to_string(),
        "baseRevision": inputs.base_revision.to_hex(),
        "revision": inputs.committed_revision.to_hex(),
        "dryRun": inputs.dry_run,
        "committed": inputs.committed,
        "documentsScanned": inputs.documents.inputs.len(),
        "fallbackEntityDocuments": inputs.documents.fallback_entity_documents,
        "discoveredEntities": inputs.plan.entities.len().saturating_add(inputs.cross_vault.entities.len()),
        "discoveredRelations": inputs.plan.relations.len().saturating_add(inputs.cross_vault.relations.len()),
        "newEntities": inputs.pending.entity_count(),
        "newRelations": inputs.pending.relation_count(),
        "newRelationsByType": counts_by_type,
        "attachedVaults": attached_json,
        "crossVaultRelations": inputs.cross_vault.relations.len(),
        "newCrossVaultRelations": inputs.pending.external_relations.len(),
        "datalog": inputs.datalog_summary,
    })
}

fn increment<K: Ord>(counts: &mut BTreeMap<K, usize>, key: K) {
    let count = counts.entry(key).or_insert(0);
    *count = count.saturating_add(1);
}

fn filter_fresh<'a, T>(
    workspace: &mneme_store::Workspace,
    candidates: &'a [T],
    identify: impl Fn(&T) -> mneme_core::RecordId,
) -> Result<Vec<&'a T>, crate::CliError> {
    let mut fresh = Vec::with_capacity(candidates.len());
    for candidate in candidates {
        if !record_exists_or_suppressed(workspace, identify(candidate))? {
            fresh.push(candidate);
        }
    }
    Ok(fresh)
}

fn record_exists_or_suppressed(
    workspace: &mneme_store::Workspace,
    record_id: mneme_core::RecordId,
) -> Result<bool, crate::CliError> {
    match workspace.current_record(record_id) {
        Ok(Some(_)) | Err(mneme_store::Failure::RetentionSuppressed { .. }) => Ok(true),
        Ok(None) => Ok(false),
        Err(error) => Err(crate::CliError::Message(error.to_string())),
    }
}

fn parse_attach_spec(
    spec: &str,
) -> Result<(std::path::PathBuf, mneme_core::ScopeId), crate::CliError> {
    let (prefix, local) = spec.rsplit_once(':').ok_or_else(|| {
        crate::CliError::Message(format!(
            "invalid --attach '{spec}': expected <VAULT_ROOT>:<CLASS>:<LOCAL>"
        ))
    })?;
    let (vault_root, class) = prefix.rsplit_once(':').ok_or_else(|| {
        crate::CliError::Message(format!(
            "invalid --attach '{spec}': expected <VAULT_ROOT>:<CLASS>:<LOCAL>"
        ))
    })?;
    if vault_root.trim().is_empty() {
        return Err(crate::CliError::Message(format!(
            "invalid --attach '{spec}': vault root must not be empty"
        )));
    }
    let scope = crate::parse_scope_id(&format!("{class}:{local}"))?;
    Ok((std::path::PathBuf::from(vault_root), scope))
}

fn load_attached_vaults(specs: &[String]) -> Result<Vec<AttachedVault>, crate::CliError> {
    let mut attached = Vec::with_capacity(specs.len());
    for spec in specs {
        let (root, scope) = parse_attach_spec(spec)?;
        let workspace = mneme_store::Workspace::open_read_only(&root, crate::workspace_config())
            .map_err(|error| {
                crate::CliError::Message(format!("attach {}: {error}", root.display()))
            })?;
        let revision = workspace.current_revision().map_err(|error| {
            crate::CliError::Message(format!("attach {}: {error}", root.display()))
        })?;
        let entities = collect_entities_indexed(&workspace, &scope)?;
        let documents = collect_documents_indexed(&workspace, &scope, &entities.by_external_id)?;
        attached.push(AttachedVault {
            root_display: root.display().to_string(),
            scope,
            revision,
            entities,
            documents,
        });
    }
    Ok(attached)
}

fn collect_entities_indexed(
    workspace: &mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
) -> Result<CollectedEntities, crate::CliError> {
    let mut inputs = Vec::new();
    let mut by_external_id = BTreeMap::new();
    let mut after = None;
    loop {
        let page = workspace
            .query_entities(&mneme_store::EntityQuery {
                scope: Some(scope.clone()),
                entity_type: None,
                external_id: None,
                after,
                limit: Some(mneme_store::MAX_METADATA_PAGE_SIZE),
            })
            .map_err(|error| crate::CliError::Message(error.to_string()))?;
        inputs.reserve(page.items.len());
        for row in page.items {
            if let Some(ext) = row
                .external_id
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty())
            {
                by_external_id
                    .entry(ext.to_owned())
                    .or_insert(row.record_id);
            }
            if !matches!(
                row.entity_type.as_str(),
                "external_document" | "external_entity"
            ) {
                inputs.push(extract::EntityInput {
                    entity_id: row.record_id,
                    entity_type: row.entity_type,
                    label: row.label,
                });
            }
        }
        if !page.has_more {
            break;
        }
        after = page.next_after;
    }
    Ok(CollectedEntities {
        inputs,
        by_external_id,
    })
}

fn collect_documents_indexed(
    workspace: &mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
    entities_by_external_id: &BTreeMap<String, mneme_core::RecordId>,
) -> Result<CollectedDocuments, crate::CliError> {
    let mut inputs = Vec::new();
    let mut fallback_entity_documents = 0_usize;
    let mut document_endpoint_ids = BTreeSet::new();
    let mut after = None;
    loop {
        let page = workspace
            .query_documents(&mneme_store::DocumentQuery {
                scope: Some(scope.clone()),
                path: None,
                after,
                limit: Some(mneme_store::MAX_METADATA_PAGE_SIZE),
            })
            .map_err(|error| crate::CliError::Message(error.to_string()))?;
        inputs.reserve(page.items.len());
        for doc in page.items {
            let Ok(Some(record)) = workspace.current_record(doc.record_id) else {
                continue;
            };
            let Some(text) = read_document_utf8(workspace, &doc) else {
                continue;
            };
            let (entity_id, used_fallback) =
                resolve_document_entity(&doc, &record, entities_by_external_id);
            if used_fallback {
                fallback_entity_documents = fallback_entity_documents.saturating_add(1);
                document_endpoint_ids.insert(entity_id);
            }
            inputs.push(extract::DocumentInput {
                entity_id,
                document_id: doc.record_id,
                title: doc.title,
                text,
            });
        }
        if !page.has_more {
            break;
        }
        after = page.next_after;
    }
    Ok(CollectedDocuments {
        inputs,
        fallback_entity_documents,
        document_endpoint_ids,
    })
}

fn read_document_utf8(
    workspace: &mneme_store::Workspace,
    doc: &mneme_store::DocumentMetadata,
) -> Option<String> {
    let src_id = doc.source_revision_id?;
    let src_rec = workspace.current_record(src_id).ok()??;
    let content_val = src_rec.payload.get("content")?;
    let mneme_core::SourceContent::Retained(retained) =
        mneme_core::SourceContent::from_value(content_val, &mneme_core::Path::root()).ok()?
    else {
        return None;
    };
    let bytes = mneme_store::payload::read(workspace.root(), retained.digest()).ok()?;
    String::from_utf8(bytes).ok()
}

/// 3-tier deterministic document entity resolution:
/// 1. Explicit `"entity"` `local-ref` on the `Document` record.
/// 2. Existing active `Entity` in scope whose `external-id` matches
///    `document:<logical_path>` or the document `RecordId` hex.
/// 3. Fallback to `record.record_id` (`used_fallback = true`).
fn resolve_document_entity(
    doc: &mneme_store::DocumentMetadata,
    record: &mneme_core::RecordEnvelope,
    entities_by_external_id: &BTreeMap<String, mneme_core::RecordId>,
) -> (mneme_core::RecordId, bool) {
    if let Some(entity_id) = extract_local_ref(record, "entity") {
        return (entity_id, false);
    }
    if let Some(path) = doc.path.as_deref() {
        let key = format!("document:{path}");
        if let Some(&entity_id) = entities_by_external_id.get(&key) {
            return (entity_id, false);
        }
    }
    let hex = doc.record_id.to_hex();
    if let Some(&entity_id) = entities_by_external_id.get(&hex) {
        return (entity_id, false);
    }
    (record.record_id, true)
}

fn extract_local_ref(
    record: &mneme_core::RecordEnvelope,
    field: &str,
) -> Option<mneme_core::RecordId> {
    let value = record.payload.get(field)?;
    let outer = value.as_record()?;
    if outer.label().as_symbol()?.as_str() != "local-ref" {
        return None;
    }
    let id_rec = outer.fields().first()?.as_record()?;
    if id_rec.label().as_symbol()?.as_str() != "record-id" {
        return None;
    }
    let hex = id_rec.fields().first()?.as_string()?;
    mneme_core::RecordId::from_hex(hex).ok()
}

fn discover_cross_vault_relations(
    primary_docs: &CollectedDocuments,
    primary_entities: &CollectedEntities,
    attached_vaults: &[AttachedVault],
    config: &extract::DiscoveryConfig,
) -> CrossVaultPlan {
    if attached_vaults.is_empty() {
        return CrossVaultPlan::default();
    }
    let primary_slice = bounded_docs(&primary_docs.inputs, config.max_documents);
    let primary_ids: Vec<DocIdentifiers> =
        primary_slice.iter().map(extract_doc_identifiers).collect();
    let mut acc = CrossVaultAccumulator::default();

    for attached in attached_vaults {
        let attached_slice = bounded_docs(&attached.documents.inputs, config.max_documents);
        discover_attached_identifier_bridges(
            primary_slice,
            &primary_ids,
            &primary_docs.document_endpoint_ids,
            attached,
            attached_slice,
            &mut acc,
        );
        discover_attached_entity_bridges(
            primary_slice,
            &primary_docs.document_endpoint_ids,
            &primary_entities.inputs,
            attached,
            attached_slice,
            &mut acc,
        );
        discover_attached_lexical_bridges(
            primary_slice,
            &primary_docs.document_endpoint_ids,
            attached,
            attached_slice,
            config,
            &mut acc,
        );
    }
    CrossVaultPlan {
        entities: acc.entities.into_values().collect(),
        relations: acc.relations.into_values().collect(),
    }
}

fn bounded_docs(
    docs: &[extract::DocumentInput],
    max_documents: usize,
) -> &[extract::DocumentInput] {
    if docs.len() > max_documents {
        &docs[..max_documents]
    } else {
        docs
    }
}

fn endpoint_kind(
    id: mneme_core::RecordId,
    document_endpoint_ids: &BTreeSet<mneme_core::RecordId>,
) -> mneme_core::RecordKind {
    if document_endpoint_ids.contains(&id) {
        mneme_core::RecordKind::Document
    } else {
        mneme_core::RecordKind::Entity
    }
}

fn attached_locator(attached: &AttachedVault, target_id: mneme_core::RecordId) -> String {
    format!(
        "mneme-vault:{}:{}@{}",
        attached.scope,
        target_id.to_hex(),
        attached.revision.to_hex()
    )
}

fn ensure_cross_vault_entity(
    entities: &mut BTreeMap<mneme_core::RecordId, CrossVaultEntity>,
    attached: &AttachedVault,
    target: &AttachedTarget<'_>,
) -> mneme_core::RecordId {
    let external_id = format!(
        "mneme-vault:{}:{}",
        attached.scope,
        target.record_id.to_hex()
    );
    let key = format!("auto-xentity:{external_id}");
    let record_id = extract::deterministic_record_id(&key);
    entities.entry(record_id).or_insert_with(|| {
        let label = if target.label.trim().is_empty() {
            target.record_id.to_hex()
        } else {
            target.label.chars().take(200).collect()
        };
        let mut properties = BTreeMap::new();
        properties.insert("external-id", external_id);
        set_bridge_provenance(&mut properties, attached, target);
        CrossVaultEntity {
            record_id,
            revision_id: extract::deterministic_revision_id(&format!("{key}:1")),
            entity_type: target.entity_type.to_owned(),
            label,
            properties,
        }
    });
    record_id
}

struct Bridge<'a> {
    relation_type: &'static str,
    key: &'a str,
    from: mneme_core::RecordId,
    from_kind: mneme_core::RecordKind,
}

fn set_bridge_provenance(
    properties: &mut BridgeProperties,
    attached: &AttachedVault,
    target: &AttachedTarget<'_>,
) {
    properties.insert("status", "proposed".to_owned());
    properties.insert("attached-vault", attached.root_display.clone());
    properties.insert("attached-scope", attached.scope.to_string());
    properties.insert("attached-revision", attached.revision.to_hex());
    properties.insert("attached-record", target.record_id.to_hex());
    if let Some(doc_id) = target.document_id {
        properties.insert("attached-document", doc_id.to_hex());
    }
}

fn insert_cross_vault_relation(
    acc: &mut CrossVaultAccumulator,
    attached: &AttachedVault,
    target: &AttachedTarget<'_>,
    bridge: Bridge<'_>,
    mut properties: BridgeProperties,
) {
    let stub_id = ensure_cross_vault_entity(&mut acc.entities, attached, target);
    let key = format!(
        "auto-xrel:{}:{}:{}:{}:{}",
        bridge.relation_type,
        bridge.from.to_hex(),
        attached.scope,
        target.record_id.to_hex(),
        bridge.key,
    );
    let record_id = extract::deterministic_record_id(&key);
    acc.relations.entry(record_id).or_insert_with(|| {
        set_bridge_provenance(&mut properties, attached, target);
        properties.insert(
            "attached-locator",
            attached_locator(attached, target.record_id),
        );
        CrossVaultRelation {
            record_id,
            revision_id: extract::deterministic_revision_id(&format!("{key}:1")),
            relation_type: bridge.relation_type.to_owned(),
            from: bridge.from,
            from_kind: bridge.from_kind,
            to: stub_id,
            properties,
        }
    });
}

fn discover_attached_identifier_bridges(
    primary_docs: &[extract::DocumentInput],
    primary_ids: &[DocIdentifiers],
    primary_doc_endpoints: &BTreeSet<mneme_core::RecordId>,
    attached: &AttachedVault,
    attached_docs: &[extract::DocumentInput],
    acc: &mut CrossVaultAccumulator,
) {
    let index = index_attached_identifiers(attached, attached_docs);

    for (doc, ids) in primary_docs.iter().zip(primary_ids.iter()) {
        let from_kind = endpoint_kind(doc.entity_id, primary_doc_endpoints);
        for matches in index.matches(ids) {
            emit_identifier_matches(doc, from_kind, attached, matches, acc);
        }
    }
}

struct IdentifierMatch<'a> {
    ids: &'a BTreeSet<String>,
    index: &'a IdentifierPostings<'a>,
    relation_type: &'static str,
    display_prefix: &'static str,
}

fn emit_identifier_matches(
    primary_doc: &extract::DocumentInput,
    from_kind: mneme_core::RecordKind,
    attached: &AttachedVault,
    matches: IdentifierMatch<'_>,
    acc: &mut CrossVaultAccumulator,
) {
    for id in matches.ids {
        let Some(targets) = matches.index.get(id) else {
            continue;
        };
        for target in targets {
            let mut props = BTreeMap::new();
            props.insert("source-document", primary_doc.document_id.to_hex());
            props.insert(
                "shared-identifier",
                format!("{}{id}", matches.display_prefix),
            );
            insert_cross_vault_relation(
                acc,
                attached,
                target,
                Bridge {
                    relation_type: matches.relation_type,
                    key: id,
                    from: primary_doc.entity_id,
                    from_kind,
                },
                props,
            );
        }
    }
}

type IdentifierPostings<'a> = BTreeMap<String, Vec<AttachedTarget<'a>>>;

#[derive(Default)]
struct IdentifierIndex<'a> {
    arxiv: IdentifierPostings<'a>,
    doi: IdentifierPostings<'a>,
    repos: IdentifierPostings<'a>,
}

impl<'a> IdentifierIndex<'a> {
    fn insert(&mut self, ids: DocIdentifiers, target: AttachedTarget<'a>) {
        for (keys, index) in [
            (ids.arxiv, &mut self.arxiv),
            (ids.doi, &mut self.doi),
            (ids.repos, &mut self.repos),
        ] {
            for key in keys {
                index.entry(key).or_default().push(target);
            }
        }
    }

    fn matches<'b>(&'b self, ids: &'b DocIdentifiers) -> [IdentifierMatch<'b>; 3] {
        [
            IdentifierMatch {
                ids: &ids.arxiv,
                index: &self.arxiv,
                relation_type: "cross_vault_cites_arxiv",
                display_prefix: "arXiv:",
            },
            IdentifierMatch {
                ids: &ids.doi,
                index: &self.doi,
                relation_type: "cross_vault_cites_doi",
                display_prefix: "doi:",
            },
            IdentifierMatch {
                ids: &ids.repos,
                index: &self.repos,
                relation_type: "cross_vault_links_repo",
                display_prefix: "github.com/",
            },
        ]
    }
}

fn index_attached_identifiers<'a>(
    attached: &'a AttachedVault,
    attached_docs: &'a [extract::DocumentInput],
) -> IdentifierIndex<'a> {
    let mut index = IdentifierIndex::default();
    for doc in attached_docs {
        index.insert(extract_doc_identifiers(doc), AttachedTarget::document(doc));
    }

    for entity in &attached.entities.inputs {
        let mut ids = DocIdentifiers::default();
        collect_identifiers(&entity.label.to_ascii_lowercase(), &mut ids);
        index.insert(ids, AttachedTarget::entity(entity));
    }
    index
}

fn discover_attached_entity_bridges(
    primary_docs: &[extract::DocumentInput],
    primary_doc_endpoints: &BTreeSet<mneme_core::RecordId>,
    primary_entities: &[extract::EntityInput],
    attached: &AttachedVault,
    attached_docs: &[extract::DocumentInput],
    acc: &mut CrossVaultAccumulator,
) {
    let attached_candidates = eligible_mention_entities(&attached.entities.inputs);
    for doc in primary_docs {
        let lower = doc.text.to_ascii_lowercase();
        let from_kind = endpoint_kind(doc.entity_id, primary_doc_endpoints);
        for (entity, needle) in &attached_candidates {
            if let Some((start, end)) = find_word_boundary_match(&lower, needle) {
                let mut props = BTreeMap::new();
                props.insert("source-document", doc.document_id.to_hex());
                props.insert("span-start", start.to_string());
                props.insert("span-end", end.to_string());
                props.insert("matched-label", entity.label.clone());
                let target = AttachedTarget::entity(entity);
                insert_cross_vault_relation(
                    acc,
                    attached,
                    &target,
                    Bridge {
                        relation_type: "cross_vault_mentions",
                        key: needle,
                        from: doc.entity_id,
                        from_kind,
                    },
                    props,
                );
            }
        }
    }

    let primary_candidates = eligible_mention_entities(primary_entities);
    for attached_doc in attached_docs {
        let lower = attached_doc.text.to_ascii_lowercase();
        let target = AttachedTarget::document(attached_doc);
        for (entity, needle) in &primary_candidates {
            if let Some((start, end)) = find_word_boundary_match(&lower, needle) {
                let mut props = BTreeMap::new();
                props.insert("matched-label", entity.label.clone());
                props.insert("attached-span-start", start.to_string());
                props.insert("attached-span-end", end.to_string());
                insert_cross_vault_relation(
                    acc,
                    attached,
                    &target,
                    Bridge {
                        relation_type: "cross_vault_mentioned_by",
                        key: needle,
                        from: entity.entity_id,
                        from_kind: mneme_core::RecordKind::Entity,
                    },
                    props,
                );
            }
        }
    }
}

fn eligible_mention_entities(
    entities: &[extract::EntityInput],
) -> Vec<(&extract::EntityInput, String)> {
    entities
        .iter()
        .filter(|entity| {
            !matches!(
                entity.entity_type.as_str(),
                "bookmark" | "author" | "repo" | "paper" | "external_document" | "external_entity"
            )
        })
        .filter_map(|entity| {
            let trimmed = entity.label.trim();
            if trimmed.len() >= MIN_MENTION_LEN && trimmed.is_ascii() {
                Some((entity, trimmed.to_ascii_lowercase()))
            } else {
                None
            }
        })
        .collect()
}

fn discover_attached_lexical_bridges(
    primary_docs: &[extract::DocumentInput],
    primary_doc_endpoints: &BTreeSet<mneme_core::RecordId>,
    attached: &AttachedVault,
    attached_docs: &[extract::DocumentInput],
    config: &extract::DiscoveryConfig,
    acc: &mut CrossVaultAccumulator,
) {
    if primary_docs.is_empty() || attached_docs.is_empty() || config.top_k == 0 {
        return;
    }
    let primary_count = primary_docs.len();
    let (vectors, norms, attached_inverted) = build_cross_vault_tfidf(primary_docs, attached_docs);
    let (primary_vectors, attached_vectors) = vectors.split_at(primary_count);
    let (primary_norms, attached_norms) = norms.split_at(primary_count);

    for ((primary_doc, primary_vec), &primary_norm) in
        primary_docs.iter().zip(primary_vectors).zip(primary_norms)
    {
        if primary_norm == 0.0 {
            continue;
        }
        let mut dots: BTreeMap<usize, f64> = BTreeMap::new();
        for (term, &weight) in primary_vec {
            if let Some(postings) = attached_inverted.get(term) {
                for &(attached_idx, other_weight) in postings {
                    *dots.entry(attached_idx).or_insert(0.0) += weight * other_weight;
                }
            }
        }
        let mut scored: Vec<(f64, usize)> = dots
            .into_iter()
            .filter_map(|(attached_idx, dot)| {
                let denom = primary_norm * attached_norms[attached_idx];
                if denom <= 0.0 {
                    return None;
                }
                let cosine = dot / denom;
                (cosine >= config.min_cosine).then_some((cosine, attached_idx))
            })
            .collect();
        scored.sort_by(|left, right| {
            right
                .0
                .total_cmp(&left.0)
                .then_with(|| left.1.cmp(&right.1))
        });

        let from_kind = endpoint_kind(primary_doc.entity_id, primary_doc_endpoints);
        for (cosine, attached_idx) in scored.into_iter().take(config.top_k) {
            let attached_doc = &attached_docs[attached_idx];
            let shared = top_shared_terms(primary_vec, &attached_vectors[attached_idx]);
            let mut props = BTreeMap::new();
            props.insert("source-document", primary_doc.document_id.to_hex());
            props.insert("cosine", format!("{cosine:.3}"));
            props.insert("shared-terms", shared.join(", "));
            let target = AttachedTarget::document(attached_doc);
            insert_cross_vault_relation(
                acc,
                attached,
                &target,
                Bridge {
                    relation_type: "cross_vault_lexically_similar",
                    key: "lexical",
                    from: primary_doc.entity_id,
                    from_kind,
                },
                props,
            );
        }
    }
}

type TfidfIndex = (
    Vec<BTreeMap<String, f64>>,
    Vec<f64>,
    BTreeMap<String, Vec<(usize, f64)>>,
);

fn build_cross_vault_tfidf(
    primary_docs: &[extract::DocumentInput],
    attached_docs: &[extract::DocumentInput],
) -> TfidfIndex {
    let term_freqs: Vec<_> = primary_docs
        .iter()
        .chain(attached_docs)
        .map(term_frequencies)
        .collect();
    let mut doc_freq = BTreeMap::new();
    for tf in &term_freqs {
        for term in tf.keys() {
            increment(&mut doc_freq, term.as_str());
        }
    }

    let total_docs = term_freqs.len();
    let primary_count = primary_docs.len();
    let max_df = total_docs.div_ceil(2);
    let n_f64 = total_docs as f64;
    let mut vectors: Vec<BTreeMap<String, f64>> = Vec::with_capacity(total_docs);
    let mut norms: Vec<f64> = Vec::with_capacity(total_docs);
    let mut attached_inverted: BTreeMap<String, Vec<(usize, f64)>> = BTreeMap::new();

    for (idx, tf) in term_freqs.iter().enumerate() {
        let mut vec_map = BTreeMap::new();
        let mut norm_sq = 0.0_f64;
        for (term, &count) in tf {
            let df = doc_freq.get(term.as_str()).copied().unwrap_or(0);
            if df >= 2 && (total_docs <= 4 || df <= max_df) {
                let idf = 1.0 + ((n_f64 + 1.0) / (df as f64 + 1.0)).ln();
                let weight = (1.0 + (count as f64).ln()) * idf;
                if weight > 0.0 {
                    norm_sq += weight * weight;
                    vec_map.insert(term.clone(), weight);
                }
            }
        }
        let norm = norm_sq.sqrt();
        if let Some(attached_idx) = idx.checked_sub(primary_count).filter(|_| norm > 0.0) {
            for (term, &weight) in &vec_map {
                attached_inverted
                    .entry(term.clone())
                    .or_default()
                    .push((attached_idx, weight));
            }
        }
        vectors.push(vec_map);
        norms.push(norm);
    }
    (vectors, norms, attached_inverted)
}

fn top_shared_terms(left: &BTreeMap<String, f64>, right: &BTreeMap<String, f64>) -> Vec<String> {
    let mut pairs: Vec<(f64, &str)> = left
        .iter()
        .filter_map(|(term, &lw)| right.get(term).map(|&rw| (lw * rw, term.as_str())))
        .collect();
    pairs.sort_by(|a, b| b.0.total_cmp(&a.0).then_with(|| a.1.cmp(b.1)));
    pairs
        .into_iter()
        .take(MAX_SHARED_TERMS)
        .map(|(_, term)| term.to_owned())
        .collect()
}

fn term_frequencies(doc: &extract::DocumentInput) -> BTreeMap<String, usize> {
    let words = words_in(&doc.title).chain(words_in(&doc.text));
    let mut counts = BTreeMap::<String, usize>::new();
    let mut lowercase = String::new();
    for word in words {
        let term = if word.bytes().any(|byte| byte.is_ascii_uppercase()) {
            lowercase.clear();
            lowercase.extend(word.chars().map(|ch| ch.to_ascii_lowercase()));
            lowercase.as_str()
        } else {
            word
        };
        if CROSS_VAULT_STOP_WORDS.binary_search(&term).is_ok() {
            continue;
        }
        if let Some(count) = counts.get_mut(term) {
            *count = count.saturating_add(1);
        } else {
            counts.insert(term.to_owned(), 1);
        }
    }
    counts
}

fn words_in(text: &str) -> impl Iterator<Item = &str> {
    text.split(|ch: char| !ch.is_ascii_alphanumeric() && !matches!(ch, '_' | '-'))
        .map(|word| word.trim_matches(['-', '_']))
        .filter(|word| {
            word.len() >= 3 && word.as_bytes().first().is_some_and(u8::is_ascii_alphabetic)
        })
}

fn extract_doc_identifiers(doc: &extract::DocumentInput) -> DocIdentifiers {
    let mut ids = DocIdentifiers::default();
    for text in [&doc.title, &doc.text] {
        collect_identifiers(&text.to_ascii_lowercase(), &mut ids);
    }
    ids
}

fn collect_identifiers(lower: &str, ids: &mut DocIdentifiers) {
    extract_arxiv_ids(lower, &mut ids.arxiv);
    extract_doi_ids(lower, &mut ids.doi);
    extract_github_repos(lower, &mut ids.repos);
}

fn follows_ascii_boundary(head: &str) -> bool {
    head.as_bytes()
        .last()
        .is_none_or(|byte| !byte.is_ascii_alphanumeric())
}

// The literal identifier markers cannot overlap another occurrence of themselves.
fn tails_after<'a>(
    text: &'a str,
    prefix: &'static str,
) -> impl Iterator<Item = (&'a str, &'a str)> {
    text.match_indices(prefix).map(move |(start, matched)| {
        let (head, rest) = text.split_at(start);
        (head, &rest[matched.len()..])
    })
}

fn identifier_tails<'a>(text: &'a str, prefix: &'static str) -> impl Iterator<Item = &'a str> {
    tails_after(text, prefix)
        .filter_map(|(head, tail)| follows_ascii_boundary(head).then_some(tail))
}

fn extract_arxiv_ids(lower: &str, out: &mut BTreeSet<String>) {
    let url_prefixes = [
        "arxiv.org/abs/",
        "arxiv.org/pdf/",
        "alphaxiv.org/abs/",
        "alphaxiv.org/pdf/",
        "arxivb.org/abs/",
        "arxivb.org/pdf/",
    ];
    for prefix in url_prefixes {
        out.extend(tails_after(lower, prefix).filter_map(|(_, tail)| parse_arxiv_digits(tail)));
    }
    out.extend(
        identifier_tails(lower, "arxiv:")
            .filter_map(|tail| parse_arxiv_digits(tail.trim_start_matches(' '))),
    );
    out.extend(identifier_tails(lower, "arxiv-").filter_map(parse_arxiv_digits));
}

fn parse_arxiv_digits(tail: &str) -> Option<String> {
    let bytes = tail.as_bytes();
    if bytes.len() < 9 || bytes[4] != b'.' || !bytes[..4].iter().all(u8::is_ascii_digit) {
        return None;
    }
    let suffix_len = bytes[5..]
        .iter()
        .take_while(|byte| byte.is_ascii_digit())
        .count();
    if !(4..=5).contains(&suffix_len) {
        return None;
    }
    tail.get(..5_usize.checked_add(suffix_len)?)
        .map(str::to_owned)
}

fn extract_doi_ids(lower: &str, out: &mut BTreeSet<String>) {
    for prefix in ["doi.org/", "dx.doi.org/"] {
        out.extend(identifier_tails(lower, prefix).filter_map(parse_doi_token));
    }
    out.extend(
        identifier_tails(lower, "doi:")
            .filter_map(|tail| parse_doi_token(tail.trim_start_matches(' '))),
    );
}

fn parse_doi_token(tail: &str) -> Option<String> {
    let token = link_token(tail.strip_prefix("10.")?);
    let (registrant, suffix) = token.split_once('/')?;
    let is_registrant_valid =
        (4..=9).contains(&registrant.len()) && registrant.bytes().all(|byte| byte.is_ascii_digit());
    (is_registrant_valid && !suffix.is_empty()).then(|| format!("10.{token}"))
}

fn extract_github_repos(lower: &str, out: &mut BTreeSet<String>) {
    out.extend(
        identifier_tails(lower, "github.com/")
            .filter_map(|tail| parse_github_owner_repo(link_token(tail))),
    );
}

fn link_token(tail: &str) -> &str {
    let end = tail
        .find(|ch: char| {
            ch.is_whitespace() || matches!(ch, '<' | '>' | '(' | ')' | '[' | ']' | '"' | '\'' | '`')
        })
        .unwrap_or(tail.len());
    tail[..end].trim_end_matches(['.', ',', ';', ':', '!', '?'])
}

fn parse_github_owner_repo(path: &str) -> Option<String> {
    let mut parts = path.split('/').filter(|seg| !seg.is_empty());
    let owner = parts.next()?;
    let repo = parts
        .next()?
        .split(['?', '#'])
        .next()?
        .trim_end_matches(".git");
    let valid_slug = |seg: &str| {
        !seg.is_empty()
            && seg
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
    };
    if !valid_slug(owner)
        || !valid_slug(repo)
        || RESERVED_GITHUB_OWNERS.binary_search(&owner).is_ok()
    {
        return None;
    }
    Some(format!("{owner}/{repo}"))
}

fn find_word_boundary_match(haystack: &str, needle: &str) -> Option<(usize, usize)> {
    let mut offset_bytes = 0_usize;
    while let Some(pos) = haystack.get(offset_bytes..)?.find(needle) {
        let start = offset_bytes.checked_add(pos)?;
        let end = start.checked_add(needle.len())?;
        let is_boundary_after = haystack
            .as_bytes()
            .get(end)
            .is_none_or(|byte| !byte.is_ascii_alphanumeric());
        if follows_ascii_boundary(haystack.get(..start)?) && is_boundary_after {
            return Some((start, end));
        }
        // Keep overlapping matches eligible when this ASCII needle is embedded in a word.
        offset_bytes = start.checked_add(1)?;
    }
    None
}

fn build_entity_draft(
    entity: &extract::ProposedEntity,
    scope: &mneme_core::ScopeId,
) -> mneme_store::RecordDraft {
    let props = mneme_core::Value::symbol_dictionary([(
        mneme_core::Symbol::from("external-id"),
        mneme_core::Value::string(entity.external_id.clone()),
    )]);
    let payload = mneme_core::Payload::new([
        (
            mneme_core::Symbol::from("entity-type"),
            mneme_core::Value::symbol(entity.entity_type.clone()),
        ),
        (
            mneme_core::Symbol::from("label"),
            mneme_core::Value::string(entity.label.clone()),
        ),
        (mneme_core::Symbol::from("properties"), props),
    ]);
    mneme_store::RecordDraft {
        schema_version: 1,
        kind: mneme_core::RecordKind::Entity,
        record_id: entity.record_id,
        revision_id: entity.revision_id,
        predecessor: None,
        scope: scope.clone(),
        payload,
    }
}

fn relation_properties_value<K: AsRef<str>>(properties: &BTreeMap<K, String>) -> mneme_core::Value {
    mneme_core::Value::symbol_dictionary(properties.iter().map(|(k, v)| {
        let key = k.as_ref();
        let val = if key == "status" {
            mneme_core::Value::symbol(v.clone())
        } else {
            mneme_core::Value::string(v.clone())
        };
        (mneme_core::Symbol::from(key), val)
    }))
}

fn build_relation_draft(
    relation: &extract::ProposedRelation,
    scope: &mneme_core::ScopeId,
    document_endpoint_ids: &BTreeSet<mneme_core::RecordId>,
) -> mneme_store::RecordDraft {
    let local_ref = |id: mneme_core::RecordId| {
        let kind = endpoint_kind(id, document_endpoint_ids);
        mneme_core::Reference::local(id, kind).to_value()
    };
    let props = relation_properties_value(&relation.properties);
    let payload = mneme_core::Payload::new([
        (
            mneme_core::Symbol::from("relation-type"),
            mneme_core::Value::symbol(relation.relation_type.clone()),
        ),
        (mneme_core::Symbol::from("from"), local_ref(relation.from)),
        (mneme_core::Symbol::from("to"), local_ref(relation.to)),
        (mneme_core::Symbol::from("properties"), props),
    ]);
    mneme_store::RecordDraft {
        schema_version: 1,
        kind: mneme_core::RecordKind::Relation,
        record_id: relation.record_id,
        revision_id: relation.revision_id,
        predecessor: None,
        scope: scope.clone(),
        payload,
    }
}

fn build_cross_vault_entity_draft(
    entity: &CrossVaultEntity,
    scope: &mneme_core::ScopeId,
) -> mneme_store::RecordDraft {
    let props = relation_properties_value(&entity.properties);
    let payload = mneme_core::Payload::new([
        (
            mneme_core::Symbol::from("entity-type"),
            mneme_core::Value::symbol(entity.entity_type.clone()),
        ),
        (
            mneme_core::Symbol::from("label"),
            mneme_core::Value::string(entity.label.clone()),
        ),
        (mneme_core::Symbol::from("properties"), props),
    ]);
    mneme_store::RecordDraft {
        schema_version: 1,
        kind: mneme_core::RecordKind::Entity,
        record_id: entity.record_id,
        revision_id: entity.revision_id,
        predecessor: None,
        scope: scope.clone(),
        payload,
    }
}

fn build_cross_vault_relation_draft(
    relation: &CrossVaultRelation,
    scope: &mneme_core::ScopeId,
) -> mneme_store::RecordDraft {
    let from_ref = mneme_core::Reference::local(relation.from, relation.from_kind).to_value();
    let to_ref =
        mneme_core::Reference::local(relation.to, mneme_core::RecordKind::Entity).to_value();
    let props = relation_properties_value(&relation.properties);
    let payload = mneme_core::Payload::new([
        (
            mneme_core::Symbol::from("relation-type"),
            mneme_core::Value::symbol(relation.relation_type.clone()),
        ),
        (mneme_core::Symbol::from("from"), from_ref),
        (mneme_core::Symbol::from("to"), to_ref),
        (mneme_core::Symbol::from("properties"), props),
    ]);
    mneme_store::RecordDraft {
        schema_version: 1,
        kind: mneme_core::RecordKind::Relation,
        record_id: relation.record_id,
        revision_id: relation.revision_id,
        predecessor: None,
        scope: scope.clone(),
        payload,
    }
}

fn run_builtin_datalog(
    workspace: &mut mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
    revision: mneme_core::WorkspaceRevisionId,
    limits: &crate::DatalogLimits,
) -> Result<serde_json::Value, crate::CliError> {
    let bundle = builtin_closure_bundle()?;
    let mut service = mneme_datalog::Service::new(workspace);
    let build = service
        .build(mneme_datalog::BuildRequest {
            actor: "auto-relation-discovery".to_owned(),
            scope: scope.clone(),
            revision,
            bundle,
            limits: limits.limits(),
            publish: false,
            incomplete_extents: BTreeSet::new(),
            cancellation: None,
            access: mneme_memory::Access::Operator,
            at: None,
        })
        .map_err(|error| crate::CliError::Message(error.to_string()))?;

    let shared = service
        .query_build(&build, mneme_datalog::Query::all("shared_artifact", 100))
        .map_err(|error| crate::CliError::Message(error.to_string()))?;
    let co_author = service
        .query_build(&build, mneme_datalog::Query::all("co_author", 100))
        .map_err(|error| crate::CliError::Message(error.to_string()))?;

    Ok(serde_json::json!({
        "sharedArtifactRows": shared.rows.len(),
        "sharedArtifactStatus": shared.status.name(),
        "coAuthorRows": co_author.rows.len(),
        "coAuthorStatus": co_author.status.name(),
    }))
}

fn builtin_closure_bundle() -> Result<mneme_datalog::RuleBundle, crate::CliError> {
    let bundle_val = builtin_bundle_value();
    mneme_api::parse_bundle(&bundle_val, &mneme_core::Path::root())
        .map_err(|error| crate::CliError::Message(crate::api_error_text(&error)))
}

fn builtin_bundle_value() -> mneme_core::Value {
    mneme_core::Value::symbol_dictionary([
        symbol_entry("id", mneme_core::Value::string("builtin-auto-relations")),
        symbol_entry("version", mneme_core::Value::string("1")),
        symbol_entry("schema-version", mneme_core::Value::integer(3)),
        symbol_entry("base-predicates", builtin_base_predicates()),
        symbol_entry("complete-predicates", builtin_complete_predicates()),
        symbol_entry("rules", mneme_core::Value::sequence(builtin_rules())),
    ])
}

fn symbol_entry(key: &str, value: mneme_core::Value) -> (mneme_core::Symbol, mneme_core::Value) {
    (mneme_core::Symbol::from(key), value)
}

fn builtin_base_predicates() -> mneme_core::Value {
    mneme_core::Value::symbol_dictionary([
        symbol_entry("entity", mneme_core::Value::integer(3)),
        symbol_entry("relation", mneme_core::Value::integer(3)),
    ])
}

fn builtin_complete_predicates() -> mneme_core::Value {
    mneme_core::Value::sequence(vec![
        mneme_core::Value::string("entity"),
        mneme_core::Value::string("relation"),
    ])
}

fn builtin_rules() -> Vec<mneme_core::Value> {
    vec![shared_repo_rule(), shared_paper_rule(), co_author_rule()]
}

fn shared_repo_rule() -> mneme_core::Value {
    datalog_rule(
        "shared-repo",
        datalog_atom(
            "shared_artifact",
            vec![
                datalog_variable("A"),
                datalog_variable("B"),
                datalog_variable("Target"),
            ],
        ),
        vec![
            datalog_positive(datalog_atom(
                "relation",
                vec![
                    datalog_constant("links_repo"),
                    datalog_variable("A"),
                    datalog_variable("Target"),
                ],
            )),
            datalog_positive(datalog_atom(
                "relation",
                vec![
                    datalog_constant("links_repo"),
                    datalog_variable("B"),
                    datalog_variable("Target"),
                ],
            )),
        ],
    )
}

fn shared_paper_rule() -> mneme_core::Value {
    datalog_rule(
        "shared-paper",
        datalog_atom(
            "shared_artifact",
            vec![
                datalog_variable("A"),
                datalog_variable("B"),
                datalog_variable("Target"),
            ],
        ),
        vec![
            datalog_positive(datalog_atom(
                "relation",
                vec![
                    datalog_constant("cites_arxiv"),
                    datalog_variable("A"),
                    datalog_variable("Target"),
                ],
            )),
            datalog_positive(datalog_atom(
                "relation",
                vec![
                    datalog_constant("cites_arxiv"),
                    datalog_variable("B"),
                    datalog_variable("Target"),
                ],
            )),
        ],
    )
}

fn co_author_rule() -> mneme_core::Value {
    datalog_rule(
        "co-author",
        datalog_atom(
            "co_author",
            vec![
                datalog_variable("A"),
                datalog_variable("B"),
                datalog_variable("Author"),
            ],
        ),
        vec![
            datalog_positive(datalog_atom(
                "relation",
                vec![
                    datalog_constant("authored_by"),
                    datalog_variable("A"),
                    datalog_variable("Author"),
                ],
            )),
            datalog_positive(datalog_atom(
                "relation",
                vec![
                    datalog_constant("authored_by"),
                    datalog_variable("B"),
                    datalog_variable("Author"),
                ],
            )),
        ],
    )
}

fn datalog_variable(name: &str) -> mneme_core::Value {
    mneme_core::Value::symbol_dictionary([
        (
            mneme_core::Symbol::from("kind"),
            mneme_core::Value::symbol("variable"),
        ),
        (
            mneme_core::Symbol::from("name"),
            mneme_core::Value::string(name),
        ),
    ])
}

fn datalog_constant(value: &str) -> mneme_core::Value {
    mneme_core::Value::symbol_dictionary([
        (
            mneme_core::Symbol::from("kind"),
            mneme_core::Value::symbol("constant"),
        ),
        (
            mneme_core::Symbol::from("value"),
            mneme_core::Value::symbol(value),
        ),
    ])
}

fn datalog_atom(predicate: &str, terms: Vec<mneme_core::Value>) -> mneme_core::Value {
    mneme_core::Value::symbol_dictionary([
        (
            mneme_core::Symbol::from("predicate"),
            mneme_core::Value::string(predicate),
        ),
        (
            mneme_core::Symbol::from("terms"),
            mneme_core::Value::sequence(terms),
        ),
    ])
}

fn datalog_positive(atom: mneme_core::Value) -> mneme_core::Value {
    mneme_core::Value::symbol_dictionary([
        (
            mneme_core::Symbol::from("kind"),
            mneme_core::Value::symbol("positive"),
        ),
        (mneme_core::Symbol::from("atom"), atom),
    ])
}

fn datalog_rule(
    id: &str,
    head: mneme_core::Value,
    body: Vec<mneme_core::Value>,
) -> mneme_core::Value {
    mneme_core::Value::symbol_dictionary([
        (
            mneme_core::Symbol::from("id"),
            mneme_core::Value::string(id),
        ),
        (mneme_core::Symbol::from("head"), head),
        (
            mneme_core::Symbol::from("body"),
            mneme_core::Value::sequence(body),
        ),
    ])
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn static_lists_are_sorted_for_binary_search() {
        let mut stop = CROSS_VAULT_STOP_WORDS.to_vec();
        stop.sort_unstable();
        assert_eq!(CROSS_VAULT_STOP_WORDS, stop.as_slice());

        let mut owners = RESERVED_GITHUB_OWNERS.to_vec();
        owners.sort_unstable();
        assert_eq!(RESERVED_GITHUB_OWNERS, owners.as_slice());
    }

    #[test]
    fn parse_attach_spec_handles_paths_and_rejects_malformed_specs() {
        let (path, scope) =
            parse_attach_spec("/mnt/vaults/x-bookmarks:user:bookmarks").expect("valid");
        assert_eq!(path, std::path::PathBuf::from("/mnt/vaults/x-bookmarks"));
        assert_eq!(scope.to_string(), "user:bookmarks");

        assert!(parse_attach_spec("missing-scope").is_err());
        assert!(parse_attach_spec(":user:bookmarks").is_err());
        assert!(parse_attach_spec("/tmp/vault:invalid:bookmarks").is_err());
    }

    #[test]
    fn extracts_inline_and_url_canonical_identifiers() {
        let doc = extract::DocumentInput {
            entity_id: extract::deterministic_record_id("doc"),
            document_id: extract::deterministic_record_id("doc"),
            title: "Bridge Notes (arXiv:2611.29709)".to_owned(),
            text: "See arxiv-2409.14252, https://arxiv.org/abs/2610.38981v2, \
                   doi:10.1145/358916.361990, https://doi.org/10.48550/arXiv.2301.10841, \
                   and https://github.com/BaaRai/ARTEX.git plus github.com/regymm/pci_eerie."
                .to_owned(),
        };
        let ids = extract_doc_identifiers(&doc);
        assert!(ids.arxiv.contains("2611.29709"));
        assert!(ids.arxiv.contains("2409.14252"));
        assert!(ids.arxiv.contains("2610.38981"));
        assert!(ids.doi.contains("10.1145/358916.361990"));
        assert!(ids.doi.contains("10.48550/arxiv.2301.10841"));
        assert!(ids.repos.contains("baarai/artex"));
        assert!(ids.repos.contains("regymm/pci_eerie"));
    }
}
