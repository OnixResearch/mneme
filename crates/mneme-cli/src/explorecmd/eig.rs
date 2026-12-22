//! Expected Information Gain (`EIG`) Epistemic Frontier Scheduler (`mneme explore eig`).
//! Strictly read-only on all vaults; only writes `<DIR>/eig-<id>/{proposal.md,tasks.md}`
//! when `--emit-cairn <DIR>` is explicitly provided.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::frontier::{FrontierArgs, NearBridgeSpark, TensionHotspot, compute_frontier};
use super::platonic::{BugContagionSpark, EarnedPlatonicForm, ProofTransferGap, analyze_platonic};
use super::{DEFAULT_LIMIT, ExploreError, limit_usize, normalized_path, round4};

const ASPEN_SCHEMA: &str = "aspen.rising-tide.receipt.v1";
const ADVISORY_NC: &str = "advisory EIG schedule only; does not mutate repos or vaults";

/// CLI arguments for `mneme explore eig`.
#[derive(Clone, Debug, clap::Args)]
pub struct EigArgs {
    /// Primary Mneme vault root directory (opened strictly read-only).
    pub vault_root: PathBuf,
    /// Optional Vault Atlas JSON path for cross-vault near-bridge sparks.
    #[arg(long, value_name = "PATH")]
    pub atlas: Option<PathBuf>,
    /// Optional code-graph Mneme vault root for Platonic signals.
    #[arg(long, value_name = "PATH")]
    pub code_vault: Option<PathBuf>,
    /// Optional Aspen Rising-Tide state root (default: `~/.local/state/aspen-rising-tide`).
    #[arg(long, value_name = "DIR")]
    pub aspen_state_root: Option<PathBuf>,
    /// Maximum ranked EIG agenda items returned.
    #[arg(long, default_value_t = DEFAULT_LIMIT)]
    pub limit: u32,
    /// Optional directory where a Cairn change (`eig-<id>/`) is emitted for the top item.
    #[arg(long, value_name = "DIR")]
    pub emit_cairn: Option<PathBuf>,
}

/// Verified Aspen Rising-Tide provenance summary for one repository.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RepoProvenanceSummary {
    pub repo: String,
    pub highest_provenance_class: String,
    pub max_verified_tier: f64,
    pub provenance_gap: f64,
    pub verified_receipt_count: u64,
}

/// One ranked Expected Information Gain agenda item.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EigAgendaItem {
    pub id: String,
    pub source_kind: &'static str,
    pub recommended_action: &'static str,
    pub title: String,
    pub summary: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub repo: Option<String>,
    pub blast_weight: f64,
    pub uncertainty_weight: f64,
    pub provenance_gap: f64,
    pub eig_score: f64,
    pub non_claims: Vec<String>,
}

/// Metadata for an emitted Cairn change directory when `--emit-cairn` is passed.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EmittedCairn {
    pub change_id: String,
    pub directory: String,
    pub proposal_path: String,
    pub tasks_path: String,
}

/// Top-level JSON report returned by `mneme explore eig`.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EigReport {
    pub vault: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub code_vault: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub aspen_state_root: Option<String>,
    pub total_candidates: usize,
    pub provenance_repos: Vec<RepoProvenanceSummary>,
    pub agenda: Vec<EigAgendaItem>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub emitted_cairn: Option<EmittedCairn>,
}

#[derive(Debug, Deserialize)]
struct AspenReceiptLite {
    schema: Option<String>,
    repo: Option<String>,
    provenance_class: Option<String>,
    status: Option<String>,
}

