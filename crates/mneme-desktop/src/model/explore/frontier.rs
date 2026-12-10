//! Capability #3: Epistemic Leverage Frontier — Tension Hotspots, Near-Bridge
//! Sparks, and Unbound Gold.
//!
//! Computes all three ranked exploration lenses strictly read-only against the
//! current workspace (and optional peer [`VaultAtlas`]), reusing
//! `mneme-memory` conflicts/corroboration/argumentation and Wave 16
//! [`crate::model::views::epistemics::v2`] indicators.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use super::atlas::{
    MAX_DOCS_PER_VAULT, MAX_ENTITIES_PER_VAULT, MAX_RELATIONS_PER_VAULT, MAX_SOURCE_READ_BYTES,
    VaultAtlas, collect_document_metadata, collect_entity_metadata, collect_relation_metadata,
};
use super::{
    bounded_snippet, bounded_usize, extract_terms, len_u32, load_scoped_view_at, open_read_only,
    read_bounded_source_text,
};
use crate::model::UiError;
use crate::model::views::epistemics::v2;

/// Default item limit per frontier lens.
pub const DEFAULT_LENS_LIMIT: u32 = 12;
/// Hard ceiling on items per frontier lens.
pub const MAX_LENS_LIMIT: u32 = 64;
/// Maximum assertions inspected for tension hotspots in one pass.
pub const MAX_ASSERTIONS_SCANNED: u32 = 1024;

const MAX_REASONS: usize = 6;
const MAX_TOP_TERMS: usize = 8;
const SNIPPET_CHARS: usize = 160;

/// Request for [`compute_frontier`].
#[derive(Clone, Debug)]
pub struct FrontierRequest {
    pub root: PathBuf,
    pub scope: mneme_core::ScopeId,
    /// Optional peer vault atlas for cross-vault near-bridge spark detection.
    pub atlas: Option<VaultAtlas>,
    /// Optional evaluation instant for conflict detection; defaults to the
    /// head revision's commit timestamp (deterministic, no ambient clock).
    pub at: Option<mneme_core::Timestamp>,
    pub limit_per_lens: u32,
}

/// Visual/triage severity of one tension hotspot.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum TensionSeverity {
    Low,
    Medium,
    High,
}

impl TensionSeverity {
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::High => "high",
            Self::Medium => "medium",
            Self::Low => "low",
        }
    }
}

/// Lens A: One epistemic tension hotspot (disputed/conflicted claim, open
/// defeater, SPOF HardCore, regime drift, bound attack, or weak corroboration).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TensionHotspot {
    pub record_id: mneme_core::RecordId,
    pub subject: mneme_core::RecordId,
    pub predicate: String,
    pub value: String,
    pub lifecycle: String,
    pub severity: TensionSeverity,
    pub leverage_score: u32,
    pub corroboration_roots: u32,
    pub defeater_count: u32,
    pub is_conflicted: bool,
    pub is_spof: bool,
    pub is_regime_drifted: bool,
    pub reasons: Vec<String>,
}

/// Mechanism that surfaced a [`BridgeSpark`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum BridgeSparkKind {
    SharedExternalId,
    SharedEntityLabel,
    SharedSalientTerm,
}

impl BridgeSparkKind {
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::SharedExternalId => "shared-external-id",
            Self::SharedEntityLabel => "shared-entity-label",
            Self::SharedSalientTerm => "shared-salient-term",
        }
    }
}

/// Lens B: An unlinked cross-scope or cross-vault conceptual bridge candidate.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BridgeSpark {
    pub kind: BridgeSparkKind,
    pub label: String,
    pub spark_score: u32,
    pub local_record_id: mneme_core::RecordId,
    pub local_scope: mneme_core::ScopeId,
    pub local_title: String,
    pub peer_vault: String,
    pub peer_scope: mneme_core::ScopeId,
    pub peer_record_id: mneme_core::RecordId,
    pub peer_title: String,
    pub reason: String,
}

