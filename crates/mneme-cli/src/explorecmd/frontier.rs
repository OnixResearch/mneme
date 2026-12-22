//! Epistemic Leverage Frontier (`mneme explore frontier`).
//!
//! Computes three strictly read-only ranked exploration lenses over a Mneme
//! vault (and optional Vault Atlas peers):
//! 1. `tensionHotspots`: disputed/conflicted assertions, low-corroboration
//!    beliefs, and assertions with open argumentation defeaters.
//! 2. `nearBridgeSparks`: entities, identifiers, or rare salient terms
//!    appearing across distinct scopes or peer atlas vaults that lack an
//!    explicit linking relation yet.
//! 3. `unboundGold`: high-density committed documents lacking an `:entity-id:`
//!    binding or outgoing relations.

use serde::Serialize;

use super::atlas::{AtlasVaultConfig, load_atlas_config};
use super::{
    DEFAULT_LIMIT, ExploreError, MAX_DOCUMENTS_PER_VAULT, MAX_ENTITIES_PER_VAULT,
    MAX_RELATIONS_PER_VAULT, MIN_MENTION_LEN, count_u64, extract_external_identifiers,
    find_word_boundary_match, is_stop_word, limit_usize, lookup_current_record, memory_error,
    merge_weighted_terms, normalize_label, normalized_path, open_read_only, parse_scope_id,
    query_documents_bounded, query_entities_bounded, query_relations_bounded, read_document_text,
    resolve_document_binding, round4, store_error, term_frequencies,
};

const MAX_FRONTIER_ASSERTIONS: usize = 512;
const FRONTIER_EXPLAIN_NODES: usize = 32;
const MAX_TERM_SPARKS_PER_PAIR: usize = 3;

/// CLI arguments for `mneme explore frontier`.
#[derive(Clone, Debug, clap::Args)]
pub struct FrontierArgs {
    /// Primary workspace root directory to inspect strictly read-only.
    pub root: std::path::PathBuf,
    /// Optional scope filter (`class:local`). When omitted, inspects all active scopes.
    #[arg(long, value_name = "SCOPE")]
    pub scope: Option<String>,
    /// Explicit path to a Vault Atlas JSON file for cross-vault near-bridge sparks.
    #[arg(long, value_name = "PATH")]
    pub atlas: Option<std::path::PathBuf>,
    /// Override or add a named peer vault as `<NAME=PATH>`. Repeat as needed.
    #[arg(long = "vault", value_name = "NAME=PATH")]
    pub vaults: Vec<String>,
    /// Maximum ranked entries emitted per frontier lens.
    #[arg(long, default_value_t = DEFAULT_LIMIT)]
    pub limit: u32,
    /// Optional RFC 3339 evaluation timestamp for belief/conflict queries
    /// (defaults deterministically to the workspace's latest recorded timestamp).
    #[arg(long, value_name = "RFC3339")]
    pub at: Option<String>,
}

/// One ranked epistemic tension hotspot from Lens A.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TensionHotspot {
    pub record_id: String,
    pub scope: String,
    pub subject: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subject_label: Option<String>,
    pub predicate: String,
    pub lifecycle: String,
    pub argumentation_status: String,
    pub independent_supports: u64,
    pub shared_ancestry: bool,
    pub defeater_count: u64,
    pub conflict_group_size: u64,
    pub score: f64,
    pub kinds: Vec<&'static str>,
    pub reasons: Vec<String>,
}

/// One endpoint of a near-bridge spark.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SparkEndpoint {
    pub vault: String,
    pub scope: String,
    pub record_id: String,
    pub label: String,
}

/// One unlinked cross-scope or cross-vault bridge opportunity from Lens B.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NearBridgeSpark {
    pub kind: &'static str,
    pub bridge_key: String,
    pub score: f64,
    pub left: SparkEndpoint,
    pub right: SparkEndpoint,
    pub reason: String,
}

/// One high-density unbound or isolated document from Lens C.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UnboundGoldItem {
    pub record_id: String,
    pub scope: String,
    pub path: Option<String>,
    pub title: String,
    pub has_entity_binding: bool,
    pub outgoing_relations: u64,
    pub byte_length: u64,
    pub unique_term_count: u64,
    pub identifier_count: u64,
    pub entity_mention_count: u64,
    pub score: f64,
    pub reasons: Vec<String>,
}

/// Top-level JSON report returned by [`run_frontier`].
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FrontierReport {
    pub vault: String,
    pub scope: Option<String>,
    pub revision: String,
    pub tension_hotspots: Vec<TensionHotspot>,
    pub near_bridge_sparks: Vec<NearBridgeSpark>,
    pub unbound_gold: Vec<UnboundGoldItem>,
}

struct PrimaryDocData {
    record_id: mneme_core::RecordId,
    scope: mneme_core::ScopeId,
    path: Option<String>,
    title: String,
    text: String,
    bound_entity: Option<mneme_core::RecordId>,
    terms: std::collections::BTreeMap<String, u32>,
    external_ids: std::collections::BTreeSet<String>,
}

pub(super) struct PeerSnapshot {
    pub(super) name: String,
    pub(super) entities: Vec<mneme_store::EntityMetadata>,
    pub(super) docs: Vec<PeerDocLite>,
}

