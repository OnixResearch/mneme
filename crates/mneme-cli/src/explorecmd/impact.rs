//! Counterfactual pre-edit impact simulator (`mneme explore impact`).
//!
//! Strictly read-only (`open_read_only`), bounded SQLite-indexed queries
//! (never calls `Workspace::snapshot()`): computes symbols in `--file`,
//! incoming `calls` + external `cutSetFiles`, cross-repo `vein` Platonic
//! siblings (`member_of` / `isomorphic_type_shape` / `ast_clone_of`), ATMS
//! playbook witnesses (`activePlaybooks` vs `stalePlaybooks`), and minimal
//! `recommendedCairnScope` paths for Kiln claims.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use mneme_core::{RecordEnvelope, RecordId, SignedInteger, Value};
use mneme_store::{
    EntityMetadata, EntityQuery, MAX_METADATA_PAGE_SIZE, RelationMetadata, RelationQuery, Workspace,
};
use serde::Serialize;

use super::{
    ExploreError, count_u64, limit_usize, lookup_current_record, open_read_only, parse_scope_id,
    store_error,
};

/// Default playbooks scope inspected when `--playbooks-vault` is provided.
pub const DEFAULT_PLAYBOOKS_SCOPE: &str = "project:mneme-ops";
/// Default per-section item limit for `mneme explore impact`.
pub const DEFAULT_IMPACT_LIMIT: u32 = 64;

const MAX_FILE_SCAN_PAGES: usize = 256;
const MAX_REL_SCAN_PAGES: usize = 64;
const MAX_SYMBOLS_PER_FILE: usize = 512;
const MAX_CLUSTERS_PER_FILE: usize = 128;

/// CLI arguments for `mneme explore impact`.
#[derive(Clone, Debug, clap::Args)]
pub struct ImpactArgs {
    /// Code-graph Mneme workspace root (opened strictly read-only).
    pub code_vault: PathBuf,
    /// Repository-relative file path to analyze for pre-edit impact.
    #[arg(long, value_name = "REL_PATH")]
    pub file: String,
    /// Optional playbooks Mneme workspace root for ATMS witness checks.
    #[arg(long, value_name = "VAULT")]
    pub playbooks_vault: Option<PathBuf>,
    /// Scope inside `--playbooks-vault` to inspect for matching playbooks.
    #[arg(long, default_value = DEFAULT_PLAYBOOKS_SCOPE, value_name = "SCOPE")]
    pub playbooks_scope: String,
    /// Maximum entries returned per bounded impact list.
    #[arg(long, default_value_t = DEFAULT_IMPACT_LIMIT)]
    pub limit: u32,
    /// Emit structured JSON output (default for `mneme explore`).
    #[arg(long)]
    pub json: bool,
}

/// One symbol defined inside the target file.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImpactedSymbol {
    pub record_id: String,
    pub name: String,
    pub qualified_name: Option<String>,
    pub entity_type: String,
    pub repo: Option<String>,
    pub start_line: Option<i64>,
    pub end_line: Option<i64>,
}

/// One cross-repo `vein` Platonic cluster or AST-clone sibling.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlatonicSibling {
    pub record_id: String,
    pub repo: Option<String>,
    pub file: Option<String>,
    pub symbol: String,
    pub link_kind: String,
    pub cluster_id: Option<String>,
    pub cluster_label: Option<String>,
}

/// One procedural playbook whose trigger file tags match the target file.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlaybookWitness {
    pub playbook_id: String,
    pub title: String,
    pub version: u64,
    pub scope: String,
    pub matched_file_tags: Vec<String>,
    pub eligibility: serde_json::Value,
}

/// Deterministic JSON report returned by [`run_impact`].
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImpactReport {
    pub code_vault: String,
    pub file: String,
    pub matched_file_ids: Vec<String>,
    pub workspace_revision: String,
    pub sequence: u64,
    pub symbols_in_file: Vec<ImpactedSymbol>,
    pub incoming_call_count: u64,
    pub cut_set_files: Vec<String>,
    pub platonic_siblings: Vec<PlatonicSibling>,
    pub active_playbooks: Vec<PlaybookWitness>,
    pub stale_playbooks: Vec<PlaybookWitness>,
    pub recommended_cairn_scope: Vec<String>,
}

