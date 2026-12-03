//! Zero-write ephemeral overlay evaluator for `mneme check` and `mneme_check_dsl`.
//!
//! Opens `--vault` strictly via `mneme_store::Workspace::open_read_only` and
//! evaluates `.mneme` / `[mneme]` blocks in memory without touching disk state.

/// Whether `UNDEC` grounding verdicts are treated as hard failures.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StrictMode {
    Normal,
    Strict,
}

/// Configuration for a zero-write `mneme check` evaluation.
#[derive(Clone, Debug)]
pub struct CheckOptions {
    pub vault: Option<std::path::PathBuf>,
    pub layer: mneme_memory::QueryLayer,
    pub strict: StrictMode,
    pub ratification: super::compiler::RatificationMode,
}

/// E-graph saturation summary emitted by `mneme check` when Egglog rules or
/// `extract` statements are present.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct DslEClassSummary {
    pub accepted_unions: u64,
    pub proposed_unions: u64,
    pub rebuild_rounds: u64,
    pub enode_count: u64,
    pub accepted_classes: u64,
    pub proposed_classes: u64,
}

/// Result of evaluating one `extract` directive during zero-write `mneme check`.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct DslExtractionReport {
    pub target: String,
    pub stratum: String,
    pub extracted_sexp: Option<String>,
    pub extracted_call: Option<String>,
    pub cost: Option<u64>,
    pub status: Option<String>,
}

/// Structured result emitted by `mneme check` and `mneme_check_dsl`.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct CheckReport {
    pub consistent: bool,
    pub file: String,
    pub scope: String,
    pub layer: String,
    pub statements: u64,
    pub assertions: u64,
    pub inertial_fluents: u64,
    pub rules: u64,
    pub diagnostics: Vec<super::parser::DslDiagnostic>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub eclasses: Option<DslEClassSummary>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub extractions: Vec<DslExtractionReport>,
}

/// Evaluate a DSL file on disk (`.mneme` or `.adoc`) without mutating any vault.
pub fn check_path(path: &std::path::Path, options: &CheckOptions) -> Result<CheckReport, String> {
    let text = std::fs::read_to_string(path)
        .map_err(|err| format!("failed to read `{}`: {err}", path.display()))?;
    let format = super::parser::SourceFormat::from_path(path);
    check_text(&path.display().to_string(), &text, format, options)
}

/// Evaluate DSL source text in memory against an optional read-only vault.
pub fn check_text(
    file: &str,
    text: &str,
    format: super::parser::SourceFormat,
    options: &CheckOptions,
) -> Result<CheckReport, String> {
    let statements = match super::parser::parse_source(file, text, format) {
        Ok(stmts) => stmts,
        Err(diagnostics) => return Ok(parse_failure_report(file, options, diagnostics)),
    };

    let base = load_base_readonly(options.vault.as_deref())?;

    let default_scope = mneme_core::ScopeId::new(mneme_core::ScopeClass::Workspace, "default")
        .map_err(|err| format!("failed to construct default scope: {err}"))?;
    let compile_opts = super::compiler::CompileOptions {
        file: file.to_owned(),
        source_bytes: text.as_bytes().to_vec(),
        actor: "mneme-check".to_owned(),
        default_scope,
        base_revision: base.0.revision,
        base_sequence: base.0.sequence,
        ratification: options.ratification,
    };
    let mut compiled = super::compiler::compile(&statements, &compile_opts);
    let mut diagnostics = std::mem::take(&mut compiled.diagnostics);
    let (view, overlay_assertion_count) = build_overlay_view(&mut compiled, base, text);

    let scan = CheckScan {
        view: &view,
        compiled: &compiled,
        layer: options.layer,
        strict: options.strict,
        file,
    };
    let mut reported_ids = std::collections::BTreeSet::new();
    scan_functional_violations(&scan, &mut reported_ids, &mut diagnostics)?;
    scan_grounding_conflicts(&scan, &mut reported_ids, &mut diagnostics)?;

    let rule_bundle = compiled.rule_bundle.take();
    let rule_count = rule_bundle
        .as_ref()
        .map_or(0_usize, |bundle| bundle.rules.len());
    let (eclasses, extractions) = evaluate_egraph(&compiled, rule_bundle, &mut diagnostics)?;

    Ok(CheckReport {
        consistent: diagnostics.is_empty(),
        file: file.to_owned(),
        scope: compiled.scope.to_string(),
        layer: options.layer.name().to_owned(),
        statements: statements.len() as u64,
        assertions: overlay_assertion_count,
        inertial_fluents: compiled.inertial_fluents.len() as u64,
        rules: rule_count as u64,
        diagnostics,
        eclasses,
        extractions,
    })
}

