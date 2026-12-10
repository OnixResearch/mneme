//! Rich `vein` Platonic Form ingestion: seam clusters (`seam_cluster` +
//! `member_of` + `Proposal`) and structural type-shape clusters
//! (`type_unit` + `type_shape_cluster` + `isomorphic_type_shape` + `Proposal`).
//!
//! Every mined entity, relation, and proposal stays strictly `proposed` and is
//! never silently promoted to an epistemic assertion.

use std::collections::{BTreeSet, HashSet};

use super::oracle::{
    VeinBuildCtx, VeinCodeUnitRef, det_record_id, ensure_vein_repo, ensure_vein_unit,
    ensure_vein_unit_in_repo, local_entity_ref, push_vein_optional_integer, record_draft,
    symbol_string, symbol_symbol,
};

/// One bounded-density seam cluster from `vein --json` (`clusters[]`).
#[derive(Clone, Debug, serde::Deserialize)]
pub(crate) struct VeinSeamCluster {
    pub(crate) id: String,
    #[serde(default)]
    pub(crate) kind: String,
    #[serde(default)]
    pub(crate) exact_kind: String,
    #[serde(default)]
    pub(crate) member_count: usize,
    #[serde(default)]
    pub(crate) repo_count: usize,
    #[serde(default)]
    pub(crate) crate_count: usize,
    #[serde(default)]
    pub(crate) duplicated_lines: usize,
    #[serde(default)]
    pub(crate) avg_jaccard: f64,
    #[serde(default)]
    pub(crate) roi_score: f64,
    #[serde(default)]
    pub(crate) category: String,
    #[serde(default)]
    pub(crate) members: Vec<VeinCodeUnitRef>,
}

/// One type declaration member inside a `vein --json` `structural_type_clusters[]` entry.
#[derive(Clone, Debug, serde::Deserialize)]
pub(crate) struct VeinTypeMemberRef {
    pub(crate) repo: String,
    pub(crate) path: String,
    pub(crate) name: String,
    #[serde(default)]
    pub(crate) line: usize,
    #[serde(default)]
    pub(crate) serde_attrs: Vec<String>,
}

/// One language-scoped structural type-shape cluster from `vein --json`
/// (`structural_type_clusters[]`).
#[derive(Clone, Debug, serde::Deserialize)]
pub(crate) struct VeinStructuralTypeCluster {
    pub(crate) shape_blake3: String,
    #[serde(default)]
    pub(crate) kind: String,
    #[serde(default)]
    pub(crate) canonical_signature: String,
    #[serde(default)]
    pub(crate) member_count: usize,
    #[serde(default)]
    pub(crate) repo_count: usize,
    #[serde(default)]
    pub(crate) language: Option<String>,
    #[serde(default)]
    pub(crate) members: Vec<VeinTypeMemberRef>,
}

/// Counters for Platonic seam and structural type-shape drafts emitted during
/// `build_vein_drafts`.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct PlatonicCounters {
    pub(super) seam_clusters: u64,
    pub(super) member_of_relations: u64,
    pub(super) type_shape_clusters: u64,
    pub(super) type_units: u64,
    pub(super) isomorphic_type_shape_relations: u64,
    pub(super) proposals: u64,
}

/// Deterministic `Proposal` record ID for a `seam_cluster` entity.
pub(crate) fn seam_cluster_proposal_id(cluster_id: mneme_core::RecordId) -> mneme_core::RecordId {
    det_record_id(&format!("code:proposal:seam_cluster:{cluster_id}"))
}

/// Deterministic `Proposal` record ID for a `type_shape_cluster` entity.
pub(crate) fn type_shape_cluster_proposal_id(
    cluster_id: mneme_core::RecordId,
) -> mneme_core::RecordId {
    det_record_id(&format!("code:proposal:type_shape_cluster:{cluster_id}"))
}

