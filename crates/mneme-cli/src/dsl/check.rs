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
pub struct Options {
    pub vault: Option<std::path::PathBuf>,
    pub layer: mneme_memory::QueryLayer,
    pub strict: StrictMode,
    pub ratification: super::compiler::RatificationMode,
}

/// E-graph saturation summary emitted by `mneme check` when Egglog rules or
/// `extract` statements are present.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct EClassSummary {
    pub accepted_unions: u64,
    pub proposed_unions: u64,
    pub rebuild_rounds: u64,
    pub enode_count: u64,
    pub accepted_classes: u64,
    pub proposed_classes: u64,
}

/// Result of evaluating one `extract` directive during zero-write `mneme check`.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct ExtractionReport {
    pub target: String,
    pub stratum: String,
    pub extracted_sexp: Option<String>,
    pub extracted_call: Option<String>,
    pub cost: Option<u64>,
    pub status: Option<String>,
}

/// Structured result emitted by `mneme check` and `mneme_check_dsl`.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct Report {
    pub consistent: bool,
    pub file: String,
    pub scope: String,
    pub layer: String,
    pub statements: u64,
    pub assertions: u64,
    pub inertial_fluents: u64,
    pub rules: u64,
    pub diagnostics: Vec<super::parser::Diagnostic>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub eclasses: Option<EClassSummary>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub extractions: Vec<ExtractionReport>,
}

/// Evaluate a DSL file on disk (`.mneme` or `.adoc`) without mutating any vault.
pub fn eval_path(path: &std::path::Path, options: &Options) -> Result<Report, String> {
    let text = std::fs::read_to_string(path)
        .map_err(|err| format!("failed to read `{}`: {err}", path.display()))?;
    let file = path.display().to_string();
    let format = super::parser::SourceFormat::from_path(path);
    eval_text(
        super::parser::SourceInput {
            file: &file,
            text: &text,
            format,
        },
        options,
    )
}

/// Evaluate DSL source text in memory against an optional read-only vault.
pub fn eval_text(
    source: super::parser::SourceInput<'_>,
    options: &Options,
) -> Result<Report, String> {
    let file = source.file;
    let text = source.text;
    let statements = match super::parser::parse_source(source) {
        Ok(statements) => statements,
        Err(diagnostics) => return Ok(parse_failure_report(file, options, diagnostics)),
    };
    let source = SourceText { file, text };
    let (mut compiled, base) = prepare_compiled(source, &statements, options)?;
    run_evaluation(&mut compiled, base, source, statements.len(), options)
}

/// File and text of one in-memory DSL evaluation.
#[derive(Clone, Copy)]
struct SourceText<'a> {
    file: &'a str,
    text: &'a str,
}

/// Report counters computed before the immutable scan view is borrowed.
struct ReportCounts {
    statements: u64,
    assertions: u64,
}

fn report_counts(statements: usize, assertions: u64) -> ReportCounts {
    ReportCounts {
        statements: statements as u64,
        assertions,
    }
}

fn prepare_compiled(
    source: SourceText<'_>,
    statements: &[super::parser::Statement],
    options: &Options,
) -> Result<(super::compiler::CompiledProgram, ReadonlyBase), String> {
    let base = load_base_readonly(options.vault.as_deref())?;
    let compiled = compile_program(source, statements, options, &base)?;
    Ok((compiled, base))
}

fn compile_program(
    source: SourceText<'_>,
    statements: &[super::parser::Statement],
    options: &Options,
    base: &ReadonlyBase,
) -> Result<super::compiler::CompiledProgram, String> {
    let default_scope = mneme_core::ScopeId::new(mneme_core::ScopeClass::Workspace, "default")
        .map_err(|err| format!("failed to construct default scope: {err}"))?;
    let compile_options = super::compiler::CompileOptions {
        file: source.file.to_owned(),
        source_bytes: source.text.as_bytes().to_vec(),
        actor: "mneme-check".to_owned(),
        default_scope,
        base_revision: base.0.revision,
        base_sequence: base.0.sequence,
        ratification: options.ratification,
    };
    Ok(super::compiler::compile(statements, &compile_options))
}

struct RuleEvaluation {
    bundle: Option<mneme_datalog::RuleBundle>,
    count: usize,
}

fn take_rule_bundle(compiled: &mut super::compiler::CompiledProgram) -> RuleEvaluation {
    let bundle = compiled.rule_bundle.take();
    let count = bundle.as_ref().map_or(0_usize, |bundle| bundle.rules.len());
    RuleEvaluation { bundle, count }
}