type ProvMap = BTreeMap<String, RepoProvenanceSummary>;
type ItemMeta = (&'static str, &'static str, &'static str);

/// Execute `mneme explore eig` and return deterministic JSON.
pub fn run_eig(args: EigArgs) -> Result<serde_json::Value, ExploreError> {
    let report = compute_eig(&args)?;
    serde_json::to_value(report).map_err(|err| ExploreError::Message(err.to_string()))
}

/// Compute the ranked EIG agenda strictly read-only on all vaults.
pub fn compute_eig(args: &EigArgs) -> Result<EigReport, ExploreError> {
    let aspen_root = resolve_aspen_root(args.aspen_state_root.as_deref());
    let prov = aspen_root
        .as_deref()
        .map(scan_aspen_provenance)
        .unwrap_or_default();
    let (mut items, platonic_items) = std::thread::scope(|scope| {
        let frontier = scope.spawn(|| collect_frontier_items(args, &prov));
        let platonic = args.code_vault.as_deref().map(|cv| {
            scope.spawn(|| collect_platonic_items(cv, args.atlas.as_deref(), args.limit, &prov))
        });
        let frontier = frontier
            .join()
            .map_err(|_| ExploreError::Message("frontier worker panicked".to_owned()))??;
        let platonic = platonic
            .map(|handle| {
                handle
                    .join()
                    .map_err(|_| ExploreError::Message("platonic worker panicked".to_owned()))?
            })
            .transpose()?
            .unwrap_or_default();
        Ok::<_, ExploreError>((frontier, platonic))
    })?;
    items.extend(platonic_items);
    let total_candidates = items.len();
    items.sort_by(|a, b| {
        b.eig_score
            .total_cmp(&a.eig_score)
            .then_with(|| a.id.cmp(&b.id))
    });
    items.truncate(limit_usize(args.limit));
    let emitted_cairn = match (args.emit_cairn.as_deref(), items.first()) {
        (Some(dir), Some(top)) => Some(emit_cairn_change(dir, top)?),
        _ => None,
    };
    let norm = |p: &Path| normalized_path(p).display().to_string();
    Ok(EigReport {
        vault: norm(&args.vault_root),
        code_vault: args.code_vault.as_deref().map(norm),
        aspen_state_root: aspen_root.as_deref().map(norm),
        total_candidates,
        provenance_repos: prov.into_values().collect(),
        agenda: items,
        emitted_cairn,
    })
}

/// Map an Aspen `provenance_class` string to its verified tier weight in `[0.0, 1.0]`.
pub fn provenance_class_tier(provenance_class: &str) -> Option<f64> {
    match provenance_class.trim() {
        "loopback_unit" => Some(0.15),
        "cassette_replay" => Some(0.35),
        "deterministic_chaos_control_vm" => Some(0.60),
        "fresh_physical_host" => Some(0.80),
        "cross_host_live" => Some(0.95),
        "world_promotion" => Some(1.0),
        _ => None,
    }
}

/// Compute `eigScore = round4(blastWeight * uncertaintyWeight * (1.0 + provenanceGap))`.
pub fn compute_eig_score(blast: f64, uncertainty: f64, gap: f64) -> f64 {
    round4(blast * uncertainty * (1.0 + gap))
}

fn make_item(
    meta: ItemMeta,
    id: String,
    copy: (String, String),
    repo: Option<String>,
    weights: (f64, f64),
    prov: &ProvMap,
) -> EigAgendaItem {
    let (source_kind, recommended_action, non_claim) = meta;
    let (title, summary) = copy;
    let (blast_weight, uncertainty_weight) = weights;
    let provenance_gap = provenance_gap_for_repo(repo.as_deref(), prov);
    let eig_score = compute_eig_score(blast_weight, uncertainty_weight, provenance_gap);
    EigAgendaItem {
        id,
        source_kind,
        recommended_action,
        title,
        summary,
        repo,
        blast_weight,
        uncertainty_weight,
        provenance_gap,
        eig_score,
        non_claims: vec![non_claim.to_owned(), ADVISORY_NC.to_owned()],
    }
}

fn collect_frontier_items(
    args: &EigArgs,
    prov: &ProvMap,
) -> Result<Vec<EigAgendaItem>, ExploreError> {
    let f = compute_frontier(&FrontierArgs {
        root: args.vault_root.clone(),
        scope: None,
        atlas: args.atlas.clone(),
        vaults: Vec::new(),
        limit: args.limit.max(DEFAULT_LIMIT),
        at: None,
    })?;
    let mut out = Vec::new();
    out.extend(f.tension_hotspots.iter().map(|h| score_tension(h, prov)));
    out.extend(f.near_bridge_sparks.iter().map(|s| score_bridge(s, prov)));
    Ok(out)
}

fn collect_platonic_items(
    code_vault: &Path,
    atlas: Option<&Path>,
    limit: u32,
    prov: &ProvMap,
) -> Result<Vec<EigAgendaItem>, ExploreError> {
    let lim = limit_usize(limit.max(DEFAULT_LIMIT));
    let p = analyze_platonic(code_vault, None, atlas, 0.0, lim).map_err(ExploreError::Message)?;
    let mut out = Vec::new();
    out.extend(
        p.bug_contagion_sparks
            .iter()
            .map(|s| score_contagion(s, prov)),
    );
    out.extend(p.proof_transfer_gaps.iter().map(|g| score_proof(g, prov)));
    out.extend(p.earned_platonic_forms.iter().map(|f| score_form(f, prov)));
    Ok(out)
}

fn resolve_aspen_root(explicit: Option<&Path>) -> Option<PathBuf> {
    if let Some(path) = explicit {
        return Some(path.to_path_buf());
    }
    let dir = PathBuf::from(std::env::var_os("HOME")?).join(".local/state/aspen-rising-tide");
    dir.is_dir().then_some(dir)
}

fn scan_aspen_provenance(state_root: &Path) -> ProvMap {
    let Ok(entries) = std::fs::read_dir(state_root.join("rising-tide/receipts")) else {
        return BTreeMap::new();
    };
    let mut map = BTreeMap::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) == Some("json")
            && let Ok(bytes) = std::fs::read(&path)
            && let Ok(receipt) = serde_json::from_slice::<AspenReceiptLite>(&bytes)
        {
            record_verified_receipt(&mut map, receipt);
        }
    }
    map
}

