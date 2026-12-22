//! Platonic Code Semantics & Cross-Repo Sparks Analyzer (`mneme explore platonic`).
//!
//! Strictly read-only analyzer over `vein`-ingested `seam_cluster` /
//! `type_shape_cluster` / `ast_clone_of` records, code-index symbols,
//! epistemic `Assertion` / `Decision` / `oracle_verdict` records, and optional
//! read-only peer vaults from a Vault Atlas (`--atlas` or
//! `~/.config/mneme/vaults.json`). Never mutates vault state or sequence.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};

use mneme_core::{RecordEnvelope, RecordId, RecordKind, ScopeClass, ScopeId, Symbol, Value};

const MAX_CLUSTER_PAIR_MEMBERS: usize = 64;
const MAX_PEER_ITEMS_PER_VAULT: usize = 2_000;
const MAX_PEER_DOC_BYTES: usize = 32 * 1024;
const MAX_SNIPPET_CHARS: usize = 180;
const MIN_UNBOUND_SYMBOL_DEGREE: usize = 2;

const NOISE_TOKENS: &[&str] = &[
    "about", "across", "after", "again", "alloc", "also", "async", "await", "been", "bool",
    "build", "bytes", "cargo", "clone", "code", "const", "core", "crate", "crates", "data",
    "debug", "default", "derive", "display", "drop", "else", "enum", "error", "false", "file",
    "files", "from", "func", "function", "hash", "have", "impl", "index", "info", "into", "item",
    "items", "iter", "json", "kind", "label", "left", "line", "lines", "list", "local", "logic",
    "main", "match", "member", "method", "mneme", "mode", "name", "near", "none", "note", "option",
    "other", "parse", "path", "paths", "prop", "props", "read", "record", "repo", "repos",
    "result", "return", "right", "root", "rust", "scope", "seam", "self", "serde", "shape", "size",
    "some", "spec", "state", "status", "string", "struct", "symbol", "test", "tests", "text",
    "that", "their", "then", "there", "these", "this", "time", "trait", "true", "type", "types",
    "unit", "units", "usize", "util", "utils", "value", "values", "vein", "version", "with",
    "work", "write",
];

/// CLI arguments for `mneme explore platonic`.
#[derive(Clone, Debug, clap::Args)]
pub struct PlatonicArgs {
    /// Path to the Mneme workspace root (opened strictly read-only).
    pub vault_root: PathBuf,
    /// Optional workspace scope filter (`<class>:<local>`).
    #[arg(long)]
    pub scope: Option<String>,
    /// Optional Vault Atlas JSON path (defaults to `~/.config/mneme/vaults.json` when present).
    #[arg(long)]
    pub atlas: Option<PathBuf>,
    /// Minimum ROI score threshold for seam and type-shape clusters.
    #[arg(long, default_value_t = 0.0)]
    pub min_roi: f64,
    /// Maximum entries returned per report section.
    #[arg(long, default_value_t = 20)]
    pub limit: usize,
    /// Emit structured JSON instead of pretty terminal output.
    #[arg(long)]
    pub json: bool,
}

/// Compact summary of one code or type unit participating in a cluster or spark.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct PlatonicMemberSummary {
    pub record_id: String,
    pub repo: String,
    pub path: String,
    pub symbol: String,
    pub kind: String,
}

/// One ranked earned Platonic abstraction (`seam_cluster` or `type_shape_cluster`).
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct EarnedPlatonicForm {
    pub cluster_id: String,
    pub record_id: String,
    pub form_kind: String,
    pub category: String,
    pub label: String,
    pub canonical_signature: Option<String>,
    pub shared_summary: String,
    pub roi_score: f64,
    pub repo_count: usize,
    pub member_count: usize,
    pub duplicated_lines: usize,
    pub language: Option<String>,
    pub has_decision: bool,
    pub members: Vec<PlatonicMemberSummary>,
}

/// Structurally linked pair where one unit has epistemic/oracle coverage and its
/// structural sibling has none.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct ProofTransferGap {
    pub covered_unit: PlatonicMemberSummary,
    pub uncovered_unit: PlatonicMemberSummary,
    pub link_kind: String,
    pub link_context: String,
    pub coverage_signals: Vec<String>,
    pub cross_repo: bool,
}

/// Structurally linked pair where one unit has a failing oracle verdict or
/// disputed/retracted assertion, flagging its structural sibling as a contagion risk.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct BugContagionSpark {
    pub failing_unit: PlatonicMemberSummary,
    pub sibling_unit: PlatonicMemberSummary,
    pub link_kind: String,
    pub link_context: String,
    pub failure_signals: Vec<String>,
    pub cross_repo: bool,
}

/// Cross-vault resonance between a code cluster and a peer-vault document, entity,
/// or assertion (Theory <-> Implementation homology).
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct TheoryCodeResonance {
    pub cluster_id: String,
    pub cluster_label: String,
    pub cluster_kind: String,
    pub peer_vault: String,
    pub peer_scope: String,
    pub peer_record_id: String,
    pub peer_kind: String,
    pub peer_title: String,
    pub score: f64,
    pub matched_terms: Vec<String>,
    pub snippet: String,
}

/// High-value cluster or high-degree code symbol with zero linked documentation
/// or engineering decisions.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct UnboundCodeGold {
    pub record_id: String,
    pub kind: String,
    pub label: String,
    pub repo: Option<String>,
    pub path: Option<String>,
    pub score: f64,
    pub degree: usize,
    pub repo_count: usize,
    pub reason: String,
}

/// Complete read-only Platonic code-semantics report.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct PlatonicReport {
    pub vault_root: String,
    pub scope: Option<String>,
    pub workspace_revision: String,
    pub sequence: u64,
    pub earned_platonic_forms: Vec<EarnedPlatonicForm>,
    pub proof_transfer_gaps: Vec<ProofTransferGap>,
    pub bug_contagion_sparks: Vec<BugContagionSpark>,
    pub theory_code_resonance: Vec<TheoryCodeResonance>,
    pub unbound_code_gold: Vec<UnboundCodeGold>,
}