fn run_evaluation(
    compiled: &mut super::compiler::CompiledProgram,
    base: ReadonlyBase,
    source: SourceText<'_>,
    statements: usize,
    options: &Options,
) -> Result<Report, String> {
    let mut diagnostics = std::mem::take(&mut compiled.diagnostics);
    let rules = take_rule_bundle(compiled);
    let is_projection_required = diagnostics.is_empty()
        && rules
            .bundle
            .as_ref()
            .is_some_and(|bundle| has_egraph_work(bundle, compiled));
    let (view, projected, assertion_count) =
        build_overlay_views(compiled, base, source, is_projection_required);
    debug_assert!(
        projected
            .as_ref()
            .is_none_or(|projected| projected.revision() == view.revision()),
        "the projected view must describe the overlay revision"
    );
    debug_assert!(
        compiled.overlay_envelopes.is_empty(),
        "the overlay envelopes are consumed once"
    );
    let counts = report_counts(statements, assertion_count);
    let scan = Scan {
        view: &view,
        compiled: &*compiled,
        layer: options.layer,
        strict: options.strict,
        file: source.file,
    };
    scan_all_conflicts(&scan, &mut diagnostics)?;
    let evaluation = evaluate_egraph(
        compiled,
        rules,
        projected.as_ref().unwrap_or(&view),
        &mut diagnostics,
    );
    Ok(finish_report(&scan, counts, diagnostics, evaluation))
}

fn finish_report(
    scan: &Scan<'_>,
    counts: ReportCounts,
    diagnostics: Vec<super::parser::Diagnostic>,
    evaluation: EgraphEvaluation,
) -> Report {
    Report {
        consistent: diagnostics.is_empty(),
        file: scan.file.to_owned(),
        scope: scan.compiled.scope.to_string(),
        layer: scan.layer.name().to_owned(),
        statements: counts.statements,
        assertions: counts.assertions,
        inertial_fluents: scan.compiled.inertial_fluents.len() as u64,
        rules: evaluation.rule_count as u64,
        diagnostics,
        eclasses: evaluation.eclasses,
        extractions: evaluation.extractions,
    }
}

fn scan_all_conflicts(
    scan: &Scan<'_>,
    diagnostics: &mut Vec<super::parser::Diagnostic>,
) -> Result<(), String> {
    let mut reported_ids = std::collections::BTreeSet::new();
    scan_functional_violations(scan, &mut reported_ids, diagnostics)?;
    scan_grounding_conflicts(scan, &reported_ids, diagnostics)?;
    Ok(())
}