pub(super) struct PeerDocLite {
    pub(super) record_id: mneme_core::RecordId,
    pub(super) scope: mneme_core::ScopeId,
    pub(super) title: String,
    pub(super) terms: std::collections::BTreeMap<String, u32>,
    pub(super) external_ids: std::collections::BTreeSet<String>,
}

/// Execute `mneme explore frontier` and return deterministic JSON.
pub fn run_frontier(args: FrontierArgs) -> Result<serde_json::Value, ExploreError> {
    let report = compute_frontier(&args)?;
    serde_json::to_value(report).map_err(|error| ExploreError::Message(error.to_string()))
}

/// Compute the typed Epistemic Leverage Frontier report strictly read-only.
pub fn compute_frontier(args: &FrontierArgs) -> Result<FrontierReport, ExploreError> {
    let scope_filter = args.scope.as_deref().map(parse_scope_id).transpose()?;
    let workspace = open_read_only(&args.root)?;
    let revision = workspace.current_revision().map_err(store_error)?;
    let snapshot = workspace.snapshot_at(revision, None).map_err(store_error)?;

    let eval_at = match args.at.as_deref() {
        Some(raw) => mneme_core::Timestamp::parse(raw)
            .map_err(|message| ExploreError::Message(message.to_owned()))?,
        None => latest_recorded_timestamp(&snapshot),
    };

    let all_entities = query_entities_bounded(&workspace, None, MAX_ENTITIES_PER_VAULT)?;
    let all_documents = query_documents_bounded(&workspace, None, MAX_DOCUMENTS_PER_VAULT)?;
    let all_relations = query_relations_bounded(&workspace, None, MAX_RELATIONS_PER_VAULT)?;

    let entity_label_map: std::collections::BTreeMap<mneme_core::RecordId, String> = all_entities
        .iter()
        .map(|entity| (entity.record_id, entity.label.clone()))
        .collect();
    let entities_by_external_id = index_entities_by_external_id(&all_entities);
    let primary_docs = load_primary_docs(&workspace, &all_documents, &entities_by_external_id);

    let limit = limit_usize(args.limit);

    let tension_hotspots = compute_tension_hotspots(
        &workspace,
        snapshot,
        scope_filter.as_ref(),
        eval_at,
        &entity_label_map,
        limit,
    )?;

    let peer_snapshots = load_peer_snapshots(args)?;
    let near_bridge_sparks = compute_near_bridge_sparks(NearBridgeInputs {
        root: &args.root,
        scope_filter: scope_filter.as_ref(),
        entities: &all_entities,
        docs: &primary_docs,
        relations: &all_relations,
        tension_hotspots: &tension_hotspots,
        peers: &peer_snapshots,
        limit,
    });

    let unbound_gold = compute_unbound_gold(
        scope_filter.as_ref(),
        &primary_docs,
        &all_entities,
        &all_relations,
        limit,
    );

    Ok(FrontierReport {
        vault: args.root.display().to_string(),
        scope: scope_filter.map(|scope| scope.to_string()),
        revision: revision.to_hex(),
        tension_hotspots,
        near_bridge_sparks,
        unbound_gold,
    })
}

fn latest_recorded_timestamp(snapshot: &mneme_store::Snapshot) -> mneme_core::Timestamp {
    snapshot
        .records
        .iter()
        .map(|record| record.recorded.at())
        .max()
        .unwrap_or_else(|| mneme_core::Timestamp::from_nanos(0))
}

fn index_entities_by_external_id(
    entities: &[mneme_store::EntityMetadata],
) -> std::collections::BTreeMap<String, mneme_core::RecordId> {
    let mut map = std::collections::BTreeMap::new();
    for entity in entities {
        if let Some(ext) = entity
            .external_id
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
        {
            map.entry(ext.to_owned()).or_insert(entity.record_id);
        }
    }
    map
}

fn load_primary_docs(
    workspace: &mneme_store::Workspace,
    docs: &[mneme_store::DocumentMetadata],
    entities_by_external_id: &std::collections::BTreeMap<String, mneme_core::RecordId>,
) -> Vec<PrimaryDocData> {
    let mut out = Vec::with_capacity(docs.len());
    for doc in docs {
        let text = read_document_text(workspace, doc).unwrap_or_default();
        let record = lookup_current_record(workspace, doc.record_id);
        let bound_entity =
            resolve_document_binding(doc, record.as_ref(), &text, entities_by_external_id);
        let mut terms = term_frequencies(&text);
        let title_terms = term_frequencies(&doc.title);
        merge_weighted_terms(&mut terms, &title_terms, 2);
        let external_ids = extract_external_identifiers(&format!("{}\n{}", doc.title, text));
        out.push(PrimaryDocData {
            record_id: doc.record_id,
            scope: doc.scope.clone(),
            path: doc.path.clone(),
            title: doc.title.clone(),
            text,
            bound_entity,
            terms,
            external_ids,
        });
    }
    out
}