/// Run the Platonic Code Semantics & Cross-Repo Sparks analysis strictly read-only.
/// Never mutates the workspace or advances its sequence number.
#[allow(unknown_lints, usize_in_public_api)] // `limit` bounds in-memory result vectors
pub fn analyze_platonic(
    vault_root: &Path,
    scope: Option<&str>,
    atlas_path: Option<&Path>,
    min_roi: f64,
    limit: usize,
) -> Result<PlatonicReport, String> {
    if !min_roi.is_finite() {
        return Err("`--min-roi` must be a finite number".to_owned());
    }
    let scope_filter = scope.map(parse_scope_id).transpose()?;
    let workspace = open_read_only(vault_root)?;
    let status = workspace.status().map_err(|err| {
        format!(
            "cannot read workspace status {}: {err}",
            vault_root.display()
        )
    })?;
    let owned_records: Vec<RecordEnvelope> = if status.record_count
        > super::platonic_indexed::INDEXED_PLATONIC_THRESHOLD
    {
        super::platonic_indexed::load_platonic_records(&workspace, scope_filter.as_ref())?
    } else {
        workspace
            .snapshot()
            .map_err(|err| format!("cannot snapshot workspace {}: {err}", vault_root.display()))?
            .records
            .into_iter()
            .filter(|rec| scope_filter.as_ref().is_none_or(|s| rec.scope == *s))
            .collect()
    };
    let scoped: Vec<&RecordEnvelope> = owned_records.iter().collect();

    let graph = CodeEpistemicGraph::build(&scoped);
    let effective_limit = limit.max(1);
    let earned_platonic_forms = graph.compute_earned_forms(min_roi, effective_limit);
    let structural_edges = graph.collect_structural_links();
    let (proof_transfer_gaps, bug_contagion_sparks) =
        graph.compute_sparks(&structural_edges, effective_limit);
    let theory_code_resonance = compute_theory_code_resonance(
        vault_root,
        atlas_path,
        &earned_platonic_forms,
        effective_limit,
    )?;
    let unbound_code_gold = graph.compute_unbound_code_gold(min_roi, effective_limit);

    Ok(PlatonicReport {
        vault_root: vault_root.display().to_string(),
        scope: scope_filter.map(|s| s.to_string()),
        workspace_revision: status.revision.to_hex(),
        sequence: status.sequence,
        earned_platonic_forms,
        proof_transfer_gaps,
        bug_contagion_sparks,
        theory_code_resonance,
        unbound_code_gold,
    })
}

/// Format a [`PlatonicReport`] as crisp, scannable terminal text.
pub fn format_platonic_report(report: &PlatonicReport) -> String {
    let scope = report.scope.as_deref().unwrap_or("<all>");
    let mut out = format!(
        "Platonic Code Semantics — {} (scope: {scope}, rev: {}, seq: {})\n{}\n",
        report.vault_root,
        report.workspace_revision,
        report.sequence,
        "=".repeat(72),
    );
    let unit = |u: &PlatonicMemberSummary| format!("{}/{}::{}", u.repo, u.path, u.symbol);
    let tag = |x: bool| if x { "cross-repo" } else { "same-repo" };
    format_section(
        &mut out,
        "1. Earned Platonic Forms",
        &report.earned_platonic_forms,
        |n, f| {
            let dec = if f.has_decision {
                "decided"
            } else {
                "undecided"
            };
            let sub = f.canonical_signature.as_deref().map_or_else(
                || format!("summary:   {}", f.shared_summary),
                |s| format!("signature: {s}"),
            );
            format!(
                "   {n}. [{} / {}] {} — ROI {:.1}, {} repo(s), {} member(s) [{dec}]\n      {sub}\n",
                f.form_kind, f.category, f.label, f.roi_score, f.repo_count, f.member_count
            )
        },
    );
    format_section(
        &mut out,
        "2. Proof-Transfer Gaps",
        &report.proof_transfer_gaps,
        |n, g| {
            format!(
                "   {n}. [{} / {}] {} -> UNCOVERED {}\n      coverage: {}\n",
                g.link_kind,
                tag(g.cross_repo),
                unit(&g.covered_unit),
                unit(&g.uncovered_unit),
                g.coverage_signals.join(", ")
            )
        },
    );
    format_section(
        &mut out,
        "3. Bug Contagion Sparks",
        &report.bug_contagion_sparks,
        |n, s| {
            format!(
                "   {n}. [{} / {}] FAILING {} -> AT-RISK {}\n      signals: {}\n",
                s.link_kind,
                tag(s.cross_repo),
                unit(&s.failing_unit),
                unit(&s.sibling_unit),
                s.failure_signals.join(", ")
            )
        },
    );
    format_section(
        &mut out,
        "4. Theory <-> Code Resonance",
        &report.theory_code_resonance,
        |n, h| {
            format!(
                "   {n}. [score {:.2}] {} <-> {}:{} ({})\n      terms: [{}]\n      snippet: {}\n",
                h.score,
                h.cluster_label,
                h.peer_vault,
                h.peer_title,
                h.peer_kind,
                h.matched_terms.join(", "),
                h.snippet
            )
        },
    );
    format_section(
        &mut out,
        "5. Unbound Code Gold",
        &report.unbound_code_gold,
        |n, g| {
            format!(
                "   {n}. [{}] {} (score {:.1}, degree {}) — {}\n",
                g.kind, g.label, g.score, g.degree, g.reason
            )
        },
    );
    out
}

/// Execute `mneme explore platonic` and return the deterministic JSON payload.
pub fn run_platonic_json(args: &PlatonicArgs) -> Result<serde_json::Value, String> {
    let report = analyze_platonic(
        &args.vault_root,
        args.scope.as_deref(),
        args.atlas.as_deref(),
        args.min_roi,
        args.limit,
    )?;
    serde_json::to_value(&report).map_err(|err| err.to_string())
}

fn parse_scope_id(raw: &str) -> Result<ScopeId, String> {
    let Some((class_str, local)) = raw.split_once(':') else {
        return Err(format!("invalid scope {raw:?}: expected `<class>:<local>`"));
    };
    let class =
        ScopeClass::parse(class_str).ok_or_else(|| format!("unknown scope class {class_str:?}"))?;
    ScopeId::new(class, local).map_err(|err| format!("invalid scope {raw:?}: {err}"))
}

fn open_read_only(vault_root: &Path) -> Result<mneme_store::Workspace, String> {
    let config = mneme_store::WorkspaceConfig {
        clock: Box::new(mneme_store::FixedClock::new(
            mneme_core::Timestamp::from_nanos(0),
        )),
        faults: Box::new(mneme_store::NoFaults),
    };
    mneme_store::Workspace::open_read_only(vault_root, config)
        .map_err(|err| format!("cannot open workspace {}: {err}", vault_root.display()))
}

// ---------------------------------------------------------------------------
// Code + Epistemic Graph Index
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
struct EntityInfo {
    record_id: RecordId,
    entity_type: String,
    label: String,
    repo: String,
    path: String,
    symbol: String,
    props: BTreeMap<String, String>,
}