fn record_verified_receipt(map: &mut ProvMap, r: AspenReceiptLite) {
    if r.schema.as_deref() != Some(ASPEN_SCHEMA) || r.status.as_deref() != Some("verified") {
        return;
    }
    let Some(repo) = r.repo.as_deref().map(str::trim).filter(|s| !s.is_empty()) else {
        return;
    };
    let Some(cls) = r.provenance_class.as_deref().map(str::trim) else {
        return;
    };
    let Some(tier) = provenance_class_tier(cls) else {
        return;
    };
    let key = repo.to_ascii_lowercase();
    let gap = round4((1.0 - tier).clamp(0.0, 1.0));
    if let Some(e) = map.get_mut(&key) {
        e.verified_receipt_count = e.verified_receipt_count.saturating_add(1);
        if tier > e.max_verified_tier {
            e.max_verified_tier = round4(tier);
            e.provenance_gap = gap;
            e.highest_provenance_class = cls.to_owned();
        }
    } else {
        map.insert(
            key,
            RepoProvenanceSummary {
                repo: repo.to_owned(),
                highest_provenance_class: cls.to_owned(),
                max_verified_tier: round4(tier),
                provenance_gap: gap,
                verified_receipt_count: 1,
            },
        );
    }
}

fn provenance_gap_for_repo(repo: Option<&str>, map: &ProvMap) -> f64 {
    repo.map(str::trim)
        .filter(|s| !s.is_empty())
        .and_then(|name| map.get(&name.to_ascii_lowercase()))
        .map_or(1.0, |e| e.provenance_gap)
}

