//! Automatic deterministic relation discovery + optional Datalog closure
//! (`mneme memory discover-relations`).
//!
//! Commits every discovered entity and relation strictly as `proposed` records
//! with exact source-document and byte-span provenance. Never auto-promotes
//! beliefs or modifies existing accepted assertions. Attached vaults (`--attach`)
//! are opened strictly read-only and are never mutated.

pub(crate) mod consolidate;
pub(crate) mod cursor;
pub(crate) mod datalog;
pub(crate) mod extract;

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
    /// Run the built-in Datalog closure query (`shared_artifact`, `co_author`,
    /// `topic_cooccurs`, transitive `connected`, violation flags, and gap views) after discovery.
    #[arg(long)]
    pub(crate) run_datalog: bool,
    /// Run Tier 3 neighborhood-pair consolidation (`extends`, `contradicts`, `supports`,
    /// `supersedes`, `implements`, `same_concept`) with verbatim-quote verification.
    #[arg(long)]
    pub(crate) consolidate_pairs: bool,
    /// Maximum candidate document pairs evaluated during Tier 3 pair consolidation.
    #[arg(long, default_value_t = consolidate::DEFAULT_MAX_PAIRS)]
    pub(crate) max_pairs: usize,
    /// Operator-owned model extractor config for Tier 3 neighborhood-pair consolidation.
    #[arg(long, requires = "model_progress")]
    pub(crate) model_config: Option<std::path::PathBuf>,
    /// Durable content-free attempt ledger paired with `--model-config`.
    #[arg(long, requires = "model_config")]
    pub(crate) model_progress: Option<std::path::PathBuf>,
    /// Enable Tier 4 standalone incremental revision-cursor persistence so repeated runs
    /// process only documents and entities committed since the stored cursor.
    #[arg(long)]
    pub(crate) incremental: bool,
    /// Optional explicit cursor job key (defaults to `discover-relations:<scope>`).
    #[arg(long)]
    pub(crate) cursor_key: Option<String>,
    /// Ignore any previously saved incremental cursor and rescan the full scope.
    #[arg(long)]
    pub(crate) reset_cursor: bool,
    /// Attach a read-only secondary vault as `<VAULT_ROOT>:<SCOPE>` for cross-vault discovery.
    /// Repeat the option to attach multiple vaults.
    #[arg(long = "attach", value_name = "VAULT_ROOT:SCOPE")]
    pub(crate) attach: Vec<String>,
    /// Refuse unless the workspace head is exactly this revision; the commit
    /// then uses it as its base, so a move before the commit is refused too.
    #[arg(long, value_name = "REVISION")]
    pub(crate) expected_base: Option<String>,
}

pub(crate) struct CollectedEntities {
    pub(crate) inputs: Vec<extract::EntityInput>,
    pub(crate) by_external_id: std::collections::BTreeMap<String, mneme_core::RecordId>,
}

#[derive(Default)]
pub(crate) struct CollectedDocuments {
    pub(crate) inputs: Vec<extract::DocumentInput>,
    pub(crate) fallback_entity_documents: usize,
    pub(crate) document_endpoint_ids: std::collections::BTreeSet<mneme_core::RecordId>,
}

impl CollectedDocuments {
    fn push_document(
        &mut self,
        workspace: &mneme_store::Workspace,
        doc: mneme_store::DocumentMetadata,
        entities_by_external_id: &std::collections::BTreeMap<String, mneme_core::RecordId>,
    ) -> Result<(), crate::CliError> {
        let Some((input, fallback_entity)) =
            resolved_document_input(workspace, doc, entities_by_external_id)
        else {
            return Ok(());
        };
        if let Some(entity_id) = fallback_entity {
            self.fallback_entity_documents = self.fallback_entity_documents.saturating_add(1);
            self.document_endpoint_ids.insert(entity_id);
        }
        self.inputs.push(input);
        Ok(())
    }
}

fn resolved_document_input(
    workspace: &mneme_store::Workspace,
    doc: mneme_store::DocumentMetadata,
    entities_by_external_id: &std::collections::BTreeMap<String, mneme_core::RecordId>,
) -> Option<(extract::DocumentInput, Option<mneme_core::RecordId>)> {
    let record = workspace.current_record(doc.record_id).ok()??;
    let (text, source_revision_id, source_revision_rev) = read_document_source(workspace, &doc)?;
    let (entity_id, used_fallback) =
        resolve_document_entity(&doc, &record, entities_by_external_id);
    let input = extract::DocumentInput {
        entity_id,
        document_id: doc.record_id,
        path: doc.path,
        source_revision_id: Some(source_revision_id),
        source_revision_rev: Some(source_revision_rev),
        title: doc.title,
        text,
    };
    Some((input, used_fallback.then_some(entity_id)))
}

struct AttachedVault {
    root_display: String,
    scope: mneme_core::ScopeId,
    revision: mneme_core::WorkspaceRevisionId,
    entities: CollectedEntities,
    documents: CollectedDocuments,
}

type BridgeProperties = std::collections::BTreeMap<&'static str, String>;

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
    arxiv: std::collections::BTreeSet<String>,
    doi: std::collections::BTreeSet<String>,
    repos: std::collections::BTreeSet<String>,
}

#[derive(Clone, Copy)]
struct AttachedTarget<'a> {
    vault: &'a AttachedVault,
    record_id: mneme_core::RecordId,
    entity_type: &'static str,
    label: &'a str,
    document_id: Option<mneme_core::RecordId>,
}

impl<'a> AttachedTarget<'a> {
    fn document(vault: &'a AttachedVault, doc: &'a extract::DocumentInput) -> Self {
        Self {
            vault,
            record_id: doc.entity_id,
            entity_type: "external_document",
            label: &doc.title,
            document_id: Some(doc.document_id),
        }
    }

    fn entity(vault: &'a AttachedVault, entity: &'a extract::EntityInput) -> Self {
        Self {
            vault,
            record_id: entity.entity_id,
            entity_type: "external_entity",
            label: &entity.label,
            document_id: None,
        }
    }
}

#[derive(Default)]
struct CrossVaultAccumulator {
    entities: std::collections::BTreeMap<mneme_core::RecordId, CrossVaultEntity>,
    relations: std::collections::BTreeMap<mneme_core::RecordId, CrossVaultRelation>,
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

    let mut workspace = open_discovery_workspace(&root, &options)?;
    let base_revision = workspace
        .current_revision()
        .map_err(|error| crate::CliError::Message(error.to_string()))?;
    require_expected_base(base_revision, options.expected_base.as_deref())?;

    let existing_entities = collect_entities_indexed(&workspace, &scope)?;
    let documents =
        collect_documents_indexed(&workspace, &scope, &existing_entities.by_external_id)?;