impl EntityInfo {
    fn member_summary(&self) -> PlatonicMemberSummary {
        PlatonicMemberSummary {
            record_id: self.record_id.to_hex(),
            repo: self.repo.clone(),
            path: self.path.clone(),
            symbol: if self.symbol.is_empty() {
                self.label.clone()
            } else {
                self.symbol.clone()
            },
            kind: self.entity_type.clone(),
        }
    }

    fn prop_str(&self, key: &str) -> Option<&str> {
        self.props
            .get(key)
            .map(String::as_str)
            .filter(|s| !s.is_empty())
    }

    fn prop_f64(&self, key: &str) -> Option<f64> {
        self.props.get(key).and_then(|v| v.parse::<f64>().ok())
    }

    fn prop_usize(&self, key: &str) -> Option<usize> {
        self.props.get(key).and_then(|v| v.parse::<usize>().ok())
    }
}

#[derive(Clone, Debug)]
struct StructuralLink {
    left: RecordId,
    right: RecordId,
    link_kind: &'static str,
    link_context: String,
}

#[derive(Default)]
struct CodeEpistemicGraph {
    entities: BTreeMap<RecordId, EntityInfo>,
    file_entity_by_key: BTreeMap<(String, String), RecordId>,
    file_entity_by_path: BTreeMap<String, Vec<RecordId>>,
    unit_to_file: BTreeMap<RecordId, RecordId>,
    seam_members: BTreeMap<RecordId, Vec<RecordId>>,
    type_shape_members: BTreeMap<RecordId, Vec<RecordId>>,
    direct_structural: Vec<StructuralLink>,
    proposal_candidate: BTreeMap<RecordId, RecordId>,
    assertion_subject: BTreeMap<RecordId, RecordId>,
    decisions_on: BTreeMap<RecordId, Vec<String>>,
    positive_signals: BTreeMap<RecordId, Vec<String>>,
    failure_signals: BTreeMap<RecordId, Vec<String>>,
    documented_entities: BTreeSet<RecordId>,
    degree: BTreeMap<RecordId, usize>,
}

impl CodeEpistemicGraph {
    fn build(records: &[&RecordEnvelope]) -> Self {
        let mut graph = Self::default();
        let mut doc_record_ids = BTreeSet::new();
        for rec in records {
            match rec.kind {
                RecordKind::Entity => {
                    let info = parse_entity_info(rec);
                    if info.entity_type == "file" && !info.path.is_empty() {
                        if !info.repo.is_empty() {
                            graph
                                .file_entity_by_key
                                .insert((info.repo.clone(), info.path.clone()), rec.record_id);
                        }
                        graph
                            .file_entity_by_path
                            .entry(info.path.clone())
                            .or_default()
                            .push(rec.record_id);
                    }
                    graph.entities.insert(rec.record_id, info);
                }
                RecordKind::Proposal => {
                    if let Some(c) = extract_ref_target(rec, "candidate") {
                        graph.proposal_candidate.insert(rec.record_id, c);
                    }
                }
                RecordKind::Document | RecordKind::DocumentBinding => {
                    if rec.kind == RecordKind::Document {
                        doc_record_ids.insert(rec.record_id);
                    }
                    if let Some(eid) = extract_ref_target(rec, "entity") {
                        graph.documented_entities.insert(eid);
                    }
                }
                RecordKind::Assertion => {
                    if let Some(sub) = extract_ref_target(rec, "subject") {
                        graph.assertion_subject.insert(rec.record_id, sub);
                        let lc = payload_sym(rec, "lifecycle").unwrap_or("proposed");
                        let pred = payload_sym(rec, "predicate").unwrap_or("claim");
                        let tag = format!("assertion:{lc}:{pred}:{}", rec.record_id.to_hex());
                        match lc {
                            "accepted" => graph.positive_signals.entry(sub).or_default().push(tag),
                            "disputed" | "retracted" => {
                                graph.failure_signals.entry(sub).or_default().push(tag)
                            }
                            _ => {}
                        }
                    }
                }
                _ => {}
            }
        }
        graph.index_relations(records, &doc_record_ids);
        graph.index_decisions_and_verdicts(records);
        graph
    }

    fn index_relations(
        &mut self,
        records: &[&RecordEnvelope],
        doc_record_ids: &BTreeSet<RecordId>,
    ) {
        let doc_entity_ids: BTreeSet<RecordId> = self
            .entities
            .iter()
            .filter(|(_, i)| {
                matches!(
                    i.entity_type.as_str(),
                    "document" | "note" | "paper" | "adr" | "spec" | "design_doc"
                )
            })
            .map(|(id, _)| *id)
            .collect();

        for rec in records.iter().filter(|r| r.kind == RecordKind::Relation) {
            let (Some(rel_type), Some(from_id), Some(to_id)) = (
                payload_sym(rec, "relation-type"),
                extract_ref_target(rec, "from"),
                extract_ref_target(rec, "to"),
            ) else {
                continue;
            };
            *self.degree.entry(from_id).or_insert(0) += 1;
            *self.degree.entry(to_id).or_insert(0) += 1;

            match rel_type {
                "member_of" => self.seam_members.entry(to_id).or_default().push(from_id),
                "isomorphic_type_shape" => self
                    .type_shape_members
                    .entry(to_id)
                    .or_default()
                    .push(from_id),
                kind @ ("ast_clone_of" | "similar_structure") => {
                    let link_kind = if kind == "ast_clone_of" {
                        "ast_clone_of"
                    } else {
                        "similar_structure"
                    };
                    self.direct_structural.push(StructuralLink {
                        left: from_id,
                        right: to_id,
                        link_kind,
                        link_context: rec.record_id.to_hex(),
                    });
                }
                "defines" | "contains" => {
                    if self
                        .entities
                        .get(&from_id)
                        .is_some_and(|e| e.entity_type == "file")
                    {
                        self.unit_to_file.insert(to_id, from_id);
                    }
                }
                "oracle_verdict" => {
                    let ent = self.entities.get(&from_id);
                    let verdict = prop_sym(rec, "verdict")
                        .or_else(|| ent.and_then(|e| e.prop_str("verdict")))
                        .unwrap_or("unknown")
                        .to_owned();
                    let tool = ent
                        .and_then(|e| e.prop_str("oracle-kind"))
                        .unwrap_or("oracle")
                        .to_owned();
                    self.record_verdict_signal(to_id, &verdict, &tool, "");
                }
                "references" | "mentions" | "documents" | "about" | "binds" | "governs"
                | "decides" | "explains" => {
                    if doc_record_ids.contains(&from_id)
                        || doc_entity_ids.contains(&from_id)
                        || matches!(rel_type, "documents" | "governs" | "decides")
                    {
                        self.documented_entities.insert(to_id);
                    }
                    if doc_record_ids.contains(&to_id) || doc_entity_ids.contains(&to_id) {
                        self.documented_entities.insert(from_id);
                    }
                }
                _ => {}
            }
        }
    }