fn score_contagion(s: &BugContagionSpark, prov: &ProvMap) -> EigAgendaItem {
    let (sib, fail) = (&s.sibling_unit, &s.failing_unit);
    let blast = round4(
        if s.cross_repo { 1.8 } else { 1.3 } + (s.failure_signals.len().min(6) as f64) * 0.15,
    );
    let nc = "structural similarity does not prove runtime defect equivalence without oracles";
    let m = ("bug_contagion_spark", "bug_contagion_check", nc);
    let id = make_id(
        "contagion",
        &format!("{}:{}->{}", sib.repo, sib.symbol, fail.symbol),
    );
    let t = format!(
        "Audit `{}` for contagion from `{}`",
        sib.symbol, fail.symbol
    );
    let d = format!(
        "{} ({}) shares {} with {}",
        sib.symbol, sib.path, s.link_kind, fail.symbol
    );
    make_item(m, id, (t, d), non_empty(&sib.repo), (blast, 1.2), prov)
}

fn score_proof(g: &ProofTransferGap, prov: &ProvMap) -> EigAgendaItem {
    let (unc, cov) = (&g.uncovered_unit, &g.covered_unit);
    let blast = round4(
        if g.cross_repo { 1.4 } else { 1.0 } + (g.coverage_signals.len().min(6) as f64) * 0.1,
    );
    let nc = "structural homology does not guarantee proof obligations transfer verbatim";
    let m = ("proof_transfer_gap", "proof_transfer", nc);
    let id = make_id(
        "proof",
        &format!("{}:{}<-{}", unc.repo, unc.symbol, cov.symbol),
    );
    let t = format!(
        "Transfer verification from `{}` to `{}`",
        cov.symbol, unc.symbol
    );
    let d = format!(
        "{} ({}) lacks coverage held by {}",
        unc.symbol, unc.path, cov.symbol
    );
    make_item(m, id, (t, d), non_empty(&unc.repo), (blast, 1.0), prov)
}

fn score_form(f: &EarnedPlatonicForm, prov: &ProvMap) -> EigAgendaItem {
    let blast = round4(f.roi_score.clamp(0.5, 5.0) * 0.4 + (f.repo_count.min(6) as f64) * 0.25);
    let unc = if f.has_decision { 0.65 } else { 1.1 };
    let nc = "clone clustering does not prove shared abstraction is architecturally desirable";
    let m = ("earned_platonic_form", "vein_extract", nc);
    let (id, repo) = (make_id("vein", &f.cluster_id), highest_gap_repo(f, prov));
    let t = format!("Evaluate Platonic seam `{}`", f.label);
    let d = format!(
        "{} across {} repo(s), {} dup lines",
        f.form_kind, f.repo_count, f.duplicated_lines
    );
    make_item(m, id, (t, d), repo, (blast, unc), prov)
}

fn score_tension(h: &TensionHotspot, prov: &ProvMap) -> EigAgendaItem {
    let repo = infer_repo(&h.subject, prov).or_else(|| infer_repo(&h.scope, prov));
    let cg = (h.conflict_group_size.min(8) as f64) * 0.25;
    let blast = round4(0.8 + cg + (h.defeater_count.min(8) as f64) * 0.2);
    let unc = round4(h.score.clamp(0.25, 3.0) * 0.5);
    let label = h.subject_label.as_deref().unwrap_or(&h.subject);
    let nc = "open vault tension reflects recorded evidence only, not external falsehood";
    let m = ("tension_hotspot", "resolve_tension", nc);
    let id = make_id("tension", &h.record_id);
    let t = format!("Resolve tension on `{label}` ({})", h.predicate);
    let d = format!(
        "scope {} status={} defeaters={}",
        h.scope, h.argumentation_status, h.defeater_count
    );
    make_item(m, id, (t, d), repo, (blast, unc), prov)
}