/// Emit `proposed` `seam_cluster`, `member_of`, `type_unit`,
/// `type_shape_cluster`, `isomorphic_type_shape`, and `Proposal` drafts for
/// rich `vein --json` reports.
pub(super) fn emit_platonic_clusters(
    ctx: &VeinBuildCtx<'_>,
    clusters: &[VeinSeamCluster],
    type_clusters: &[VeinStructuralTypeCluster],
    emitted_ids: &mut BTreeSet<mneme_core::RecordId>,
    drafts: &mut Vec<mneme_store::RecordDraft>,
) -> PlatonicCounters {
    let mut counters = PlatonicCounters::default();
    for cluster in clusters {
        emit_seam_cluster(ctx, cluster, emitted_ids, drafts, &mut counters);
    }
    for type_cluster in type_clusters {
        emit_type_shape_cluster(ctx, type_cluster, emitted_ids, drafts, &mut counters);
    }
    counters
}

fn emit_seam_cluster(
    ctx: &VeinBuildCtx<'_>,
    cluster: &VeinSeamCluster,
    emitted_ids: &mut BTreeSet<mneme_core::RecordId>,
    drafts: &mut Vec<mneme_store::RecordDraft>,
    counters: &mut PlatonicCounters,
) {
    if cluster.id.trim().is_empty() {
        return;
    }
    let cluster_id = det_record_id(&format!("code:seam_cluster:{}", cluster.id));
    let meta = SeamMeta::from_cluster(cluster);
    if !ctx.existing_by_id.contains_key(&cluster_id) && emitted_ids.insert(cluster_id) {
        drafts.push(build_seam_cluster_entity(ctx, cluster, &meta, cluster_id));
        counters.seam_clusters = counters.seam_clusters.saturating_add(1);
    }
    for member in &cluster.members {
        let unit_id = ensure_vein_unit(ctx, member, emitted_ids, drafts);
        let rel_id = det_record_id(&format!("code:rel:member_of:{unit_id}:{cluster_id}"));
        if !ctx.existing_by_id.contains_key(&rel_id) && emitted_ids.insert(rel_id) {
            drafts.push(build_member_of_relation(
                ctx, cluster, &meta, unit_id, cluster_id, rel_id,
            ));
            counters.member_of_relations = counters.member_of_relations.saturating_add(1);
        }
    }
    let prop_id = seam_cluster_proposal_id(cluster_id);
    if !ctx.existing_by_id.contains_key(&prop_id) && emitted_ids.insert(prop_id) {
        drafts.push(build_seam_cluster_proposal(
            ctx, cluster, &meta, cluster_id, prop_id,
        ));
        counters.proposals = counters.proposals.saturating_add(1);
    }
}

struct SeamMeta<'a> {
    kind: &'a str,
    exact_kind: &'a str,
    category: &'a str,
    member_count: u64,
    repo_count: u64,
    crate_count: u64,
    duplicated_lines: u64,
    shared_symbols: String,
    representative_symbol: String,
}

impl<'a> SeamMeta<'a> {
    fn from_cluster(cluster: &'a VeinSeamCluster) -> Self {
        let kind = non_empty_or(&cluster.kind, "function");
        let exact_kind = non_empty_or(&cluster.exact_kind, "near-clone");
        let category = non_empty_or(&cluster.category, "logic");
        let member_count = if cluster.member_count > 0 {
            cluster.member_count
        } else {
            cluster.members.len()
        };
        let repo_count = if cluster.repo_count > 0 {
            cluster.repo_count
        } else {
            cluster
                .members
                .iter()
                .map(|m| m.repo.as_str())
                .collect::<HashSet<_>>()
                .len()
        };
        let mut symbols: BTreeSet<&str> = BTreeSet::new();
        for m in &cluster.members {
            let trimmed = m.symbol.trim();
            if !trimmed.is_empty() {
                symbols.insert(trimmed);
            }
        }
        let representative_symbol = symbols.iter().next().copied().unwrap_or("").to_owned();
        let shared_symbols = symbols.into_iter().take(8).collect::<Vec<_>>().join(", ");
        Self {
            kind,
            exact_kind,
            category,
            member_count: member_count as u64,
            repo_count: repo_count as u64,
            crate_count: cluster.crate_count as u64,
            duplicated_lines: cluster.duplicated_lines as u64,
            shared_symbols,
            representative_symbol,
        }
    }
}