fn parse_failure_report(
    file: &str,
    options: &Options,
    diagnostics: Vec<super::parser::Diagnostic>,
) -> Report {
    Report {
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
struct Scan<'a> {
    view: &'a mneme_memory::View,
    compiled: &'a super::compiler::CompiledProgram,
    layer: mneme_memory::QueryLayer,
    strict: StrictMode,
    file: &'a str,
}

struct OverlaySnapshot {
    snapshot: mneme_store::Snapshot,
    sequences: std::collections::BTreeMap<mneme_core::WorkspaceRevisionId, u64>,
}

/// Merge compiled overlay envelopes over the read-only base snapshot.
///
/// When `is_projection_required` is set, also shape the projection-visible
/// slice used for Datalog so belief diagnostics cannot resolve references
/// outside the checked scope.
fn build_overlay_views(
    compiled: &mut super::compiler::CompiledProgram,
    base: ReadonlyBase,
    source: SourceText<'_>,
    is_projection_required: bool,
) -> (mneme_memory::View, Option<mneme_memory::View>, u64) {
    let (base_snapshot, base_root, base_history, mut base_sequences, base_suppressions) = base;
    let (overlay, assertion_count) = overlay_snapshot_and_count(base_snapshot, compiled, source);
    base_sequences.extend(overlay.sequences);
    let access = mneme_memory::Access::Operator;
    let projected = is_projection_required
        .then(|| {
            mneme_datalog::narrow_overlay_snapshot(&overlay.snapshot, &compiled.scope, &access).map(
                |snapshot| {
                    // The history filter below binary-searches in record-id order.
                    debug_assert!(
                        snapshot
                            .records
                            .windows(2)
                            .all(|pair| pair[0].record_id < pair[1].record_id),
                        "projected records must stay ordered by record id"
                    );
                    let history = base_history
                        .iter()
                        .filter(|((id, _), _)| {
                            // The overlay is assembled in record-id order above.
                            snapshot
                                .records
                                .binary_search_by_key(id, |record| record.record_id)
                                .is_ok()
                        })
                        .map(|(key, record)| (*key, record.clone()))
                        .collect();
                    mneme_memory::View::with_retention(
                        snapshot,
                        base_root.as_path(),
                        history,
                        base_sequences.clone(),
                        base_suppressions.clone(),
                    )
                    .with_access(access.clone())
                },
            )
        })
        .flatten();
    debug_assert!(
        base_sequences.contains_key(&overlay.snapshot.revision),
        "the overlay revision must carry a sequence"
    );
    let view = mneme_memory::View::with_retention(
        overlay.snapshot,
        base_root,
        base_history,
        base_sequences,
        base_suppressions,
    )
    .with_access(access);
    (view, projected, assertion_count)
}

fn overlay_snapshot_and_count(
    base: mneme_store::Snapshot,
    compiled: &mut super::compiler::CompiledProgram,
    source: SourceText<'_>,
) -> (OverlaySnapshot, u64) {
    let (base, records) = BaseSnapshotFields::from_snapshot(base);
    let (merged_records, assertion_count) =
        merge_overlay_records(records, std::mem::take(&mut compiled.overlay_envelopes));
    let (revision, sequence, text_digest) = overlay_identity(&base, source);
    let mut sequences = std::mem::take(&mut compiled.overlay_revision_sequences);
    sequences.insert(revision, sequence);
    let snapshot = overlay_snapshot_record(
        base,
        revision,
        sequence,
        text_digest,
        merged_records.into_values().collect(),
    );
    debug_assert!(
        snapshot
            .records
            .windows(2)
            .all(|pair| pair[0].record_id < pair[1].record_id),
        "merged overlay records must stay ordered by record id"
    );
    debug_assert_eq!(sequences.get(&revision), Some(&sequence));
    (
        OverlaySnapshot {
            snapshot,
            sequences,
        },
        assertion_count,
    )
}

fn overlay_identity(
    base: &BaseSnapshotFields,
    source: SourceText<'_>,
) -> (
    mneme_core::WorkspaceRevisionId,
    u64,
    mneme_core::ContentDigest,
) {
    let digest = mneme_core::ContentDigest::of_source_bytes(source.text.as_bytes());
    (
        overlay_revision(digest),
        base.sequence.saturating_add(1),
        digest,
    )
}

struct BaseSnapshotFields {
    revision: mneme_core::WorkspaceRevisionId,
    sequence: u64,
    eligibility_generation: u64,
    index: mneme_core::SnapshotIndex,
}

impl BaseSnapshotFields {
    fn from_snapshot(base: mneme_store::Snapshot) -> (Self, Vec<mneme_core::RecordEnvelope>) {
        (
            Self {
                revision: base.revision,
                sequence: base.sequence,
                eligibility_generation: base.eligibility_generation,
                index: base.index,
            },
            base.records,
        )
    }
}

fn merge_overlay_records(
    base_records: Vec<mneme_core::RecordEnvelope>,
    overlays: Vec<mneme_core::RecordEnvelope>,
) -> (
    std::collections::BTreeMap<mneme_core::RecordId, mneme_core::RecordEnvelope>,
    u64,
) {
    let mut merged: std::collections::BTreeMap<_, _> = base_records
        .into_iter()
        .map(|record| (record.record_id, record))
        .collect();
    let mut assertion_count = 0_u64;
    for envelope in overlays {
        if envelope.kind == mneme_core::RecordKind::Assertion {
            assertion_count = assertion_count.saturating_add(1);
        }
        merged.insert(envelope.record_id, envelope);
    }
    (merged, assertion_count)
}

fn overlay_revision(digest: mneme_core::ContentDigest) -> mneme_core::WorkspaceRevisionId {
    let mut bytes = [0_u8; 16];
    bytes.copy_from_slice(&digest.as_bytes()[..16]);
    mneme_core::WorkspaceRevisionId::from_bytes(bytes)
}

fn overlay_snapshot_record(
    base: BaseSnapshotFields,
    revision: mneme_core::WorkspaceRevisionId,
    sequence: u64,
    digest: mneme_core::ContentDigest,
    records: Vec<mneme_core::RecordEnvelope>,
) -> mneme_store::Snapshot {
    mneme_store::Snapshot {
        revision,
        sequence,
        parent: Some(base.revision),
        manifest_digest: digest,
        eligibility_generation: base.eligibility_generation,
        index: base.index,
        records,
    }
}

/// Functional-predicate overlaps across half-open `ValidTime`.
fn scan_functional_violations(
    scan: &Scan<'_>,
    reported_ids: &mut std::collections::BTreeSet<mneme_core::RecordId>,
    diagnostics: &mut Vec<super::parser::Diagnostic>,
) -> Result<(), String> {
    let violations = scan
        .view
        .functional_violations(&scan.compiled.scope, scan.layer)
        .map_err(|err| format!("functional check failed: {err}"))?;
    for violation in violations {
        reported_ids.insert(violation.left);
        reported_ids.insert(violation.right);
        diagnostics.push(functional_violation_diagnostic(scan, &violation));
    }
    Ok(())
}

fn functional_violation_diagnostic(
    scan: &Scan<'_>,
    violation: &mneme_memory::FunctionalViolation,
) -> super::parser::Diagnostic {
    let loc = first_record_loc(scan, [violation.right, violation.left]);
    let mut diagnostic = super::parser::Diagnostic::syntax(
        &loc,
        "functional-violation",
        format!(
            "functional predicate `{}` has conflicting active values over overlapping valid time",
            violation.predicate
        ),
    );
    diagnostic.conflicting_ids = vec![violation.left.to_hex(), violation.right.to_hex()];
    diagnostic.minimal_antichains =
        collect_antichains(scan.view, &[violation.left, violation.right]);
    diagnostic
}

fn first_record_loc(scan: &Scan<'_>, ids: [mneme_core::RecordId; 2]) -> super::parser::SourceLoc {
    ids.iter()
        .find_map(|id| scan.compiled.record_locs.get(id).cloned())
        .unwrap_or_else(|| default_loc(scan.file))
}

fn record_loc(scan: &Scan<'_>, record_id: mneme_core::RecordId) -> super::parser::SourceLoc {
    scan.compiled
        .record_locs
        .get(&record_id)
        .cloned()
        .unwrap_or_else(|| default_loc(scan.file))
}

/// Unresolved Accepted conflicts and strict UNDEC grounding violations.
fn scan_grounding_conflicts(
    scan: &Scan<'_>,
    reported_ids: &std::collections::BTreeSet<mneme_core::RecordId>,
    diagnostics: &mut Vec<super::parser::Diagnostic>,
) -> Result<(), String> {
    let assertions = scan
        .view
        .assertions()
        .map_err(|err| format!("assertion scan failed: {err}"))?;
    for assertion in &assertions {
        scan_assertion_grounding(scan, assertion, reported_ids, diagnostics);
    }
    Ok(())
}

fn grounding_candidate(
    scan: &Scan<'_>,
    reported_ids: &std::collections::BTreeSet<mneme_core::RecordId>,
    assertion: &mneme_memory::AssertionView,
) -> bool {
    if assertion.record.scope != scan.compiled.scope
        || assertion.predicate == mneme_memory::PREDICATE_TRAIT_PREDICATE
        || reported_ids.contains(&assertion.record.record_id)
    {
        return false;
    }
    layer_includes(scan, assertion)
}

fn layer_includes(scan: &Scan<'_>, assertion: &mneme_memory::AssertionView) -> bool {
    match scan.layer {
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
    }
}

fn scan_assertion_grounding(
    scan: &Scan<'_>,
    assertion: &mneme_memory::AssertionView,
    reported_ids: &std::collections::BTreeSet<mneme_core::RecordId>,
    diagnostics: &mut Vec<super::parser::Diagnostic>,
) {
    if !grounding_candidate(scan, reported_ids, assertion) {
        return;
    }
    let Ok(verdict) = scan.view.argumentation_verdict(assertion.record.record_id) else {
        return;
    };
    if !matches!(verdict.status, mneme_memory::ArgumentationStatus::Undec) {
        return;
    }
    let is_accepted = matches!(assertion.lifecycle, mneme_core::Lifecycle::Accepted);
    if is_accepted || matches!(scan.strict, StrictMode::Strict) {
        emit_undec_conflict(scan, assertion, &verdict, is_accepted, diagnostics);
    }
}

fn emit_undec_conflict(
    scan: &Scan<'_>,
    assertion: &mneme_memory::AssertionView,
    verdict: &mneme_memory::ArgumentationVerdict,
    is_accepted: bool,
    diagnostics: &mut Vec<super::parser::Diagnostic>,
) {
    diagnostics.push(undec_conflict_diagnostic(
        scan,
        assertion,
        verdict,
        is_accepted,
    ));
}

fn undec_conflict_diagnostic(
    scan: &Scan<'_>,
    assertion: &mneme_memory::AssertionView,
    verdict: &mneme_memory::ArgumentationVerdict,
    is_accepted: bool,
) -> super::parser::Diagnostic {
    let loc = record_loc(scan, assertion.record.record_id);
    let mut diagnostic = super::parser::Diagnostic::syntax(
        &loc,
        undec_code(is_accepted),
        format!(
            "unresolved UNDEC grounding conflict on predicate `{}`",
            assertion.predicate
        ),
    );
    diagnostic.conflicting_ids = conflicting_ids(assertion.record.record_id, &verdict.defeats);
    diagnostic.minimal_antichains = collect_antichains(scan.view, &[assertion.record.record_id]);
    diagnostic
}

fn undec_code(is_accepted: bool) -> &'static str {
    if is_accepted {
        "accepted-conflict"
    } else {
        "strict-undec-violation"
    }
}