    let incremental_session = if options.incremental {
        let cursor_key = options
            .cursor_key
            .clone()
            .unwrap_or_else(|| format!("discover-relations:{scope}"));
        Some(cursor::IncrementalSession::open(
            &workspace,
            &scope,
            cursor::CursorRequest {
                job_id: &cursor_key,
                base_revision,
                dry_run: options.dry_run,
                reset_cursor: options.reset_cursor,
            },
            &documents.inputs,
        )?)
    } else {
        None
    };

    let (mut plan, cross_vault) = discovery_plan(
        &documents,
        &existing_entities,
        &attached_vaults,
        &options,
        incremental_session.as_ref().and_then(|s| s.filter.as_ref()),
    );

    let consolidation_outcome = if options.consolidate_pairs || options.model_config.is_some() {
        let outcome = run_tier3_pair_consolidation(
            &documents.inputs,
            &plan.relations,
            &options,
            incremental_session.as_ref().and_then(|s| s.filter.as_ref()),
        )?;
        merge_pair_proposals(&mut plan.relations, &outcome.proposals);
        Some(outcome)
    } else {
        None
    };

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

    if let Some(session) = incremental_session.as_ref()
        && !options.dry_run
    {
        session.save(&workspace, &scope, committed_revision)?;
    }

    let datalog_summary = if options.run_datalog {
        Some(
            datalog::run_builtin_datalog(&mut workspace, &scope, committed_revision, limits)?
                .to_json(),
        )
    } else {
        None
    };

    debug_assert!(committed || committed_revision == base_revision);
    debug_assert!(!options.dry_run || !committed);
    let output = build_report_json(ReportInputs {
        scope: &scope,
        base_revision,
        committed_revision,
        dry_run: options.dry_run,
        committed,
        documents: &documents,
        documents_scanned: incremental_session
            .as_ref()
            .map_or(documents.inputs.len(), |s| s.changed_documents),
        plan: &plan,
        attached_vaults: &attached_vaults,
        cross_vault: &cross_vault,
        pending: &pending,
        datalog_summary,
        consolidation_summary: consolidation_outcome.as_ref().map(consolidation_json),
        incremental_summary: incremental_session
            .as_ref()
            .map(|s| s.to_json(committed_revision)),
    });
    crate::print_json(&output)?;
    Ok(std::process::ExitCode::SUCCESS)
}

fn run_tier3_pair_consolidation(
    documents: &[extract::DocumentInput],
    tier1_relations: &[extract::ProposedRelation],
    options: &DiscoverOptions,
    delta_filter: Option<&extract::IncrementalFilter>,
) -> Result<consolidate::PairConsolidationOutcome, crate::CliError> {
    let mut pairs =
        consolidate::collect_candidate_pairs(documents, tier1_relations, &[], options.max_pairs);
    if let Some(filter) = delta_filter {
        pairs.retain(|pair| {
            let left_changed = documents
                .get(pair.left_index)
                .is_some_and(|doc| filter.changed_documents.contains(&doc.document_id));
            let right_changed = documents
                .get(pair.right_index)
                .is_some_and(|doc| filter.changed_documents.contains(&doc.document_id));
            left_changed || right_changed
        });
    }
    match (
        options.model_config.as_deref(),
        options.model_progress.as_deref(),
    ) {
        (Some(config), Some(progress)) => {
            if let Some(parent) = progress.parent()
                && !parent.as_os_str().is_empty()
                && !options.dry_run
            {
                std::fs::create_dir_all(parent).map_err(store_error)?;
            }
            let (extractor, control) = crate::consolidatecmd::load_model_extractor(config)?;
            let outcome =
                consolidate::consolidate_pairs_with_model(documents, &pairs, &extractor, &control);
            if !options.dry_run {
                let progress_summary = serde_json::json!({
                    "mode": outcome.mode,
                    "pairsConsidered": outcome.pairs_considered,
                    "proposals": outcome.proposals.len(),
                    "rejections": outcome.rejections.len(),
                });
                let bytes = serde_json::to_vec(&progress_summary).map_err(store_error)?;
                std::fs::write(progress, bytes).map_err(store_error)?;
            }
            Ok(outcome)
        }
        (None, None) => Ok(consolidate::consolidate_pairs_deterministic(
            documents, &pairs,
        )),
        _ => Err(crate::CliError::Message(
            "--model-config and --model-progress must be supplied together".to_owned(),
        )),
    }
}

fn merge_pair_proposals(
    relations: &mut Vec<extract::ProposedRelation>,
    proposals: &[consolidate::PairProposal],
) {
    let mut existing: std::collections::BTreeSet<mneme_core::RecordId> =
        relations.iter().map(|rel| rel.record_id).collect();
    for proposal in proposals {
        if existing.insert(proposal.relation.record_id) {
            relations.push(proposal.relation.clone());
        }
    }
}

fn consolidation_json(outcome: &consolidate::PairConsolidationOutcome) -> serde_json::Value {
    let mut by_type = std::collections::BTreeMap::new();
    for proposal in &outcome.proposals {
        increment(&mut by_type, proposal.kind.name());
    }
    serde_json::json!({
        "mode": outcome.mode,
        "pairsConsidered": outcome.pairs_considered,
        "proposals": outcome.proposals.len(),
        "proposalsByType": by_type,
        "rejections": outcome.rejections,
        "accepted": false,
    })
}

fn open_discovery_workspace(
    root: &std::path::Path,
    options: &DiscoverOptions,
) -> Result<mneme_store::Workspace, crate::CliError> {
    if options.dry_run {
        mneme_store::Workspace::open_read_only(root, crate::workspace_config())
            .map_err(|error| crate::CliError::Message(error.to_string()))
    } else {
        crate::open_workspace(root)
    }
}

/// Refuse to discover against any head but the one a caller pinned.
fn require_expected_base(
    base: mneme_core::WorkspaceRevisionId,
    expected: Option<&str>,
) -> Result<(), crate::CliError> {
    let Some(text) = expected else {
        return Ok(());
    };
    let expected = mneme_core::WorkspaceRevisionId::from_hex(text).map_err(|_| {
        crate::CliError::Message(format!(
            "--expected-base {text:?} is not a 32-digit workspace revision"
        ))
    })?;
    if base != expected {
        return Err(crate::CliError::Message(format!(
            "workspace head {} is not the expected base {}",
            base.to_hex(),
            expected.to_hex()
        )));
    }
    Ok(())
}

fn discovery_plan(
    documents: &CollectedDocuments,
    entities: &CollectedEntities,
    attached_vaults: &[AttachedVault],
    options: &DiscoverOptions,
    delta_filter: Option<&extract::IncrementalFilter>,
) -> (extract::DiscoveryPlan, CrossVaultPlan) {
    let config = extract::DiscoveryConfig {
        min_cosine: options.min_cosine,
        top_k: options.top_k,
        max_documents: 4096,
    };
    let plan = match delta_filter {
        Some(filter) => extract::discover_relations_incremental(
            &documents.inputs,
            &entities.inputs,
            &config,
            filter,
        ),
        None => extract::discover_relations(&documents.inputs, &entities.inputs, &config),
    };
    let cross_vault = discover_cross_vault_relations(documents, entities, attached_vaults, &config);
    (plan, cross_vault)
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
    documents_scanned: usize,
    plan: &'a extract::DiscoveryPlan,
    attached_vaults: &'a [AttachedVault],
    cross_vault: &'a CrossVaultPlan,
    pending: &'a PendingDiscoveries<'a>,
    datalog_summary: Option<serde_json::Value>,
    consolidation_summary: Option<serde_json::Value>,
    incremental_summary: Option<serde_json::Value>,
}