/// Lens C: A high-density committed document lacking an `:entity-id:` binding
/// or graph relations.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnboundGoldEntry {
    pub document_id: mneme_core::RecordId,
    pub path: Option<String>,
    pub title: String,
    pub source_bytes: u64,
    pub term_count: u32,
    pub has_entity_binding: bool,
    pub relation_count: u32,
    pub density_score: u32,
    pub top_terms: Vec<String>,
    pub snippet: String,
}

/// Complete Epistemic Leverage Frontier output for one scope.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FrontierReport {
    pub revision: mneme_core::WorkspaceRevisionId,
    pub scope: mneme_core::ScopeId,
    pub tension_hotspots: Vec<TensionHotspot>,
    pub near_bridge_sparks: Vec<BridgeSpark>,
    pub unbound_gold: Vec<UnboundGoldEntry>,
    pub truncated: bool,
}

/// Compute all three Epistemic Leverage Frontier lenses strictly read-only.
pub fn compute_frontier(request: &FrontierRequest) -> Result<FrontierReport, UiError> {
    if let Some(atlas) = request.atlas.as_ref() {
        atlas.validate()?;
    }
    let limit = bounded_usize(request.limit_per_lens, DEFAULT_LENS_LIMIT, MAX_LENS_LIMIT);
    let workspace = open_read_only(&request.root)?;
    let revision = workspace.current_revision()?;
    let view = load_scoped_view_at(&workspace, &request.scope, Some(revision))?;

    let eval_at = match request.at {
        Some(ts) => ts,
        None => head_commit_timestamp(&workspace, revision),
    };

    let (tension_hotspots, tension_cut) =
        compute_tension_hotspots(&view, &request.scope, eval_at, limit);
    let (unbound_gold, gold_cut) = compute_unbound_gold(&workspace, &view, &request.scope, limit);
    let (near_bridge_sparks, sparks_cut) = compute_near_bridge_sparks(
        &workspace,
        &request.root,
        &view,
        &request.scope,
        request.atlas.as_ref(),
        limit,
    );

    Ok(FrontierReport {
        revision,
        scope: request.scope.clone(),
        tension_hotspots,
        near_bridge_sparks,
        unbound_gold,
        truncated: tension_cut || gold_cut || sparks_cut,
    })
}

fn head_commit_timestamp(
    workspace: &mneme_store::Workspace,
    revision: mneme_core::WorkspaceRevisionId,
) -> mneme_core::Timestamp {
    let wanted = BTreeSet::from([revision]);
    let nanos = workspace
        .revision_commits_for(&wanted)
        .ok()
        .and_then(|commits| commits.get(&revision).map(|commit| commit.committed_at_ns))
        .unwrap_or(0);
    mneme_core::Timestamp::from_nanos(nanos)
}

fn compute_tension_hotspots(
    view: &mneme_memory::View,
    scope: &mneme_core::ScopeId,
    at: mneme_core::Timestamp,
    limit: usize,
) -> (Vec<TensionHotspot>, bool) {
    let signals = v2::project(view);
    let belief_query = mneme_memory::BeliefView {
        scope: scope.clone(),
        at,
        include_hypothetical: false,
        include_disputed: true,
    };
    let conflicted_ids: BTreeSet<mneme_core::RecordId> = view
        .conflicts(&belief_query)
        .map(|groups| {
            groups
                .into_iter()
                .flat_map(|group| group.assertions.into_iter().map(|a| a.record.record_id))
                .collect()
        })
        .unwrap_or_default();

    let scan_cap = bounded_usize(
        MAX_ASSERTIONS_SCANNED,
        MAX_ASSERTIONS_SCANNED,
        MAX_ASSERTIONS_SCANNED,
    );
    let mut scanned = 0_usize;
    let mut truncated = false;
    let mut hotspots = Vec::new();

    for record in &view.snapshot().records {
        if record.scope != *scope || record.kind != mneme_core::RecordKind::Assertion {
            continue;
        }
        if view.suppression_for(record).is_some() {
            continue;
        }
        if scanned >= scan_cap {
            truncated = true;
            break;
        }
        scanned = scanned.saturating_add(1);
        let Ok(assertion) = mneme_memory::AssertionView::parse(record.clone()) else {
            continue;
        };
        if matches!(
            assertion.lifecycle,
            mneme_core::Lifecycle::Retracted | mneme_core::Lifecycle::Superseded
        ) {
            continue;
        }
        if let Some(hotspot) = score_tension_assertion(view, &signals, &conflicted_ids, &assertion)
        {
            hotspots.push(hotspot);
        }
    }

    hotspots.sort_by(|left, right| {
        right
            .leverage_score
            .cmp(&left.leverage_score)
            .then_with(|| right.severity.cmp(&left.severity))
            .then_with(|| left.record_id.to_hex().cmp(&right.record_id.to_hex()))
    });
    if hotspots.len() > limit {
        truncated = true;
        hotspots.truncate(limit);
    }
    (hotspots, truncated)
}