    fn index_decisions_and_verdicts(&mut self, records: &[&RecordEnvelope]) {
        for rec in records {
            match rec.kind {
                RecordKind::Decision => {
                    let kind = payload_sym(rec, "decision-kind").unwrap_or("decision");
                    let outcome = payload_sym(rec, "outcome").unwrap_or("recorded");
                    let label = format!("decision:{kind}:{outcome}:{}", rec.record_id.to_hex());
                    let mut targets = extract_ref_set(rec, "related");
                    if let Some(t) = extract_ref_target(rec, "target") {
                        targets.push(t);
                    }
                    let mut expanded = BTreeSet::new();
                    for t in targets {
                        expanded.insert(t);
                        if let Some(&c) = self.proposal_candidate.get(&t) {
                            expanded.insert(c);
                        }
                        if let Some(&s) = self.assertion_subject.get(&t) {
                            expanded.insert(s);
                        }
                    }
                    for eid in expanded {
                        self.decisions_on
                            .entry(eid)
                            .or_default()
                            .push(label.clone());
                        self.positive_signals
                            .entry(eid)
                            .or_default()
                            .push(label.clone());
                        self.documented_entities.insert(eid);
                    }
                }
                RecordKind::Episode
                    if payload_sym(rec, "episode-type") == Some("oracle_verdict") =>
                {
                    let verdict = payload_sym(rec, "verdict").unwrap_or("unknown");
                    let tool = payload_sym(rec, "oracle-kind").unwrap_or("oracle");
                    let summary = payload_str(rec, "summary").unwrap_or("");
                    if let Some(target) = extract_ref_target(rec, "target-entity") {
                        self.record_verdict_signal(target, verdict, tool, summary);
                    }
                    if let Some(file) = payload_str(rec, "target-file")
                        && let Some(fids) = self.file_entity_by_path.get(file).cloned()
                    {
                        for fid in fids {
                            self.record_verdict_signal(fid, verdict, tool, summary);
                        }
                    }
                }
                RecordKind::OracleVerdict => {
                    let outcome = payload_sym(rec, "outcome").unwrap_or("unknown");
                    let tool = payload_sym(rec, "oracle-kind").unwrap_or("oracle");
                    if let Some(hyp) = extract_ref_target(rec, "hypothesis") {
                        self.record_verdict_signal(hyp, outcome, tool, "");
                        if let Some(&sub) = self.assertion_subject.get(&hyp) {
                            self.record_verdict_signal(sub, outcome, tool, "");
                        }
                    }
                }
                _ => {}
            }
        }
    }

    fn record_verdict_signal(
        &mut self,
        target: RecordId,
        verdict: &str,
        tool: &str,
        summary: &str,
    ) {
        let detail = if summary.is_empty() {
            format!("oracle_verdict:{verdict}:{tool}")
        } else {
            format!(
                "oracle_verdict:{verdict}:{tool}:{}",
                truncate_chars(summary, 72)
            )
        };
        match verdict {
            "passed" | "verified" => {
                push_unique(self.positive_signals.entry(target).or_default(), detail);
            }
            "failed" | "error" => {
                push_unique(self.failure_signals.entry(target).or_default(), detail);
            }
            _ => {}
        }
    }

    fn enclosing_file_id(&self, unit_id: RecordId) -> Option<RecordId> {
        if let Some(&fid) = self.unit_to_file.get(&unit_id) {
            return Some(fid);
        }
        let info = self.entities.get(&unit_id)?;
        if info.path.is_empty() {
            return None;
        }
        if !info.repo.is_empty()
            && let Some(&fid) = self
                .file_entity_by_key
                .get(&(info.repo.clone(), info.path.clone()))
        {
            return Some(fid);
        }
        self.file_entity_by_path
            .get(&info.path)
            .and_then(|ids| (ids.len() == 1).then_some(ids[0]))
    }

    fn collect_signals(
        &self,
        table: &BTreeMap<RecordId, Vec<String>>,
        unit_id: RecordId,
    ) -> Vec<String> {
        let mut signals = BTreeSet::new();
        if let Some(direct) = table.get(&unit_id) {
            signals.extend(direct.iter().cloned());
        }
        if let Some(fid) = self.enclosing_file_id(unit_id)
            && let Some(file_sigs) = table.get(&fid)
        {
            signals.extend(file_sigs.iter().cloned());
        }
        signals.into_iter().collect()
    }

    fn cluster_has_decision(&self, cluster_id: RecordId, members: &[RecordId]) -> bool {
        self.decisions_on.contains_key(&cluster_id)
            || members.iter().any(|m| {
                self.decisions_on.contains_key(m)
                    || self
                        .enclosing_file_id(*m)
                        .is_some_and(|fid| self.decisions_on.contains_key(&fid))
            })
    }

    fn cluster_has_documentation(&self, cluster_id: RecordId, members: &[RecordId]) -> bool {
        self.documented_entities.contains(&cluster_id)
            || members.iter().any(|m| self.documented_entities.contains(m))
    }

    fn compute_earned_forms(&self, min_roi: f64, limit: usize) -> Vec<EarnedPlatonicForm> {
        let mut forms: Vec<EarnedPlatonicForm> = self
            .entities
            .iter()
            .filter_map(|(&id, info)| match info.entity_type.as_str() {
                kind @ ("seam_cluster" | "type_shape_cluster") => {
                    self.build_cluster_form(id, info, kind, min_roi)
                }
                _ => None,
            })
            .collect();
        forms.sort_by(|a, b| {
            b.roi_score
                .total_cmp(&a.roi_score)
                .then_with(|| b.repo_count.cmp(&a.repo_count))
                .then_with(|| b.member_count.cmp(&a.member_count))
                .then_with(|| a.cluster_id.cmp(&b.cluster_id))
        });
        forms.truncate(limit);
        forms
    }

    fn cluster_members(&self, kind: &str, id: RecordId) -> &[RecordId] {
        let map = if kind == "seam_cluster" {
            &self.seam_members
        } else {
            &self.type_shape_members
        };
        map.get(&id).map(Vec::as_slice).unwrap_or(&[])
    }

