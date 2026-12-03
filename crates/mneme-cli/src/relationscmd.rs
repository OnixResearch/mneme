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

struct CrossVaultEntity {
    record_id: mneme_core::RecordId,
    revision_id: mneme_core::RevisionId,
    entity_type: String,
    label: String,
    properties: BTreeMap<String, String>,
}

struct CrossVaultRelation {
    record_id: mneme_core::RecordId,
    revision_id: mneme_core::RevisionId,
    relation_type: String,
    from: mneme_core::RecordId,
    from_kind: mneme_core::RecordKind,
    to: mneme_core::RecordId,
    properties: BTreeMap<String, String>,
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

struct AttachedTarget {
    record_id: mneme_core::RecordId,
    entity_type: &'static str,
    label: String,
    document_id: Option<mneme_core::RecordId>,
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

    let new_entities = filter_new_entities(&workspace, &plan.entities)?;
    let new_relations = filter_new_relations(&workspace, &plan.relations)?;
    let new_cross_vault_entities =
        filter_new_cross_vault_entities(&workspace, &cross_vault.entities)?;
    let new_cross_vault = filter_new_cross_vault(&workspace, &cross_vault.relations)?;

    let (committed_revision, committed) = maybe_commit_discoveries(
        &mut workspace,
        &scope,
        base_revision,
        &options,
        &documents.document_endpoint_ids,
        &attached_vaults,
        &new_entities,
        &new_relations,
        &new_cross_vault_entities,
        &new_cross_vault,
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
        new_entities: &new_entities,
        new_relations: &new_relations,
        new_cross_vault_entities: &new_cross_vault_entities,
        new_cross_vault: &new_cross_vault,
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
    new_entities: &'a [&'a extract::ProposedEntity],
    new_relations: &'a [&'a extract::ProposedRelation],
    new_cross_vault_entities: &'a [&'a CrossVaultEntity],
    new_cross_vault: &'a [&'a CrossVaultRelation],
    datalog_summary: Option<serde_json::Value>,
}

#[allow(clippy::too_many_arguments)]
fn maybe_commit_discoveries(
    workspace: &mut mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
    base_revision: mneme_core::WorkspaceRevisionId,
    options: &DiscoverOptions,
    document_endpoint_ids: &BTreeSet<mneme_core::RecordId>,
    attached_vaults: &[AttachedVault],
    new_entities: &[&extract::ProposedEntity],
    new_relations: &[&extract::ProposedRelation],
    new_cross_vault_entities: &[&CrossVaultEntity],
    new_cross_vault: &[&CrossVaultRelation],
) -> Result<(mneme_core::WorkspaceRevisionId, bool), crate::CliError> {
    if options.dry_run
        || (new_entities.is_empty()
            && new_relations.is_empty()
            && new_cross_vault_entities.is_empty()
            && new_cross_vault.is_empty())
    {
        return Ok((base_revision, false));
    }
    let mut drafts = Vec::with_capacity(
        new_entities.len()
            + new_relations.len()
            + new_cross_vault_entities.len()
            + new_cross_vault.len(),
    );
    for entity in new_entities {
        drafts.push(build_entity_draft(entity, scope));
    }
    for entity in new_cross_vault_entities {
        drafts.push(build_cross_vault_entity_draft(entity, scope));
    }
    for relation in new_relations {
        drafts.push(build_relation_draft(relation, scope, document_endpoint_ids));
    }
    for relation in new_cross_vault {
        drafts.push(build_cross_vault_relation_draft(relation, scope));
    }
    let key = options
        .idempotency_key
        .clone()
        .unwrap_or_else(|| default_idempotency_key(scope, base_revision, attached_vaults));
    let outcome = workspace
        .commit(mneme_store::CommitCommand {
            base: base_revision,
            actor: options.actor.clone(),
            scope: scope.clone(),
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
    let mut counts_by_type: BTreeMap<&str, usize> = BTreeMap::new();
    for relation in inputs.new_relations {
        *counts_by_type
            .entry(relation.relation_type.as_str())
            .or_insert(0) += 1;
    }
    for relation in inputs.new_cross_vault {
        *counts_by_type
            .entry(relation.relation_type.as_str())
            .or_insert(0) += 1;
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
        "discoveredEntities": inputs.plan.entities.len() + inputs.cross_vault.entities.len(),
        "discoveredRelations": inputs.plan.relations.len() + inputs.cross_vault.relations.len(),
        "newEntities": inputs.new_entities.len() + inputs.new_cross_vault_entities.len(),
        "newRelations": inputs.new_relations.len() + inputs.new_cross_vault.len(),
        "newRelationsByType": counts_by_type,
        "attachedVaults": attached_json,
        "crossVaultRelations": inputs.cross_vault.relations.len(),
        "newCrossVaultRelations": inputs.new_cross_vault.len(),
        "datalog": inputs.datalog_summary,
    })
}

fn filter_new_entities<'a>(
    workspace: &mneme_store::Workspace,
    entities: &'a [extract::ProposedEntity],
) -> Result<Vec<&'a extract::ProposedEntity>, crate::CliError> {
    let mut fresh = Vec::with_capacity(entities.len());
    for entity in entities {
        if !record_exists_or_suppressed(workspace, entity.record_id)? {
            fresh.push(entity);
        }
    }
    Ok(fresh)
}