fn build_seam_cluster_entity(
    ctx: &VeinBuildCtx<'_>,
    cluster: &VeinSeamCluster,
    meta: &SeamMeta<'_>,
    cluster_id: mneme_core::RecordId,
) -> mneme_store::RecordDraft {
    let label = if meta.representative_symbol.is_empty() {
        format!("seam:{}", cluster.id)
    } else {
        format!("seam:{} ({})", cluster.id, meta.representative_symbol)
    };
    let mut props = vec![
        symbol_string("avg-jaccard", format!("{:.4}", cluster.avg_jaccard)),
        symbol_symbol(("category", meta.category)),
        symbol_string("cluster-id", cluster.id.clone()),
        symbol_symbol(("exact-kind", meta.exact_kind)),
        symbol_string("external-id", format!("code:seam_cluster:{}", cluster.id)),
        symbol_symbol(("kind", meta.kind)),
        symbol_string("miner", "vein".to_owned()),
        symbol_string("roi-score", format!("{:.4}", cluster.roi_score)),
        symbol_string("shared-symbols", meta.shared_symbols.clone()),
        // Strictly proposed: mined seam clusters are never silently promoted.
        symbol_symbol(("status", "proposed")),
    ];
    push_vein_optional_integer(&mut props, "crate-count", meta.crate_count);
    push_vein_optional_integer(&mut props, "duplicated-lines", meta.duplicated_lines);
    push_vein_optional_integer(&mut props, "member-count", meta.member_count);
    push_vein_optional_integer(&mut props, "repo-count", meta.repo_count);

    let payload = mneme_core::Payload::new([
        symbol_symbol(("entity-type", "seam_cluster")),
        symbol_string("label", label),
        (
            mneme_core::Symbol::from("properties"),
            mneme_core::Value::symbol_dictionary(props),
        ),
    ]);
    record_draft(
        ctx.scope,
        ctx.next_sequence,
        mneme_core::RecordKind::Entity,
        cluster_id,
        payload,
    )
}

fn build_member_of_relation(
    ctx: &VeinBuildCtx<'_>,
    cluster: &VeinSeamCluster,
    meta: &SeamMeta<'_>,
    unit_id: mneme_core::RecordId,
    cluster_id: mneme_core::RecordId,
    rel_id: mneme_core::RecordId,
) -> mneme_store::RecordDraft {
    let props = mneme_core::Value::symbol_dictionary([
        symbol_symbol(("category", meta.category)),
        symbol_string("cluster-id", cluster.id.clone()),
        symbol_symbol(("exact-kind", meta.exact_kind)),
        symbol_string("miner", "vein".to_owned()),
        symbol_string("roi-score", format!("{:.4}", cluster.roi_score)),
        // Strictly proposed: mined memberships are never silently promoted.
        symbol_symbol(("status", "proposed")),
    ]);
    let payload = mneme_core::Payload::new([
        symbol_symbol(("relation-type", "member_of")),
        (mneme_core::Symbol::from("from"), local_entity_ref(unit_id)),
        (mneme_core::Symbol::from("to"), local_entity_ref(cluster_id)),
        (mneme_core::Symbol::from("properties"), props),
    ]);
    record_draft(
        ctx.scope,
        ctx.next_sequence,
        mneme_core::RecordKind::Relation,
        rel_id,
        payload,
    )
}