fn score_tension_assertion(
    view: &mneme_memory::View,
    signals: &v2::EpistemicSignals,
    conflicted_ids: &BTreeSet<mneme_core::RecordId>,
    assertion: &mneme_memory::AssertionView,
) -> Option<TensionHotspot> {
    let id = assertion.record.record_id;
    let node_id = id.to_hex();
    let mut score = 0_u32;
    let mut reasons = Vec::new();

    let is_conflicted = conflicted_ids.contains(&id);
    if is_conflicted {
        score = score.saturating_add(350);
        push_reason(&mut reasons, "part of an active belief conflict".to_owned());
    }
    if assertion.lifecycle == mneme_core::Lifecycle::Disputed {
        score = score.saturating_add(320);
        push_reason(&mut reasons, "assertion lifecycle is disputed".to_owned());
    }

    let verdict = view.argumentation_verdict(id).ok();
    let defeater_count = verdict.as_ref().map_or(0_u32, |v| len_u32(v.defeats.len()));
    if let Some(verdict) = verdict.as_ref() {
        match verdict.status {
            mneme_memory::ArgumentationStatus::Out => {
                score = score.saturating_add(300);
                push_reason(
                    &mut reasons,
                    format!("defeated (OUT) with {defeater_count} open defeater(s)"),
                );
            }
            mneme_memory::ArgumentationStatus::Undec => {
                score = score.saturating_add(220);
                push_reason(
                    &mut reasons,
                    format!("contested (UNDEC) with {defeater_count} defeater(s)"),
                );
            }
            mneme_memory::ArgumentationStatus::In if defeater_count > 0 => {
                score = score.saturating_add(120);
                push_reason(
                    &mut reasons,
                    format!("challenged by {defeater_count} defeater(s)"),
                );
            }
            mneme_memory::ArgumentationStatus::In => {}
        }
    }

    let corroboration_roots = view
        .corroboration(id)
        .ok()
        .map_or(0_u32, |corr| len_u32(corr.independent_supports));
    if corroboration_roots == 0 {
        score = score.saturating_add(160);
        push_reason(
            &mut reasons,
            "zero independent corroboration roots".to_owned(),
        );
    } else if corroboration_roots == 1 {
        score = score.saturating_add(80);
        push_reason(
            &mut reasons,
            "single corroboration root (low corroboration)".to_owned(),
        );
    }

    let is_regime_drifted = signals
        .regime_for(&node_id)
        .is_some_and(v2::RegimeIndicator::is_drifted);
    if is_regime_drifted {
        score = score.saturating_add(280);
        push_reason(
            &mut reasons,
            "validity envelope has RegimeDrifted".to_owned(),
        );
    }

    let is_spof = signals.debt_for(&node_id).is_some_and(|debt| debt.is_spof);
    if let Some(debt) = signals.debt_for(&node_id) {
        if debt.is_spof {
            score = score.saturating_add(260);
            push_reason(
                &mut reasons,
                format!(
                    "SPOF HardCore #{} (blast radius {})",
                    debt.fragility_rank, debt.downstream_blast_radius
                ),
            );
        } else if debt.role == v2::DebtRole::HardCore {
            score = score.saturating_add(120);
            push_reason(&mut reasons, format!("HardCore #{}", debt.fragility_rank));
        }
    }

    let attack_count = len_u32(signals.attacks_targeting(&node_id).len());
    if attack_count > 0 {
        score = score.saturating_add(240);
        push_reason(
            &mut reasons,
            format!("targeted by {attack_count} quantitative bound attack(s)"),
        );
    }

    if score == 0 {
        return None;
    }

    let severity = if score >= 400 || is_conflicted || is_spof || is_regime_drifted {
        TensionSeverity::High
    } else if score >= 200 {
        TensionSeverity::Medium
    } else {
        TensionSeverity::Low
    };

    Some(TensionHotspot {
        record_id: id,
        subject: assertion.subject,
        predicate: assertion.predicate.clone(),
        value: mneme_core::text::render(&assertion.value),
        lifecycle: assertion.lifecycle.symbol().to_owned(),
        severity,
        leverage_score: score,
        corroboration_roots,
        defeater_count,
        is_conflicted,
        is_spof,
        is_regime_drifted,
        reasons,
    })
}