fn conflicting_ids(
    primary: mneme_core::RecordId,
    defeats: &[mneme_memory::DefeatReason],
) -> Vec<String> {
    let mut conflicting_ids = vec![primary.to_hex()];
    for reason in defeats {
        let attacker_hex = reason.attacker.to_hex();
        if !conflicting_ids.contains(&attacker_hex) {
            conflicting_ids.push(attacker_hex);
        }
    }
    conflicting_ids
}

struct EgraphEvaluation {
    rule_count: usize,
    eclasses: Option<EClassSummary>,
    extractions: Vec<ExtractionReport>,
}

impl EgraphEvaluation {
    fn empty(rule_count: usize) -> Self {
        Self {
            rule_count,
            eclasses: None,
            extractions: Vec::new(),
        }
    }

    fn from_table(
        rule_count: usize,
        table: &mneme_datalog::EClassTable,
        compiled: &super::compiler::CompiledProgram,
        diagnostics: &mut Vec<super::parser::Diagnostic>,
    ) -> Self {
        Self {
            rule_count,
            eclasses: Some(summarize_eclasses(table)),
            extractions: extract_terms(table, compiled, diagnostics),
        }
    }
}

fn has_egraph_work(
    bundle: &mneme_datalog::RuleBundle,
    compiled: &super::compiler::CompiledProgram,
) -> bool {
    bundle
        .rules
        .iter()
        .any(|rule| !rule.actions.is_empty() || rule.lattice_merge.is_some())
        || !compiled.extractions.is_empty()
}