    fn cluster_metrics(
        &self,
        id: RecordId,
        info: &EntityInfo,
        is_seam: bool,
    ) -> (Vec<PlatonicMemberSummary>, usize, usize, usize, f64) {
        let member_ids = self.cluster_members(
            if is_seam {
                "seam_cluster"
            } else {
                "type_shape_cluster"
            },
            id,
        );
        let members = self.sorted_member_summaries(member_ids);
        let member_count = info
            .prop_usize("member-count")
            .filter(|&c| c > 0)
            .unwrap_or(members.len());
        let repo_count = info
            .prop_usize("repo-count")
            .filter(|&c| c > 0)
            .unwrap_or_else(|| {
                members
                    .iter()
                    .map(|m| m.repo.as_str())
                    .filter(|r| !r.is_empty())
                    .collect::<HashSet<_>>()
                    .len()
            });
        let dup_lines = if is_seam {
            info.prop_usize("duplicated-lines").unwrap_or(0)
        } else {
            0
        };
        let roi = info.prop_f64("roi-score").unwrap_or_else(|| {
            let spread = 1.0 + 0.35 * (repo_count.saturating_sub(1) as f64);
            if is_seam {
                (dup_lines as f64) * spread
            } else {
                (member_count.saturating_sub(1) as f64) * 15.0 * spread
            }
        });
        (members, member_count, repo_count, dup_lines, roi)
    }

    fn build_cluster_form(
        &self,
        id: RecordId,
        info: &EntityInfo,
        kind: &str,
        min_roi: f64,
    ) -> Option<EarnedPlatonicForm> {
        let is_seam = kind == "seam_cluster";
        let (members, member_count, repo_count, duplicated_lines, roi_score) =
            self.cluster_metrics(id, info, is_seam);
        if roi_score < min_roi || (is_seam && repo_count < 2 && roi_score <= 0.0 && min_roi > 0.0) {
            return None;
        }
        let language = info.prop_str("language").map(str::to_owned);
        let names = members
            .iter()
            .map(|m| m.symbol.as_str())
            .filter(|s| !s.is_empty())
            .collect::<BTreeSet<_>>()
            .into_iter()
            .take(6)
            .collect::<Vec<_>>()
            .join(", ");
        let (cluster_id, category, canonical_signature, shared_summary) = if is_seam {
            let exact = info.prop_str("exact-kind").unwrap_or("near-clone");
            let syms = info.prop_str("shared-symbols").unwrap_or(&names);
            let summary = if syms.is_empty() {
                format!("{exact} across {repo_count} repo(s), {duplicated_lines} dup lines")
            } else {
                format!("{syms} ({exact}, {repo_count} repo(s))")
            };
            let cid = info
                .prop_str("cluster-id")
                .map_or_else(|| id.to_hex(), str::to_owned);
            let cat = info.prop_str("category").unwrap_or("logic").to_owned();
            (cid, cat, None, summary)
        } else {
            let decl = info.prop_str("kind").unwrap_or("struct");
            let lang = language.as_deref().unwrap_or("unknown");
            let summary = if names.is_empty() {
                format!("{lang} {decl} across {repo_count} repo(s)")
            } else {
                format!("{lang} {decl} across {repo_count} repo(s): {names}")
            };
            let cid = info
                .prop_str("shape-blake3")
                .map_or_else(|| id.to_hex(), str::to_owned);
            let sig = info.prop_str("canonical-signature").map(str::to_owned);
            (cid, "type-shape".to_owned(), sig, summary)
        };
        Some(EarnedPlatonicForm {
            cluster_id,
            record_id: id.to_hex(),
            form_kind: kind.to_owned(),
            category,
            label: info.label.clone(),
            canonical_signature,
            shared_summary,
            roi_score,
            repo_count,
            member_count,
            duplicated_lines,
            language,
            has_decision: self.cluster_has_decision(id, self.cluster_members(kind, id)),
            members,
        })
    }

    fn sorted_member_summaries(&self, member_ids: &[RecordId]) -> Vec<PlatonicMemberSummary> {
        let mut seen = BTreeSet::new();
        let mut out: Vec<PlatonicMemberSummary> = member_ids
            .iter()
            .filter(|&&mid| seen.insert(mid))
            .filter_map(|mid| self.entities.get(mid).map(EntityInfo::member_summary))
            .collect();
        out.sort_by(|a, b| {
            a.repo
                .cmp(&b.repo)
                .then_with(|| a.path.cmp(&b.path))
                .then_with(|| a.symbol.cmp(&b.symbol))
                .then_with(|| a.record_id.cmp(&b.record_id))
        });
        out
    }

    fn collect_structural_links(&self) -> Vec<StructuralLink> {
        let mut links = self.direct_structural.clone();
        for (map, prop, kind) in [
            (&self.seam_members, "cluster-id", "seam_cluster"),
            (
                &self.type_shape_members,
                "shape-blake3",
                "isomorphic_type_shape",
            ),
        ] {
            for (cid, members) in map {
                let ctx = self
                    .entities
                    .get(cid)
                    .and_then(|e| e.props.get(prop).cloned())
                    .unwrap_or_else(|| cid.to_hex());
                let unique: Vec<RecordId> = members
                    .iter()
                    .copied()
                    .collect::<BTreeSet<_>>()
                    .into_iter()
                    .take(MAX_CLUSTER_PAIR_MEMBERS)
                    .collect();
                for (i, &left) in unique.iter().enumerate() {
                    for &right in unique.iter().skip(i + 1) {
                        links.push(StructuralLink {
                            left,
                            right,
                            link_kind: kind,
                            link_context: ctx.clone(),
                        });
                    }
                }
            }
        }
        links
    }