fn compute_unbound_gold(
    workspace: &mneme_store::Workspace,
    view: &mneme_memory::View,
    scope: &mneme_core::ScopeId,
    limit: usize,
) -> (Vec<UnboundGoldEntry>, bool) {
    let (relations, rels_cut) =
        collect_relation_metadata(workspace, Some(scope), MAX_RELATIONS_PER_VAULT);
    let mut relation_degree: BTreeMap<mneme_core::RecordId, u32> = BTreeMap::new();
    for relation in &relations {
        if let Some(from) = relation.from_id {
            let count = relation_degree.entry(from).or_insert(0);
            *count = count.saturating_add(1);
        }
        if let Some(to) = relation.to_id {
            let count = relation_degree.entry(to).or_insert(0);
            *count = count.saturating_add(1);
        }
    }

    let max_source_bytes = bounded_usize(
        MAX_SOURCE_READ_BYTES,
        MAX_SOURCE_READ_BYTES,
        MAX_SOURCE_READ_BYTES,
    );
    let doc_cap = bounded_usize(MAX_DOCS_PER_VAULT, MAX_DOCS_PER_VAULT, MAX_DOCS_PER_VAULT);
    let mut scanned = 0_usize;
    let mut truncated = rels_cut;
    let mut entries = Vec::new();

    for record in &view.snapshot().records {
        if record.scope != *scope || record.kind != mneme_core::RecordKind::Document {
            continue;
        }
        if view.suppression_for(record).is_some() {
            continue;
        }
        if scanned >= doc_cap {
            truncated = true;
            break;
        }
        scanned = scanned.saturating_add(1);
        let Ok(doc) = mneme_doc::DocumentView::parse(record.clone()) else {
            continue;
        };
        let has_entity_binding = doc.entity.is_some();
        let doc_relations = relation_degree.get(&record.record_id).copied().unwrap_or(0);
        let entity_relations = doc
            .entity
            .and_then(|eid| relation_degree.get(&eid).copied())
            .unwrap_or(0);
        let relation_count = doc_relations.saturating_add(entity_relations);
        if has_entity_binding && relation_count > 0 {
            continue;
        }

        let source_pin = mneme_core::SourcePin::new(doc.source.source, doc.source.revision);
        let source_text =
            read_bounded_source_text(view, scope, source_pin, max_source_bytes).unwrap_or_default();
        let source_bytes = u64::try_from(source_text.len()).unwrap_or(u64::MAX);
        let terms = extract_terms(&format!("{}\n{}", doc.title, source_text), 128);
        let term_count = len_u32(terms.len());
        let non_empty_lines = len_u32(
            source_text
                .lines()
                .filter(|line| !line.trim().is_empty())
                .count(),
        );
        let density_score = term_count
            .saturating_mul(15)
            .saturating_add(non_empty_lines.saturating_mul(8))
            .saturating_add(if has_entity_binding { 0 } else { 100 })
            .saturating_add(if relation_count == 0 { 60 } else { 0 });

        let mut ranked: Vec<(&String, u32)> = terms.iter().map(|(k, v)| (k, *v)).collect();
        ranked.sort_by(|left, right| right.1.cmp(&left.1).then_with(|| left.0.cmp(right.0)));
        let top_terms = ranked
            .into_iter()
            .take(MAX_TOP_TERMS)
            .map(|(term, _)| term.clone())
            .collect();

        entries.push(UnboundGoldEntry {
            document_id: record.record_id,
            path: doc.path,
            title: doc.title,
            source_bytes,
            term_count,
            has_entity_binding,
            relation_count,
            density_score,
            top_terms,
            snippet: bounded_snippet(&source_text, SNIPPET_CHARS),
        });
    }

    entries.sort_by(|left, right| {
        right
            .density_score
            .cmp(&left.density_score)
            .then_with(|| left.document_id.to_hex().cmp(&right.document_id.to_hex()))
    });
    if entries.len() > limit {
        truncated = true;
        entries.truncate(limit);
    }
    (entries, truncated)
}