fn evaluate_egraph(
    compiled: &super::compiler::CompiledProgram,
    rules: RuleEvaluation,
    view: &mneme_memory::View,
    diagnostics: &mut Vec<super::parser::Diagnostic>,
) -> EgraphEvaluation {
    let rule_count = rules.count;
    let Some(bundle) = rules.bundle else {
        return EgraphEvaluation::empty(rule_count);
    };
    if !has_egraph_work(&bundle, compiled) {
        debug_assert!(
            compiled.extractions.is_empty(),
            "the no-work e-graph path must not drop extraction requests"
        );
        return EgraphEvaluation::empty(rule_count);
    }
    if !diagnostics.is_empty() {
        return EgraphEvaluation::empty(rule_count);
    }
    match build_evaluated_egraph(compiled, bundle, view) {
        Ok(table) => {
            let evaluation =
                EgraphEvaluation::from_table(rule_count, &table, compiled, diagnostics);
            debug_assert!(evaluation.extractions.len() <= compiled.extractions.len());
            evaluation
        }
        Err(err) => {
            push_egraph_diagnostic(
                diagnostics,
                "egraph-eval-error",
                format!("e-graph evaluation failed: {err}"),
            );
            EgraphEvaluation::empty(rule_count)
        }
    }
}

fn push_egraph_diagnostic(
    diagnostics: &mut Vec<super::parser::Diagnostic>,
    code: &str,
    message: String,
) {
    diagnostics.push(super::parser::Diagnostic::syntax(
        &default_loc("dsl-egraph"),
        code,
        message,
    ));
}

fn build_evaluated_egraph(
    compiled: &super::compiler::CompiledProgram,
    bundle: mneme_datalog::RuleBundle,
    view: &mneme_memory::View,
) -> Result<mneme_datalog::EClassTable, mneme_datalog::Error> {
    mneme_datalog::build_overlay_eclasses(
        view,
        mneme_datalog::BuildRequest {
            actor: "mneme-check".to_owned(),
            scope: compiled.scope.clone(),
            revision: view.revision(),
            bundle,
            limits: mneme_datalog::Limits {
                max_work: 100_000,
                max_time_ms: 2_000,
                max_result_rows: 1_000,
                max_supports_per_fact: 8,
                max_recursion_depth: 32,
            },
            publish: false,
            incomplete_extents: std::collections::BTreeSet::new(),
            cancellation: None,
            access: view.access().clone(),
            at: None,
        },
    )
}