fn parse_failure_report(
    file: &str,
    options: &CheckOptions,
    diagnostics: Vec<super::parser::DslDiagnostic>,
) -> CheckReport {
    CheckReport {
        consistent: false,
        file: file.to_owned(),
        scope: "workspace:default".to_owned(),
        layer: options.layer.name().to_owned(),
        statements: 0,
        assertions: 0,
        inertial_fluents: 0,
        rules: 0,
        diagnostics,
        eclasses: None,
        extractions: Vec::new(),
    }
}

/// Read-only base view inputs shared by every `mneme check` evaluation.
struct CheckScan<'a> {
    view: &'a mneme_memory::View,
    compiled: &'a super::compiler::CompiledProgram,
    layer: mneme_memory::QueryLayer,
    strict: StrictMode,
    file: &'a str,
}

/// Merge compiled overlay envelopes over the read-only base snapshot.
fn build_overlay_view(
    compiled: &mut super::compiler::CompiledProgram,
    base: ReadonlyBase,
    text: &str,
) -> (mneme_memory::View, u64) {
    let (base_snapshot, base_root, base_history, mut base_sequences, base_suppressions) = base;
    let mut merged_records: std::collections::BTreeMap<
        mneme_core::RecordId,
        mneme_core::RecordEnvelope,
    > = base_snapshot
        .records
        .into_iter()
        .map(|record| (record.record_id, record))
        .collect();
    let mut overlay_assertion_count = 0_u64;
    for envelope in std::mem::take(&mut compiled.overlay_envelopes) {
        if envelope.kind == mneme_core::RecordKind::Assertion {
            overlay_assertion_count = overlay_assertion_count.saturating_add(1);
        }
        merged_records.insert(envelope.record_id, envelope);
    }
    let records_vec: Vec<mneme_core::RecordEnvelope> = merged_records.into_values().collect();
    let text_digest = mneme_core::ContentDigest::of_source_bytes(text.as_bytes());
    let overlay_seq = base_snapshot.sequence.saturating_add(1);
    let overlay_rev = mneme_core::WorkspaceRevisionId::from_bytes({
        let mut bytes = [0_u8; 16];
        bytes.copy_from_slice(&text_digest.as_bytes()[..16]);
        bytes
    });
    base_sequences.extend(std::mem::take(&mut compiled.overlay_revision_sequences));
    base_sequences.insert(overlay_rev, overlay_seq);

    let overlay_snapshot = mneme_store::Snapshot {
        revision: overlay_rev,
        sequence: overlay_seq,
        parent: Some(base_snapshot.revision),
        manifest_digest: text_digest,
        eligibility_generation: base_snapshot.eligibility_generation,
        index: base_snapshot.index,
        records: records_vec,
    };
    let view = mneme_memory::View::with_retention(
        overlay_snapshot,
        base_root,
        base_history,
        base_sequences,
        base_suppressions,
    )
    .with_access(mneme_memory::Access::Operator);
    (view, overlay_assertion_count)
}

/// Functional-predicate overlaps across half-open `ValidTime`.
fn scan_functional_violations(
    scan: &CheckScan<'_>,
    reported_ids: &mut std::collections::BTreeSet<mneme_core::RecordId>,
    diagnostics: &mut Vec<super::parser::DslDiagnostic>,
) -> Result<(), String> {
    let violations = scan
        .view
        .functional_violations(&scan.compiled.scope, scan.layer)
        .map_err(|err| format!("functional check failed: {err}"))?;
    for violation in violations {
        reported_ids.insert(violation.left);
        reported_ids.insert(violation.right);
        let loc = scan
            .compiled
            .record_locs
            .get(&violation.right)
            .or_else(|| scan.compiled.record_locs.get(&violation.left))
            .cloned()
            .unwrap_or_else(|| default_loc(scan.file));
        let antichains = collect_antichains(scan.view, &[violation.left, violation.right]);
        diagnostics.push(super::parser::DslDiagnostic {
            file: loc.file,
            line: loc.line,
            col: loc.col,
            code: "functional-violation".to_owned(),
            message: format!(
                "functional predicate `{}` has conflicting active values over overlapping valid time",
                violation.predicate
            ),
            conflicting_ids: vec![violation.left.to_hex(), violation.right.to_hex()],
            minimal_antichains: antichains,
        });
    }
    Ok(())
}