/// Execute `mneme explore impact` and serialize [`ImpactReport`] as JSON.
pub fn run_impact(args: &ImpactArgs) -> Result<serde_json::Value, ExploreError> {
    serde_json::to_value(compute_impact(args)?).map_err(|e| ExploreError::Message(e.to_string()))
}

/// Compute the counterfactual pre-edit impact report strictly read-only.
pub fn compute_impact(args: &ImpactArgs) -> Result<ImpactReport, ExploreError> {
    let target = norm_path(&args.file);
    if target.is_empty() {
        return Err(ExploreError::Message("`--file` must not be empty".into()));
    }
    let limit = limit_usize(args.limit.max(1));
    let ws = open_read_only(&args.code_vault)?;
    let status = ws.status().map_err(store_error)?;
    let file_ids: Vec<RecordId> = find_files(&ws, &target)?
        .into_iter()
        .map(|m| m.record_id)
        .collect();
    let (sym_ids, mut symbols) = collect_symbols(&ws, &file_ids)?;
    let (incoming_call_count, mut cut_set) = collect_calls(&ws, &sym_ids, &target)?;
    let mut siblings = collect_siblings(&ws, &sym_ids)?;
    let (active_playbooks, stale_playbooks) = match args.playbooks_vault.as_deref() {
        Some(pb) => check_playbooks(pb, &args.playbooks_scope, &target, limit)?,
        None => (Vec::new(), Vec::new()),
    };
    let recommended_cairn_scope = build_cairn_scope(&target, &cut_set, &siblings, limit);
    symbols.truncate(limit);
    cut_set.truncate(limit);
    siblings.truncate(limit);
    Ok(ImpactReport {
        code_vault: args.code_vault.display().to_string(),
        file: target,
        matched_file_ids: file_ids.iter().copied().map(RecordId::to_hex).collect(),
        workspace_revision: status.revision.to_hex(),
        sequence: status.sequence,
        symbols_in_file: symbols,
        incoming_call_count,
        cut_set_files: cut_set,
        platonic_siblings: siblings,
        active_playbooks,
        stale_playbooks,
        recommended_cairn_scope,
    })
}

fn norm_path(raw: &str) -> String {
    raw.trim()
        .replace('\\', "/")
        .trim_start_matches("./")
        .trim_start_matches('/')
        .trim_end_matches('/')
        .to_owned()
}

fn file_matches(meta: &EntityMetadata, target: &str) -> bool {
    if norm_path(&meta.label) == target {
        return true;
    }
    let Some((repo, path)) = meta
        .external_id
        .as_deref()
        .and_then(|ext| ext.strip_prefix("code:file:"))
        .and_then(|rest| rest.split_once(':'))
    else {
        return false;
    };
    let norm = norm_path(path);
    norm == target || format!("{repo}/{norm}") == target
}

fn find_files(ws: &Workspace, target: &str) -> Result<Vec<EntityMetadata>, ExploreError> {
    let mut matched = Vec::new();
    let mut q = EntityQuery {
        scope: None,
        entity_type: Some("file".into()),
        external_id: None,
        after: None,
        limit: Some(MAX_METADATA_PAGE_SIZE),
    };
    for _ in 0..MAX_FILE_SCAN_PAGES {
        let page = ws.query_entities(&q).map_err(store_error)?;
        matched.extend(page.items.into_iter().filter(|m| file_matches(m, target)));
        if !page.has_more {
            break;
        }
        q.after = page.next_after;
    }
    Ok(matched)
}

fn query_rels(
    ws: &Workspace,
    rel_type: &str,
    from_id: Option<RecordId>,
    to_id: Option<RecordId>,
) -> Result<Vec<RelationMetadata>, ExploreError> {
    let mut rows = Vec::new();
    let mut q = RelationQuery {
        scope: None,
        relation_type: Some(rel_type.into()),
        from_id,
        to_id,
        after: None,
        limit: Some(MAX_METADATA_PAGE_SIZE),
    };
    for _ in 0..MAX_REL_SCAN_PAGES {
        let page = ws.query_relations(&q).map_err(store_error)?;
        rows.extend(page.items);
        if !page.has_more {
            break;
        }
        q.after = page.next_after;
    }
    Ok(rows)
}