fn summarize_eclasses(table: &mneme_datalog::EClassTable) -> EClassSummary {
    EClassSummary {
        accepted_unions: table.accepted_unions(),
        proposed_unions: table.proposed_unions(),
        rebuild_rounds: table.rebuild_rounds(),
        enode_count: table.enode_count(),
        accepted_classes: table.accepted_classes().len() as u64,
        proposed_classes: table.proposed_classes().len() as u64,
    }
}

fn extract_terms(
    table: &mneme_datalog::EClassTable,
    compiled: &super::compiler::CompiledProgram,
    diagnostics: &mut Vec<super::parser::Diagnostic>,
) -> Vec<ExtractionReport> {
    if compiled.extractions.is_empty() {
        return Vec::new();
    }
    let mut extractions = Vec::with_capacity(compiled.extractions.len());
    for req in &compiled.extractions {
        if let Some(report) = extract_one(table, req, &compiled.scope, diagnostics) {
            extractions.push(report);
        }
    }
    extractions
}

fn extract_one(
    table: &mneme_datalog::EClassTable,
    req: &super::compiler::ExtractRequest,
    scope: &mneme_core::ScopeId,
    diagnostics: &mut Vec<super::parser::Diagnostic>,
) -> Option<ExtractionReport> {
    let target_call = req.target.display_call();
    if super::parser::extract_target_variable(&req.target).is_some() {
        diagnostics.push(super::parser::Diagnostic::syntax(
            &req.loc,
            "invalid-extract-target",
            format!("extract target `{target_call}` must be ground (no unbound variables)"),
        ));
        return None;
    }
    let target = resolve_extract_names(&req.target, table, scope);
    let extracted = extract_costed(table, req, &target);
    Some(extraction_report(
        target_call,
        req.stratum,
        extracted.as_ref(),
    ))
}

fn extract_costed(
    table: &mneme_datalog::EClassTable,
    req: &super::compiler::ExtractRequest,
    target: &mneme_datalog::TermExpr,
) -> Option<mneme_datalog::ExtractedTerm> {
    if req.weights.is_empty() {
        table.extract_expr(target, req.stratum, &mneme_datalog::AstSizeCost)
    } else {
        let cost = mneme_datalog::WeightedCost {
            constructor_weights: req.weights.clone(),
            default_node_weight: 1,
            leaf_weight: 1,
        };
        table.extract_expr(target, req.stratum, &cost)
    }
}

/// A parent owns only the rewritten arguments of its constructor.
struct NameResolveFrame<'a> {
    constructor: &'a str,
    pending: std::slice::Iter<'a, mneme_datalog::TermExpr>,
    arity: usize,
    resolved: Vec<mneme_datalog::TermExpr>,
}

impl<'a> NameResolveFrame<'a> {
    fn new(constructor: &'a str, args: &'a [mneme_datalog::TermExpr]) -> Self {
        Self {
            constructor,
            pending: args.iter(),
            arity: args.len(),
            resolved: Vec::with_capacity(args.len()),
        }
    }

    fn assemble(&mut self) -> mneme_datalog::TermExpr {
        debug_assert_eq!(self.pending.len(), 0);
        debug_assert_eq!(self.resolved.len(), self.arity);
        mneme_datalog::TermExpr::apply(
            self.constructor.to_owned(),
            std::mem::take(&mut self.resolved),
        )
    }
}

fn resolve_extract_names(
    expr: &mneme_datalog::TermExpr,
    table: &mneme_datalog::EClassTable,
    scope: &mneme_core::ScopeId,
) -> mneme_datalog::TermExpr {
    let mut target = expr;
    let mut parents = Vec::new();
    loop {
        let mut resolved = match target {
            mneme_datalog::TermExpr::Leaf(mneme_datalog::Term::Constant(val)) => {
                resolve_extract_constant(val, table, scope)
            }
            mneme_datalog::TermExpr::Leaf(mneme_datalog::Term::Variable(_)) => target.clone(),
            mneme_datalog::TermExpr::Apply { constructor, args } => {
                let mut frame = NameResolveFrame::new(constructor, args);
                if let Some(first) = frame.pending.next() {
                    debug_assert_eq!(frame.pending.len().saturating_add(1), frame.arity);
                    parents.reserve(1);
                    parents.push(frame);
                    target = first;
                    continue;
                }
                target.clone()
            }
        };
        loop {
            let Some(parent) = parents.last_mut() else {
                return resolved;
            };
            parent.resolved.push(resolved);
            debug_assert_eq!(
                parent.resolved.len().saturating_add(parent.pending.len()),
                parent.arity
            );
            if let Some(sibling) = parent.pending.next() {
                target = sibling;
                break;
            }
            debug_assert_eq!(parent.resolved.len(), parent.arity);
            resolved = parent.assemble();
            drop(parents.pop());
        }
    }
}