    fn compute_sparks(
        &self,
        links: &[StructuralLink],
        limit: usize,
    ) -> (Vec<ProofTransferGap>, Vec<BugContagionSpark>) {
        let mut gaps_map: BTreeMap<(RecordId, RecordId), ProofTransferGap> = BTreeMap::new();
        let mut bugs_map: BTreeMap<(RecordId, RecordId), BugContagionSpark> = BTreeMap::new();
        for link in links.iter().filter(|l| l.left != l.right) {
            let (Some(left), Some(right)) = (
                self.entities.get(&link.left),
                self.entities.get(&link.right),
            ) else {
                continue;
            };
            let cross = !left.repo.is_empty() && !right.repo.is_empty() && left.repo != right.repo;
            let lc = self.collect_signals(&self.positive_signals, link.left);
            let rc = self.collect_signals(&self.positive_signals, link.right);
            if let Some((cov, uncov, signals)) = match (lc.is_empty(), rc.is_empty()) {
                (false, true) => Some((left, right, lc)),
                (true, false) => Some((right, left, rc)),
                _ => None,
            } {
                gaps_map
                    .entry((cov.record_id, uncov.record_id))
                    .or_insert_with(|| ProofTransferGap {
                        covered_unit: cov.member_summary(),
                        uncovered_unit: uncov.member_summary(),
                        link_kind: link.link_kind.to_owned(),
                        link_context: link.link_context.clone(),
                        coverage_signals: signals,
                        cross_repo: cross,
                    });
            }
            let lf = self.collect_signals(&self.failure_signals, link.left);
            let rf = self.collect_signals(&self.failure_signals, link.right);
            for (fail, sib, f_sigs, s_sigs) in [(left, right, &lf, &rf), (right, left, &rf, &lf)] {
                if !f_sigs.is_empty()
                    && (s_sigs.is_empty() || fail.repo != sib.repo || fail.path != sib.path)
                {
                    bugs_map
                        .entry((fail.record_id, sib.record_id))
                        .or_insert_with(|| BugContagionSpark {
                            failing_unit: fail.member_summary(),
                            sibling_unit: sib.member_summary(),
                            link_kind: link.link_kind.to_owned(),
                            link_context: link.link_context.clone(),
                            failure_signals: f_sigs.clone(),
                            cross_repo: cross,
                        });
                }
            }
        }
        let mut gaps: Vec<ProofTransferGap> = gaps_map.into_values().collect();
        gaps.sort_by(|a, b| {
            b.cross_repo
                .cmp(&a.cross_repo)
                .then_with(|| b.coverage_signals.len().cmp(&a.coverage_signals.len()))
                .then_with(|| a.covered_unit.record_id.cmp(&b.covered_unit.record_id))
                .then_with(|| a.uncovered_unit.record_id.cmp(&b.uncovered_unit.record_id))
        });
        gaps.truncate(limit);
        let mut sparks: Vec<BugContagionSpark> = bugs_map.into_values().collect();
        sparks.sort_by(|a, b| {
            b.cross_repo
                .cmp(&a.cross_repo)
                .then_with(|| b.failure_signals.len().cmp(&a.failure_signals.len()))
                .then_with(|| a.failing_unit.record_id.cmp(&b.failing_unit.record_id))
                .then_with(|| a.sibling_unit.record_id.cmp(&b.sibling_unit.record_id))
        });
        sparks.truncate(limit);
        (gaps, sparks)
    }

    fn compute_unbound_code_gold(&self, min_roi: f64, limit: usize) -> Vec<UnboundCodeGold> {
        let mut gold: Vec<UnboundCodeGold> = self
            .entities
            .iter()
            .filter_map(|(&id, info)| match info.entity_type.as_str() {
                kind @ ("seam_cluster" | "type_shape_cluster") => {
                    let members = self.cluster_members(kind, id);
                    if self.cluster_has_decision(id, members)
                        || self.cluster_has_documentation(id, members)
                    {
                        return None;
                    }
                    let (_, member_count, repo_count, _, roi) =
                        self.cluster_metrics(id, info, kind == "seam_cluster");
                    if roi < min_roi {
                        return None;
                    }
                    let degree = self.degree.get(&id).copied().unwrap_or(members.len());
                    Some(UnboundCodeGold {
                        record_id: id.to_hex(),
                        kind: kind.to_owned(),
                        label: info.label.clone(),
                        repo: None,
                        path: None,
                        score: roi + (repo_count as f64) * 10.0,
                        degree,
                        repo_count,
                        reason: format!(
                            "{kind} (roi={roi:.1}, members={member_count}, repos={repo_count}) has no linked documentation or decision"
                        ),
                    })
                }
                "fn" | "struct" | "enum" | "trait" | "type" | "code_unit" | "type_unit" => {
                    let degree = self.degree.get(&id).copied().unwrap_or(0);
                    if degree < MIN_UNBOUND_SYMBOL_DEGREE
                        || self.documented_entities.contains(&id)
                        || self.decisions_on.contains_key(&id)
                    {
                        return None;
                    }
                    Some(UnboundCodeGold {
                        record_id: id.to_hex(),
                        kind: "code_symbol".to_owned(),
                        label: info.label.clone(),
                        repo: (!info.repo.is_empty()).then(|| info.repo.clone()),
                        path: (!info.path.is_empty()).then(|| info.path.clone()),
                        score: (degree as f64) * 10.0,
                        degree,
                        repo_count: usize::from(!info.repo.is_empty()),
                        reason: format!(
                            "high-degree {} (degree={degree}) has zero linked documentation or decisions",
                            info.entity_type
                        ),
                    })
                }
                _ => None,
            })
            .collect();
        gold.sort_by(|a, b| {
            b.score
                .total_cmp(&a.score)
                .then_with(|| b.degree.cmp(&a.degree))
                .then_with(|| a.record_id.cmp(&b.record_id))
        });
        gold.truncate(limit);
        gold
    }
}

#[derive(Clone, Debug, serde::Deserialize)]
struct AtlasVaultEntry {
    name: String,
    path: String,
    #[serde(default)]
    scopes: Vec<String>,
}

#[derive(Clone, Debug, serde::Deserialize)]
#[serde(untagged)]
enum AtlasConfigFile {
    Wrapped { vaults: Vec<AtlasVaultEntry> },
    List(Vec<AtlasVaultEntry>),
}

struct PeerItem {
    vault_name: String,
    scope: String,
    record_id: String,
    kind: String,
    title: String,
    title_tokens: BTreeSet<String>,
    body_tokens: BTreeSet<String>,
    text: String,
}