fn collect_symbols(
    ws: &Workspace,
    file_ids: &[RecordId],
) -> Result<(BTreeSet<RecordId>, Vec<ImpactedSymbol>), ExploreError> {
    let mut ids = BTreeSet::new();
    for &fid in file_ids {
        for rel in query_rels(ws, "in_file", None, Some(fid))? {
            if ids.len() >= MAX_SYMBOLS_PER_FILE {
                break;
            }
            ids.extend(rel.from_id);
        }
    }
    let mut syms: Vec<ImpactedSymbol> = ids
        .iter()
        .filter_map(|&id| lookup_current_record(ws, id).map(|r| extract_symbol(&r)))
        .collect();
    syms.sort_by(|a, b| {
        a.start_line
            .cmp(&b.start_line)
            .then_with(|| a.name.cmp(&b.name))
    });
    Ok((ids, syms))
}

fn collect_calls(
    ws: &Workspace,
    sym_ids: &BTreeSet<RecordId>,
    target: &str,
) -> Result<(u64, Vec<String>), ExploreError> {
    let (mut count, mut cut_set, mut cache) = (0usize, BTreeSet::new(), BTreeMap::new());
    for &sid in sym_ids {
        let rels = query_rels(ws, "calls", None, Some(sid))?;
        count = count.saturating_add(rels.len());
        for rel in rels {
            if let Some(p) = resolve_caller_file(ws, &rel, &mut cache) {
                let norm = norm_path(&p);
                if !norm.is_empty() && norm != target {
                    cut_set.insert(norm);
                }
            }
        }
    }
    Ok((count_u64(count), cut_set.into_iter().collect()))
}

fn resolve_caller_file(
    ws: &Workspace,
    rel: &RelationMetadata,
    cache: &mut BTreeMap<RecordId, Option<String>>,
) -> Option<String> {
    if let Some(cid) = rel.from_id {
        let hit = cache.entry(cid).or_insert_with(|| {
            lookup_current_record(ws, cid).and_then(|r| prop_str(&r, "file").map(str::to_owned))
        });
        if hit.is_some() {
            return hit.clone();
        }
    }
    lookup_current_record(ws, rel.record_id)
        .and_then(|r| prop_str(&r, "origin-file").map(str::to_owned))
}

fn collect_siblings(
    ws: &Workspace,
    sym_ids: &BTreeSet<RecordId>,
) -> Result<Vec<PlatonicSibling>, ExploreError> {
    let mut out = BTreeMap::new();
    for rtype in ["member_of", "isomorphic_type_shape"] {
        let mut clusters = BTreeSet::new();
        for &sid in sym_ids {
            for rel in query_rels(ws, rtype, Some(sid), None)? {
                if clusters.len() >= MAX_CLUSTERS_PER_FILE {
                    break;
                }
                clusters.extend(rel.to_id);
            }
        }
        for cid in clusters {
            let lbl = lookup_current_record(ws, cid).and_then(|r| label(&r));
            for rel in query_rels(ws, rtype, None, Some(cid))? {
                if let Some(pid) = rel.from_id.filter(|id| !sym_ids.contains(id))
                    && let Some(rec) = lookup_current_record(ws, pid)
                {
                    insert_sibling(&mut out, &rec, rtype, Some(cid), lbl.as_deref());
                }
            }
        }
    }
    for &sid in sym_ids {
        let peers = query_rels(ws, "ast_clone_of", Some(sid), None)?
            .into_iter()
            .filter_map(|r| r.to_id)
            .chain(
                query_rels(ws, "ast_clone_of", None, Some(sid))?
                    .into_iter()
                    .filter_map(|r| r.from_id),
            );
        for pid in peers.filter(|id| !sym_ids.contains(id)) {
            if let Some(rec) = lookup_current_record(ws, pid) {
                insert_sibling(&mut out, &rec, "ast_clone_of", None, None);
            }
        }
    }
    Ok(out.into_values().collect())
}