/// Unresolved Accepted conflicts and strict UNDEC grounding violations.
fn scan_grounding_conflicts(
    scan: &CheckScan<'_>,
    reported_ids: &std::collections::BTreeSet<mneme_core::RecordId>,
    diagnostics: &mut Vec<super::parser::DslDiagnostic>,
) -> Result<(), String> {
    let assertions = scan
        .view
        .assertions()
        .map_err(|err| format!("assertion scan failed: {err}"))?;
    for assertion in &assertions {
        if assertion.record.scope != scan.compiled.scope {
            continue;
        }
        if assertion.predicate == mneme_memory::PREDICATE_TRAIT_PREDICATE {
            continue;
        }
        if reported_ids.contains(&assertion.record.record_id) {
            continue;
        }
        let is_in_layer = match scan.layer {
            mneme_memory::QueryLayer::Certain => {
                matches!(assertion.lifecycle, mneme_core::Lifecycle::Accepted)
                    && scan.view.accepted_decision(assertion).unwrap_or(false)
            }
            mneme_memory::QueryLayer::Shadow => matches!(
                assertion.lifecycle,
                mneme_core::Lifecycle::Accepted
                    | mneme_core::Lifecycle::Disputed
                    | mneme_core::Lifecycle::Proposed
            ),
        };
        if !is_in_layer {
            continue;
        }
        let Ok(verdict) = scan.view.argumentation_verdict(assertion.record.record_id) else {
            continue;
        };
        if !matches!(verdict.status, mneme_memory::ArgumentationStatus::Undec) {
            continue;
        }
        let is_accepted = matches!(assertion.lifecycle, mneme_core::Lifecycle::Accepted);
        if is_accepted || matches!(scan.strict, StrictMode::Strict) {
            emit_undec_conflict(scan, assertion, &verdict, is_accepted, diagnostics);
        }
    }
    Ok(())
}

fn emit_undec_conflict(
    scan: &CheckScan<'_>,
    assertion: &mneme_memory::AssertionView,
    verdict: &mneme_memory::ArgumentationVerdict,
    is_accepted: bool,
    diagnostics: &mut Vec<super::parser::DslDiagnostic>,
) {
    let loc = scan
        .compiled
        .record_locs
        .get(&assertion.record.record_id)
        .cloned()
        .unwrap_or_else(|| default_loc(scan.file));
    let code = if is_accepted {
        "accepted-conflict"
    } else {
        "strict-undec-violation"
    };
    let mut conflicting_ids = vec![assertion.record.record_id.to_hex()];
    for reason in &verdict.defeats {
        let attacker_hex = reason.attacker.to_hex();
        if !conflicting_ids.contains(&attacker_hex) {
            conflicting_ids.push(attacker_hex);
        }
    }
    let antichains = collect_antichains(scan.view, &[assertion.record.record_id]);
    diagnostics.push(super::parser::DslDiagnostic {
        file: loc.file,
        line: loc.line,
        col: loc.col,
        code: code.to_owned(),
        message: format!(
            "unresolved UNDEC grounding conflict on predicate `{}`",
            assertion.predicate
        ),
        conflicting_ids,
        minimal_antichains: antichains,
    });
}

const EGRAPH_LIMITS: mneme_datalog::Limits = mneme_datalog::Limits {
    max_work: 100_000,
    max_time_ms: 2_000,
    max_result_rows: 1_000,
    max_supports_per_fact: 8,
    max_recursion_depth: 32,
};