fn build_seam_cluster_proposal(
    ctx: &VeinBuildCtx<'_>,
    cluster: &VeinSeamCluster,
    meta: &SeamMeta<'_>,
    cluster_id: mneme_core::RecordId,
    prop_id: mneme_core::RecordId,
) -> mneme_store::RecordDraft {
    let rationale = format!(
        "vein seam cluster {} (category={}, exact_kind={}, members={}, repos={}, duplicated_lines={}, roi={:.2})",
        cluster.id,
        meta.category,
        meta.exact_kind,
        meta.member_count,
        meta.repo_count,
        meta.duplicated_lines,
        cluster.roi_score,
    );
    let mut entries = vec![
        symbol_symbol(("proposal-kind", "seam_cluster")),
        (
            mneme_core::Symbol::from("candidate"),
            local_entity_ref(cluster_id),
        ),
        symbol_string("rationale", rationale),
        symbol_symbol(("status", "proposed")),
        symbol_string("cluster-id", cluster.id.clone()),
        symbol_string("roi-score", format!("{:.4}", cluster.roi_score)),
        symbol_symbol(("category", meta.category)),
        symbol_symbol(("exact-kind", meta.exact_kind)),
    ];
    push_vein_optional_integer(&mut entries, "repo-count", meta.repo_count);
    push_vein_optional_integer(&mut entries, "duplicated-lines", meta.duplicated_lines);
    push_vein_optional_integer(&mut entries, "member-count", meta.member_count);
    let payload = mneme_core::Payload::new(entries);
    record_draft(
        ctx.scope,
        ctx.next_sequence,
        mneme_core::RecordKind::Proposal,
        prop_id,
        payload,
    )
}

fn emit_type_shape_cluster(
    ctx: &VeinBuildCtx<'_>,
    cluster: &VeinStructuralTypeCluster,
    emitted_ids: &mut BTreeSet<mneme_core::RecordId>,
    drafts: &mut Vec<mneme_store::RecordDraft>,
    counters: &mut PlatonicCounters,
) {
    if cluster.shape_blake3.trim().is_empty() {
        return;
    }
    let meta = TypeShapeMeta::from_cluster(cluster);
    let cluster_id = det_record_id(&format!(
        "code:type_shape_cluster:{}:{}:{}",
        meta.language, meta.kind, cluster.shape_blake3
    ));
    if !ctx.existing_by_id.contains_key(&cluster_id) && emitted_ids.insert(cluster_id) {
        drafts.push(build_type_shape_cluster_entity(
            ctx, cluster, &meta, cluster_id,
        ));
        counters.type_shape_clusters = counters.type_shape_clusters.saturating_add(1);
    }
    for member in &cluster.members {
        let type_unit_id =
            ensure_type_unit(ctx, member, cluster, &meta, emitted_ids, drafts, counters);
        let rel_id = det_record_id(&format!(
            "code:rel:isomorphic_type_shape:{type_unit_id}:{cluster_id}"
        ));
        if !ctx.existing_by_id.contains_key(&rel_id) && emitted_ids.insert(rel_id) {
            drafts.push(build_isomorphic_type_shape_relation(
                ctx,
                cluster,
                &meta,
                type_unit_id,
                cluster_id,
                rel_id,
            ));
            counters.isomorphic_type_shape_relations =
                counters.isomorphic_type_shape_relations.saturating_add(1);
        }
    }
    let prop_id = type_shape_cluster_proposal_id(cluster_id);
    if !ctx.existing_by_id.contains_key(&prop_id) && emitted_ids.insert(prop_id) {
        drafts.push(build_type_shape_proposal(
            ctx, cluster, &meta, cluster_id, prop_id,
        ));
        counters.proposals = counters.proposals.saturating_add(1);
    }
}

struct TypeShapeMeta<'a> {
    kind: &'a str,
    language: &'a str,
    member_count: u64,
    repo_count: u64,
}

impl<'a> TypeShapeMeta<'a> {
    fn from_cluster(cluster: &'a VeinStructuralTypeCluster) -> Self {
        let kind = non_empty_or(&cluster.kind, "struct");
        let language = cluster
            .language
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("unknown");
        let member_count = if cluster.member_count > 0 {
            cluster.member_count
        } else {
            cluster.members.len()
        };
        let repo_count = if cluster.repo_count > 0 {
            cluster.repo_count
        } else {
            cluster
                .members
                .iter()
                .map(|m| m.repo.as_str())
                .collect::<HashSet<_>>()
                .len()
        };
        Self {
            kind,
            language,
            member_count: member_count as u64,
            repo_count: repo_count as u64,
        }
    }
}