struct CommitContext<'a> {
    scope: &'a mneme_core::ScopeId,
    base_revision: mneme_core::WorkspaceRevisionId,
    document_endpoint_ids: &'a std::collections::BTreeSet<mneme_core::RecordId>,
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
        let drafts: Vec<mneme_store::RecordDraft> = self
            .entities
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
            .collect();
        debug_assert_eq!(
            drafts.len(),
            self.entity_count().saturating_add(self.relation_count())
        );
        debug_assert_eq!(
            self.entities
                .len()
                .saturating_add(self.external_entities.len()),
            self.entity_count()
        );
        drafts
    }
}

fn maybe_commit_discoveries(
    workspace: &mut mneme_store::Workspace,
    options: &DiscoverOptions,
    pending: &PendingDiscoveries<'_>,
    context: CommitContext<'_>,
) -> Result<(mneme_core::WorkspaceRevisionId, bool), crate::CliError> {
    let has_discoveries = pending.entity_count() > 0 || pending.relation_count() > 0;
    if options.dry_run || !has_discoveries {
        return Ok((context.base_revision, false));
    }
    let drafts = pending.drafts(&context);
    debug_assert_eq!(
        drafts.len(),
        pending
            .entity_count()
            .saturating_add(pending.relation_count())
    );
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
    debug_assert!(pending.entity_count() > 0 || pending.relation_count() > 0);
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
    let counts_by_type = relation_type_counts(inputs.pending);
    let attached_json = attached_vaults_json(inputs.attached_vaults);
    let discovered_entities = inputs
        .plan
        .entities
        .len()
        .saturating_add(inputs.cross_vault.entities.len());
    let discovered_relations = inputs
        .plan
        .relations
        .len()
        .saturating_add(inputs.cross_vault.relations.len());
    debug_assert!(inputs.pending.entity_count() <= discovered_entities);
    debug_assert!(inputs.pending.relation_count() <= discovered_relations);
    serde_json::json!({
        "scope": inputs.scope.to_string(),
        "baseRevision": inputs.base_revision.to_hex(),
        "revision": inputs.committed_revision.to_hex(),
        "dryRun": inputs.dry_run,
        "committed": inputs.committed,
        "documentsScanned": inputs.documents_scanned,
        "fallbackEntityDocuments": inputs.documents.fallback_entity_documents,
        "discoveredEntities": discovered_entities,
        "discoveredRelations": discovered_relations,
        "newEntities": inputs.pending.entity_count(),
        "newRelations": inputs.pending.relation_count(),
        "newRelationsByType": counts_by_type,
        "attachedVaults": attached_json,
        "crossVaultRelations": inputs.cross_vault.relations.len(),
        "newCrossVaultRelations": inputs.pending.external_relations.len(),
        "datalog": inputs.datalog_summary,
        "consolidation": inputs.consolidation_summary,
        "incremental": inputs.incremental_summary,
    })
}

fn relation_type_counts<'a>(
    pending: &'a PendingDiscoveries<'_>,
) -> std::collections::BTreeMap<&'a str, usize> {
    let relation_types = pending
        .relations
        .iter()
        .map(|entry| entry.relation_type.as_str())
        .chain(
            pending
                .external_relations
                .iter()
                .map(|entry| entry.relation_type.as_str()),
        );
    let mut counts_by_type = std::collections::BTreeMap::new();
    for relation_type in relation_types {
        increment(&mut counts_by_type, relation_type);
    }
    counts_by_type
}

fn attached_vaults_json(attached_vaults: &[AttachedVault]) -> Vec<serde_json::Value> {
    attached_vaults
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
        .collect()
}

fn increment<K: Ord>(counts: &mut std::collections::BTreeMap<K, usize>, key: K) {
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

pub(crate) fn record_exists_or_suppressed(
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
        attached.push(load_attached_vault(spec)?);
    }
    debug_assert_eq!(attached.len(), specs.len());
    Ok(attached)
}

fn load_attached_vault(spec: &str) -> Result<AttachedVault, crate::CliError> {
    let (root, scope) = parse_attach_spec(spec)?;
    let workspace = mneme_store::Workspace::open_read_only(&root, crate::workspace_config())
        .map_err(|error| crate::CliError::Message(format!("attach {}: {error}", root.display())))?;
    let revision = workspace
        .current_revision()
        .map_err(|error| crate::CliError::Message(format!("attach {}: {error}", root.display())))?;
    let entities = collect_entities_indexed(&workspace, &scope)?;
    let documents = collect_documents_indexed(&workspace, &scope, &entities.by_external_id)?;
    Ok(AttachedVault {
        root_display: root.display().to_string(),
        scope,
        revision,
        entities,
        documents,
    })
}

fn entity_page_query(scope: &mneme_core::ScopeId) -> mneme_store::EntityQuery {
    mneme_store::EntityQuery {
        scope: Some(scope.clone()),
        entity_type: None,
        external_id: None,
        after: None,
        limit: Some(mneme_store::MAX_METADATA_PAGE_SIZE),
    }
}

fn store_error(error: impl std::fmt::Display) -> crate::CliError {
    crate::CliError::Message(error.to_string())
}

pub(crate) fn collect_entities_indexed(
    workspace: &mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
) -> Result<CollectedEntities, crate::CliError> {
    let mut inputs = Vec::new();
    let mut by_external_id = std::collections::BTreeMap::new();
    let mut query = entity_page_query(scope);
    loop {
        let page = workspace.query_entities(&query).map_err(store_error)?;
        index_entity_page(page.items, &mut inputs, &mut by_external_id);
        if !page.has_more {
            break;
        }
        query.after = page.next_after;
    }
    Ok(CollectedEntities {
        inputs,
        by_external_id,
    })
}

fn index_entity_page(
    items: Vec<mneme_store::EntityMetadata>,
    inputs: &mut Vec<extract::EntityInput>,
    by_external_id: &mut std::collections::BTreeMap<String, mneme_core::RecordId>,
) {
    inputs.reserve(items.len());
    for row in items {
        index_entity_row(row, inputs, by_external_id);
    }
}