fn evaluate_egraph(
    compiled: &super::compiler::CompiledProgram,
    rule_bundle: Option<mneme_datalog::RuleBundle>,
    diagnostics: &mut Vec<super::parser::DslDiagnostic>,
) -> Result<(Option<DslEClassSummary>, Vec<DslExtractionReport>), String> {
    let Some(bundle) = rule_bundle else {
        return Ok((None, Vec::new()));
    };
    let has_egraph = bundle
        .rules
        .iter()
        .any(|rule| !rule.actions.is_empty() || rule.lattice_merge.is_some());
    if !has_egraph && compiled.extractions.is_empty() {
        return Ok((None, Vec::new()));
    }
    if !diagnostics.is_empty() {
        return Ok((None, Vec::new()));
    }

    let tmp = tempfile::tempdir()
        .map_err(|err| format!("failed to allocate ephemeral e-graph tempdir: {err}"))?;
    let mut ephemeral = mneme_store::Workspace::create(
        tmp.path(),
        mneme_store::WorkspaceConfig {
            clock: Box::new(mneme_store::FixedClock::new(
                mneme_core::Timestamp::from_nanos(1_000),
            )),
            faults: Box::new(mneme_store::NoFaults),
        },
    )
    .map_err(|err| format!("failed to initialize ephemeral e-graph workspace: {err}"))?;
    if let Err(err) = commit_compiled_batch(&mut ephemeral, &compiled.batch) {
        diagnostics.push(super::parser::DslDiagnostic::syntax(
            &default_loc("dsl-egraph"),
            "egraph-overlay-commit",
            format!("ephemeral e-graph overlay commit failed: {err}"),
        ));
        return Ok((None, Vec::new()));
    }
    let revision = ephemeral
        .current_revision()
        .map_err(|err| format!("failed to read ephemeral revision: {err}"))?;
    let build = match build_egraph(&mut ephemeral, compiled, revision, bundle) {
        Ok(build) => build,
        Err(err) => {
            diagnostics.push(super::parser::DslDiagnostic::syntax(
                &default_loc("dsl-egraph"),
                "egraph-eval-error",
                format!("e-graph evaluation failed: {err}"),
            ));
            return Ok((None, Vec::new()));
        }
    };

    let summary = summarize_eclasses(build.eclasses());
    let extractions = extract_terms(&build, compiled, diagnostics);
    Ok((Some(summary), extractions))
}

fn build_egraph(
    workspace: &mut mneme_store::Workspace,
    compiled: &super::compiler::CompiledProgram,
    revision: mneme_core::WorkspaceRevisionId,
    bundle: mneme_datalog::RuleBundle,
) -> Result<mneme_datalog::Build, mneme_datalog::Error> {
    let mut service = mneme_datalog::Service::new(workspace);
    service.build(mneme_datalog::BuildRequest {
        actor: "mneme-check".to_owned(),
        scope: compiled.scope.clone(),
        revision,
        bundle,
        limits: EGRAPH_LIMITS,
        publish: false,
        incomplete_extents: std::collections::BTreeSet::new(),
        cancellation: None,
        access: mneme_memory::Access::Operator,
        at: None,
    })
}

fn summarize_eclasses(table: &mneme_datalog::EClassTable) -> DslEClassSummary {
    DslEClassSummary {
        accepted_unions: table.accepted_unions(),
        proposed_unions: table.proposed_unions(),
        rebuild_rounds: table.rebuild_rounds(),
        enode_count: table.enode_count(),
        accepted_classes: table.accepted_classes().len() as u64,
        proposed_classes: table.proposed_classes().len() as u64,
    }
}

fn extract_terms(
    build: &mneme_datalog::Build,
    compiled: &super::compiler::CompiledProgram,
    diagnostics: &mut Vec<super::parser::DslDiagnostic>,
) -> Vec<DslExtractionReport> {
    if compiled.extractions.is_empty() {
        return Vec::new();
    }
    let table = build.eclasses();
    let enodes = table.enodes();
    let mut extractions = Vec::with_capacity(compiled.extractions.len());
    for req in &compiled.extractions {
        let target_call = req.target.display_call();
        let resolve = ExtractResolve {
            table,
            stratum: req.stratum,
            scope: &compiled.scope,
            enodes: enodes.as_slice(),
        };
        let Some(target_val) = resolve_extract_target(&req.target, &resolve) else {
            diagnostics.push(super::parser::DslDiagnostic::syntax(
                &req.loc,
                "invalid-extract-target",
                format!("extract target `{target_call}` must be ground (no unbound variables)"),
            ));
            continue;
        };
        let extracted = if req.weights.is_empty() {
            build.extract_term(&target_val, req.stratum, &mneme_datalog::AstSizeCost)
        } else {
            let cost = mneme_datalog::WeightedCost {
                constructor_weights: req.weights.clone(),
                default_node_weight: 1,
                leaf_weight: 1,
            };
            build.extract_term(&target_val, req.stratum, &cost)
        };
        extractions.push(DslExtractionReport {
            target: target_call,
            stratum: req.stratum.name().to_owned(),
            extracted_sexp: extracted
                .as_ref()
                .map(mneme_datalog::ExtractedTerm::display_sexp),
            extracted_call: extracted
                .as_ref()
                .map(mneme_datalog::ExtractedTerm::display_call),
            cost: extracted.as_ref().map(|e| e.cost),
            status: extracted.as_ref().map(|e| e.status.name().to_owned()),
        });
    }
    extractions
}

