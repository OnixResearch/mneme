//! `RecordDraft`s for `vein` clone reports: mined clones stay strictly
//! `proposed` (`ast_clone_of` + `Proposal`).

use super::*;

/// Build `RecordDraft`s for a `vein` clone report, keeping every mined clone
/// strictly `proposed` (`ast_clone_of` + `Proposal`).
pub(crate) fn build_vein_drafts(
    report: &VeinReport,
    existing: &[mneme_core::RecordEnvelope],
    scope: &mneme_core::ScopeId,
    next_sequence: u64,
) -> (Vec<mneme_store::RecordDraft>, VeinImportStats) {
    let existing_by_id = existing_vein_records(existing, scope);

    // Index existing code symbols by (repo, file, symbol_name/qname) so vein
    // clones attach to indexed code entities when already present.
    let indexed_symbols = index_vein_symbols(existing, scope);

    let mut drafts = Vec::with_capacity(report.matches.len().saturating_mul(2));
    let mut emitted_ids = std::collections::BTreeSet::new();
    let mut counters = VeinCounters::default();

    let ctx = VeinBuildCtx {
        existing_by_id: &existing_by_id,
        indexed_symbols: &indexed_symbols,
        scope,
        next_sequence,
    };

    for m in &report.matches {
        emit_vein_match(&ctx, m, &mut emitted_ids, &mut drafts, &mut counters);
    }

    let platonic = crate::codecmd::oracle_platonic::emit_platonic_clusters(
        &ctx,
        &report.clusters,
        &report.structural_type_clusters,
        &mut emitted_ids,
        &mut drafts,
    );

    (
        drafts,
        counters.stats(
            report.matches.len(),
            report.clusters.len(),
            report.structural_type_clusters.len(),
            platonic,
        ),
    )
}

fn existing_vein_records<'a>(
    existing: &'a [mneme_core::RecordEnvelope],
    scope: &mneme_core::ScopeId,
) -> std::collections::BTreeMap<mneme_core::RecordId, &'a mneme_core::RecordEnvelope> {
    existing
        .iter()
        .filter(|record| record.scope == *scope)
        .map(|record| (record.record_id, record))
        .collect()
}

#[derive(Default)]
struct VeinCounters {
    clone_relations: u64,
    proposals: u64,
}

impl VeinCounters {
    fn stats(
        self,
        matches_read: usize,
        seam_clusters_read: usize,
        type_shape_clusters_read: usize,
        platonic: crate::codecmd::oracle_platonic::PlatonicCounters,
    ) -> VeinImportStats {
        VeinImportStats {
            matches_read: matches_read as u64,
            clone_relations: self.clone_relations,
            proposals: self.proposals.saturating_add(platonic.proposals),
            seam_clusters_read: seam_clusters_read as u64,
            seam_clusters: platonic.seam_clusters,
            member_of_relations: platonic.member_of_relations,
            type_shape_clusters_read: type_shape_clusters_read as u64,
            type_shape_clusters: platonic.type_shape_clusters,
            type_units: platonic.type_units,
            isomorphic_type_shape_relations: platonic.isomorphic_type_shape_relations,
        }
    }
}

fn emit_vein_match(
    ctx: &VeinBuildCtx<'_>,
    m: &VeinCloneMatch,
    emitted_ids: &mut std::collections::BTreeSet<mneme_core::RecordId>,
    drafts: &mut Vec<mneme_store::RecordDraft>,
    counters: &mut VeinCounters,
) {
    let left_id = ensure_vein_unit(ctx, &m.left, emitted_ids, drafts);
    let right_id = ensure_vein_unit(ctx, &m.right, emitted_ids, drafts);
    let rel_id = det_record_id(&format!("code:rel:ast_clone_of:{left_id}:{right_id}"));
    if !ctx.existing_by_id.contains_key(&rel_id) && emitted_ids.insert(rel_id) {
        drafts.push(build_clone_relation_draft(
            ctx, m, left_id, right_id, rel_id,
        ));
        counters.clone_relations = counters.clone_relations.saturating_add(1);
    }
    let prop_id = det_record_id(&format!("code:proposal:ast_clone_of:{rel_id}"));
    if !ctx.existing_by_id.contains_key(&prop_id) && emitted_ids.insert(prop_id) {
        drafts.push(build_clone_proposal_draft(ctx, m, rel_id, prop_id));
        counters.proposals = counters.proposals.saturating_add(1);
    }
}