fn insert_sibling(
    out: &mut BTreeMap<(String, String), PlatonicSibling>,
    rec: &RecordEnvelope,
    link_kind: &str,
    cluster_id: Option<RecordId>,
    cluster_label: Option<&str>,
) {
    let rid = rec.record_id.to_hex();
    let sym = prop_str(rec, "symbol")
        .or_else(|| prop_str(rec, "qualified-name"))
        .or_else(|| prop_str(rec, "name"))
        .map(str::to_owned)
        .or_else(|| label(rec))
        .unwrap_or_else(|| rid.clone());
    out.entry((rid.clone(), link_kind.into()))
        .or_insert(PlatonicSibling {
            record_id: rid,
            repo: prop_str(rec, "repo").map(str::to_owned),
            file: prop_str(rec, "file").map(norm_path),
            symbol: sym,
            link_kind: link_kind.into(),
            cluster_id: cluster_id.map(RecordId::to_hex),
            cluster_label: cluster_label.map(str::to_owned),
        });
}

fn check_playbooks(
    pb_vault: &Path,
    scope_text: &str,
    target: &str,
    limit: usize,
) -> Result<(Vec<PlaybookWitness>, Vec<PlaybookWitness>), ExploreError> {
    let mut pb_ws = open_read_only(pb_vault)?;
    let req = crate::playbooks::ListRequest {
        scope: parse_scope_id(scope_text)?,
        include_inactive: crate::playbooks::IncludeInactive::All,
        limit: crate::playbooks::MAX_LIST_LIMIT,
    };
    let listed = crate::playbooks::list_playbooks(&mut pb_ws, &req)
        .map_err(|e| ExploreError::Message(e.to_string()))?;
    let (mut active, mut stale) = (Vec::new(), Vec::new());
    for view in &listed.playbooks {
        let matched: Vec<String> = view
            .playbook
            .trigger_pattern
            .file_tags
            .iter()
            .filter(|t| tag_matches(t, target))
            .cloned()
            .collect();
        if matched.is_empty() {
            continue;
        }
        let witness = PlaybookWitness {
            playbook_id: view.playbook.playbook_id.to_hex(),
            title: view.playbook.title.clone(),
            version: view.playbook.version,
            scope: view.playbook.record.scope.to_string(),
            matched_file_tags: matched,
            eligibility: crate::playbooks::eligibility_json(&view.eligibility),
        };
        let dst = if matches!(view.eligibility, mneme_memory::PlaybookEligibility::Active) {
            &mut active
        } else {
            &mut stale
        };
        if dst.len() < limit {
            dst.push(witness);
        }
    }
    Ok((active, stale))
}

fn tag_matches(raw_tag: &str, target: &str) -> bool {
    let t = raw_tag.trim().replace('\\', "/");
    if let Some(ext) = t.strip_prefix("*.") {
        return !ext.is_empty() && target.ends_with(&format!(".{ext}"));
    }
    let norm = norm_path(t.trim_end_matches("/**").trim_end_matches("/*"));
    !norm.is_empty() && (target == norm || target.starts_with(&format!("{norm}/")))
}

fn build_cairn_scope(
    target: &str,
    cut_set: &[String],
    siblings: &[PlatonicSibling],
    limit: usize,
) -> Vec<String> {
    let mut scopes: BTreeSet<String> = BTreeSet::from([target.into()]);
    scopes.extend(cut_set.iter().cloned());
    for sib in siblings {
        let Some(file) = sib.file.as_deref().filter(|f| !f.is_empty()) else {
            continue;
        };
        let entry = match sib.repo.as_deref().filter(|r| !r.is_empty()) {
            Some(repo) => format!("{repo}:{file}"),
            None => file.into(),
        };
        scopes.insert(entry);
    }
    scopes.into_iter().take(limit).collect()
}

fn label(rec: &RecordEnvelope) -> Option<String> {
    rec.payload.get("label")?.as_string().map(str::to_owned)
}

fn prop_val<'a>(rec: &'a RecordEnvelope, key: &str) -> Option<&'a Value> {
    rec.payload
        .get("properties")?
        .as_dictionary()?
        .get(&Value::symbol(key))
}

fn prop_str<'a>(rec: &'a RecordEnvelope, key: &str) -> Option<&'a str> {
    prop_val(rec, key)?.as_string()
}