fn index_entity_row(
    row: mneme_store::EntityMetadata,
    inputs: &mut Vec<extract::EntityInput>,
    by_external_id: &mut std::collections::BTreeMap<String, mneme_core::RecordId>,
) {
    if let Some(ext) = trimmed_external_id(row.external_id.as_deref()) {
        record_external_entity(by_external_id, ext, row.record_id);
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

fn trimmed_external_id(external_id: Option<&str>) -> Option<&str> {
    external_id.map(str::trim).filter(|value| !value.is_empty())
}

fn record_external_entity(
    by_external_id: &mut std::collections::BTreeMap<String, mneme_core::RecordId>,
    external_id: &str,
    record_id: mneme_core::RecordId,
) {
    if !by_external_id.contains_key(external_id) {
        by_external_id.insert(external_id.to_owned(), record_id);
    }
}

fn document_page_query(scope: &mneme_core::ScopeId) -> mneme_store::DocumentQuery {
    mneme_store::DocumentQuery {
        scope: Some(scope.clone()),
        path: None,
        after: None,
        limit: Some(mneme_store::MAX_METADATA_PAGE_SIZE),
    }
}

pub(crate) fn collect_documents_indexed(
    workspace: &mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
    entities_by_external_id: &std::collections::BTreeMap<String, mneme_core::RecordId>,
) -> Result<CollectedDocuments, crate::CliError> {
    let mut documents = CollectedDocuments::default();
    let mut query = document_page_query(scope);
    loop {
        let page = workspace.query_documents(&query).map_err(store_error)?;
        documents.inputs.reserve(page.items.len());
        for doc in page.items {
            documents.push_document(workspace, doc, entities_by_external_id)?;
        }
        if !page.has_more {
            break;
        }
        query.after = page.next_after;
    }
    Ok(documents)
}

fn read_document_source(
    workspace: &mneme_store::Workspace,
    doc: &mneme_store::DocumentMetadata,
) -> Option<(String, mneme_core::RecordId, mneme_core::RevisionId)> {
    let src_id = doc.source_revision_id?;
    let src_rec = workspace.current_record(src_id).ok()??;
    let content_val = src_rec.payload.get("content")?;
    let mneme_core::SourceContent::Retained(retained) =
        mneme_core::SourceContent::from_value(content_val, &mneme_core::Path::root()).ok()?
    else {
        return None;
    };
    let bytes = mneme_store::payload::read(workspace.root(), retained.digest()).ok()?;
    let text = String::from_utf8(bytes).ok()?;
    Some((text, src_rec.record_id, src_rec.revision_id))
}

/// 3-tier deterministic document entity resolution:
/// 1. Explicit `"entity"` `local-ref` on the `Document` record.
/// 2. Existing active `Entity` in scope whose `external-id` matches
///    `document:<logical_path>` or the document `RecordId` hex.
/// 3. Fallback to `record.record_id` (`used_fallback = true`).
fn resolve_document_entity(
    doc: &mneme_store::DocumentMetadata,
    record: &mneme_core::RecordEnvelope,
    entities_by_external_id: &std::collections::BTreeMap<String, mneme_core::RecordId>,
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
    let primary = PrimaryDocuments {
        documents: primary_slice,
        endpoint_ids: &primary_docs.document_endpoint_ids,
    };
    debug_assert!(primary.documents.len() <= config.max_documents);
    let primary_ids: Vec<DocIdentifiers> =
        primary_slice.iter().map(extract_doc_identifiers).collect();
    let mut acc = CrossVaultAccumulator::default();

    for attached in attached_vaults {
        let attached_slice = bounded_docs(&attached.documents.inputs, config.max_documents);
        debug_assert!(attached_slice.len() <= config.max_documents);
        discover_attached_identifier_bridges(
            primary,
            &primary_ids,
            attached,
            attached_slice,
            &mut acc,
        );
        discover_attached_entity_bridges(
            primary,
            &primary_entities.inputs,
            attached,
            attached_slice,
            &mut acc,
        );
        discover_attached_lexical_bridges(primary, attached, attached_slice, config, &mut acc);
    }
    CrossVaultPlan {
        entities: acc.entities.into_values().collect(),
        relations: acc.relations.into_values().collect(),
    }
}

/// Primary documents and the endpoint kind assigned to each.
#[derive(Clone, Copy)]
struct PrimaryDocuments<'a> {
    documents: &'a [extract::DocumentInput],
    endpoint_ids: &'a std::collections::BTreeSet<mneme_core::RecordId>,
}

impl PrimaryDocuments<'_> {
    fn kind_of(self, id: mneme_core::RecordId) -> mneme_core::RecordKind {
        endpoint_kind(id, self.endpoint_ids)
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
    document_endpoint_ids: &std::collections::BTreeSet<mneme_core::RecordId>,
) -> mneme_core::RecordKind {
    if document_endpoint_ids.contains(&id) {
        mneme_core::RecordKind::Document
    } else {
        mneme_core::RecordKind::Entity
    }
}

fn attached_locator(target: &AttachedTarget<'_>) -> String {
    let attached = target.vault;
    format!(
        "mneme-vault:{}:{}@{}",
        attached.scope,
        target.record_id.to_hex(),
        attached.revision.to_hex()
    )
}

fn ensure_cross_vault_entity(
    entities: &mut std::collections::BTreeMap<mneme_core::RecordId, CrossVaultEntity>,
    target: &AttachedTarget<'_>,
) -> mneme_core::RecordId {
    let (external_id, record_id) = cross_vault_identity(target);
    entities
        .entry(record_id)
        .or_insert_with(|| new_cross_vault_entity(&external_id, target));
    record_id
}

fn cross_vault_identity(target: &AttachedTarget<'_>) -> (String, mneme_core::RecordId) {
    let external_id = format!(
        "mneme-vault:{}:{}",
        target.vault.scope,
        target.record_id.to_hex()
    );
    let key = format!("auto-xentity:{external_id}");
    let record_id = extract::deterministic_record_id(&key);
    (external_id, record_id)
}

fn new_cross_vault_entity(external_id: &str, target: &AttachedTarget<'_>) -> CrossVaultEntity {
    let key = format!("auto-xentity:{external_id}");
    let label = if target.label.trim().is_empty() {
        target.record_id.to_hex()
    } else {
        target.label.chars().take(200).collect()
    };
    let mut properties = std::collections::BTreeMap::new();
    properties.insert("external-id", external_id.to_owned());
    set_bridge_provenance(&mut properties, target);
    CrossVaultEntity {
        record_id: extract::deterministic_record_id(&key),
        revision_id: extract::deterministic_revision_id(&format!("{key}:1")),
        entity_type: target.entity_type.to_owned(),
        label,
        properties,
    }
}

struct Bridge<'a> {
    relation_type: &'static str,
    key: &'a str,
    from: mneme_core::RecordId,
    from_kind: mneme_core::RecordKind,
}

fn set_bridge_provenance(properties: &mut BridgeProperties, target: &AttachedTarget<'_>) {
    let attached = target.vault;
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
    target: &AttachedTarget<'_>,
    bridge: Bridge<'_>,
    properties: BridgeProperties,
) {
    let stub_id = ensure_cross_vault_entity(&mut acc.entities, target);
    let key = cross_vault_relation_key(&bridge, target);
    let record_id = extract::deterministic_record_id(&key);
    acc.relations
        .entry(record_id)
        .or_insert_with(|| cross_vault_relation(&key, bridge, stub_id, target, properties));
}