fn compute_tension_hotspots(
    workspace: &mneme_store::Workspace,
    snapshot: mneme_store::Snapshot,
    scope_filter: Option<&mneme_core::ScopeId>,
    eval_at: mneme_core::Timestamp,
    entity_labels: &std::collections::BTreeMap<mneme_core::RecordId, String>,
    limit: usize,
) -> Result<Vec<TensionHotspot>, ExploreError> {
    let context = mneme_memory::view_context(workspace, &snapshot).map_err(memory_error)?;
    let suppressions = workspace.active_suppressions().map_err(store_error)?;
    let view = mneme_memory::View::with_retention(
        snapshot,
        workspace.root(),
        context.history,
        context.revision_sequences,
        suppressions,
    )
    .with_access(mneme_memory::Access::Operator);

    let all_assertions = view.assertions().map_err(memory_error)?;
    let active_assertions: Vec<&mneme_memory::AssertionView> = all_assertions
        .iter()
        .filter(|assertion| {
            let scope_ok = scope_filter.is_none_or(|scope| assertion.record.scope == *scope);
            let live_lifecycle = !matches!(
                assertion.lifecycle,
                mneme_core::Lifecycle::Retracted | mneme_core::Lifecycle::Superseded
            );
            scope_ok && live_lifecycle
        })
        .take(MAX_FRONTIER_ASSERTIONS)
        .collect();

    if active_assertions.is_empty() {
        return Ok(Vec::new());
    }

    let mut target_scopes = std::collections::BTreeSet::<mneme_core::ScopeId>::new();
    for assertion in &active_assertions {
        target_scopes.insert(assertion.record.scope.clone());
    }

    let mut conflict_sizes = std::collections::BTreeMap::<mneme_core::RecordId, usize>::new();
    for scope in &target_scopes {
        let belief = mneme_memory::BeliefView {
            scope: scope.clone(),
            at: eval_at,
            include_hypothetical: false,
            include_disputed: true,
        };
        if let Ok(groups) = view.conflicts(&belief) {
            for group in groups {
                let group_len = group.assertions.len();
                for member in &group.assertions {
                    let entry = conflict_sizes.entry(member.record.record_id).or_insert(0);
                    *entry = (*entry).max(group_len);
                }
            }
        }
    }

    let policy = mneme_memory::Policy {
        max_explanation_nodes: FRONTIER_EXPLAIN_NODES,
        max_excerpt_bytes: 0,
    };

    let mut hotspots = Vec::new();
    for assertion in active_assertions {
        let id = assertion.record.record_id;
        let conflict_size = conflict_sizes.get(&id).copied().unwrap_or(0);
        let corroboration = view.corroboration(id).ok();
        let explanation = view.explain(id, policy).ok();

        let independent_supports = corroboration
            .as_ref()
            .map_or(0, |item| item.independent_supports);
        let shared_ancestry = corroboration
            .as_ref()
            .is_some_and(|item| item.shared_ancestry);
        let (arg_status, defeater_count, opinion_conflict) = match explanation.as_ref() {
            Some(exp) => (
                exp.argumentation.status.name().to_owned(),
                exp.argumentation.defeats.len(),
                exp.opinion.conflict(),
            ),
            None => ("unknown".to_owned(), 0, 0.0),
        };

        let mut score = 0.0;
        let mut kinds = Vec::new();
        let mut reasons = Vec::new();

        if conflict_size > 1 {
            score += 5.0 + (conflict_size.saturating_sub(2) as f64) * 0.75;
            kinds.push("conflict");
            reasons.push(format!(
                "active conflict group ({conflict_size} competing assertions on '{}')",
                assertion.predicate
            ));
        }

        if assertion.lifecycle == mneme_core::Lifecycle::Disputed {
            score += 4.0;
            kinds.push("disputed");
            reasons.push("assertion lifecycle is disputed".to_owned());
        }

        if defeater_count > 0 || matches!(arg_status.as_str(), "out" | "undec") {
            score += 3.5 + (defeater_count as f64) * 0.5;
            kinds.push("open_defeater");
            reasons.push(format!(
                "{defeater_count} argumentation defeat(s) (status={arg_status})"
            ));
        }

        if opinion_conflict > 0.0 {
            score += 2.5 * opinion_conflict;
            kinds.push("opinion_conflict");
            reasons.push(format!("subjective-logic conflict={:.3}", opinion_conflict));
        }

        if independent_supports == 0 {
            score += 2.5;
            kinds.push("uncorroborated");
            reasons.push("zero independent evidence roots".to_owned());
        } else if independent_supports == 1 {
            score += 1.5;
            kinds.push("single_source");
            reasons.push("low corroboration (1 independent root)".to_owned());
        }

        if shared_ancestry {
            score += 1.0;
            kinds.push("shared_ancestry");
            reasons.push("echoed evidence with shared ancestry".to_owned());
        }

        if score <= 0.0 || reasons.is_empty() {
            continue;
        }

        hotspots.push(TensionHotspot {
            record_id: id.to_hex(),
            scope: assertion.record.scope.to_string(),
            subject: assertion.subject.to_hex(),
            subject_label: entity_labels.get(&assertion.subject).cloned(),
            predicate: assertion.predicate.clone(),
            lifecycle: assertion.lifecycle.symbol().to_owned(),
            argumentation_status: arg_status,
            independent_supports: count_u64(independent_supports),
            shared_ancestry,
            defeater_count: count_u64(defeater_count),
            conflict_group_size: count_u64(conflict_size),
            score: round4(score),
            kinds,
            reasons,
        });
    }

    hotspots.sort_by(|left, right| {
        right
            .score
            .total_cmp(&left.score)
            .then_with(|| left.record_id.cmp(&right.record_id))
    });
    hotspots.truncate(limit);
    Ok(hotspots)
}