fn filter_new_cross_vault_entities<'a>(
    workspace: &mneme_store::Workspace,
    entities: &'a [CrossVaultEntity],
) -> Result<Vec<&'a CrossVaultEntity>, crate::CliError> {
    let mut fresh = Vec::new();
    for entity in entities {
        if !record_exists_or_suppressed(workspace, entity.record_id)? {
            fresh.push(entity);
        }
    }
    Ok(fresh)
}

fn filter_new_relations<'a>(
    workspace: &mneme_store::Workspace,
    relations: &'a [extract::ProposedRelation],
) -> Result<Vec<&'a extract::ProposedRelation>, crate::CliError> {
    let mut fresh = Vec::with_capacity(relations.len());
    for relation in relations {
        if !record_exists_or_suppressed(workspace, relation.record_id)? {
            fresh.push(relation);
        }
    }
    Ok(fresh)
}

fn filter_new_cross_vault<'a>(
    workspace: &mneme_store::Workspace,
    relations: &'a [CrossVaultRelation],
) -> Result<Vec<&'a CrossVaultRelation>, crate::CliError> {
    let mut fresh = Vec::new();
    for relation in relations {
        if !record_exists_or_suppressed(workspace, relation.record_id)? {
            fresh.push(relation);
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
    let mut fallback_entity_documents = 0;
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
                fallback_entity_documents += 1;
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
    target: &AttachedTarget,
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
        properties.insert("external-id".to_owned(), external_id);
        properties.insert("status".to_owned(), "proposed".to_owned());
        properties.insert("attached-vault".to_owned(), attached.root_display.clone());
        properties.insert("attached-scope".to_owned(), attached.scope.to_string());
        properties.insert("attached-revision".to_owned(), attached.revision.to_hex());
        properties.insert("attached-record".to_owned(), target.record_id.to_hex());
        if let Some(doc_id) = target.document_id {
            properties.insert("attached-document".to_owned(), doc_id.to_hex());
        }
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

#[allow(clippy::too_many_arguments)]
fn insert_cross_vault_relation(
    acc: &mut CrossVaultAccumulator,
    relation_type: &str,
    bridge_key: &str,
    from: mneme_core::RecordId,
    from_kind: mneme_core::RecordKind,
    attached: &AttachedVault,
    target: &AttachedTarget,
    mut properties: BTreeMap<String, String>,
) {
    let stub_id = ensure_cross_vault_entity(&mut acc.entities, attached, target);
    let key = format!(
        "auto-xrel:{relation_type}:{}:{}:{}:{bridge_key}",
        from.to_hex(),
        attached.scope,
        target.record_id.to_hex()
    );
    let record_id = extract::deterministic_record_id(&key);
    properties.insert("status".to_owned(), "proposed".to_owned());
    properties.insert("attached-vault".to_owned(), attached.root_display.clone());
    properties.insert("attached-scope".to_owned(), attached.scope.to_string());
    properties.insert("attached-revision".to_owned(), attached.revision.to_hex());
    properties.insert("attached-record".to_owned(), target.record_id.to_hex());
    properties.insert(
        "attached-locator".to_owned(),
        attached_locator(attached, target.record_id),
    );
    if let Some(doc_id) = target.document_id {
        properties.insert("attached-document".to_owned(), doc_id.to_hex());
    }
    acc.relations
        .entry(record_id)
        .or_insert_with(|| CrossVaultRelation {
            record_id,
            revision_id: extract::deterministic_revision_id(&format!("{key}:1")),
            relation_type: relation_type.to_owned(),
            from,
            from_kind,
            to: stub_id,
            properties,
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
    let (arxiv_idx, doi_idx, repo_idx) = index_attached_identifiers(attached, attached_docs);

    for (doc, ids) in primary_docs.iter().zip(primary_ids.iter()) {
        let from_kind = endpoint_kind(doc.entity_id, primary_doc_endpoints);
        emit_identifier_matches(
            doc,
            from_kind,
            &ids.arxiv,
            &arxiv_idx,
            "cross_vault_cites_arxiv",
            "arXiv:",
            attached,
            acc,
        );
        emit_identifier_matches(
            doc,
            from_kind,
            &ids.doi,
            &doi_idx,
            "cross_vault_cites_doi",
            "doi:",
            attached,
            acc,
        );
        emit_identifier_matches(
            doc,
            from_kind,
            &ids.repos,
            &repo_idx,
            "cross_vault_links_repo",
            "github.com/",
            attached,
            acc,
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn emit_identifier_matches(
    primary_doc: &extract::DocumentInput,
    from_kind: mneme_core::RecordKind,
    ids: &BTreeSet<String>,
    index: &BTreeMap<String, Vec<AttachedTarget>>,
    relation_type: &str,
    display_prefix: &str,
    attached: &AttachedVault,
    acc: &mut CrossVaultAccumulator,
) {
    for id in ids {
        let Some(targets) = index.get(id) else {
            continue;
        };
        for target in targets {
            let mut props = BTreeMap::new();
            props.insert(
                "source-document".to_owned(),
                primary_doc.document_id.to_hex(),
            );
            props.insert(
                "shared-identifier".to_owned(),
                format!("{display_prefix}{id}"),
            );
            insert_cross_vault_relation(
                acc,
                relation_type,
                id,
                primary_doc.entity_id,
                from_kind,
                attached,
                target,
                props,
            );
        }
    }
}

type IdentifierIndex = (
    BTreeMap<String, Vec<AttachedTarget>>,
    BTreeMap<String, Vec<AttachedTarget>>,
    BTreeMap<String, Vec<AttachedTarget>>,
);

fn index_attached_identifiers(
    attached: &AttachedVault,
    attached_docs: &[extract::DocumentInput],
) -> IdentifierIndex {
    let mut by_arxiv: BTreeMap<String, Vec<AttachedTarget>> = BTreeMap::new();
    let mut by_doi: BTreeMap<String, Vec<AttachedTarget>> = BTreeMap::new();
    let mut by_repo: BTreeMap<String, Vec<AttachedTarget>> = BTreeMap::new();

    for doc in attached_docs {
        let ids = extract_doc_identifiers(doc);
        for arxiv in ids.arxiv {
            by_arxiv.entry(arxiv).or_default().push(AttachedTarget {
                record_id: doc.entity_id,
                entity_type: "external_document",
                label: doc.title.clone(),
                document_id: Some(doc.document_id),
            });
        }
        for doi in ids.doi {
            by_doi.entry(doi).or_default().push(AttachedTarget {
                record_id: doc.entity_id,
                entity_type: "external_document",
                label: doc.title.clone(),
                document_id: Some(doc.document_id),
            });
        }
        for repo in ids.repos {
            by_repo.entry(repo).or_default().push(AttachedTarget {
                record_id: doc.entity_id,
                entity_type: "external_document",
                label: doc.title.clone(),
                document_id: Some(doc.document_id),
            });
        }
    }

    for entity in &attached.entities.inputs {
        let lower = entity.label.to_ascii_lowercase();
        let mut ids = DocIdentifiers::default();
        extract_arxiv_ids(&lower, &mut ids.arxiv);
        extract_doi_ids(&lower, &mut ids.doi);
        extract_github_repos(&lower, &mut ids.repos);
        for arxiv in ids.arxiv {
            by_arxiv.entry(arxiv).or_default().push(AttachedTarget {
                record_id: entity.entity_id,
                entity_type: "external_entity",
                label: entity.label.clone(),
                document_id: None,
            });
        }
        for doi in ids.doi {
            by_doi.entry(doi).or_default().push(AttachedTarget {
                record_id: entity.entity_id,
                entity_type: "external_entity",
                label: entity.label.clone(),
                document_id: None,
            });
        }
        for repo in ids.repos {
            by_repo.entry(repo).or_default().push(AttachedTarget {
                record_id: entity.entity_id,
                entity_type: "external_entity",
                label: entity.label.clone(),
                document_id: None,
            });
        }
    }
    (by_arxiv, by_doi, by_repo)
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
                props.insert("source-document".to_owned(), doc.document_id.to_hex());
                props.insert("span-start".to_owned(), start.to_string());
                props.insert("span-end".to_owned(), end.to_string());
                props.insert("matched-label".to_owned(), entity.label.clone());
                let target = AttachedTarget {
                    record_id: entity.entity_id,
                    entity_type: "external_entity",
                    label: entity.label.clone(),
                    document_id: None,
                };
                insert_cross_vault_relation(
                    acc,
                    "cross_vault_mentions",
                    needle,
                    doc.entity_id,
                    from_kind,
                    attached,
                    &target,
                    props,
                );
            }
        }
    }

    let primary_candidates = eligible_mention_entities(primary_entities);
    for attached_doc in attached_docs {
        let lower = attached_doc.text.to_ascii_lowercase();
        let target = AttachedTarget {
            record_id: attached_doc.entity_id,
            entity_type: "external_document",
            label: attached_doc.title.clone(),
            document_id: Some(attached_doc.document_id),
        };
        for (entity, needle) in &primary_candidates {
            if let Some((start, end)) = find_word_boundary_match(&lower, needle) {
                let mut props = BTreeMap::new();
                props.insert("matched-label".to_owned(), entity.label.clone());
                props.insert("attached-span-start".to_owned(), start.to_string());
                props.insert("attached-span-end".to_owned(), end.to_string());
                insert_cross_vault_relation(
                    acc,
                    "cross_vault_mentioned_by",
                    needle,
                    entity.entity_id,
                    mneme_core::RecordKind::Entity,
                    attached,
                    &target,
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
    let total_docs = primary_count + attached_docs.len();
    let (vectors, norms, attached_inverted) =
        build_cross_vault_tfidf(primary_docs, attached_docs, total_docs);

    for (primary_idx, primary_vec) in vectors[..primary_count].iter().enumerate() {
        if norms[primary_idx] == 0.0 {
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
                let denom = norms[primary_idx] * norms[primary_count + attached_idx];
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

        let primary_doc = &primary_docs[primary_idx];
        let from_kind = endpoint_kind(primary_doc.entity_id, primary_doc_endpoints);
        for (cosine, attached_idx) in scored.into_iter().take(config.top_k) {
            let attached_doc = &attached_docs[attached_idx];
            let shared = top_shared_terms(primary_vec, &vectors[primary_count + attached_idx]);
            let mut props = BTreeMap::new();
            props.insert(
                "source-document".to_owned(),
                primary_doc.document_id.to_hex(),
            );
            props.insert("cosine".to_owned(), format!("{cosine:.3}"));
            props.insert("shared-terms".to_owned(), shared.join(", "));
            let target = AttachedTarget {
                record_id: attached_doc.entity_id,
                entity_type: "external_document",
                label: attached_doc.title.clone(),
                document_id: Some(attached_doc.document_id),
            };
            insert_cross_vault_relation(
                acc,
                "cross_vault_lexically_similar",
                "lexical",
                primary_doc.entity_id,
                from_kind,
                attached,
                &target,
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
    total_docs: usize,
) -> TfidfIndex {
    let mut term_freqs: Vec<BTreeMap<String, usize>> = Vec::with_capacity(total_docs);
    let mut doc_freq: BTreeMap<String, usize> = BTreeMap::new();
    for doc in primary_docs.iter().chain(attached_docs.iter()) {
        let mut tf: BTreeMap<String, usize> = BTreeMap::new();
        for token in tokenize_text(&doc.title)
            .into_iter()
            .chain(tokenize_text(&doc.text))
        {
            *tf.entry(token).or_insert(0) += 1;
        }
        for term in tf.keys() {
            *doc_freq.entry(term.clone()).or_insert(0) += 1;
        }
        term_freqs.push(tf);
    }

    let primary_count = primary_docs.len();
    let max_df = ((total_docs as f64) * 0.50).ceil() as usize;
    let n_f64 = total_docs as f64;
    let mut vectors: Vec<BTreeMap<String, f64>> = Vec::with_capacity(total_docs);
    let mut norms: Vec<f64> = Vec::with_capacity(total_docs);
    let mut attached_inverted: BTreeMap<String, Vec<(usize, f64)>> = BTreeMap::new();

    for (idx, tf) in term_freqs.iter().enumerate() {
        let mut vec_map = BTreeMap::new();
        let mut norm_sq = 0.0_f64;
        for (term, &count) in tf {
            let df = doc_freq.get(term).copied().unwrap_or(0);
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
        if norm > 0.0 && idx >= primary_count {
            let attached_idx = idx - primary_count;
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
    let mut pairs: Vec<(f64, String)> = left
        .iter()
        .filter_map(|(term, &lw)| right.get(term).map(|&rw| (lw * rw, term.clone())))
        .collect();
    pairs.sort_by(|a, b| b.0.total_cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    pairs
        .into_iter()
        .take(MAX_SHARED_TERMS)
        .map(|(_, term)| term)
        .collect()
}

fn tokenize_text(text: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    for ch in text.chars() {
        let lower = ch.to_ascii_lowercase();
        if lower.is_ascii_alphanumeric() || matches!(lower, '_' | '-') {
            current.push(lower);
        } else {
            flush_token(&mut current, &mut tokens);
        }
    }
    flush_token(&mut current, &mut tokens);
    tokens
}

fn flush_token(current: &mut String, tokens: &mut Vec<String>) {
    if current.is_empty() {
        return;
    }
    let trimmed = current.trim_matches(['-', '_']);
    if trimmed.len() >= 3
        && trimmed
            .chars()
            .next()
            .is_some_and(|ch| ch.is_ascii_alphabetic())
        && CROSS_VAULT_STOP_WORDS.binary_search(&trimmed).is_err()
    {
        tokens.push(trimmed.to_owned());
    }
    current.clear();
}

fn extract_doc_identifiers(doc: &extract::DocumentInput) -> DocIdentifiers {
    let mut ids = DocIdentifiers::default();
    let combined = format!("{}\n{}", doc.title, doc.text).to_ascii_lowercase();
    extract_arxiv_ids(&combined, &mut ids.arxiv);
    extract_doi_ids(&combined, &mut ids.doi);
    extract_github_repos(&combined, &mut ids.repos);
    ids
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
        let mut offset_bytes = 0;
        while let Some(pos) = lower[offset_bytes..].find(prefix) {
            let start = offset_bytes + pos + prefix.len();
            if let Some(id) = parse_arxiv_digits(&lower[start..]) {
                out.insert(id);
            }
            offset_bytes = start;
        }
    }
    let bytes = lower.as_bytes();
    for prefix in ["arxiv:", "arxiv-"] {
        let mut offset_bytes = 0;
        while let Some(pos) = lower[offset_bytes..].find(prefix) {
            let abs_pos = offset_bytes + pos;
            let is_boundary_ok = abs_pos == 0 || !bytes[abs_pos - 1].is_ascii_alphanumeric();
            let after_prefix = abs_pos + prefix.len();
            if is_boundary_ok {
                let tail = if prefix == "arxiv:" {
                    lower[after_prefix..].trim_start_matches(' ')
                } else {
                    &lower[after_prefix..]
                };
                if let Some(id) = parse_arxiv_digits(tail) {
                    out.insert(id);
                }
            }
            offset_bytes = after_prefix;
        }
    }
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
    Some(tail[..5 + suffix_len].to_owned())
}

fn extract_doi_ids(lower: &str, out: &mut BTreeSet<String>) {
    let bytes = lower.as_bytes();
    for prefix in ["doi.org/", "dx.doi.org/", "doi:"] {
        let mut offset_bytes = 0;
        while let Some(pos) = lower[offset_bytes..].find(prefix) {
            let abs_pos = offset_bytes + pos;
            let is_boundary_ok = abs_pos == 0 || !bytes[abs_pos - 1].is_ascii_alphanumeric();
            let after_prefix = abs_pos + prefix.len();
            if is_boundary_ok {
                let tail = if prefix == "doi:" {
                    lower[after_prefix..].trim_start_matches(' ')
                } else {
                    &lower[after_prefix..]
                };
                if let Some(doi) = parse_doi_token(tail) {
                    out.insert(doi);
                }
            }
            offset_bytes = after_prefix;
        }
    }
}

fn parse_doi_token(tail: &str) -> Option<String> {
    let rest = tail.strip_prefix("10.")?;
    let end = tail
        .find(|ch: char| {
            ch.is_whitespace() || matches!(ch, '<' | '>' | '(' | ')' | '[' | ']' | '"' | '\'' | '`')
        })
        .unwrap_or(tail.len());
    let candidate = tail[..end].trim_end_matches(['.', ',', ';', ':', '!', '?']);
    let slash_pos = rest.find('/')?;
    if !(4..=9).contains(&slash_pos) || !rest[..slash_pos].bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let min_len = 3 + slash_pos + 2;
    (candidate.len() >= min_len).then(|| candidate.to_owned())
}

fn extract_github_repos(lower: &str, out: &mut BTreeSet<String>) {
    let prefix = "github.com/";
    let bytes = lower.as_bytes();
    let mut offset_bytes = 0;
    while let Some(pos) = lower[offset_bytes..].find(prefix) {
        let abs_pos = offset_bytes + pos;
        let is_boundary_ok = abs_pos == 0 || !bytes[abs_pos - 1].is_ascii_alphanumeric();
        let after_prefix = abs_pos + prefix.len();
        if is_boundary_ok {
            let tail = &lower[after_prefix..];
            let end = tail
                .find(|ch: char| {
                    ch.is_whitespace()
                        || matches!(ch, '<' | '>' | '(' | ')' | '[' | ']' | '"' | '\'' | '`')
                })
                .unwrap_or(tail.len());
            let path = tail[..end].trim_end_matches(['.', ',', ';', ':', '!', '?']);
            if let Some(repo) = parse_github_owner_repo(path) {
                out.insert(repo);
            }
        }
        offset_bytes = after_prefix;
    }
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
    let mut offset_bytes = 0;
    let bytes = haystack.as_bytes();
    while let Some(pos) = haystack[offset_bytes..].find(needle) {
        let start = offset_bytes + pos;
        let end = start + needle.len();
        let is_before_ok = start == 0 || !bytes[start - 1].is_ascii_alphanumeric();
        let is_after_ok = end == bytes.len() || !bytes[end].is_ascii_alphanumeric();
        if is_before_ok && is_after_ok {
            return Some((start, end));
        }
        offset_bytes = start + 1;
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

fn relation_properties_value(properties: &BTreeMap<String, String>) -> mneme_core::Value {
    mneme_core::Value::symbol_dictionary(properties.iter().map(|(k, v)| {
        let val = if k == "status" {
            mneme_core::Value::symbol(v.clone())
        } else {
            mneme_core::Value::string(v.clone())
        };
        (mneme_core::Symbol::from(k.as_str()), val)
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
    let var = |name: &str| {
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
    };
    let const_sym = |val: &str| {
        mneme_core::Value::symbol_dictionary([
            (
                mneme_core::Symbol::from("kind"),
                mneme_core::Value::symbol("constant"),
            ),
            (
                mneme_core::Symbol::from("value"),
                mneme_core::Value::symbol(val),
            ),
        ])
    };
    let atom = |pred: &str, terms: Vec<mneme_core::Value>| {
        mneme_core::Value::symbol_dictionary([
            (
                mneme_core::Symbol::from("predicate"),
                mneme_core::Value::string(pred),
            ),
            (
                mneme_core::Symbol::from("terms"),
                mneme_core::Value::sequence(terms),
            ),
        ])
    };
    let pos = |a: mneme_core::Value| {
        mneme_core::Value::symbol_dictionary([
            (
                mneme_core::Symbol::from("kind"),
                mneme_core::Value::symbol("positive"),
            ),
            (mneme_core::Symbol::from("atom"), a),
        ])
    };
    let rule = |id: &str, head: mneme_core::Value, body: Vec<mneme_core::Value>| {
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
    };

    let bundle_val = mneme_core::Value::symbol_dictionary([
        (
            mneme_core::Symbol::from("id"),
            mneme_core::Value::string("builtin-auto-relations"),
        ),
        (
            mneme_core::Symbol::from("version"),
            mneme_core::Value::string("1"),
        ),
        (
            mneme_core::Symbol::from("schema-version"),
            mneme_core::Value::integer(3),
        ),
        (
            mneme_core::Symbol::from("base-predicates"),
            mneme_core::Value::symbol_dictionary([
                (
                    mneme_core::Symbol::from("entity"),
                    mneme_core::Value::integer(3),
                ),
                (
                    mneme_core::Symbol::from("relation"),
                    mneme_core::Value::integer(3),
                ),
            ]),
        ),
        (
            mneme_core::Symbol::from("complete-predicates"),
            mneme_core::Value::sequence(vec![
                mneme_core::Value::string("entity"),
                mneme_core::Value::string("relation"),
            ]),
        ),
        (
            mneme_core::Symbol::from("rules"),
            mneme_core::Value::sequence(vec![
                rule(
                    "shared-repo",
                    atom("shared_artifact", vec![var("A"), var("B"), var("Target")]),
                    vec![
                        pos(atom(
                            "relation",
                            vec![const_sym("links_repo"), var("A"), var("Target")],
                        )),
                        pos(atom(
                            "relation",
                            vec![const_sym("links_repo"), var("B"), var("Target")],
                        )),
                    ],
                ),
                rule(
                    "shared-paper",
                    atom("shared_artifact", vec![var("A"), var("B"), var("Target")]),
                    vec![
                        pos(atom(
                            "relation",
                            vec![const_sym("cites_arxiv"), var("A"), var("Target")],
                        )),
                        pos(atom(
                            "relation",
                            vec![const_sym("cites_arxiv"), var("B"), var("Target")],
                        )),
                    ],
                ),
                rule(
                    "co-author",
                    atom("co_author", vec![var("A"), var("B"), var("Author")]),
                    vec![
                        pos(atom(
                            "relation",
                            vec![const_sym("authored_by"), var("A"), var("Author")],
                        )),
                        pos(atom(
                            "relation",
                            vec![const_sym("authored_by"), var("B"), var("Author")],
                        )),
                    ],
                ),
            ]),
        ),
    ]);
    mneme_api::parse_bundle(&bundle_val, &mneme_core::Path::root())
        .map_err(|error| crate::CliError::Message(crate::api_error_text(&error)))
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