struct LocalBridgeIndex {
    linked_pairs: BTreeSet<(mneme_core::RecordId, mneme_core::RecordId)>,
    entities_by_ext: BTreeMap<String, (mneme_core::RecordId, String)>,
    entities_by_label: BTreeMap<String, (mneme_core::RecordId, String)>,
    docs_by_term: BTreeMap<String, (mneme_core::RecordId, String)>,
}

fn build_local_bridge_index(
    workspace: &mneme_store::Workspace,
    view: &mneme_memory::View,
    scope: &mneme_core::ScopeId,
) -> (LocalBridgeIndex, bool) {
    let (relations, rels_cut) =
        collect_relation_metadata(workspace, Some(scope), MAX_RELATIONS_PER_VAULT);
    let mut linked_pairs = BTreeSet::new();
    for relation in relations {
        if let (Some(from), Some(to)) = (relation.from_id, relation.to_id) {
            linked_pairs.insert((from, to));
            linked_pairs.insert((to, from));
        }
    }

    let (entities, ent_cut) =
        collect_entity_metadata(workspace, Some(scope), MAX_ENTITIES_PER_VAULT);
    let mut entities_by_ext = BTreeMap::new();
    let mut entities_by_label = BTreeMap::new();
    for entity in entities {
        if let Some(ext) = entity.external_id.as_deref() {
            let norm = ext.trim().to_ascii_lowercase();
            if !norm.is_empty() {
                entities_by_ext
                    .entry(norm)
                    .or_insert((entity.record_id, entity.label.clone()));
            }
        }
        let label_norm = entity.label.trim().to_ascii_lowercase();
        if label_norm.len() >= 4 {
            entities_by_label
                .entry(label_norm)
                .or_insert((entity.record_id, entity.label));
        }
    }

    let max_source_bytes = bounded_usize(
        MAX_SOURCE_READ_BYTES,
        MAX_SOURCE_READ_BYTES,
        MAX_SOURCE_READ_BYTES,
    );
    let mut docs_by_term = BTreeMap::new();
    for record in &view.snapshot().records {
        if record.scope != *scope || record.kind != mneme_core::RecordKind::Document {
            continue;
        }
        let Ok(doc) = mneme_doc::DocumentView::parse(record.clone()) else {
            continue;
        };
        let source_pin = mneme_core::SourcePin::new(doc.source.source, doc.source.revision);
        let text =
            read_bounded_source_text(view, scope, source_pin, max_source_bytes).unwrap_or_default();
        let terms = extract_terms(&format!("{}\n{}", doc.title, text), 64);
        for term in terms.into_keys() {
            if term.len() >= 5 {
                docs_by_term
                    .entry(term)
                    .or_insert((record.record_id, doc.title.clone()));
            }
        }
    }

    (
        LocalBridgeIndex {
            linked_pairs,
            entities_by_ext,
            entities_by_label,
            docs_by_term,
        },
        rels_cut || ent_cut,
    )
}