fn extract_symbol(rec: &RecordEnvelope) -> ImpactedSymbol {
    let rid = rec.record_id.to_hex();
    let entity_type = rec
        .payload
        .get("entity-type")
        .and_then(Value::as_symbol)
        .map_or_else(|| "symbol".into(), |s| s.as_str().into());
    let name = prop_str(rec, "name")
        .map(str::to_owned)
        .or_else(|| label(rec))
        .unwrap_or_else(|| rid.clone());
    ImpactedSymbol {
        record_id: rid,
        name,
        qualified_name: prop_str(rec, "qualified-name").map(str::to_owned),
        entity_type,
        repo: prop_str(rec, "repo").map(str::to_owned),
        start_line: prop_val(rec, "start-line")
            .and_then(Value::as_integer)
            .and_then(SignedInteger::to_i64),
        end_line: prop_val(rec, "end-line")
            .and_then(Value::as_integer)
            .and_then(SignedInteger::to_i64),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mneme_core::{Payload, RecordKind, RevisionId, ScopeClass, ScopeId, Symbol};
    use mneme_store::{CommitCommand, RecordDraft};

    fn ent(
        s: &ScopeId,
        id: u8,
        rev: u8,
        pred: Option<u8>,
        kind: &str,
        lbl: &str,
        kv: &[(&str, &str)],
    ) -> RecordDraft {
        let dict =
            Value::symbol_dictionary(kv.iter().map(|&(k, v)| (Symbol::from(k), Value::string(v))));
        RecordDraft {
            schema_version: 1,
            record_id: RecordId::from_bytes([id; 16]),
            revision_id: RevisionId::from_bytes([rev; 16]),
            predecessor: pred.map(|p| RevisionId::from_bytes([p; 16])),
            scope: s.clone(),
            kind: RecordKind::Entity,
            payload: Payload::new([
                (Symbol::from("entity-type"), Value::symbol(kind)),
                (Symbol::from("label"), Value::string(lbl)),
                (Symbol::from("properties"), dict),
            ]),
        }
    }

    fn rel(s: &ScopeId, id: u8, rtype: &str, from: u8, to: u8) -> RecordDraft {
        let lref = |b: u8| {
            Value::record(
                Value::symbol("local-ref"),
                vec![
                    RecordId::from_bytes([b; 16]).to_value(),
                    Value::symbol("entity"),
                ],
            )
        };
        RecordDraft {
            schema_version: 1,
            record_id: RecordId::from_bytes([id; 16]),
            revision_id: RevisionId::from_bytes([id.wrapping_add(100); 16]),
            predecessor: None,
            scope: s.clone(),
            kind: RecordKind::Relation,
            payload: Payload::new([
                (Symbol::from("relation-type"), Value::symbol(rtype)),
                (Symbol::from("from"), lref(from)),
                (Symbol::from("to"), lref(to)),
                (Symbol::from("properties"), Value::symbol_dictionary([])),
            ]),
        }
    }

    fn commit(ws: &mut Workspace, scope: &ScopeId, key: &str, records: Vec<RecordDraft>) {
        let base = ws.current_revision().expect("base");
        ws.commit(CommitCommand {
            base,
            actor: "test".into(),
            scope: scope.clone(),
            idempotency_key: key.into(),
            records,
            source_blobs: vec![],
            publications: vec![],
            import_candidates: vec![],
            retention: None,
        })
        .expect("commit");
    }

    fn seed_code(root: &Path) {
        let mut ws =
            Workspace::create(root, super::super::read_only_workspace_config()).expect("cws");
        let s = ScopeId::new(ScopeClass::Project, "code").expect("cs");
        let f = "crates/core/src/hash.rs";
        let e = |id, kind, lbl, kv: &[(&str, &str)]| ent(&s, id, id + 10, None, kind, lbl, kv);
        let mut recs = vec![
            e(
                1,
                "file",
                f,
                &[
                    ("external-id", "code:file:mneme:crates/core/src/hash.rs"),
                    ("repo", "mneme"),
                ],
            ),
            e(
                2,
                "function",
                "hash_envelope",
                &[("name", "hash_envelope"), ("file", f), ("repo", "mneme")],
            ),
            e(
                3,
                "function",
                "verify_block",
                &[
                    ("name", "verify_block"),
                    ("file", "crates/store/src/ledger.rs"),
                ],
            ),
            e(
                4,
                "function",
                "sync_commit",
                &[("name", "sync_commit"), ("file", "crates/sync/src/push.rs")],
            ),
            e(5, "seam_cluster", "Canonical Envelope Hash", &[]),
            e(
                6,
                "code_unit",
                "digest_envelope",
                &[
                    ("repo", "cairn"),
                    ("file", "crates/cairn-core/src/hash.rs"),
                    ("symbol", "digest_envelope"),
                ],
            ),
        ];
        for (id, rt, from, to) in [
            (21, "in_file", 2, 1),
            (22, "calls", 3, 2),
            (23, "calls", 4, 2),
            (24, "member_of", 2, 5),
            (25, "member_of", 6, 5),
        ] {
            recs.push(rel(&s, id, rt, from, to));
        }
        commit(&mut ws, &s, "seed-code", recs);
    }

    fn seed_playbooks(root: &Path) {
        let mut ws =
            Workspace::create(root, super::super::read_only_workspace_config()).expect("pws");
        let s = ScopeId::new(ScopeClass::Project, "mneme-ops").expect("ps");
        let f = "crates/core/src/hash.rs";
        commit(
            &mut ws,
            &s,
            "dep-v1",
            vec![ent(&s, 40, 41, None, "file", f, &[])],
        );
        let step = mneme_memory::PlaybookStep {
            instruction: "Run hash tests".into(),
            verification: None,
        };
        let dep = RecordId::from_bytes([40; 16]);
        for (title, tag, deps, key) in [
            (
                "Active Core Hash Checklist",
                "file:crates/core/src",
                vec![],
                "pb-active",
            ),
            (
                "Pinned Hash Invariant Playbook",
                "file:crates/core/src/hash.rs",
                vec![dep],
                "pb-stale",
            ),
        ] {
            let req = crate::playbooks::CreateRequest {
                scope: s.clone(),
                actor: "test".into(),
                title: title.into(),
                trigger_tags: vec![tag.into()],
                preconditions: vec![],
                steps: vec![step.clone()],
                pin_dependencies: deps,
                outcome_evidence: vec![],
                idempotency_key: Some(key.into()),
            };
            crate::playbooks::create_playbook(&mut ws, &req).expect("playbook");
        }
        let drifted = ent(&s, 40, 42, Some(41), "file", f, &[("note", "drifted")]);
        commit(&mut ws, &s, "dep-v2", vec![drifted]);
    }

    #[test]
    fn impact_reports_callers_cut_set_siblings_and_playbook_witnesses() {
        let (code_dir, pb_dir) = (
            tempfile::tempdir().expect("c"),
            tempfile::tempdir().expect("p"),
        );
        seed_code(code_dir.path());
        seed_playbooks(pb_dir.path());
        let args = ImpactArgs {
            code_vault: code_dir.path().to_path_buf(),
            file: "crates/core/src/hash.rs".into(),
            playbooks_vault: Some(pb_dir.path().to_path_buf()),
            playbooks_scope: DEFAULT_PLAYBOOKS_SCOPE.into(),
            limit: DEFAULT_IMPACT_LIMIT,
            json: true,
        };
        let val = run_impact(&args).expect("run_impact");
        assert_eq!(val["incomingCallCount"], 2);
        assert_eq!(val["symbolsInFile"][0]["name"], "hash_envelope");
        let strs = |k: &str| {
            val[k]
                .as_array()
                .expect(k)
                .iter()
                .filter_map(serde_json::Value::as_str)
                .collect::<Vec<_>>()
        };
        assert_eq!(
            strs("cutSetFiles"),
            vec!["crates/store/src/ledger.rs", "crates/sync/src/push.rs"]
        );
        assert_eq!(val["platonicSiblings"][0]["repo"], "cairn");
        assert_eq!(val["platonicSiblings"][0]["symbol"], "digest_envelope");
        assert_eq!(
            val["activePlaybooks"][0]["title"],
            "Active Core Hash Checklist"
        );
        assert_eq!(
            val["stalePlaybooks"][0]["title"],
            "Pinned Hash Invariant Playbook"
        );
        assert_eq!(
            val["stalePlaybooks"][0]["eligibility"]["status"],
            "needs-reverification"
        );
        let cairn = strs("recommendedCairnScope");
        assert!(cairn.contains(&"crates/core/src/hash.rs"));
        assert!(cairn.contains(&"crates/store/src/ledger.rs"));
        assert!(cairn.contains(&"cairn:crates/cairn-core/src/hash.rs"));
    }
}