fn resolve_extract_constant(
    val: &mneme_core::Value,
    table: &mneme_datalog::EClassTable,
    scope: &mneme_core::ScopeId,
) -> mneme_datalog::TermExpr {
    if let Some(sym) = val.as_symbol()
        && !table.contains_value(val)
    {
        let key = format!("{scope}:{}", sym.as_str());
        let id = super::compiler::deterministic_record_id(
            "dsl-entity",
            super::compiler::DomainKey(&key),
        )
        .to_value();
        if table.contains_value(&id) {
            return mneme_datalog::TermExpr::constant(id);
        }
    }
    mneme_datalog::TermExpr::constant(val.clone())
}

fn extraction_report(
    target: String,
    stratum: mneme_datalog::EpistemicStatus,
    extracted: Option<&mneme_datalog::ExtractedTerm>,
) -> ExtractionReport {
    ExtractionReport {
        target,
        stratum: stratum.name().to_owned(),
        extracted_sexp: extracted.map(mneme_datalog::ExtractedTerm::display_sexp),
        extracted_call: extracted.map(mneme_datalog::ExtractedTerm::display_call),
        cost: extracted.map(|term| term.cost),
        status: extracted.map(|term| term.status.name().to_owned()),
    }
}

/// Commit a compiled DSL batch into a workspace, staging base proposals first
/// and then applying each `(Decision, promoted Assertion revision)` pair under
/// its decision actor so lifecycle transition policies hold.
pub fn commit_compiled_batch(
    workspace: &mut mneme_store::Workspace,
    batch: &mneme_memory::Batch,
) -> Result<(), String> {
    let (base_records, promotions) = split_promotions(batch);
    commit_base_records(workspace, batch, base_records)?;
    for (index, group) in promotions.into_iter().enumerate() {
        commit_promotion_group(workspace, batch, index, group)?;
    }
    Ok(())
}

fn split_promotions(
    batch: &mneme_memory::Batch,
) -> (
    Vec<mneme_store::RecordDraft>,
    Vec<Vec<mneme_store::RecordDraft>>,
) {
    let mut base_records = Vec::with_capacity(batch.records.len());
    let mut promotions: Vec<Vec<mneme_store::RecordDraft>> =
        Vec::with_capacity(batch.records.len());
    let mut idx = 0_usize;
    while idx < batch.records.len() {
        let record = &batch.records[idx];
        if record.kind == mneme_core::RecordKind::Decision {
            let mut group = vec![record.clone()];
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
            base_records.push(record.clone());
            idx = idx.saturating_add(1);
        }
    }
    debug_assert_eq!(idx, batch.records.len());
    debug_assert_eq!(
        base_records
            .len()
            .saturating_add(promotions.iter().map(Vec::len).sum::<usize>()),
        batch.records.len(),
    );
    (base_records, promotions)
}

fn commit_base_records(
    workspace: &mut mneme_store::Workspace,
    batch: &mneme_memory::Batch,
    records: Vec<mneme_store::RecordDraft>,
) -> Result<(), String> {
    let mut engine = mneme_memory::Engine::new(workspace, mneme_memory::Access::Operator);
    engine
        .commit(mneme_memory::Batch {
            actor: batch.actor.clone(),
            scope: batch.scope.clone(),
            idempotency_key: format!("{}:base", batch.idempotency_key),
            records,
            source_blobs: batch.source_blobs.clone(),
            publications: Vec::new(),
        })
        .map_err(|err| err.to_string())?;
    Ok(())
}

fn current_workspace_revision(
    workspace: &mneme_store::Workspace,
) -> Result<mneme_core::WorkspaceRevisionId, String> {
    workspace.current_revision().map_err(|err| err.to_string())
}

fn promotion_actor(group: &[mneme_store::RecordDraft], batch: &mneme_memory::Batch) -> String {
    group
        .first()
        .and_then(|decision| decision.payload.get("actor"))
        .and_then(|value| value.as_string())
        .map(ToOwned::to_owned)
        .unwrap_or_else(|| batch.actor.clone())
}