fn load_peer_snapshots(args: &FrontierArgs) -> Result<Vec<PeerSnapshot>, ExploreError> {
    let loaded = load_atlas_config(args.atlas.as_deref(), &args.vaults)?;
    let self_root = normalized_path(&args.root);
    let mut seen_paths = std::collections::BTreeSet::new();
    seen_paths.insert(self_root);

    let entries: Vec<_> = loaded
        .vaults
        .iter()
        .filter(|entry| {
            let canonical = normalized_path(&entry.path);
            seen_paths.insert(canonical)
        })
        .collect();
    let mut snapshots = std::thread::scope(|scope| {
        let handles: Vec<_> = entries
            .into_iter()
            .map(|entry| scope.spawn(move || open_peer_snapshot(entry)))
            .collect();
        handles
            .into_iter()
            .filter_map(|handle| handle.join().ok().flatten())
            .collect::<Vec<_>>()
    });
    snapshots.sort_by(|left, right| left.name.cmp(&right.name));
    Ok(snapshots)
}

fn open_peer_snapshot(entry: &AtlasVaultConfig) -> Option<PeerSnapshot> {
    if entry.role.as_deref() == Some("multi-repo-code-graph") {
        return None;
    }
    let workspace = open_read_only(&entry.path).ok()?;
    let entities = query_entities_bounded(&workspace, None, MAX_ENTITIES_PER_VAULT).ok()?;
    let raw_docs = query_documents_bounded(&workspace, None, MAX_DOCUMENTS_PER_VAULT).ok()?;
    let mut docs = Vec::with_capacity(raw_docs.len());
    for doc in raw_docs {
        let text = read_document_text(&workspace, &doc).unwrap_or_default();
        let mut terms = term_frequencies(&text);
        let title_terms = term_frequencies(&doc.title);
        merge_weighted_terms(&mut terms, &title_terms, 2);
        let external_ids = extract_external_identifiers(&format!("{}\n{}", doc.title, text));
        docs.push(PeerDocLite {
            record_id: doc.record_id,
            scope: doc.scope,
            title: doc.title,
            terms,
            external_ids,
        });
    }
    Some(PeerSnapshot {
        name: entry.name.clone(),
        entities,
        docs,
    })
}

struct NearBridgeInputs<'a> {
    root: &'a std::path::Path,
    scope_filter: Option<&'a mneme_core::ScopeId>,
    entities: &'a [mneme_store::EntityMetadata],
    docs: &'a [PrimaryDocData],
    relations: &'a [mneme_store::RelationMetadata],
    tension_hotspots: &'a [TensionHotspot],
    peers: &'a [PeerSnapshot],
    limit: usize,
}

fn compute_near_bridge_sparks(inputs: NearBridgeInputs<'_>) -> Vec<NearBridgeSpark> {
    let NearBridgeInputs {
        root,
        scope_filter,
        entities,
        docs,
        relations,
        tension_hotspots,
        peers,
        limit,
    } = inputs;
    let primary_vault_name = root
        .file_name()
        .and_then(|value| value.to_str())
        .filter(|value| !value.is_empty())
        .unwrap_or("primary")
        .to_owned();

    // Build set of explicitly linked record pairs in the primary vault.
    let mut linked_pairs =
        std::collections::BTreeSet::<(mneme_core::RecordId, mneme_core::RecordId)>::new();
    for relation in relations {
        if let (Some(from_id), Some(to_id)) = (relation.from_id, relation.to_id) {
            linked_pairs.insert((from_id, to_id));
            linked_pairs.insert((to_id, from_id));
        }
    }

    // Track cross-vault targets already bridged via `external_entity` / `external_document` stubs.
    let mut bridged_external_targets = std::collections::BTreeSet::<String>::new();
    for entity in entities {
        if matches!(
            entity.entity_type.as_str(),
            "external_entity" | "external_document"
        ) && let Some(ext) = entity.external_id.as_deref()
        {
            bridged_external_targets.insert(ext.to_owned());
        }
    }

    let mut sparks_by_key = std::collections::BTreeMap::<String, NearBridgeSpark>::new();

    collect_cross_scope_entity_sparks(
        &primary_vault_name,
        scope_filter,
        entities,
        &linked_pairs,
        &mut sparks_by_key,
    );
    collect_cross_scope_doc_sparks(
        &primary_vault_name,
        scope_filter,
        docs,
        &linked_pairs,
        &mut sparks_by_key,
    );
    collect_cross_vault_sparks(
        &primary_vault_name,
        scope_filter,
        entities,
        docs,
        peers,
        &bridged_external_targets,
        &mut sparks_by_key,
    );
    super::sparks::collect_swanson_abc_sparks(
        &primary_vault_name,
        scope_filter,
        entities,
        relations,
        &linked_pairs,
        &mut sparks_by_key,
    );
    super::sparks::collect_tension_bridge_sparks(
        &primary_vault_name,
        tension_hotspots,
        peers,
        &mut sparks_by_key,
    );

    let mut sparks: Vec<NearBridgeSpark> = sparks_by_key.into_values().collect();
    sparks.sort_by(|left, right| {
        right
            .score
            .total_cmp(&left.score)
            .then_with(|| left.bridge_key.cmp(&right.bridge_key))
            .then_with(|| left.left.record_id.cmp(&right.left.record_id))
            .then_with(|| left.right.record_id.cmp(&right.right.record_id))
    });
    sparks.truncate(limit);
    sparks
}