fn score_bridge(s: &NearBridgeSpark, prov: &ProvMap) -> EigAgendaItem {
    let blast = round4(0.75 + s.score.clamp(0.1, 4.0) * 0.25);
    let nc = "lexical or identifier overlap across vaults does not prove equivalence";
    let m = ("near_bridge_spark", "bridge_research", nc);
    let id = make_id("bridge", &format!("{}:{}", s.kind, s.bridge_key));
    let t = format!(
        "Bridge `{}` ({} <-> {})",
        s.bridge_key, s.left.label, s.right.label
    );
    let r = infer_repo(&s.bridge_key, prov);
    make_item(m, id, (t, s.reason.clone()), r, (blast, 0.85), prov)
}

fn highest_gap_repo(form: &EarnedPlatonicForm, prov: &ProvMap) -> Option<String> {
    form.members
        .iter()
        .filter_map(|m| non_empty(&m.repo))
        .max_by(|a, b| {
            provenance_gap_for_repo(Some(a), prov)
                .total_cmp(&provenance_gap_for_repo(Some(b), prov))
        })
}

fn non_empty(raw: &str) -> Option<String> {
    let t = raw.trim();
    (!t.is_empty()).then(|| t.to_owned())
}

fn infer_repo(text: &str, prov: &ProvMap) -> Option<String> {
    let low = text.to_ascii_lowercase();
    prov.iter()
        .find(|(k, _)| low.contains(k.as_str()))
        .map(|(_, v)| v.repo.clone())
}

fn make_id(prefix: &str, seed: &str) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for chunk in [prefix.as_bytes(), b":", seed.as_bytes()] {
        for &b in chunk {
            hash = (hash ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01b3);
        }
    }
    let mut slug = String::new();
    for ch in seed.chars().take(40) {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch.to_ascii_lowercase());
        } else if !slug.is_empty() && !slug.ends_with('-') {
            slug.push('-');
        }
    }
    let s = slug.trim_matches('-');
    let s: String = s.chars().take(28).collect();
    if s.is_empty() {
        format!("{prefix}-{:08x}", hash as u32)
    } else {
        format!("{prefix}-{s}-{:08x}", hash as u32)
    }
}