fn build_type_shape_cluster_entity(
    ctx: &VeinBuildCtx<'_>,
    cluster: &VeinStructuralTypeCluster,
    meta: &TypeShapeMeta<'_>,
    cluster_id: mneme_core::RecordId,
) -> mneme_store::RecordDraft {
    let short_hash: String = cluster.shape_blake3.chars().take(12).collect();
    let label = if cluster.canonical_signature.is_empty() {
        format!("type_shape:{short_hash}")
    } else {
        let sig_preview = truncate_chars(&cluster.canonical_signature, 80);
        format!("type_shape:{short_hash} ({sig_preview})")
    };
    let mut props = vec![
        symbol_string("canonical-signature", cluster.canonical_signature.clone()),
        symbol_string(
            "external-id",
            format!(
                "code:type_shape_cluster:{}:{}:{}",
                meta.language, meta.kind, cluster.shape_blake3
            ),
        ),
        symbol_symbol(("kind", meta.kind)),
        symbol_symbol(("language", meta.language)),
        symbol_string("miner", "vein".to_owned()),
        symbol_string("shape-blake3", cluster.shape_blake3.clone()),
        // Strictly proposed: mined structural type shapes are never silently promoted.
        symbol_symbol(("status", "proposed")),
    ];
    push_vein_optional_integer(&mut props, "member-count", meta.member_count);
    push_vein_optional_integer(&mut props, "repo-count", meta.repo_count);

    let payload = mneme_core::Payload::new([
        symbol_symbol(("entity-type", "type_shape_cluster")),
        symbol_string("label", label),
        (
            mneme_core::Symbol::from("properties"),
            mneme_core::Value::symbol_dictionary(props),
        ),
    ]);
    record_draft(
        ctx.scope,
        ctx.next_sequence,
        mneme_core::RecordKind::Entity,
        cluster_id,
        payload,
    )
}

fn ensure_type_unit(
    ctx: &VeinBuildCtx<'_>,
    member: &VeinTypeMemberRef,
    cluster: &VeinStructuralTypeCluster,
    meta: &TypeShapeMeta<'_>,
    emitted_ids: &mut BTreeSet<mneme_core::RecordId>,
    drafts: &mut Vec<mneme_store::RecordDraft>,
    counters: &mut PlatonicCounters,
) -> mneme_core::RecordId {
    let repo_id = ensure_vein_repo(ctx, &member.repo, emitted_ids, drafts);
    let unit_id = ctx
        .indexed_symbols
        .get(&(
            member.repo.as_str(),
            member.path.as_str(),
            member.name.as_str(),
        ))
        .copied()
        .unwrap_or_else(|| {
            det_record_id(&format!(
                "code:type_unit:{}:{}:{}:{}",
                member.repo, member.path, member.name, member.line
            ))
        });
    if !ctx.existing_by_id.contains_key(&unit_id) && emitted_ids.insert(unit_id) {
        drafts.push(build_type_unit_entity(ctx, member, cluster, meta, unit_id));
        counters.type_units = counters.type_units.saturating_add(1);
    }
    ensure_vein_unit_in_repo(ctx, unit_id, repo_id, emitted_ids, drafts);
    unit_id
}

fn build_type_unit_entity(
    ctx: &VeinBuildCtx<'_>,
    member: &VeinTypeMemberRef,
    cluster: &VeinStructuralTypeCluster,
    meta: &TypeShapeMeta<'_>,
    unit_id: mneme_core::RecordId,
) -> mneme_store::RecordDraft {
    let label = format!("{}/{}::{}", member.repo, member.path, member.name);
    let mut props = vec![
        symbol_string(
            "external-id",
            format!(
                "code:type_unit:{}:{}:{}:{}",
                member.repo, member.path, member.name, member.line
            ),
        ),
        symbol_string("file", member.path.clone()),
        symbol_symbol(("kind", meta.kind)),
        symbol_symbol(("language", meta.language)),
        symbol_string("miner", "vein".to_owned()),
        symbol_string("name", member.name.clone()),
        symbol_string("repo", member.repo.clone()),
        symbol_string("serde-attrs", member.serde_attrs.join(",")),
        symbol_string("shape-blake3", cluster.shape_blake3.clone()),
        symbol_symbol(("status", "proposed")),
        symbol_string("symbol", member.name.clone()),
    ];
    push_vein_optional_integer(&mut props, "line", member.line as u64);

    let payload = mneme_core::Payload::new([
        symbol_symbol(("entity-type", "type_unit")),
        symbol_string("label", label),
        (
            mneme_core::Symbol::from("properties"),
            mneme_core::Value::symbol_dictionary(props),
        ),
    ]);
    record_draft(
        ctx.scope,
        ctx.next_sequence,
        mneme_core::RecordKind::Entity,
        unit_id,
        payload,
    )
}