fn collect_cross_scope_entity_sparks(
    vault_name: &str,
    scope_filter: Option<&mneme_core::ScopeId>,
    entities: &[mneme_store::EntityMetadata],
    linked_pairs: &std::collections::BTreeSet<(mneme_core::RecordId, mneme_core::RecordId)>,
    out: &mut std::collections::BTreeMap<String, NearBridgeSpark>,
) {
    let mut by_label =
        std::collections::BTreeMap::<String, Vec<&mneme_store::EntityMetadata>>::new();
    let mut by_ext_id =
        std::collections::BTreeMap::<String, Vec<&mneme_store::EntityMetadata>>::new();

    for entity in entities {
        if matches!(
            entity.entity_type.as_str(),
            "external_entity" | "external_document"
        ) {
            continue;
        }
        let norm = normalize_label(&entity.label);
        if norm.len() >= MIN_MENTION_LEN && !is_stop_word(&norm) {
            by_label.entry(norm).or_default().push(entity);
        }
        if let Some(ext) = entity
            .external_id
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty() && !value.starts_with("document:"))
        {
            by_ext_id.entry(ext.to_owned()).or_default().push(entity);
        }
    }

    let context = EntityGroupSparkContext {
        vault_name,
        scope_filter,
        linked_pairs,
    };
    for (ext, group) in by_ext_id {
        emit_entity_group_sparks(
            &context,
            EntityGroupSpec {
                key: &ext,
                score: 6.2,
                reason_text: "shared external-id across distinct scopes without explicit relation",
            },
            &group,
            out,
        );
    }
    for (norm_label, group) in by_label {
        emit_entity_group_sparks(
            &context,
            EntityGroupSpec {
                key: &norm_label,
                score: 4.8,
                reason_text: "shared entity label across distinct scopes without explicit relation",
            },
            &group,
            out,
        );
    }
}

struct EntityGroupSparkContext<'a> {
    vault_name: &'a str,
    scope_filter: Option<&'a mneme_core::ScopeId>,
    linked_pairs: &'a std::collections::BTreeSet<(mneme_core::RecordId, mneme_core::RecordId)>,
}

struct EntityGroupSpec<'a> {
    key: &'a str,
    score: f64,
    reason_text: &'a str,
}

fn emit_entity_group_sparks(
    context: &EntityGroupSparkContext<'_>,
    spec: EntityGroupSpec<'_>,
    group: &[&mneme_store::EntityMetadata],
    out: &mut std::collections::BTreeMap<String, NearBridgeSpark>,
) {
    if group.len() < 2 {
        return;
    }
    for (i, left) in group.iter().enumerate() {
        for right in &group[i.saturating_add(1)..] {
            if left.scope == right.scope {
                continue;
            }
            if let Some(target_scope) = context.scope_filter
                && left.scope != *target_scope
                && right.scope != *target_scope
            {
                continue;
            }
            if context
                .linked_pairs
                .contains(&(left.record_id, right.record_id))
            {
                continue;
            }
            let dedup_key = format!(
                "cs-ent:{}:{}:{}",
                spec.key,
                left.record_id.to_hex(),
                right.record_id.to_hex()
            );
            insert_stronger_spark(
                out,
                dedup_key,
                NearBridgeSpark {
                    kind: "cross_scope_entity",
                    bridge_key: spec.key.to_owned(),
                    score: round4(spec.score),
                    left: SparkEndpoint {
                        vault: context.vault_name.to_owned(),
                        scope: left.scope.to_string(),
                        record_id: left.record_id.to_hex(),
                        label: left.label.clone(),
                    },
                    right: SparkEndpoint {
                        vault: context.vault_name.to_owned(),
                        scope: right.scope.to_string(),
                        record_id: right.record_id.to_hex(),
                        label: right.label.clone(),
                    },
                    reason: format!("{}: '{}'", spec.reason_text, spec.key),
                },
            );
        }
    }
}