fn compute_near_bridge_sparks(
    workspace: &mneme_store::Workspace,
    local_root: &std::path::Path,
    view: &mneme_memory::View,
    scope: &mneme_core::ScopeId,
    atlas: Option<&VaultAtlas>,
    limit: usize,
) -> (Vec<BridgeSpark>, bool) {
    let (local_idx, mut truncated) = build_local_bridge_index(workspace, view, scope);
    let mut sparks = Vec::new();
    let mut seen_keys: BTreeSet<(String, String, String)> = BTreeSet::new();

    // 1. Cross-scope sparks inside the same vault.
    let (all_entities, ent_cut) = collect_entity_metadata(workspace, None, MAX_ENTITIES_PER_VAULT);
    let (all_docs, doc_cut) = collect_document_metadata(workspace, None, MAX_DOCS_PER_VAULT);
    truncated = truncated || ent_cut || doc_cut;

    for entity in &all_entities {
        if entity.scope == *scope {
            continue;
        }
        collect_entity_sparks(
            &local_idx,
            scope,
            "local",
            entity,
            &mut seen_keys,
            &mut sparks,
        );
    }
    for doc in &all_docs {
        if doc.scope == *scope {
            continue;
        }
        collect_doc_title_sparks(&local_idx, scope, "local", doc, &mut seen_keys, &mut sparks);
    }

    // 2. Cross-vault sparks from optional peer atlas (strictly read-only).
    if let Some(atlas) = atlas {
        let canonical_local =
            std::fs::canonicalize(local_root).unwrap_or_else(|_| local_root.to_path_buf());
        let mut entries: Vec<&super::atlas::VaultEntry> = atlas.vaults.iter().collect();
        entries.sort_by(|left, right| left.name.cmp(&right.name));
        for entry in entries {
            let canonical_peer =
                std::fs::canonicalize(&entry.path).unwrap_or_else(|_| entry.path.clone());
            if canonical_peer == canonical_local {
                continue;
            }
            let Ok(peer_ws) = open_read_only(&entry.path) else {
                continue;
            };
            let (peer_entities, peer_ent_cut) =
                collect_entity_metadata(&peer_ws, None, MAX_ENTITIES_PER_VAULT);
            let (peer_docs, peer_doc_cut) =
                collect_document_metadata(&peer_ws, None, MAX_DOCS_PER_VAULT);
            truncated = truncated || peer_ent_cut || peer_doc_cut;
            for entity in &peer_entities {
                collect_entity_sparks(
                    &local_idx,
                    scope,
                    &entry.name,
                    entity,
                    &mut seen_keys,
                    &mut sparks,
                );
            }
            for doc in &peer_docs {
                collect_doc_title_sparks(
                    &local_idx,
                    scope,
                    &entry.name,
                    doc,
                    &mut seen_keys,
                    &mut sparks,
                );
            }
        }
    }

    sparks.sort_by(|left, right| {
        right
            .spark_score
            .cmp(&left.spark_score)
            .then_with(|| left.peer_vault.cmp(&right.peer_vault))
            .then_with(|| left.label.cmp(&right.label))
            .then_with(|| {
                left.peer_record_id
                    .to_hex()
                    .cmp(&right.peer_record_id.to_hex())
            })
    });
    if sparks.len() > limit {
        truncated = true;
        sparks.truncate(limit);
    }
    (sparks, truncated)
}