fn cross_vault_relation_key(bridge: &Bridge<'_>, target: &AttachedTarget<'_>) -> String {
    format!(
        "auto-xrel:{}:{}:{}:{}:{}",
        bridge.relation_type,
        bridge.from.to_hex(),
        target.vault.scope,
        target.record_id.to_hex(),
        bridge.key,
    )
}

fn cross_vault_relation(
    key: &str,
    bridge: Bridge<'_>,
    stub_id: mneme_core::RecordId,
    target: &AttachedTarget<'_>,
    mut properties: BridgeProperties,
) -> CrossVaultRelation {
    set_bridge_provenance(&mut properties, target);
    properties.insert("attached-locator", attached_locator(target));
    CrossVaultRelation {
        record_id: extract::deterministic_record_id(key),
        revision_id: extract::deterministic_revision_id(&format!("{key}:1")),
        relation_type: bridge.relation_type.to_owned(),
        from: bridge.from,
        from_kind: bridge.from_kind,
        to: stub_id,
        properties,
    }
}

fn discover_attached_identifier_bridges(
    primary: PrimaryDocuments<'_>,
    primary_ids: &[DocIdentifiers],
    attached: &AttachedVault,
    attached_docs: &[extract::DocumentInput],
    acc: &mut CrossVaultAccumulator,
) {
    let index = index_attached_identifiers(attached, attached_docs);

    for (doc, ids) in primary.documents.iter().zip(primary_ids.iter()) {
        let from_kind = primary.kind_of(doc.entity_id);
        for matches in index.matches(ids) {
            emit_identifier_matches(doc, from_kind, matches, acc);
        }
    }
}

struct IdentifierMatch<'a> {
    ids: &'a std::collections::BTreeSet<String>,
    index: &'a IdentifierPostings<'a>,
    relation_type: &'static str,
    display_prefix: IdentifierDisplay,
}

#[derive(Clone, Copy)]
struct IdentifierDisplay(&'static str);

fn emit_identifier_matches(
    primary_doc: &extract::DocumentInput,
    from_kind: mneme_core::RecordKind,
    matches: IdentifierMatch<'_>,
    acc: &mut CrossVaultAccumulator,
) {
    for id in matches.ids {
        let Some(targets) = matches.index.get(id) else {
            continue;
        };
        for target in targets {
            let props = identifier_properties(primary_doc, id, matches.display_prefix);
            insert_cross_vault_relation(
                acc,
                target,
                identifier_bridge(primary_doc, from_kind, id, &matches),
                props,
            );
        }
    }
}

fn identifier_bridge<'a>(
    primary_doc: &extract::DocumentInput,
    from_kind: mneme_core::RecordKind,
    id: &'a str,
    matches: &IdentifierMatch<'_>,
) -> Bridge<'a> {
    Bridge {
        relation_type: matches.relation_type,
        key: id,
        from: primary_doc.entity_id,
        from_kind,
    }
}

fn identifier_properties(
    primary_doc: &extract::DocumentInput,
    id: &str,
    display_prefix: IdentifierDisplay,
) -> BridgeProperties {
    let mut props = std::collections::BTreeMap::new();
    props.insert("source-document", primary_doc.document_id.to_hex());
    props.insert("shared-identifier", format!("{}{id}", display_prefix.0));
    props
}

type IdentifierPostings<'a> = std::collections::BTreeMap<String, Vec<AttachedTarget<'a>>>;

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
        let matches = [
            identifier_match(
                &ids.arxiv,
                &self.arxiv,
                "cross_vault_cites_arxiv",
                IdentifierDisplay("arXiv:"),
            ),
            identifier_match(
                &ids.doi,
                &self.doi,
                "cross_vault_cites_doi",
                IdentifierDisplay("doi:"),
            ),
            identifier_match(
                &ids.repos,
                &self.repos,
                "cross_vault_links_repo",
                IdentifierDisplay("github.com/"),
            ),
        ];
        debug_assert!(
            matches
                .iter()
                .all(|matched| !matched.display_prefix.0.is_empty())
        );
        let relation_types: std::collections::BTreeSet<&str> = matches
            .iter()
            .map(|matched| matched.relation_type)
            .collect();
        debug_assert_eq!(relation_types.len(), matches.len());
        matches
    }
}

fn identifier_match<'a>(
    ids: &'a std::collections::BTreeSet<String>,
    index: &'a IdentifierPostings<'a>,
    relation_type: &'static str,
    display_prefix: IdentifierDisplay,
) -> IdentifierMatch<'a> {
    IdentifierMatch {
        ids,
        index,
        relation_type,
        display_prefix,
    }
}

fn index_attached_identifiers<'a>(
    attached: &'a AttachedVault,
    attached_docs: &'a [extract::DocumentInput],
) -> IdentifierIndex<'a> {
    let mut index = IdentifierIndex::default();
    for doc in attached_docs {
        index.insert(
            extract_doc_identifiers(doc),
            AttachedTarget::document(attached, doc),
        );
    }

    for entity in &attached.entities.inputs {
        let mut ids = DocIdentifiers::default();
        collect_identifiers(&entity.label.to_ascii_lowercase(), &mut ids);
        index.insert(ids, AttachedTarget::entity(attached, entity));
    }
    index
}

fn discover_attached_entity_bridges(
    primary: PrimaryDocuments<'_>,
    primary_entities: &[extract::EntityInput],
    attached: &AttachedVault,
    attached_docs: &[extract::DocumentInput],
    acc: &mut CrossVaultAccumulator,
) {
    emit_attached_entity_mentions(primary, attached, acc);
    emit_primary_entity_mentions(primary_entities, attached, attached_docs, acc);
}

fn emit_attached_entity_mentions(
    primary: PrimaryDocuments<'_>,
    attached: &AttachedVault,
    acc: &mut CrossVaultAccumulator,
) {
    let attached_candidates = eligible_mention_entities(&attached.entities.inputs);
    debug_assert!(
        attached_candidates
            .iter()
            .all(|(_, needle)| needle.len() >= MIN_MENTION_LEN)
    );
    for doc in primary.documents {
        let lower = doc.text.to_ascii_lowercase();
        debug_assert_eq!(lower.len(), doc.text.len());
        let from_kind = primary.kind_of(doc.entity_id);
        for (entity, needle) in &attached_candidates {
            let search = WordSearch {
                haystack: &lower,
                needle,
            };
            if let Some(span) = find_word_boundary_match(search) {
                let target = AttachedTarget::entity(attached, entity);
                insert_cross_vault_relation(
                    acc,
                    &target,
                    attached_mention_bridge(doc, needle, from_kind),
                    attached_mention_properties(doc, span, &entity.label),
                );
            }
        }
    }
}