fn build_isomorphic_type_shape_relation(
    ctx: &VeinBuildCtx<'_>,
    cluster: &VeinStructuralTypeCluster,
    meta: &TypeShapeMeta<'_>,
    type_unit_id: mneme_core::RecordId,
    cluster_id: mneme_core::RecordId,
    rel_id: mneme_core::RecordId,
) -> mneme_store::RecordDraft {
    let props = mneme_core::Value::symbol_dictionary([
        symbol_string("canonical-signature", cluster.canonical_signature.clone()),
        symbol_symbol(("kind", meta.kind)),
        symbol_symbol(("language", meta.language)),
        symbol_string("miner", "vein".to_owned()),
        symbol_string("shape-blake3", cluster.shape_blake3.clone()),
        // Strictly proposed: mined type-shape links are never silently promoted.
        symbol_symbol(("status", "proposed")),
    ]);
    let payload = mneme_core::Payload::new([
        symbol_symbol(("relation-type", "isomorphic_type_shape")),
        (
            mneme_core::Symbol::from("from"),
            local_entity_ref(type_unit_id),
        ),
        (mneme_core::Symbol::from("to"), local_entity_ref(cluster_id)),
        (mneme_core::Symbol::from("properties"), props),
    ]);
    record_draft(
        ctx.scope,
        ctx.next_sequence,
        mneme_core::RecordKind::Relation,
        rel_id,
        payload,
    )
}

fn build_type_shape_proposal(
    ctx: &VeinBuildCtx<'_>,
    cluster: &VeinStructuralTypeCluster,
    meta: &TypeShapeMeta<'_>,
    cluster_id: mneme_core::RecordId,
    prop_id: mneme_core::RecordId,
) -> mneme_store::RecordDraft {
    let rationale = format!(
        "vein structural type shape {} ({} {}, repos={}, members={}): {}",
        cluster.shape_blake3,
        meta.language,
        meta.kind,
        meta.repo_count,
        meta.member_count,
        cluster.canonical_signature,
    );
    let mut entries = vec![
        symbol_symbol(("proposal-kind", "type_shape_cluster")),
        (
            mneme_core::Symbol::from("candidate"),
            local_entity_ref(cluster_id),
        ),
        symbol_string("rationale", rationale),
        symbol_symbol(("status", "proposed")),
        symbol_string("shape-blake3", cluster.shape_blake3.clone()),
        symbol_string("canonical-signature", cluster.canonical_signature.clone()),
        symbol_symbol(("kind", meta.kind)),
        symbol_symbol(("language", meta.language)),
    ];
    push_vein_optional_integer(&mut entries, "repo-count", meta.repo_count);
    push_vein_optional_integer(&mut entries, "member-count", meta.member_count);
    let payload = mneme_core::Payload::new(entries);
    record_draft(
        ctx.scope,
        ctx.next_sequence,
        mneme_core::RecordKind::Proposal,
        prop_id,
        payload,
    )
}

fn non_empty_or<'a>(value: &'a str, fallback: &'a str) -> &'a str {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        fallback
    } else {
        trimmed
    }
}

fn truncate_chars(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        return text.to_owned();
    }
    let mut out: String = text.chars().take(max_chars.saturating_sub(3)).collect();
    out.push_str("...");
    out
}

#[cfg(test)]
mod tests {
    use super::super::oracle::{build_vein_drafts, parse_vein_report};