fn commit_promotion_group(
    workspace: &mut mneme_store::Workspace,
    batch: &mneme_memory::Batch,
    index: usize,
    mut group: Vec<mneme_store::RecordDraft>,
) -> Result<(), String> {
    let current_base = current_workspace_revision(workspace)?;
    set_promotion_input_revision(&mut group, current_base);
    let decision_actor = promotion_actor(&group, batch);
    let mut engine = mneme_memory::Engine::new(workspace, mneme_memory::Access::Operator);
    engine
        .commit(mneme_memory::Batch {
            actor: decision_actor,
            scope: batch.scope.clone(),
            idempotency_key: format!("{}:promo:{index}", batch.idempotency_key),
            records: group,
            source_blobs: Vec::new(),
            publications: Vec::new(),
        })
        .map_err(|err| err.to_string())?;
    Ok(())
}

fn set_promotion_input_revision(
    group: &mut [mneme_store::RecordDraft],
    revision: mneme_core::WorkspaceRevisionId,
) {
    if let Some(decision) = group.first_mut() {
        decision
            .payload
            .insert("input-revision", revision.to_value());
    }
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
    match vault {
        Some(vault_root) => open_vault_base(vault_root),
        None => Ok(empty_readonly_base()),
    }
}

fn empty_readonly_base() -> ReadonlyBase {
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
    (
        snapshot,
        std::path::PathBuf::new(),
        std::collections::BTreeMap::new(),
        std::collections::BTreeMap::from([(genesis, 0)]),
        Vec::new(),
    )
}

fn open_vault_base(vault_root: &std::path::Path) -> Result<ReadonlyBase, String> {
    let workspace = open_readonly_workspace(vault_root)?;
    read_vault_base(&workspace)
}

fn open_readonly_workspace(vault_root: &std::path::Path) -> Result<mneme_store::Workspace, String> {
    mneme_store::Workspace::open_read_only(
        vault_root,
        mneme_store::WorkspaceConfig {
            clock: Box::new(mneme_store::FixedClock::new(
                mneme_core::Timestamp::from_nanos(0),
            )),
            faults: Box::new(mneme_store::NoFaults),
        },
    )
    .map_err(|err| format!("failed to open vault read-only: {err}"))
}

fn read_vault_base(workspace: &mneme_store::Workspace) -> Result<ReadonlyBase, String> {
    let revision = workspace
        .current_revision()
        .map_err(|err| format!("failed to read vault revision: {err}"))?;
    let snapshot = workspace
        .snapshot_at(revision, None)
        .map_err(|err| format!("failed to read vault snapshot: {err}"))?;
    let context = mneme_memory::view_context(workspace, &snapshot)
        .map_err(|err| format!("failed to load vault view context: {err}"))?;
    let suppressions = workspace
        .active_suppressions()
        .map_err(|err| format!("failed to load vault suppressions: {err}"))?;
    Ok(vault_base_parts(workspace, snapshot, context, suppressions))
}

fn vault_base_parts(
    workspace: &mneme_store::Workspace,
    snapshot: mneme_store::Snapshot,
    context: mneme_memory::ViewContext,
    suppressions: Vec<mneme_store::RetentionSuppression>,
) -> ReadonlyBase {
    (
        snapshot,
        workspace.root().to_path_buf(),
        context.history,
        context.revision_sequences,
        suppressions,
    )
}

fn collect_antichains(view: &mneme_memory::View, ids: &[mneme_core::RecordId]) -> Vec<Vec<String>> {
    let (absorbed, _) = mneme_memory::absorb_support_sets(
        support_sets(view, ids),
        mneme_memory::MAX_ANTICHAIN_SETS,
    );
    absorbed
        .into_iter()
        .map(|set| set.into_iter().map(|id| id.to_hex()).collect())
        .collect()
}

fn support_sets(
    view: &mneme_memory::View,
    ids: &[mneme_core::RecordId],
) -> Vec<std::collections::BTreeSet<mneme_core::RecordId>> {
    let mut raw_sets = Vec::with_capacity(ids.len());
    for id in ids {
        if let Ok(explanation) = view.explain(
            *id,
            mneme_memory::Policy {
                max_explanation_nodes: 64,
                max_excerpt_bytes: 4096,
            },
        ) {
            raw_sets.extend(explanation.minimal_supports);
        }
    }
    raw_sets
}

fn default_loc(file: &str) -> super::parser::SourceLoc {
    super::parser::SourceLoc {
        file: file.to_owned(),
        line: 1,
        col: 1,
    }
}