fn compute_theory_code_resonance(
    code_vault_root: &Path,
    atlas_path: Option<&Path>,
    forms: &[EarnedPlatonicForm],
    limit: usize,
) -> Result<Vec<TheoryCodeResonance>, String> {
    if forms.is_empty() {
        return Ok(Vec::new());
    }
    let entries = load_atlas_entries(atlas_path)?;
    if entries.is_empty() {
        return Ok(Vec::new());
    }
    let self_canon = std::fs::canonicalize(code_vault_root).ok();
    let mut peer_items = Vec::new();
    for entry in entries {
        let resolved = entry
            .path
            .strip_prefix("~/")
            .and_then(|r| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(r)))
            .unwrap_or_else(|| PathBuf::from(&entry.path));
        if self_canon
            .as_ref()
            .zip(std::fs::canonicalize(&resolved).ok().as_ref())
            .is_some_and(|(a, b)| a == b)
        {
            continue;
        }
        collect_peer_vault_items(&entry.name, &resolved, &entry.scopes, &mut peer_items);
    }
    if peer_items.is_empty() {
        return Ok(Vec::new());
    }
    let mut df: HashMap<String, usize> = HashMap::new();
    for item in &peer_items {
        for tok in item.title_tokens.union(&item.body_tokens) {
            *df.entry(tok.clone()).or_insert(0) += 1;
        }
    }
    let total_docs = (peer_items.len() as f64).max(1.0);
    let mut hits = Vec::new();
    for form in forms {
        let mut q = tokenize_salient(&form.label);
        if let Some(sig) = &form.canonical_signature {
            q.extend(tokenize_salient(sig));
        }
        for m in &form.members {
            q.extend(tokenize_salient(&m.symbol));
            if let Some(stem) = Path::new(&m.path).file_stem().and_then(|s| s.to_str()) {
                q.extend(tokenize_salient(stem));
            }
        }
        if q.is_empty() {
            continue;
        }
        for item in &peer_items {
            let (mut terms, mut score) = (Vec::new(), 0.0_f64);
            for tok in &q {
                let (in_t, in_b) = (
                    item.title_tokens.contains(tok),
                    item.body_tokens.contains(tok),
                );
                if !in_t && !in_b {
                    continue;
                }
                let idf = ((total_docs + 1.0) / (df.get(tok).copied().unwrap_or(1) as f64 + 0.5))
                    .ln()
                    .max(0.25)
                    + 1.0;
                score += if in_t { idf * 1.75 } else { idf };
                terms.push(tok.clone());
            }
            let strong_single =
                terms.len() == 1 && terms[0].len() >= 6 && item.title_tokens.contains(&terms[0]);
            if terms.is_empty() || (terms.len() < 2 && !strong_single) {
                continue;
            }
            terms.sort();
            hits.push(TheoryCodeResonance {
                cluster_id: form.cluster_id.clone(),
                cluster_label: form.label.clone(),
                cluster_kind: form.form_kind.clone(),
                peer_vault: item.vault_name.clone(),
                peer_scope: item.scope.clone(),
                peer_record_id: item.record_id.clone(),
                peer_kind: item.kind.clone(),
                peer_title: item.title.clone(),
                score: (score * 100.0).round() / 100.0,
                snippet: extract_snippet(&item.text, &terms),
                matched_terms: terms,
            });
        }
    }
    hits.sort_by(|a, b| {
        b.score
            .total_cmp(&a.score)
            .then_with(|| a.peer_vault.cmp(&b.peer_vault))
            .then_with(|| a.peer_record_id.cmp(&b.peer_record_id))
            .then_with(|| a.cluster_id.cmp(&b.cluster_id))
    });
    hits.truncate(limit);
    Ok(hits)
}

fn load_atlas_entries(atlas_path: Option<&Path>) -> Result<Vec<AtlasVaultEntry>, String> {
    let resolved = match atlas_path {
        Some(path) => path.to_path_buf(),
        None => {
            let default_path = std::env::var_os("XDG_CONFIG_HOME")
                .filter(|v| !v.is_empty())
                .map(|xdg| PathBuf::from(xdg).join("mneme").join("vaults.json"))
                .or_else(|| {
                    std::env::var_os("HOME")
                        .map(|h| PathBuf::from(h).join(".config/mneme/vaults.json"))
                });
            let Some(path) = default_path.filter(|p| p.is_file()) else {
                return Ok(Vec::new());
            };
            path
        }
    };
    let text = std::fs::read_to_string(&resolved)
        .map_err(|err| format!("cannot read atlas {}: {err}", resolved.display()))?;
    let parsed: AtlasConfigFile = serde_json::from_str(&text)
        .map_err(|err| format!("invalid atlas JSON {}: {err}", resolved.display()))?;
    Ok(match parsed {
        AtlasConfigFile::Wrapped { vaults } | AtlasConfigFile::List(vaults) => vaults,
    })
}

fn collect_peer_vault_items(
    vault_name: &str,
    vault_path: &Path,
    scopes: &[String],
    out: &mut Vec<PeerItem>,
) {
    let (Ok(workspace), allowed) = (
        open_read_only(vault_path),
        scopes.iter().map(String::as_str).collect::<HashSet<_>>(),
    ) else {
        return;
    };
    let Ok(status) = workspace.status() else {
        return;
    };
    if status.record_count > super::platonic_indexed::INDEXED_PLATONIC_THRESHOLD {
        return;
    }
    let Ok(snapshot) = workspace.snapshot() else {
        return;
    };
    let sources: BTreeMap<RecordId, &RecordEnvelope> = snapshot
        .records
        .iter()
        .filter(|r| r.kind == RecordKind::SourceRevision)
        .map(|r| (r.record_id, r))
        .collect();
    let mut added = 0_usize;
    for rec in &snapshot.records {
        if added >= MAX_PEER_ITEMS_PER_VAULT
            || (!allowed.is_empty() && !allowed.contains(rec.scope.to_string().as_str()))
        {
            continue;
        }
        let spec: Option<(&str, String, String)> = match rec.kind {
            RecordKind::Document => {
                let title = payload_str(rec, "title").unwrap_or("").to_owned();
                let body = extract_ref_target(rec, "source-revision")
                    .and_then(|sid| sources.get(&sid).copied())
                    .and_then(|s| read_retained_snippet(vault_path, s))
                    .unwrap_or_default();
                Some(("document", title, body))
            }
            RecordKind::Entity => payload_str(rec, "label")
                .filter(|l| !l.is_empty())
                .map(|label| ("entity", label.to_owned(), entity_summary_text(rec))),
            RecordKind::Assertion => {
                let pred = payload_sym(rec, "predicate").unwrap_or("");
                let val = payload_str(rec, "value").unwrap_or("");
                let title = if val.is_empty() {
                    pred.to_owned()
                } else {
                    format!("{pred}: {}", truncate_chars(val, 80))
                };
                Some(("assertion", title, val.to_owned()))
            }
            _ => None,
        };
        if let Some((kind, title, body)) = spec
            && let Some(item) = make_peer_item(vault_name, rec, kind, title, &body)
        {
            out.push(item);
            added = added.saturating_add(1);
        }
    }
}

fn read_retained_snippet(vault_path: &Path, src: &RecordEnvelope) -> Option<String> {
    let val = src.payload.get("content")?;
    let mneme_core::SourceContent::Retained(ret) =
        mneme_core::SourceContent::from_value(val, &mneme_core::Path::root()).ok()?
    else {
        return None;
    };
    let bytes = mneme_store::payload::read(vault_path, ret.digest()).ok()?;
    Some(String::from_utf8_lossy(&bytes[..bytes.len().min(MAX_PEER_DOC_BYTES)]).into_owned())
}