fn emit_primary_entity_mentions(
    primary_entities: &[extract::EntityInput],
    attached: &AttachedVault,
    attached_docs: &[extract::DocumentInput],
    acc: &mut CrossVaultAccumulator,
) {
    let primary_candidates = eligible_mention_entities(primary_entities);
    debug_assert!(
        primary_candidates
            .iter()
            .all(|(_, needle)| needle.len() >= MIN_MENTION_LEN)
    );
    for attached_doc in attached_docs {
        let lower = attached_doc.text.to_ascii_lowercase();
        debug_assert_eq!(lower.len(), attached_doc.text.len());
        let target = AttachedTarget::document(attached, attached_doc);
        for (entity, needle) in &primary_candidates {
            let search = WordSearch {
                haystack: &lower,
                needle,
            };
            if let Some(span) = find_word_boundary_match(search) {
                insert_cross_vault_relation(
                    acc,
                    &target,
                    primary_mention_bridge(entity, needle),
                    primary_mention_properties(span, &entity.label),
                );
            }
        }
    }
}

fn attached_mention_bridge<'a>(
    doc: &extract::DocumentInput,
    needle: &'a str,
    from_kind: mneme_core::RecordKind,
) -> Bridge<'a> {
    Bridge {
        relation_type: "cross_vault_mentions",
        key: needle,
        from: doc.entity_id,
        from_kind,
    }
}

fn primary_mention_bridge<'a>(entity: &extract::EntityInput, needle: &'a str) -> Bridge<'a> {
    Bridge {
        relation_type: "cross_vault_mentioned_by",
        key: needle,
        from: entity.entity_id,
        from_kind: mneme_core::RecordKind::Entity,
    }
}

fn attached_mention_properties(
    doc: &extract::DocumentInput,
    span: MatchedSpan,
    label: &str,
) -> BridgeProperties {
    let mut props = std::collections::BTreeMap::new();
    props.insert("source-document", doc.document_id.to_hex());
    props.insert("span-start", span.start.to_string());
    props.insert("span-end", span.end.to_string());
    props.insert("matched-label", label.to_owned());
    props
}

fn primary_mention_properties(span: MatchedSpan, label: &str) -> BridgeProperties {
    let mut props = std::collections::BTreeMap::new();
    props.insert("matched-label", label.to_owned());
    props.insert("attached-span-start", span.start.to_string());
    props.insert("attached-span-end", span.end.to_string());
    props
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
    primary: PrimaryDocuments<'_>,
    attached: &AttachedVault,
    attached_docs: &[extract::DocumentInput],
    config: &extract::DiscoveryConfig,
    acc: &mut CrossVaultAccumulator,
) {
    debug_assert!(primary.documents.len() <= config.max_documents);
    debug_assert!(attached_docs.len() <= config.max_documents);
    if primary.documents.is_empty() || attached_docs.is_empty() {
        return;
    }
    if config.top_k == 0 {
        return;
    }
    let primary_count = primary.documents.len();
    let (vectors, norms) = build_cross_vault_tfidf(primary.documents, attached_docs);
    let (primary_vectors, attached_vectors) = vectors.split_at(primary_count);
    let (primary_norms, attached_norms) = norms.split_at(primary_count);
    let attached_inverted = extract::invert_vectors(attached_vectors);
    let scan = LexicalScan {
        primary,
        attached,
        attached_docs,
        attached_vectors,
        attached_norms,
        config,
    };

    for ((primary_doc, primary_vec), &primary_norm) in primary
        .documents
        .iter()
        .zip(primary_vectors)
        .zip(primary_norms)
    {
        scan.emit(
            primary_doc,
            primary_vec,
            primary_norm,
            &attached_inverted,
            acc,
        );
    }
}

struct LexicalScan<'a> {
    primary: PrimaryDocuments<'a>,
    attached: &'a AttachedVault,
    attached_docs: &'a [extract::DocumentInput],
    attached_vectors: &'a [std::collections::BTreeMap<String, f64>],
    attached_norms: &'a [f64],
    config: &'a extract::DiscoveryConfig,
}

impl<'a> LexicalScan<'a> {
    fn emit(
        &self,
        doc: &extract::DocumentInput,
        vector: &std::collections::BTreeMap<String, f64>,
        norm: f64,
        inverted: &std::collections::BTreeMap<&str, Vec<(usize, f64)>>,
        acc: &mut CrossVaultAccumulator,
    ) {
        if norm == 0.0 {
            return;
        }
        let dots = lexical_dots(vector, inverted);
        let query = CosineQuery {
            norm,
            min_cosine: self.config.min_cosine,
        };
        let scored = ranked_lexical(dots, query, self.attached_norms);
        for (cosine, attached_idx) in scored.into_iter().take(self.config.top_k) {
            self.record_match(doc, vector, cosine, attached_idx, acc);
        }
    }

    fn record_match(
        &self,
        doc: &extract::DocumentInput,
        vector: &std::collections::BTreeMap<String, f64>,
        cosine: f64,
        attached_idx: usize,
        acc: &mut CrossVaultAccumulator,
    ) {
        let attached_doc = &self.attached_docs[attached_idx];
        let shared = top_shared_terms(vector, &self.attached_vectors[attached_idx]);
        let target = AttachedTarget::document(self.attached, attached_doc);
        insert_cross_vault_relation(
            acc,
            &target,
            Bridge {
                relation_type: "cross_vault_lexically_similar",
                key: "lexical",
                from: doc.entity_id,
                from_kind: self.primary.kind_of(doc.entity_id),
            },
            lexical_properties(doc, cosine, &shared),
        );
    }
}

fn lexical_properties(
    doc: &extract::DocumentInput,
    cosine: f64,
    shared: &[String],
) -> BridgeProperties {
    let mut props = std::collections::BTreeMap::new();
    props.insert("source-document", doc.document_id.to_hex());
    props.insert("cosine", format!("{cosine:.3}"));
    props.insert("shared-terms", shared.join(", "));
    props
}

fn lexical_dots(
    vector: &std::collections::BTreeMap<String, f64>,
    inverted: &std::collections::BTreeMap<&str, Vec<(usize, f64)>>,
) -> std::collections::BTreeMap<usize, f64> {
    let mut dots = std::collections::BTreeMap::new();
    for (term, &weight) in vector {
        if let Some(postings) = inverted.get(term.as_str()) {
            for &(attached_idx, other_weight) in postings {
                *dots.entry(attached_idx).or_insert(0.0) += weight * other_weight;
            }
        }
    }
    dots
}

/// Per-document cosine scale and the policy cutoff for one ranking pass.
#[derive(Clone, Copy)]
struct CosineQuery {
    norm: f64,
    min_cosine: f64,
}