/// Commit a compiled DSL batch into a workspace, staging base proposals first
/// and then applying each `(Decision, promoted Assertion revision)` pair under
/// its decision actor so lifecycle transition policies hold.
pub fn commit_compiled_batch(
    workspace: &mut mneme_store::Workspace,
    batch: &mneme_memory::Batch,
) -> Result<(), String> {
    let mut base_records = Vec::with_capacity(batch.records.len());
    let mut promotions: Vec<Vec<mneme_store::RecordDraft>> = Vec::new();
    let mut idx = 0_usize;
    while idx < batch.records.len() {
        let rec = &batch.records[idx];
        if rec.kind == mneme_core::RecordKind::Decision {
            let mut group = vec![rec.clone()];
            if let Some(next) = batch.records.get(idx.saturating_add(1))
                && next.predecessor.is_some()
            {
                group.push(next.clone());
                idx = idx.saturating_add(2);
            } else {
                idx = idx.saturating_add(1);
            }
            promotions.push(group);
        } else {
            base_records.push(rec.clone());
            idx = idx.saturating_add(1);
        }
    }
    let mut engine = mneme_memory::Engine::new(workspace, mneme_memory::Access::Operator);
    engine
        .commit(mneme_memory::Batch {
            actor: batch.actor.clone(),
            scope: batch.scope.clone(),
            idempotency_key: format!("{}:base", batch.idempotency_key),
            records: base_records,
            source_blobs: batch.source_blobs.clone(),
            publications: Vec::new(),
        })
        .map_err(|err| err.to_string())?;
    for (p_idx, mut group) in promotions.into_iter().enumerate() {
        let current_base = workspace
            .current_revision()
            .map_err(|err| err.to_string())?;
        if let Some(decision) = group.first_mut() {
            decision
                .payload
                .insert("input-revision", current_base.to_value());
        }
        let decision_actor = group
            .first()
            .and_then(|d| d.payload.get("actor"))
            .and_then(|v| v.as_string())
            .map(ToOwned::to_owned)
            .unwrap_or_else(|| batch.actor.clone());
        let mut engine = mneme_memory::Engine::new(workspace, mneme_memory::Access::Operator);
        engine
            .commit(mneme_memory::Batch {
                actor: decision_actor,
                scope: batch.scope.clone(),
                idempotency_key: format!("{}:promo:{p_idx}", batch.idempotency_key),
                records: group,
                source_blobs: Vec::new(),
                publications: Vec::new(),
            })
            .map_err(|err| err.to_string())?;
    }
    Ok(())
}

struct ExtractResolve<'a> {
    table: &'a mneme_datalog::EClassTable,
    stratum: mneme_datalog::EpistemicStatus,
    scope: &'a mneme_core::ScopeId,
    enodes: &'a [mneme_datalog::StoredENode],
}

impl ExtractResolve<'_> {
    fn canonical(&self, value: &mneme_core::Value) -> mneme_core::Value {
        if self.stratum == mneme_datalog::EpistemicStatus::Accepted {
            self.table.find_accepted(value).clone()
        } else {
            self.table.find_proposed(value).clone()
        }
    }
}

fn resolve_extract_target(
    expr: &mneme_datalog::TermExpr,
    resolve: &ExtractResolve<'_>,
) -> Option<mneme_core::Value> {
    match expr {
        mneme_datalog::TermExpr::Leaf(mneme_datalog::Term::Variable(_)) => None,
        mneme_datalog::TermExpr::Leaf(mneme_datalog::Term::Constant(val)) => {
            Some(resolve_constant_target(val, resolve))
        }
        mneme_datalog::TermExpr::Apply { constructor, args } => {
            let mut resolved_args = Vec::with_capacity(args.len());
            for arg in args {
                let raw = resolve_extract_target(arg, resolve)?;
                resolved_args.push(resolve.canonical(&raw));
            }
            for stored in resolve.enodes {
                if enode_matches(stored, constructor, &resolved_args, resolve) {
                    return Some(stored.eclass.clone());
                }
            }
            Some(mneme_datalog::skolem_eclass_id(constructor, &resolved_args))
        }
    }
}

fn resolve_constant_target(
    val: &mneme_core::Value,
    resolve: &ExtractResolve<'_>,
) -> mneme_core::Value {
    let Some(sym) = val.as_symbol() else {
        return val.clone();
    };
    let proposed_classes = resolve.table.proposed_classes();
    let is_known_direct = proposed_classes
        .values()
        .any(|members| members.contains(val))
        || resolve
            .enodes
            .iter()
            .any(|enode| &enode.eclass == val || enode.node.args.contains(val));
    if is_known_direct {
        return val.clone();
    }
    let key = format!("{}:{}", resolve.scope, sym.as_str());
    let entity_val = super::compiler::deterministic_record_id("dsl-entity", &key).to_value();
    if proposed_classes
        .values()
        .any(|members| members.contains(&entity_val))
    {
        entity_val
    } else {
        val.clone()
    }
}