fn collect_entity_sparks(
    local: &LocalBridgeIndex,
    local_scope: &mneme_core::ScopeId,
    peer_vault: &str,
    entity: &mneme_store::EntityMetadata,
    seen: &mut BTreeSet<(String, String, String)>,
    sparks: &mut Vec<BridgeSpark>,
) {
    if let Some(ext) = entity.external_id.as_deref() {
        let norm = ext.trim().to_ascii_lowercase();
        if let Some((local_id, local_title)) = local.entities_by_ext.get(&norm)
            && !local.linked_pairs.contains(&(*local_id, entity.record_id))
            && seen.insert((
                peer_vault.to_owned(),
                local_id.to_hex(),
                entity.record_id.to_hex(),
            ))
        {
            sparks.push(BridgeSpark {
                kind: BridgeSparkKind::SharedExternalId,
                label: ext.trim().to_owned(),
                spark_score: 500,
                local_record_id: *local_id,
                local_scope: local_scope.clone(),
                local_title: local_title.clone(),
                peer_vault: peer_vault.to_owned(),
                peer_scope: entity.scope.clone(),
                peer_record_id: entity.record_id,
                peer_title: entity.label.clone(),
                reason: format!("shared external id {ext} without linking relation"),
            });
            return;
        }
    }

    let label_norm = entity.label.trim().to_ascii_lowercase();
    if let Some((local_id, local_title)) = local.entities_by_label.get(&label_norm)
        && !local.linked_pairs.contains(&(*local_id, entity.record_id))
        && seen.insert((
            peer_vault.to_owned(),
            local_id.to_hex(),
            entity.record_id.to_hex(),
        ))
    {
        sparks.push(BridgeSpark {
            kind: BridgeSparkKind::SharedEntityLabel,
            label: entity.label.clone(),
            spark_score: 360,
            local_record_id: *local_id,
            local_scope: local_scope.clone(),
            local_title: local_title.clone(),
            peer_vault: peer_vault.to_owned(),
            peer_scope: entity.scope.clone(),
            peer_record_id: entity.record_id,
            peer_title: entity.label.clone(),
            reason: format!(
                "entity {:?} appears in both {local_scope} and {} ({peer_vault}) without relation",
                entity.label, entity.scope
            ),
        });
    }
}

fn collect_doc_title_sparks(
    local: &LocalBridgeIndex,
    local_scope: &mneme_core::ScopeId,
    peer_vault: &str,
    doc: &mneme_store::DocumentMetadata,
    seen: &mut BTreeSet<(String, String, String)>,
    sparks: &mut Vec<BridgeSpark>,
) {
    let title_terms = extract_terms(&doc.title, 16);
    for term in title_terms.into_keys() {
        if term.len() < 5 {
            continue;
        }
        if let Some((local_id, local_title)) = local.docs_by_term.get(&term)
            && !local.linked_pairs.contains(&(*local_id, doc.record_id))
            && seen.insert((
                peer_vault.to_owned(),
                local_id.to_hex(),
                doc.record_id.to_hex(),
            ))
        {
            sparks.push(BridgeSpark {
                kind: BridgeSparkKind::SharedSalientTerm,
                label: term.clone(),
                spark_score: 210,
                local_record_id: *local_id,
                local_scope: local_scope.clone(),
                local_title: local_title.clone(),
                peer_vault: peer_vault.to_owned(),
                peer_scope: doc.scope.clone(),
                peer_record_id: doc.record_id,
                peer_title: doc.title.clone(),
                reason: format!(
                    "shared salient term {term:?} across {local_scope} and {} ({peer_vault})",
                    doc.scope
                ),
            });
            break;
        }
    }
}

fn push_reason(reasons: &mut Vec<String>, reason: String) {
    if reasons.len() < MAX_REASONS && !reasons.iter().any(|existing| existing == &reason) {
        reasons.push(reason);
    }
}