fn collect_cross_scope_doc_sparks(
    vault_name: &str,
    scope_filter: Option<&mneme_core::ScopeId>,
    docs: &[PrimaryDocData],
    linked_pairs: &std::collections::BTreeSet<(mneme_core::RecordId, mneme_core::RecordId)>,
    out: &mut std::collections::BTreeMap<String, NearBridgeSpark>,
) {
    if docs.len() < 2 {
        return;
    }
    let doc_freq = compute_primary_doc_freq(docs);
    let total_docs = docs.len() as f64;

    for (i, left) in docs.iter().enumerate() {
        for right in &docs[i.saturating_add(1)..] {
            if left.scope == right.scope {
                continue;
            }
            if let Some(target_scope) = scope_filter
                && left.scope != *target_scope
                && right.scope != *target_scope
            {
                continue;
            }
            if docs_are_linked(left, right, linked_pairs) {
                continue;
            }

            // Shared identifiers across distinct scopes.
            for shared_id in left.external_ids.intersection(&right.external_ids) {
                let dedup_key = format!(
                    "cs-id:{}:{}:{}",
                    shared_id,
                    left.record_id.to_hex(),
                    right.record_id.to_hex()
                );
                insert_stronger_spark(
                    out,
                    dedup_key,
                    NearBridgeSpark {
                        kind: "cross_scope_identifier",
                        bridge_key: shared_id.clone(),
                        score: 6.0,
                        left: SparkEndpoint {
                            vault: vault_name.to_owned(),
                            scope: left.scope.to_string(),
                            record_id: left.record_id.to_hex(),
                            label: left.title.clone(),
                        },
                        right: SparkEndpoint {
                            vault: vault_name.to_owned(),
                            scope: right.scope.to_string(),
                            record_id: right.record_id.to_hex(),
                            label: right.title.clone(),
                        },
                        reason: format!(
                            "shared identifier '{shared_id}' across scopes {} and {} with no linking relation",
                            left.scope, right.scope
                        ),
                    },
                );
            }

            // Rare shared salient terms across distinct scopes.
            let shared_terms =
                top_shared_rare_terms(&left.terms, &right.terms, &doc_freq, total_docs);
            for (term_score, term) in shared_terms.into_iter().take(MAX_TERM_SPARKS_PER_PAIR) {
                let dedup_key = format!(
                    "cs-term:{}:{}:{}",
                    term,
                    left.record_id.to_hex(),
                    right.record_id.to_hex()
                );
                insert_stronger_spark(
                    out,
                    dedup_key,
                    NearBridgeSpark {
                        kind: "cross_scope_term",
                        bridge_key: term.clone(),
                        score: round4(2.5 + term_score.min(1.8)),
                        left: SparkEndpoint {
                            vault: vault_name.to_owned(),
                            scope: left.scope.to_string(),
                            record_id: left.record_id.to_hex(),
                            label: left.title.clone(),
                        },
                        right: SparkEndpoint {
                            vault: vault_name.to_owned(),
                            scope: right.scope.to_string(),
                            record_id: right.record_id.to_hex(),
                            label: right.title.clone(),
                        },
                        reason: format!(
                            "salient term '{term}' bridges scopes {} and {} without an explicit relation",
                            left.scope, right.scope
                        ),
                    },
                );
            }
        }
    }
}