fn ranked_lexical(
    dots: std::collections::BTreeMap<usize, f64>,
    query: CosineQuery,
    attached_norms: &[f64],
) -> Vec<(f64, usize)> {
    let mut scored: Vec<(f64, usize)> = dots
        .into_iter()
        .filter_map(|(attached_idx, dot)| {
            let denom = query.norm * attached_norms[attached_idx];
            if denom <= 0.0 {
                return None;
            }
            let cosine = dot / denom;
            (cosine >= query.min_cosine).then_some((cosine, attached_idx))
        })
        .collect();
    scored.sort_by(cosine_order);
    scored
}

fn cosine_order(left: &(f64, usize), right: &(f64, usize)) -> std::cmp::Ordering {
    right
        .0
        .total_cmp(&left.0)
        .then_with(|| left.1.cmp(&right.1))
}

#[derive(Clone, Copy)]
struct TfidfBounds {
    doc_count: usize,
    max_df: usize,
    n_f64: f64,
}

fn build_cross_vault_tfidf(
    primary_docs: &[extract::DocumentInput],
    attached_docs: &[extract::DocumentInput],
) -> (Vec<std::collections::BTreeMap<String, f64>>, Vec<f64>) {
    let term_freqs: Vec<_> = primary_docs
        .iter()
        .chain(attached_docs)
        .map(term_frequencies)
        .collect();
    let doc_freq = document_frequencies(&term_freqs);
    let total_docs = term_freqs.len();
    let bounds = TfidfBounds {
        doc_count: total_docs,
        max_df: total_docs.div_ceil(2),
        n_f64: total_docs as f64,
    };
    let mut vectors: Vec<std::collections::BTreeMap<String, f64>> = Vec::with_capacity(total_docs);
    let mut norms: Vec<f64> = Vec::with_capacity(total_docs);
    for tf in term_freqs {
        let (vector, norm) = cross_vault_vector(tf, &doc_freq, bounds);
        vectors.push(vector);
        norms.push(norm);
    }
    debug_assert_eq!(vectors.len(), total_docs);
    debug_assert_eq!(norms.len(), total_docs);
    (vectors, norms)
}

fn document_frequencies(
    term_freqs: &[std::collections::BTreeMap<String, usize>],
) -> std::collections::BTreeMap<String, usize> {
    let mut frequencies = std::collections::BTreeMap::new();
    for term in term_freqs.iter().flat_map(std::collections::BTreeMap::keys) {
        accumulate_term(&mut frequencies, term);
    }
    debug_assert!(frequencies.values().all(|&count| count <= term_freqs.len()));
    frequencies
}

fn cross_vault_vector(
    tf: std::collections::BTreeMap<String, usize>,
    doc_freq: &std::collections::BTreeMap<String, usize>,
    bounds: TfidfBounds,
) -> (std::collections::BTreeMap<String, f64>, f64) {
    let max_terms = tf.len();
    let mut vector = std::collections::BTreeMap::new();
    vector.extend(
        tf.into_iter()
            .filter_map(|(term, count)| cross_vault_weight(term, count, doc_freq, bounds)),
    );
    debug_assert!(vector.len() <= max_terms);
    let norm_sq = vector.values().map(|weight| weight * weight).sum::<f64>();
    debug_assert!(norm_sq >= 0.0);
    (vector, norm_sq.sqrt())
}

fn cross_vault_weight(
    term: String,
    count: usize,
    doc_freq: &std::collections::BTreeMap<String, usize>,
    bounds: TfidfBounds,
) -> Option<(String, f64)> {
    let df = doc_freq.get(&term).copied().unwrap_or(0);
    let is_common_term = bounds.doc_count <= 4 || df <= bounds.max_df;
    if df < 2 || !is_common_term {
        return None;
    }
    let idf = 1.0 + ((bounds.n_f64 + 1.0) / (df as f64 + 1.0)).ln();
    let weight = (1.0 + (count as f64).ln()) * idf;
    (weight > 0.0).then_some((term, weight))
}