    fn test_scope() -> mneme_core::ScopeId {
        match mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "code") {
            Ok(scope) => scope,
            Err(err) => unreachable!("static scope must parse: {err}"),
        }
    }

    fn prop_sym<'a>(draft: &'a mneme_store::RecordDraft, key: &str) -> Option<&'a str> {
        draft
            .payload
            .get("properties")
            .and_then(mneme_core::Value::as_dictionary)
            .and_then(|d| d.get(&mneme_core::Value::symbol(key)))
            .and_then(mneme_core::Value::as_symbol)
            .map(mneme_core::Symbol::as_str)
    }

    fn prop_str<'a>(draft: &'a mneme_store::RecordDraft, key: &str) -> Option<&'a str> {
        draft
            .payload
            .get("properties")
            .and_then(mneme_core::Value::as_dictionary)
            .and_then(|d| d.get(&mneme_core::Value::symbol(key)))
            .and_then(mneme_core::Value::as_string)
    }

    #[test]
    fn legacy_vein_json_without_clusters_is_backward_compatible() {
        let json = r#"{
            "files_indexed": 2,
            "matches": [
                {
                    "jaccard": 0.92,
                    "containment": 0.95,
                    "shared_shingles": 18,
                    "exact_ast_match": "exact-normalized-ast",
                    "left": { "repo": "repo-a", "path": "src/a.rs", "symbol": "parse_hdr", "start_line": 1, "end_line": 10, "token_count": 40, "blake3": "aaaa" },
                    "right": { "repo": "repo-b", "path": "src/b.rs", "symbol": "read_hdr", "start_line": 5, "end_line": 14, "token_count": 40, "blake3": "bbbb" }
                }
            ]
        }"#;
        let report = match parse_vein_report(json) {
            Ok(r) => r,
            Err(e) => {
                assert!(e.is_empty(), "legacy vein JSON must parse: {e}");
                return;
            }
        };
        assert_eq!(report.matches.len(), 1);
        assert!(report.clusters.is_empty());
        assert!(report.structural_type_clusters.is_empty());

        let (drafts, stats) = build_vein_drafts(&report, &[], &test_scope(), 1);
        assert_eq!(stats.matches_read, 1);
        assert_eq!(stats.clone_relations, 1);
        assert_eq!(stats.proposals, 1);
        assert_eq!(stats.seam_clusters, 0);
        assert_eq!(stats.type_shape_clusters, 0);
        assert!(
            drafts
                .iter()
                .all(|d| d.kind != mneme_core::RecordKind::Assertion)
        );
    }

    #[test]
    fn rich_vein_clusters_and_type_shapes_emit_strictly_proposed_records() {
        let json = r#"{
            "files_indexed": 6,
            "matches": [],
            "clusters": [
                {
                    "id": "c0ffee1234567890",
                    "kind": "function",
                    "exact_kind": "exact-normalized-ast",
                    "member_count": 2,
                    "repo_count": 2,
                    "crate_count": 2,
                    "duplicated_lines": 42,
                    "avg_jaccard": 0.96,
                    "roi_score": 85.05,
                    "category": "logic",
                    "members": [
                        { "repo": "mneme", "path": "crates/a/src/hash.rs", "symbol": "hash_envelope", "start_line": 10, "end_line": 52, "token_count": 120, "blake3": "1111" },
                        { "repo": "cairn", "path": "crates/b/src/hash.rs", "symbol": "digest_envelope", "start_line": 20, "end_line": 62, "token_count": 120, "blake3": "2222" }
                    ]
                }
            ],
            "structural_type_clusters": [
                {
                    "shape_blake3": "deadbeefcafe0001",
                    "kind": "struct",
                    "canonical_signature": "struct { id: String, digest: [u8; 32], sequence: u64 }",
                    "member_count": 2,
                    "repo_count": 2,
                    "language": "rust",
                    "members": [
                        { "repo": "mneme", "path": "crates/a/src/types.rs", "name": "EnvelopeHeader", "line": 12, "serde_attrs": ["rename_all = \"camelCase\""] },
                        { "repo": "lattice", "path": "crates/x/src/wire.rs", "name": "WireHeader", "line": 34, "serde_attrs": ["rename_all = \"camelCase\""] }
                    ]
                }
            ]
        }"#;

        let report = match parse_vein_report(json) {
            Ok(r) => r,
            Err(e) => {
                assert!(e.is_empty(), "rich vein JSON must parse: {e}");
                return;
            }
        };
        let (drafts, stats) = build_vein_drafts(&report, &[], &test_scope(), 1);
        assert_eq!(stats.seam_clusters_read, 1);
        assert_eq!(stats.seam_clusters, 1);
        assert_eq!(stats.member_of_relations, 2);
        assert_eq!(stats.type_shape_clusters_read, 1);
        assert_eq!(stats.type_shape_clusters, 1);
        assert_eq!(stats.isomorphic_type_shape_relations, 2);
        assert_eq!(stats.proposals, 2);

        let seam_entities: Vec<_> = drafts
            .iter()
            .filter(|d| {
                d.kind == mneme_core::RecordKind::Entity
                    && d.payload
                        .get("entity-type")
                        .and_then(mneme_core::Value::as_symbol)
                        .map(mneme_core::Symbol::as_str)
                        == Some("seam_cluster")
            })
            .collect();
        assert_eq!(seam_entities.len(), 1);
        assert_eq!(prop_sym(seam_entities[0], "status"), Some("proposed"));
        assert_eq!(prop_str(seam_entities[0], "roi-score"), Some("85.0500"));

        let type_clusters: Vec<_> = drafts
            .iter()
            .filter(|d| {
                d.kind == mneme_core::RecordKind::Entity
                    && d.payload
                        .get("entity-type")
                        .and_then(mneme_core::Value::as_symbol)
                        .map(mneme_core::Symbol::as_str)
                        == Some("type_shape_cluster")
            })
            .collect();
        assert_eq!(type_clusters.len(), 1);
        assert_eq!(prop_sym(type_clusters[0], "status"), Some("proposed"));
        assert_eq!(
            prop_str(type_clusters[0], "canonical-signature"),
            Some("struct { id: String, digest: [u8; 32], sequence: u64 }")
        );

        let type_units: Vec<_> = drafts
            .iter()
            .filter(|d| {
                d.kind == mneme_core::RecordKind::Entity
                    && d.payload
                        .get("entity-type")
                        .and_then(mneme_core::Value::as_symbol)
                        .map(mneme_core::Symbol::as_str)
                        == Some("type_unit")
            })
            .collect();
        assert_eq!(type_units.len(), 2);

        let member_of_rels: Vec<_> = drafts
            .iter()
            .filter(|d| {
                d.kind == mneme_core::RecordKind::Relation
                    && d.payload
                        .get("relation-type")
                        .and_then(mneme_core::Value::as_symbol)
                        .map(mneme_core::Symbol::as_str)
                        == Some("member_of")
            })
            .collect();
        assert_eq!(member_of_rels.len(), 2);
        for rel in member_of_rels {
            assert_eq!(prop_sym(rel, "status"), Some("proposed"));
        }

        let iso_rels: Vec<_> = drafts
            .iter()
            .filter(|d| {
                d.kind == mneme_core::RecordKind::Relation
                    && d.payload
                        .get("relation-type")
                        .and_then(mneme_core::Value::as_symbol)
                        .map(mneme_core::Symbol::as_str)
                        == Some("isomorphic_type_shape")
            })
            .collect();
        assert_eq!(iso_rels.len(), 2);
        for rel in iso_rels {
            assert_eq!(prop_sym(rel, "status"), Some("proposed"));
        }

        let proposals: Vec<_> = drafts
            .iter()
            .filter(|d| d.kind == mneme_core::RecordKind::Proposal)
            .collect();
        assert_eq!(proposals.len(), 2);
        for prop in proposals {
            let status = prop
                .payload
                .get("status")
                .and_then(mneme_core::Value::as_symbol)
                .map(mneme_core::Symbol::as_str);
            assert_eq!(status, Some("proposed"));
        }
        assert!(
            drafts
                .iter()
                .all(|d| d.kind != mneme_core::RecordKind::Assertion)
        );
    }
}