fn collect_cross_vault_sparks(
    primary_vault_name: &str,
    scope_filter: Option<&mneme_core::ScopeId>,
    primary_entities: &[mneme_store::EntityMetadata],
    primary_docs: &[PrimaryDocData],
    peers: &[PeerSnapshot],
    bridged_external_targets: &std::collections::BTreeSet<String>,
    out: &mut std::collections::BTreeMap<String, NearBridgeSpark>,
) {
    if peers.is_empty() {
        return;
    }
    let filtered_entities: Vec<&mneme_store::EntityMetadata> = primary_entities
        .iter()
        .filter(|entity| {
            scope_filter.is_none_or(|scope| entity.scope == *scope)
                && !matches!(
                    entity.entity_type.as_str(),
                    "external_entity" | "external_document"
                )
        })
        .collect();
    let filtered_docs: Vec<&PrimaryDocData> = primary_docs
        .iter()
        .filter(|doc| scope_filter.is_none_or(|scope| doc.scope == *scope))
        .collect();

    for peer in peers {
        // 1. Entity label / external-id overlap against peer vault entities.
        for local_ent in &filtered_entities {
            let local_norm = normalize_label(&local_ent.label);
            let local_ext = local_ent
                .external_id
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty() && !value.starts_with("document:"));
            for peer_ent in &peer.entities {
                if matches!(
                    peer_ent.entity_type.as_str(),
                    "external_entity" | "external_document"
                ) {
                    continue;
                }
                let bridge_locator = format!(
                    "mneme-vault:{}:{}",
                    peer_ent.scope,
                    peer_ent.record_id.to_hex()
                );
                if bridged_external_targets.contains(&bridge_locator) {
                    continue;
                }
                let peer_norm = normalize_label(&peer_ent.label);
                let peer_ext = peer_ent
                    .external_id
                    .as_deref()
                    .map(str::trim)
                    .filter(|value| !value.is_empty() && !value.starts_with("document:"));

                let ext_match = local_ext.is_some() && local_ext == peer_ext;
                let label_match = local_norm.len() >= MIN_MENTION_LEN
                    && !is_stop_word(&local_norm)
                    && local_norm == peer_norm;
                if !ext_match && !label_match {
                    continue;
                }
                let (key, score, reason) = if let (true, Some(ext)) = (ext_match, local_ext) {
                    (
                        ext.to_owned(),
                        6.8,
                        format!(
                            "entity external-id '{ext}' appears in peer vault '{}' without a bridge relation",
                            peer.name
                        ),
                    )
                } else {
                    (
                        local_norm.clone(),
                        5.4,
                        format!(
                            "entity '{}' appears in peer vault '{}' without a bridge relation",
                            local_ent.label, peer.name
                        ),
                    )
                };
                let dedup_key = format!(
                    "cv-ent:{}:{}:{}:{}",
                    peer.name,
                    key,
                    local_ent.record_id.to_hex(),
                    peer_ent.record_id.to_hex()
                );
                insert_stronger_spark(
                    out,
                    dedup_key,
                    NearBridgeSpark {
                        kind: "cross_vault_entity",
                        bridge_key: key,
                        score: round4(score),
                        left: SparkEndpoint {
                            vault: primary_vault_name.to_owned(),
                            scope: local_ent.scope.to_string(),
                            record_id: local_ent.record_id.to_hex(),
                            label: local_ent.label.clone(),
                        },
                        right: SparkEndpoint {
                            vault: peer.name.clone(),
                            scope: peer_ent.scope.to_string(),
                            record_id: peer_ent.record_id.to_hex(),
                            label: peer_ent.label.clone(),
                        },
                        reason,
                    },
                );
            }
        }

        // 2. Document identifier and rare term overlap against peer vault documents.
        let mut combined_df = std::collections::BTreeMap::<String, usize>::new();
        for doc in &filtered_docs {
            for term in doc.terms.keys() {
                *combined_df.entry(term.clone()).or_insert(0) += 1;
            }
        }
        for doc in &peer.docs {
            for term in doc.terms.keys() {
                *combined_df.entry(term.clone()).or_insert(0) += 1;
            }
        }
        let total_docs = filtered_docs.len().saturating_add(peer.docs.len()).max(1) as f64;

        for local_doc in &filtered_docs {
            for peer_doc in &peer.docs {
                let bridge_locator = format!(
                    "mneme-vault:{}:{}",
                    peer_doc.scope,
                    peer_doc.record_id.to_hex()
                );
                if bridged_external_targets.contains(&bridge_locator) {
                    continue;
                }
                for shared_id in local_doc.external_ids.intersection(&peer_doc.external_ids) {
                    let dedup_key = format!(
                        "cv-id:{}:{}:{}:{}",
                        peer.name,
                        shared_id,
                        local_doc.record_id.to_hex(),
                        peer_doc.record_id.to_hex()
                    );
                    insert_stronger_spark(
                        out,
                        dedup_key,
                        NearBridgeSpark {
                            kind: "cross_vault_identifier",
                            bridge_key: shared_id.clone(),
                            score: 6.5,
                            left: SparkEndpoint {
                                vault: primary_vault_name.to_owned(),
                                scope: local_doc.scope.to_string(),
                                record_id: local_doc.record_id.to_hex(),
                                label: local_doc.title.clone(),
                            },
                            right: SparkEndpoint {
                                vault: peer.name.clone(),
                                scope: peer_doc.scope.to_string(),
                                record_id: peer_doc.record_id.to_hex(),
                                label: peer_doc.title.clone(),
                            },
                            reason: format!(
                                "shared identifier '{shared_id}' with peer vault '{}' lacks an explicit bridge",
                                peer.name
                            ),
                        },
                    );
                }

                let shared_terms = top_shared_rare_terms(
                    &local_doc.terms,
                    &peer_doc.terms,
                    &combined_df,
                    total_docs,
                );
                for (term_score, term) in shared_terms.into_iter().take(MAX_TERM_SPARKS_PER_PAIR) {
                    let dedup_key = format!(
                        "cv-term:{}:{}:{}:{}",
                        peer.name,
                        term,
                        local_doc.record_id.to_hex(),
                        peer_doc.record_id.to_hex()
                    );
                    insert_stronger_spark(
                        out,
                        dedup_key,
                        NearBridgeSpark {
                            kind: "cross_vault_term",
                            bridge_key: term.clone(),
                            score: round4(2.8 + term_score.min(1.8)),
                            left: SparkEndpoint {
                                vault: primary_vault_name.to_owned(),
                                scope: local_doc.scope.to_string(),
                                record_id: local_doc.record_id.to_hex(),
                                label: local_doc.title.clone(),
                            },
                            right: SparkEndpoint {
                                vault: peer.name.clone(),
                                scope: peer_doc.scope.to_string(),
                                record_id: peer_doc.record_id.to_hex(),
                                label: peer_doc.title.clone(),
                            },
                            reason: format!(
                                "salient term '{term}' appears in peer vault '{}' without a linking relation",
                                peer.name
                            ),
                        },
                    );
                }
            }
        }
    }
}

fn docs_are_linked(
    left: &PrimaryDocData,
    right: &PrimaryDocData,
    linked_pairs: &std::collections::BTreeSet<(mneme_core::RecordId, mneme_core::RecordId)>,
) -> bool {
    let left_ids = [Some(left.record_id), left.bound_entity];
    let right_ids = [Some(right.record_id), right.bound_entity];
    for lid in left_ids.into_iter().flatten() {
        for rid in right_ids.into_iter().flatten() {
            if linked_pairs.contains(&(lid, rid)) {
                return true;
            }
        }
    }
    false
}