fn index_vein_symbols<'a>(
    existing: &'a [mneme_core::RecordEnvelope],
    scope: &mneme_core::ScopeId,
) -> std::collections::BTreeMap<(&'a str, &'a str, &'a str), mneme_core::RecordId> {
    existing
        .iter()
        .filter(|rec| rec.scope == *scope && rec.kind == mneme_core::RecordKind::Entity)
        .filter_map(vein_symbol_keys)
        .flat_map(vein_symbol_aliases)
        .flatten()
        .collect()
}

#[derive(Clone, Copy)]
struct VeinSymbolKeys<'a> {
    repo: &'a str,
    file: &'a str,
    name: Option<&'a str>,
    qname: Option<&'a str>,
    record_id: mneme_core::RecordId,
}

fn vein_symbol_keys(rec: &mneme_core::RecordEnvelope) -> Option<VeinSymbolKeys<'_>> {
    let props = payload_properties(rec)?;
    Some(VeinSymbolKeys {
        repo: property_string(props, "repo")?,
        file: property_string(props, "file")?,
        name: property_string(props, "name"),
        qname: property_string(props, "qualified-name"),
        record_id: rec.record_id,
    })
}

fn payload_properties(
    rec: &mneme_core::RecordEnvelope,
) -> Option<&std::collections::BTreeMap<mneme_core::Value, mneme_core::Value>> {
    rec.payload
        .get("properties")
        .and_then(mneme_core::Value::as_dictionary)
}

fn property_string<'a>(
    props: &'a std::collections::BTreeMap<mneme_core::Value, mneme_core::Value>,
    key: &str,
) -> Option<&'a str> {
    props
        .get(&mneme_core::Value::symbol(key))
        .and_then(mneme_core::Value::as_string)
}

type SymbolAlias<'a> = ((&'a str, &'a str, &'a str), mneme_core::RecordId);

fn vein_symbol_aliases(keys: VeinSymbolKeys<'_>) -> [Option<SymbolAlias<'_>>; 2] {
    [
        keys.name
            .map(|name| ((keys.repo, keys.file, name), keys.record_id)),
        keys.qname
            .map(|qname| ((keys.repo, keys.file, qname), keys.record_id)),
    ]
}

fn build_clone_relation_draft(
    ctx: &VeinBuildCtx<'_>,
    m: &VeinCloneMatch,
    left_id: mneme_core::RecordId,
    right_id: mneme_core::RecordId,
    rel_id: mneme_core::RecordId,
) -> mneme_store::RecordDraft {
    let payload = mneme_core::Payload::new([
        symbol_symbol(("relation-type", "ast_clone_of")),
        (mneme_core::Symbol::from("from"), local_entity_ref(left_id)),
        (mneme_core::Symbol::from("to"), local_entity_ref(right_id)),
        (
            mneme_core::Symbol::from("properties"),
            clone_relation_properties(m),
        ),
    ]);
    record_draft(
        ctx.scope,
        ctx.next_sequence,
        mneme_core::RecordKind::Relation,
        rel_id,
        payload,
    )
}

fn exact_match_label(m: &VeinCloneMatch) -> &str {
    if m.exact_ast_match.is_empty() {
        "near-clone"
    } else {
        m.exact_ast_match.as_str()
    }
}

fn clone_relation_properties(m: &VeinCloneMatch) -> mneme_core::Value {
    mneme_core::Value::symbol_dictionary([
        symbol_string("containment", format!("{:.4}", m.containment)),
        symbol_symbol(("exact-ast-match", exact_match_label(m))),
        symbol_string("jaccard", format!("{:.4}", m.jaccard)),
        symbol_string("miner", "vein".to_owned()),
        symbol_string("shared-shingles", m.shared_shingles.to_string()),
        // Strictly proposed: mined clones are never silently promoted.
        symbol_symbol(("status", "proposed")),
    ])
}