fn emit_cairn_change(base_dir: &Path, top: &EigAgendaItem) -> Result<EmittedCairn, ExploreError> {
    let change_id = format!("eig-{}", top.id);
    let dir = base_dir.join(&change_id);
    std::fs::create_dir_all(&dir).map_err(|e| ExploreError::Message(e.to_string()))?;
    let (proposal_path, tasks_path) = (dir.join("proposal.md"), dir.join("tasks.md"));
    let repo = top.repo.as_deref().unwrap_or("unassigned");
    let nc = top
        .non_claims
        .iter()
        .map(|c| format!("- {c}"))
        .collect::<Vec<_>>()
        .join("\n");
    let p_body = format!(
        "# Proposal: {}\n\n- **Change**: `{change_id}`\n- **Action**: `{}`\n- **Repo**: `{repo}`\n- **EIG**: `{}`\n\n## Summary\n\n{}\n\n## Non-Claims\n\n{nc}\n",
        top.title, top.recommended_action, top.eig_score, top.summary,
    );
    let t_body = format!(
        "# Tasks: {change_id}\n\n- [ ] Inspect `{repo}` and verify `{}`.\n- [ ] Run targeted oracle/test checks.\n- [ ] Emit updated Aspen Rising-Tide receipt.\n",
        top.recommended_action,
    );
    for (p, body) in [(&proposal_path, p_body), (&tasks_path, t_body)] {
        std::fs::write(p, body).map_err(|e| ExploreError::Message(e.to_string()))?;
    }
    let norm = |p: &Path| normalized_path(p).display().to_string();
    Ok(EmittedCairn {
        change_id,
        directory: norm(&dir),
        proposal_path: norm(&proposal_path),
        tasks_path: norm(&tasks_path),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::explorecmd::platonic::PlatonicMemberSummary;

    fn member(repo: &str, sym: &str) -> PlatonicMemberSummary {
        PlatonicMemberSummary {
            record_id: "00000000000000000000000000000001".to_owned(),
            repo: repo.to_owned(),
            path: "src/lib.rs".to_owned(),
            symbol: sym.to_owned(),
            kind: "function".to_owned(),
        }
    }

    #[test]
    fn aspen_provenance_gap_decreases_with_higher_verified_tier() {
        let dir = tempfile::tempdir().unwrap();
        let rdir = dir.path().join("rising-tide").join("receipts");
        std::fs::create_dir_all(&rdir).unwrap();
        let r1 = r#"{"schema":"aspen.rising-tide.receipt.v1","repo":"OnixResearch/mneme","provenance_class":"loopback_unit","status":"verified"}"#;
        let r2 = r#"{"schema":"aspen.rising-tide.receipt.v1","repo":"OnixResearch/mneme","provenance_class":"fresh_physical_host","status":"verified"}"#;
        let r3 = r#"{"schema":"aspen.rising-tide.receipt.v1","repo":"OnixResearch/kiln","provenance_class":"world_promotion","status":"unverified"}"#;
        for (n, b) in [("r1.json", r1), ("r2.json", r2), ("r3.json", r3)] {
            std::fs::write(rdir.join(n), b).unwrap();
        }
        let map = scan_aspen_provenance(dir.path());
        let gap = |r| provenance_gap_for_repo(Some(r), &map);
        assert_eq!(gap("OnixResearch/mneme"), 0.2);
        assert_eq!(gap("OnixResearch/kiln"), 1.0);
        assert_eq!(gap("OnixResearch/cairn"), 1.0);
    }

    #[test]
    fn eig_ranking_weights_provenance_gap_and_sets_non_claims() {
        let mut prov = BTreeMap::new();
        let rcpt = AspenReceiptLite {
            schema: Some(ASPEN_SCHEMA.to_owned()),
            repo: Some("OnixResearch/mneme".to_owned()),
            provenance_class: Some("cross_host_live".to_owned()),
            status: Some("verified".to_owned()),
        };
        record_verified_receipt(&mut prov, rcpt);
        let mk = |repo: &str| BugContagionSpark {
            failing_unit: member("OnixResearch/kiln", "parse_header"),
            sibling_unit: member(repo, "parse_header"),
            link_kind: "ast_clone_of".to_owned(),
            link_context: "cluster-1".to_owned(),
            failure_signals: vec!["octet:fail".to_owned()],
            cross_repo: true,
        };
        let verified = score_contagion(&mk("OnixResearch/mneme"), &prov);
        let unrec = score_contagion(&mk("OnixResearch/cairn"), &prov);
        assert!(unrec.eig_score > verified.eig_score);
        assert_eq!(verified.provenance_gap, 0.05);
        assert_eq!(unrec.provenance_gap, 1.0);
        assert_eq!(verified.recommended_action, "bug_contagion_check");
        assert!(!verified.non_claims.is_empty() && !unrec.non_claims.is_empty());
    }

    #[test]
    fn emit_cairn_writes_proposal_and_tasks_for_top_item() {
        let dir = tempfile::tempdir().unwrap();
        let m = (
            "bug_contagion_spark",
            "bug_contagion_check",
            "advisory only",
        );
        let c = ("Audit `foo`".to_owned(), "shared AST clone".to_owned());
        let r = Some("OnixResearch/cairn".to_owned());
        let top = make_item(
            m,
            "demo-1234".to_owned(),
            c,
            r,
            (1.95, 1.2),
            &BTreeMap::new(),
        );
        let emitted = emit_cairn_change(dir.path(), &top).unwrap();
        assert_eq!(emitted.change_id, "eig-demo-1234");
        let prop = std::fs::read_to_string(&emitted.proposal_path).unwrap();
        let tasks = std::fs::read_to_string(&emitted.tasks_path).unwrap();
        assert!(prop.contains("bug_contagion_check") && prop.contains("advisory only"));
        assert!(tasks.contains("OnixResearch/cairn"));
    }
}