fn compute_primary_doc_freq(docs: &[PrimaryDocData]) -> std::collections::BTreeMap<String, usize> {
    let mut df = std::collections::BTreeMap::new();
    for doc in docs {
        for term in doc.terms.keys() {
            *df.entry(term.clone()).or_insert(0) += 1;
        }
    }
    df
}

fn top_shared_rare_terms(
    left: &std::collections::BTreeMap<String, u32>,
    right: &std::collections::BTreeMap<String, u32>,
    doc_freq: &std::collections::BTreeMap<String, usize>,
    total_docs: f64,
) -> Vec<(f64, String)> {
    let mut pairs = Vec::new();
    for (term, &l_tf) in left {
        let Some(&r_tf) = right.get(term) else {
            continue;
        };
        if term.len() < 4 {
            continue;
        }
        let df = doc_freq.get(term).copied().unwrap_or(2) as f64;
        let idf = ((total_docs + 1.0) / (df + 1.0)).ln() + 0.5;
        let weight = idf * (1.0 + (l_tf.min(r_tf) as f64).ln());
        pairs.push((weight, term.clone()));
    }
    pairs.sort_by(|a, b| b.0.total_cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    pairs
}

pub(super) fn insert_stronger_spark(
    out: &mut std::collections::BTreeMap<String, NearBridgeSpark>,
    key: String,
    candidate: NearBridgeSpark,
) {
    match out.get(&key) {
        Some(existing) if existing.score >= candidate.score => {}
        _ => {
            out.insert(key, candidate);
        }
    }
}

fn compute_unbound_gold(
    scope_filter: Option<&mneme_core::ScopeId>,
    docs: &[PrimaryDocData],
    entities: &[mneme_store::EntityMetadata],
    relations: &[mneme_store::RelationMetadata],
    limit: usize,
) -> Vec<UnboundGoldItem> {
    let mut outgoing_counts = std::collections::BTreeMap::<mneme_core::RecordId, u64>::new();
    for relation in relations {
        if let Some(from_id) = relation.from_id {
            let entry = outgoing_counts.entry(from_id).or_insert(0);
            *entry = entry.saturating_add(1);
        }
    }

    let mention_needles: Vec<String> = entities
        .iter()
        .filter(|entity| {
            !matches!(
                entity.entity_type.as_str(),
                "external_entity" | "external_document"
            )
        })
        .map(|entity| normalize_label(&entity.label))
        .filter(|norm| norm.len() >= MIN_MENTION_LEN && !is_stop_word(norm))
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect();

    let mut items = Vec::new();
    for doc in docs {
        if let Some(scope) = scope_filter
            && doc.scope != *scope
        {
            continue;
        }
        let has_entity_binding = doc.bound_entity.is_some();
        let mut outgoing = outgoing_counts.get(&doc.record_id).copied().unwrap_or(0);
        if let Some(bound_id) = doc.bound_entity
            && bound_id != doc.record_id
        {
            outgoing =
                outgoing.saturating_add(outgoing_counts.get(&bound_id).copied().unwrap_or(0));
        }

        if has_entity_binding && outgoing > 0 {
            continue;
        }

        let byte_length = doc.text.len();
        let unique_term_count = doc.terms.len();
        let identifier_count = doc.external_ids.len();
        if byte_length == 0 && unique_term_count == 0 {
            continue;
        }

        let lower_text = doc.text.to_ascii_lowercase();
        let entity_mention_count = mention_needles
            .iter()
            .filter(|needle| find_word_boundary_match(&lower_text, needle).is_some())
            .count();

        let density_score = ((unique_term_count as f64) + 1.0).ln() * 1.5
            + (identifier_count as f64) * 2.0
            + (entity_mention_count as f64) * 1.5
            + ((byte_length as f64) / 500.0).min(3.0);
        let isolation_bonus = match (has_entity_binding, outgoing == 0) {
            (false, true) => 2.2,
            (false, false) => 1.2,
            (true, true) => 1.0,
            (true, false) => 0.0,
        };
        let total_score = round4(density_score + isolation_bonus);

        let mut reasons = Vec::new();
        if !has_entity_binding {
            reasons.push("missing :entity-id: binding".to_owned());
        }
        if outgoing == 0 {
            reasons.push("0 outgoing relations".to_owned());
        }
        reasons.push(format!("{unique_term_count} unique salient terms"));
        if identifier_count > 0 {
            reasons.push(format!("{identifier_count} embedded identifier(s)"));
        }
        if entity_mention_count > 0 {
            reasons.push(format!("{entity_mention_count} vault entity mention(s)"));
        }

        items.push(UnboundGoldItem {
            record_id: doc.record_id.to_hex(),
            scope: doc.scope.to_string(),
            path: doc.path.clone(),
            title: doc.title.clone(),
            has_entity_binding,
            outgoing_relations: outgoing,
            byte_length: count_u64(byte_length),
            unique_term_count: count_u64(unique_term_count),
            identifier_count: count_u64(identifier_count),
            entity_mention_count: count_u64(entity_mention_count),
            score: total_score,
            reasons,
        });
    }

    items.sort_by(|left, right| {
        right
            .score
            .total_cmp(&left.score)
            .then_with(|| left.record_id.cmp(&right.record_id))
    });
    items.truncate(limit);
    items
}