fn build_clone_proposal_draft(
    ctx: &VeinBuildCtx<'_>,
    m: &VeinCloneMatch,
    rel_id: mneme_core::RecordId,
    prop_id: mneme_core::RecordId,
) -> mneme_store::RecordDraft {
    let payload = mneme_core::Payload::new([
        symbol_symbol(("proposal-kind", "ast_clone_of")),
        (
            mneme_core::Symbol::from("candidate"),
            local_relation_ref(rel_id),
        ),
        symbol_string("rationale", clone_rationale(m)),
        symbol_symbol(("status", "proposed")),
    ]);
    record_draft(
        ctx.scope,
        ctx.next_sequence,
        mneme_core::RecordKind::Proposal,
        prop_id,
        payload,
    )
}

fn clone_rationale(m: &VeinCloneMatch) -> String {
    format!(
        "vein AST clone candidate ({}/{}::{} <-> {}/{}::{}, jaccard={:.3}, containment={:.3})",
        m.left.repo,
        m.left.path,
        m.left.symbol,
        m.right.repo,
        m.right.path,
        m.right.symbol,
        m.jaccard,
        m.containment
    )
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct VeinImportStats {
    pub(crate) matches_read: u64,
    pub(crate) clone_relations: u64,
    pub(crate) proposals: u64,
    pub(crate) seam_clusters_read: u64,
    pub(crate) seam_clusters: u64,
    pub(crate) member_of_relations: u64,
    pub(crate) type_shape_clusters_read: u64,
    pub(crate) type_shape_clusters: u64,
    pub(crate) type_units: u64,
    pub(crate) isomorphic_type_shape_relations: u64,
}

pub(in crate::codecmd) struct VeinBuildCtx<'a> {
    pub(in crate::codecmd) existing_by_id:
        &'a std::collections::BTreeMap<mneme_core::RecordId, &'a mneme_core::RecordEnvelope>,
    pub(in crate::codecmd) indexed_symbols:
        &'a std::collections::BTreeMap<(&'a str, &'a str, &'a str), mneme_core::RecordId>,
    pub(in crate::codecmd) scope: &'a mneme_core::ScopeId,
    pub(in crate::codecmd) next_sequence: u64,
}

pub(in crate::codecmd) fn ensure_vein_repo(
    ctx: &VeinBuildCtx<'_>,
    repo_name: &str,
    emitted_ids: &mut std::collections::BTreeSet<mneme_core::RecordId>,
    drafts: &mut Vec<mneme_store::RecordDraft>,
) -> mneme_core::RecordId {
    let rid = det_record_id(&format!("code:repo:{repo_name}"));
    if !ctx.existing_by_id.contains_key(&rid) && emitted_ids.insert(rid) {
        drafts.push(vein_repo_draft(ctx, repo_name, rid));
    }
    rid
}

fn vein_repo_draft(
    ctx: &VeinBuildCtx<'_>,
    repo_name: &str,
    repo_id: mneme_core::RecordId,
) -> mneme_store::RecordDraft {
    let props = mneme_core::Value::symbol_dictionary([
        symbol_string("external-id", format!("code:repo:{repo_name}")),
        symbol_string("repo", repo_name.to_owned()),
    ]);
    let payload = mneme_core::Payload::new([
        symbol_symbol(("entity-type", "repo")),
        symbol_string("label", repo_name.to_owned()),
        (mneme_core::Symbol::from("properties"), props),
    ]);
    record_draft(
        ctx.scope,
        ctx.next_sequence,
        mneme_core::RecordKind::Entity,
        repo_id,
        payload,
    )
}