fn entity_summary_text(rec: &RecordEnvelope) -> String {
    let Some(props) = rec.payload.get("properties").and_then(Value::as_dictionary) else {
        return String::new();
    };
    props
        .iter()
        .filter_map(|(k, v)| {
            matches!(
                k.as_symbol().map(Symbol::as_str),
                Some("summary" | "description" | "notes" | "topic" | "abstract")
            )
            .then(|| v.as_string())
            .flatten()
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn make_peer_item(
    vault_name: &str,
    rec: &RecordEnvelope,
    kind: &str,
    title: String,
    body: &str,
) -> Option<PeerItem> {
    let title_tokens = tokenize_salient(&title);
    let body_tokens = tokenize_salient(body);
    if title_tokens.is_empty() && body_tokens.is_empty() {
        return None;
    }
    let text = if body.is_empty() {
        title.clone()
    } else {
        format!("{title} {body}")
    };
    Some(PeerItem {
        vault_name: vault_name.to_owned(),
        scope: rec.scope.to_string(),
        record_id: rec.record_id.to_hex(),
        kind: kind.to_owned(),
        title: if title.is_empty() {
            rec.record_id.to_hex()
        } else {
            title
        },
        title_tokens,
        body_tokens,
        text,
    })
}

fn tokenize_salient(text: &str) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for raw in text.split(|c: char| !c.is_alphanumeric() && c != '_') {
        for seg in raw.split('_').filter(|s| !s.is_empty()) {
            let mut cur = String::new();
            let mut prev_lower = false;
            for ch in seg.chars() {
                if ch.is_uppercase() && prev_lower && !cur.is_empty() {
                    insert_if_salient(&mut out, &std::mem::take(&mut cur));
                }
                cur.push(ch);
                prev_lower = ch.is_lowercase();
            }
            insert_if_salient(&mut out, &cur);
        }
    }
    out
}

fn insert_if_salient(out: &mut BTreeSet<String>, part: &str) {
    let lower = part.to_ascii_lowercase();
    let is_hex = lower.len() >= 12 && lower.bytes().all(|b| b.is_ascii_hexdigit());
    if lower.len() >= 3
        && !lower.chars().all(|c| c.is_ascii_digit())
        && !is_hex
        && !NOISE_TOKENS.contains(&lower.as_str())
    {
        out.insert(lower);
    }
}

fn extract_snippet(text: &str, matched_terms: &[String]) -> String {
    let collapsed = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.chars().count() <= MAX_SNIPPET_CHARS {
        return collapsed;
    }
    let lower = collapsed.to_ascii_lowercase();
    let hit = matched_terms
        .iter()
        .filter_map(|t| lower.find(t.as_str()))
        .min()
        .unwrap_or(0);
    let start = lower[..hit].chars().count().saturating_sub(40);
    let win: String = collapsed
        .chars()
        .skip(start)
        .take(MAX_SNIPPET_CHARS)
        .collect();
    if start > 0 {
        format!("...{win}...")
    } else {
        format!("{win}...")
    }
}

fn payload_sym<'a>(rec: &'a RecordEnvelope, key: &str) -> Option<&'a str> {
    rec.payload
        .get(key)
        .and_then(Value::as_symbol)
        .map(Symbol::as_str)
}

fn payload_str<'a>(rec: &'a RecordEnvelope, key: &str) -> Option<&'a str> {
    rec.payload.get(key).and_then(Value::as_string)
}

fn prop_sym<'a>(rec: &'a RecordEnvelope, key: &str) -> Option<&'a str> {
    rec.payload
        .get("properties")
        .and_then(Value::as_dictionary)
        .and_then(|d| d.get(&Value::symbol(key)))
        .and_then(Value::as_symbol)
        .map(Symbol::as_str)
}

fn parse_entity_info(rec: &RecordEnvelope) -> EntityInfo {
    let mut props = BTreeMap::new();
    if let Some(dict) = rec.payload.get("properties").and_then(Value::as_dictionary) {
        for (k, v) in dict {
            let val = v
                .as_string()
                .map(str::to_owned)
                .or_else(|| v.as_symbol().map(|s| s.as_str().to_owned()))
                .or_else(|| {
                    v.as_integer()
                        .and_then(mneme_core::SignedInteger::to_i64)
                        .map(|i| i.to_string())
                });
            if let (Some(key), Some(val_str)) = (k.as_symbol().map(Symbol::as_str), val) {
                props.insert(key.to_owned(), val_str);
            }
        }
    }
    let repo = props.get("repo").cloned().unwrap_or_default();
    let path = props
        .get("file")
        .or_else(|| props.get("path"))
        .cloned()
        .unwrap_or_default();
    let symbol = props
        .get("qualified-name")
        .or_else(|| props.get("symbol"))
        .or_else(|| props.get("name"))
        .cloned()
        .unwrap_or_default();
    EntityInfo {
        record_id: rec.record_id,
        entity_type: payload_sym(rec, "entity-type").unwrap_or("").to_owned(),
        label: payload_str(rec, "label").unwrap_or("").to_owned(),
        repo,
        path,
        symbol,
        props,
    }
}

fn extract_ref_target(rec: &RecordEnvelope, field: &str) -> Option<RecordId> {
    mneme_core::Reference::from_value(rec.payload.get(field)?, &mneme_core::Path::root())
        .ok()?
        .target()
}

fn extract_ref_set(rec: &RecordEnvelope, field: &str) -> Vec<RecordId> {
    let slice: Vec<&Value> = match rec.payload.get(field) {
        Some(Value::Set(set)) => set.iter().collect(),
        Some(Value::Sequence(seq)) => seq.iter().collect(),
        _ => return Vec::new(),
    };
    slice
        .into_iter()
        .filter_map(|v| {
            mneme_core::Reference::from_value(v, &mneme_core::Path::root())
                .ok()
                .and_then(|r| r.target())
        })
        .collect()
}

fn push_unique(vec: &mut Vec<String>, item: String) {
    if !vec.contains(&item) {
        vec.push(item);
    }
}

fn truncate_chars(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        return text.to_owned();
    }
    format!(
        "{}...",
        text.chars()
            .take(max_chars.saturating_sub(3))
            .collect::<String>()
    )
}

fn format_section<T>(
    out: &mut String,
    heading: &str,
    items: &[T],
    render: impl Fn(usize, &T) -> String,
) {
    out.push_str(&format!("\n{heading} ({})\n", items.len()));
    if items.is_empty() {
        out.push_str("   (none)\n");
        return;
    }
    for (idx, item) in items.iter().enumerate() {
        out.push_str(&render(idx + 1, item));
    }
}