fn top_shared_terms(
    left: &std::collections::BTreeMap<String, f64>,
    right: &std::collections::BTreeMap<String, f64>,
) -> Vec<String> {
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

fn term_frequencies(doc: &extract::DocumentInput) -> std::collections::BTreeMap<String, usize> {
    let mut counts = std::collections::BTreeMap::<String, usize>::new();
    let mut lowercase = String::new();
    for word in words_in(&doc.title).chain(words_in(&doc.text)) {
        let term = normalized_term(word, &mut lowercase);
        if is_cross_vault_stop_word(term) {
            continue;
        }
        accumulate_term(&mut counts, term);
    }
    counts
}

fn normalized_term<'a>(word: &'a str, lowercase: &'a mut String) -> &'a str {
    if word.bytes().any(|byte| byte.is_ascii_uppercase()) {
        lowercase.clear();
        lowercase.extend(word.chars().map(|ch| ch.to_ascii_lowercase()));
        lowercase.as_str()
    } else {
        word
    }
}

fn is_cross_vault_stop_word(term: &str) -> bool {
    CROSS_VAULT_STOP_WORDS.binary_search(&term).is_ok()
}

fn accumulate_term(counts: &mut std::collections::BTreeMap<String, usize>, term: &str) {
    if let Some(count) = counts.get_mut(term) {
        *count = count.saturating_add(1);
    } else {
        counts.insert(term.to_owned(), 1);
    }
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
fn tails_after(text: &str, marker: IdentifierMarker) -> impl Iterator<Item = (&str, &str)> {
    let prefix = marker.0;
    text.match_indices(prefix).map(move |(start, matched)| {
        let (head, rest) = text.split_at(start);
        (head, &rest[matched.len()..])
    })
}

/// A literal identifier prefix such as `arxiv:` or `github.com/`.
#[derive(Clone, Copy)]
struct IdentifierMarker(&'static str);

fn identifier_tails(text: &str, marker: IdentifierMarker) -> impl Iterator<Item = &str> {
    tails_after(text, marker)
        .filter_map(|(head, tail)| follows_ascii_boundary(head).then_some(tail))
}

fn extract_arxiv_ids(lower: &str, out: &mut std::collections::BTreeSet<String>) {
    let url_prefixes = [
        IdentifierMarker("arxiv.org/abs/"),
        IdentifierMarker("arxiv.org/pdf/"),
        IdentifierMarker("alphaxiv.org/abs/"),
        IdentifierMarker("alphaxiv.org/pdf/"),
        IdentifierMarker("arxivb.org/abs/"),
        IdentifierMarker("arxivb.org/pdf/"),
    ];
    for prefix in url_prefixes {
        out.extend(tails_after(lower, prefix).filter_map(|(_, tail)| parse_arxiv_digits(tail)));
    }
    out.extend(
        identifier_tails(lower, IdentifierMarker("arxiv:"))
            .filter_map(|tail| parse_arxiv_digits(tail.trim_start_matches(' '))),
    );
    out.extend(identifier_tails(lower, IdentifierMarker("arxiv-")).filter_map(parse_arxiv_digits));
    debug_assert!(url_prefixes.iter().all(|marker| marker.0.ends_with('/')));
    debug_assert!(out.iter().all(|id| (9..=10).contains(&id.len())));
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

fn extract_doi_ids(lower: &str, out: &mut std::collections::BTreeSet<String>) {
    for prefix in [
        IdentifierMarker("doi.org/"),
        IdentifierMarker("dx.doi.org/"),
    ] {
        out.extend(identifier_tails(lower, prefix).filter_map(parse_doi_token));
    }
    out.extend(
        identifier_tails(lower, IdentifierMarker("doi:"))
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

fn extract_github_repos(lower: &str, out: &mut std::collections::BTreeSet<String>) {
    out.extend(
        identifier_tails(lower, IdentifierMarker("github.com/"))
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
    let (owner, repo) = github_owner_repo(path)?;
    if !valid_github_slug(owner) {
        return None;
    }
    if !valid_github_slug(repo) || RESERVED_GITHUB_OWNERS.binary_search(&owner).is_ok() {
        return None;
    }
    Some(format!("{owner}/{repo}"))
}

fn github_owner_repo(path: &str) -> Option<(&str, &str)> {
    let mut parts = path.split('/').filter(|seg| !seg.is_empty());
    let owner = parts.next()?;
    let repo = parts
        .next()?
        .split(['?', '#'])
        .next()?
        .trim_end_matches(".git");
    Some((owner, repo))
}

fn valid_github_slug(seg: &str) -> bool {
    !seg.is_empty()
        && seg
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'))
}

/// Lowercase haystack and needle for a standalone-word search.
#[derive(Clone, Copy)]
struct WordSearch<'a> {
    haystack: &'a str,
    needle: &'a str,
}

/// Byte range of a standalone word match.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct MatchedSpan {
    start: usize,
    end: usize,
}

fn find_word_boundary_match(search: WordSearch<'_>) -> Option<MatchedSpan> {
    let WordSearch { haystack, needle } = search;
    let mut offset_bytes = 0_usize;
    while let Some(pos) = haystack.get(offset_bytes..)?.find(needle) {
        let start = offset_bytes.checked_add(pos)?;
        let end = start.checked_add(needle.len())?;
        let is_boundary_after = haystack
            .as_bytes()
            .get(end)
            .is_none_or(|byte| !byte.is_ascii_alphanumeric());
        if follows_ascii_boundary(haystack.get(..start)?) && is_boundary_after {
            return Some(MatchedSpan { start, end });
        }
        // Keep overlapping matches eligible when this ASCII needle is embedded in a word.
        offset_bytes = start.checked_add(1)?;
    }
    None
}

pub(crate) fn build_entity_draft(
    entity: &extract::ProposedEntity,
    scope: &mneme_core::ScopeId,
) -> mneme_store::RecordDraft {
    let props = mneme_core::Value::symbol_dictionary([(
        mneme_core::Symbol::from("external-id"),
        mneme_core::Value::string(entity.external_id.clone()),
    )]);
    let text = EntityText {
        entity_type: &entity.entity_type,
        label: &entity.label,
    };
    record_draft(
        mneme_core::RecordKind::Entity,
        entity.record_id,
        entity.revision_id,
        scope,
        entity_payload(text, props),
    )
}

#[derive(Clone, Copy)]
struct EntityText<'a> {
    entity_type: &'a str,
    label: &'a str,
}

fn entity_payload(text: EntityText<'_>, props: mneme_core::Value) -> mneme_core::Payload {
    mneme_core::Payload::new([
        (
            mneme_core::Symbol::from("entity-type"),
            mneme_core::Value::symbol(text.entity_type.to_owned()),
        ),
        (
            mneme_core::Symbol::from("label"),
            mneme_core::Value::string(text.label.to_owned()),
        ),
        (mneme_core::Symbol::from("properties"), props),
    ])
}

fn relation_payload(
    relation_type: &str,
    from: mneme_core::Value,
    to: mneme_core::Value,
    props: mneme_core::Value,
) -> mneme_core::Payload {
    mneme_core::Payload::new([
        (
            mneme_core::Symbol::from("relation-type"),
            mneme_core::Value::symbol(relation_type.to_owned()),
        ),
        (mneme_core::Symbol::from("from"), from),
        (mneme_core::Symbol::from("to"), to),
        (mneme_core::Symbol::from("properties"), props),
    ])
}

fn record_draft(
    kind: mneme_core::RecordKind,
    record_id: mneme_core::RecordId,
    revision_id: mneme_core::RevisionId,
    scope: &mneme_core::ScopeId,
    payload: mneme_core::Payload,
) -> mneme_store::RecordDraft {
    mneme_store::RecordDraft {
        schema_version: 1,
        kind,
        record_id,
        revision_id,
        predecessor: None,
        scope: scope.clone(),
        payload,
    }
}

fn relation_properties_value<K: AsRef<str>>(
    properties: &std::collections::BTreeMap<K, String>,
) -> mneme_core::Value {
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

pub(crate) fn build_relation_draft(
    relation: &extract::ProposedRelation,
    scope: &mneme_core::ScopeId,
    document_endpoint_ids: &std::collections::BTreeSet<mneme_core::RecordId>,
) -> mneme_store::RecordDraft {
    debug_assert_ne!(relation.from, relation.to);
    debug_assert!(relation.properties.contains_key("status"));
    let local_ref = |id: mneme_core::RecordId| {
        let kind = endpoint_kind(id, document_endpoint_ids);
        mneme_core::Reference::local(id, kind).to_value()
    };
    let props = relation_properties_value(&relation.properties);
    let payload = relation_payload(
        &relation.relation_type,
        local_ref(relation.from),
        local_ref(relation.to),
        props,
    );
    record_draft(
        mneme_core::RecordKind::Relation,
        relation.record_id,
        relation.revision_id,
        scope,
        payload,
    )
}

fn build_cross_vault_entity_draft(
    entity: &CrossVaultEntity,
    scope: &mneme_core::ScopeId,
) -> mneme_store::RecordDraft {
    let props = relation_properties_value(&entity.properties);
    let text = EntityText {
        entity_type: &entity.entity_type,
        label: &entity.label,
    };
    record_draft(
        mneme_core::RecordKind::Entity,
        entity.record_id,
        entity.revision_id,
        scope,
        entity_payload(text, props),
    )
}

fn build_cross_vault_relation_draft(
    relation: &CrossVaultRelation,
    scope: &mneme_core::ScopeId,
) -> mneme_store::RecordDraft {
    let from_ref = mneme_core::Reference::local(relation.from, relation.from_kind).to_value();
    let to_ref =
        mneme_core::Reference::local(relation.to, mneme_core::RecordKind::Entity).to_value();
    let props = relation_properties_value(&relation.properties);
    let payload = relation_payload(&relation.relation_type, from_ref, to_ref, props);
    record_draft(
        mneme_core::RecordKind::Relation,
        relation.record_id,
        relation.revision_id,
        scope,
        payload,
    )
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
            path: None,
            source_revision_id: None,
            source_revision_rev: None,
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