pub(in crate::codecmd) fn ensure_vein_unit(
    ctx: &VeinBuildCtx<'_>,
    u: &VeinCodeUnitRef,
    emitted_ids: &mut std::collections::BTreeSet<mneme_core::RecordId>,
    drafts: &mut Vec<mneme_store::RecordDraft>,
) -> mneme_core::RecordId {
    let repo_id = ensure_vein_repo(ctx, &u.repo, emitted_ids, drafts);
    let unit_id = vein_unit_id(ctx, u);
    if !ctx.existing_by_id.contains_key(&unit_id) && emitted_ids.insert(unit_id) {
        drafts.push(build_vein_unit_draft(ctx, u, unit_id));
    }
    ensure_vein_unit_in_repo(ctx, unit_id, repo_id, emitted_ids, drafts);
    unit_id
}

fn vein_unit_id(ctx: &VeinBuildCtx<'_>, u: &VeinCodeUnitRef) -> mneme_core::RecordId {
    ctx.indexed_symbols
        .get(&(u.repo.as_str(), u.path.as_str(), u.symbol.as_str()))
        .copied()
        .unwrap_or_else(|| {
            det_record_id(&format!(
                "code:unit:{}:{}:{}:{}",
                u.repo, u.path, u.symbol, u.blake3
            ))
        })
}

fn build_vein_unit_draft(
    ctx: &VeinBuildCtx<'_>,
    u: &VeinCodeUnitRef,
    unit_id: mneme_core::RecordId,
) -> mneme_store::RecordDraft {
    let label = format!("{}/{}::{}", u.repo, u.path, u.symbol);
    let payload = mneme_core::Payload::new([
        symbol_symbol(("entity-type", "code_unit")),
        symbol_string("label", label),
        (
            mneme_core::Symbol::from("properties"),
            vein_unit_properties(u),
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

fn vein_unit_properties(u: &VeinCodeUnitRef) -> mneme_core::Value {
    let mut entries = vec![
        symbol_string("blake3", u.blake3.clone()),
        symbol_string("file", u.path.clone()),
        symbol_string("repo", u.repo.clone()),
        symbol_string("symbol", u.symbol.clone()),
    ];
    push_vein_optional_integer(&mut entries, "end-line", u.end_line);
    push_vein_optional_integer(&mut entries, "start-line", u.start_line);
    push_vein_optional_integer(&mut entries, "token-count", u.token_count);
    mneme_core::Value::symbol_dictionary(entries)
}

pub(in crate::codecmd) fn push_vein_optional_integer(
    entries: &mut Vec<(mneme_core::Symbol, mneme_core::Value)>,
    key: &str,
    value: u64,
) {
    if let Ok(value) = i64::try_from(value) {
        entries.push((
            mneme_core::Symbol::from(key),
            mneme_core::Value::integer(value),
        ));
    }
}

pub(in crate::codecmd) fn ensure_vein_unit_in_repo(
    ctx: &VeinBuildCtx<'_>,
    unit_id: mneme_core::RecordId,
    repo_id: mneme_core::RecordId,
    emitted_ids: &mut std::collections::BTreeSet<mneme_core::RecordId>,
    drafts: &mut Vec<mneme_store::RecordDraft>,
) {
    let in_repo_id = det_record_id(&format!("code:rel:in_repo:{unit_id}:{repo_id}"));
    if !ctx.existing_by_id.contains_key(&in_repo_id) && emitted_ids.insert(in_repo_id) {
        drafts.push(record_draft(
            ctx.scope,
            ctx.next_sequence,
            mneme_core::RecordKind::Relation,
            in_repo_id,
            in_repo_payload(unit_id, repo_id),
        ));
    }
}

fn in_repo_payload(
    unit_id: mneme_core::RecordId,
    repo_id: mneme_core::RecordId,
) -> mneme_core::Payload {
    mneme_core::Payload::new([
        symbol_symbol(("relation-type", "in_repo")),
        (mneme_core::Symbol::from("from"), local_entity_ref(unit_id)),
        (mneme_core::Symbol::from("to"), local_entity_ref(repo_id)),
        (
            mneme_core::Symbol::from("properties"),
            mneme_core::Value::symbol_dictionary([]),
        ),
    ])
}