fn enode_matches(
    stored: &mneme_datalog::StoredENode,
    constructor: &str,
    resolved_args: &[mneme_core::Value],
    resolve: &ExtractResolve<'_>,
) -> bool {
    if resolve.stratum == mneme_datalog::EpistemicStatus::Accepted
        && stored.status != mneme_datalog::EpistemicStatus::Accepted
    {
        return false;
    }
    if stored.node.constructor.as_str() != constructor
        || stored.node.args.len() != resolved_args.len()
    {
        return false;
    }
    stored
        .node
        .args
        .iter()
        .zip(resolved_args.iter())
        .all(|(stored_arg, expected)| {
            if resolve.stratum == mneme_datalog::EpistemicStatus::Accepted {
                resolve.table.find_accepted(stored_arg) == expected
            } else {
                resolve.table.find_proposed(stored_arg) == expected
            }
        })
}

type ReadonlyBase = (
    mneme_store::Snapshot,
    std::path::PathBuf,
    std::collections::BTreeMap<
        (mneme_core::RecordId, mneme_core::RevisionId),
        mneme_core::RecordEnvelope,
    >,
    std::collections::BTreeMap<mneme_core::WorkspaceRevisionId, u64>,
    Vec<mneme_store::RetentionSuppression>,
);

fn load_base_readonly(vault: Option<&std::path::Path>) -> Result<ReadonlyBase, String> {
    let Some(vault_root) = vault else {
        let genesis = mneme_core::WorkspaceRevisionId::from_bytes([0_u8; 16]);
        let snapshot = mneme_store::Snapshot {
            revision: genesis,
            sequence: 0,
            parent: None,
            manifest_digest: mneme_core::ContentDigest::of_source_bytes(&[]),
            eligibility_generation: 0,
            index: mneme_core::SnapshotIndex::new(),
            records: Vec::new(),
        };
        return Ok((
            snapshot,
            std::path::PathBuf::new(),
            std::collections::BTreeMap::new(),
            std::collections::BTreeMap::from([(genesis, 0)]),
            Vec::new(),
        ));
    };

    let workspace = mneme_store::Workspace::open_read_only(
        vault_root,
        mneme_store::WorkspaceConfig {
            clock: Box::new(mneme_store::FixedClock::new(
                mneme_core::Timestamp::from_nanos(0),
            )),
            faults: Box::new(mneme_store::NoFaults),
        },
    )
    .map_err(|err| format!("failed to open vault read-only: {err}"))?;
    let revision = workspace
        .current_revision()
        .map_err(|err| format!("failed to read vault revision: {err}"))?;
    let snapshot = workspace
        .snapshot_at(revision, None)
        .map_err(|err| format!("failed to read vault snapshot: {err}"))?;
    let context = mneme_memory::view_context(&workspace, &snapshot)
        .map_err(|err| format!("failed to load vault view context: {err}"))?;
    let suppressions = workspace
        .active_suppressions()
        .map_err(|err| format!("failed to load vault suppressions: {err}"))?;
    Ok((
        snapshot,
        workspace.root().to_path_buf(),
        context.history,
        context.revision_sequences,
        suppressions,
    ))
}

fn collect_antichains(view: &mneme_memory::View, ids: &[mneme_core::RecordId]) -> Vec<Vec<String>> {
    let mut raw_sets = Vec::with_capacity(ids.len());
    for id in ids {
        if let Ok(expl) = view.explain(
            *id,
            mneme_memory::Policy {
                max_explanation_nodes: 64,
                max_excerpt_bytes: 4096,
            },
        ) {
            raw_sets.extend(expl.minimal_supports);
        }
    }
    let (absorbed, _) =
        mneme_memory::absorb_support_sets(raw_sets, mneme_memory::MAX_ANTICHAIN_SETS);
    absorbed
        .into_iter()
        .map(|set| set.into_iter().map(|id| id.to_hex()).collect())
        .collect()
}

fn default_loc(file: &str) -> super::parser::SourceLoc {
    super::parser::SourceLoc {
        file: file.to_owned(),
        line: 1,
        col: 1,
    }
}
