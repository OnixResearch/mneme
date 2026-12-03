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
    let (mut compiled, view, assertion_count) = prepare_compiled(source, &statements, options)?;
    let counts = report_counts(statements.len(), assertion_count);
    run_evaluation(&mut compiled, &view, source, counts, options)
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

type PreparedProgram = (super::compiler::CompiledProgram, mneme_memory::View, u64);

fn prepare_compiled(
    source: SourceText<'_>,
    statements: &[super::parser::Statement],
    options: &Options,
) -> Result<PreparedProgram, String> {
    let base = load_base_readonly(options.vault.as_deref())?;
    let mut compiled = compile_program(source, statements, options, &base)?;
    let (view, assertion_count) = build_overlay_view(&mut compiled, base, source);
    Ok((compiled, view, assertion_count))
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
    view: &mneme_memory::View,
    source: SourceText<'_>,
    counts: ReportCounts,
    options: &Options,
) -> Result<Report, String> {
    let mut diagnostics = std::mem::take(&mut compiled.diagnostics);
    let rules = take_rule_bundle(compiled);
    let scan = Scan {
        view,
        compiled: &*compiled,
        layer: options.layer,
        strict: options.strict,
        file: source.file,
    };
    scan_all_conflicts(&scan, &mut diagnostics)?;
    let evaluation = evaluate_egraph(compiled, rules, &mut diagnostics)?;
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
fn build_overlay_view(
    compiled: &mut super::compiler::CompiledProgram,
    base: ReadonlyBase,
    source: SourceText<'_>,
) -> (mneme_memory::View, u64) {
    let (base_snapshot, base_root, base_history, mut base_sequences, base_suppressions) = base;
    let (overlay, assertion_count) = overlay_snapshot_and_count(base_snapshot, compiled, source);
    base_sequences.extend(overlay.sequences);
    let view = mneme_memory::View::with_retention(
        overlay.snapshot,
        base_root,
        base_history,
        base_sequences,
        base_suppressions,
    )
    .with_access(mneme_memory::Access::Operator);
    (view, assertion_count)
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

const EGRAPH_LIMITS: mneme_datalog::Limits = mneme_datalog::Limits {
    max_work: 100_000,
    max_time_ms: 2_000,
    max_result_rows: 1_000,
    max_supports_per_fact: 8,
    max_recursion_depth: 32,
};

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

    fn from_build(
        rule_count: usize,
        build: &mneme_datalog::Build,
        compiled: &super::compiler::CompiledProgram,
        diagnostics: &mut Vec<super::parser::Diagnostic>,
    ) -> Self {
        Self {
            rule_count,
            eclasses: Some(summarize_eclasses(build.eclasses())),
            extractions: extract_terms(build, compiled, diagnostics),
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
    diagnostics: &mut Vec<super::parser::Diagnostic>,
) -> Result<EgraphEvaluation, String> {
    let rule_count = rules.count;
    let Some(bundle) = rules.bundle else {
        return Ok(EgraphEvaluation::empty(rule_count));
    };
    if !has_egraph_work(&bundle, compiled) || !diagnostics.is_empty() {
        return Ok(EgraphEvaluation::empty(rule_count));
    }
    match evaluate_egraph_build(compiled, bundle, diagnostics) {
        Ok(Some(build)) => Ok(EgraphEvaluation::from_build(
            rule_count,
            &build,
            compiled,
            diagnostics,
        )),
        Ok(None) => Ok(EgraphEvaluation::empty(rule_count)),
        Err(err) => Err(err),
    }
}

fn ephemeral_workspace() -> Result<(tempfile::TempDir, mneme_store::Workspace), String> {
    let tmp = tempfile::tempdir()
        .map_err(|err| format!("failed to allocate ephemeral e-graph tempdir: {err}"))?;
    let workspace = mneme_store::Workspace::create(
        tmp.path(),
        mneme_store::WorkspaceConfig {
            clock: Box::new(mneme_store::FixedClock::new(
                mneme_core::Timestamp::from_nanos(1_000),
            )),
            faults: Box::new(mneme_store::NoFaults),
        },
    )
    .map_err(|err| format!("failed to initialize ephemeral e-graph workspace: {err}"))?;
    Ok((tmp, workspace))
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

fn evaluate_egraph_build(
    compiled: &super::compiler::CompiledProgram,
    bundle: mneme_datalog::RuleBundle,
    diagnostics: &mut Vec<super::parser::Diagnostic>,
) -> Result<Option<mneme_datalog::Build>, String> {
    let (_tmp, mut ephemeral) = ephemeral_workspace()?;
    if let Err(err) = commit_compiled_batch(&mut ephemeral, &compiled.batch) {
        push_egraph_diagnostic(
            diagnostics,
            "egraph-overlay-commit",
            format!("ephemeral e-graph overlay commit failed: {err}"),
        );
        return Ok(None);
    }
    build_evaluated_egraph(&mut ephemeral, compiled, bundle, diagnostics)
}

fn build_evaluated_egraph(
    workspace: &mut mneme_store::Workspace,
    compiled: &super::compiler::CompiledProgram,
    bundle: mneme_datalog::RuleBundle,
    diagnostics: &mut Vec<super::parser::Diagnostic>,
) -> Result<Option<mneme_datalog::Build>, String> {
    let revision = workspace
        .current_revision()
        .map_err(|err| format!("failed to read ephemeral revision: {err}"))?;
    match build_egraph(workspace, compiled, revision, bundle) {
        Ok(build) => Ok(Some(build)),
        Err(err) => {
            push_egraph_diagnostic(
                diagnostics,
                "egraph-eval-error",
                format!("e-graph evaluation failed: {err}"),
            );
            Ok(None)
        }
    }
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
    build: &mneme_datalog::Build,
    compiled: &super::compiler::CompiledProgram,
    diagnostics: &mut Vec<super::parser::Diagnostic>,
) -> Vec<ExtractionReport> {
    if compiled.extractions.is_empty() {
        return Vec::new();
    }
    let table = build.eclasses();
    let enodes = table.enodes();
    let mut extractions = Vec::with_capacity(compiled.extractions.len());
    for req in &compiled.extractions {
        let resolve = extract_resolve(table, enodes.as_slice(), req, &compiled.scope);
        if let Some(report) = extract_one(build, &resolve, req, diagnostics) {
            extractions.push(report);
        }
    }
    extractions
}

fn extract_resolve<'a>(
    table: &'a mneme_datalog::EClassTable,
    enodes: &'a [mneme_datalog::StoredENode],
    req: &super::compiler::ExtractRequest,
    scope: &'a mneme_core::ScopeId,
) -> ExtractResolve<'a> {
    ExtractResolve {
        table,
        stratum: req.stratum,
        scope,
        enodes,
    }
}

fn extract_one(
    build: &mneme_datalog::Build,
    resolve: &ExtractResolve<'_>,
    req: &super::compiler::ExtractRequest,
    diagnostics: &mut Vec<super::parser::Diagnostic>,
) -> Option<ExtractionReport> {
    let target_call = req.target.display_call();
    let Some(target_val) = resolve_extract_target(&req.target, resolve) else {
        diagnostics.push(super::parser::Diagnostic::syntax(
            &req.loc,
            "invalid-extract-target",
            format!("extract target `{target_call}` must be ground (no unbound variables)"),
        ));
        return None;
    };
    let extracted = extract_costed(build, req, &target_val);
    Some(extraction_report(
        target_call,
        req.stratum,
        extracted.as_ref(),
    ))
}

fn extract_costed(
    build: &mneme_datalog::Build,
    req: &super::compiler::ExtractRequest,
    target: &mneme_core::Value,
) -> Option<mneme_datalog::ExtractedTerm> {
    if req.weights.is_empty() {
        build.extract_term(target, req.stratum, &mneme_datalog::AstSizeCost)
    } else {
        let cost = mneme_datalog::WeightedCost {
            constructor_weights: req.weights.clone(),
            default_node_weight: 1,
            leaf_weight: 1,
        };
        build.extract_term(target, req.stratum, &cost)
    }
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

/// One step of the explicit post-order walk over a ground `extract` term.
#[derive(Clone, Copy)]
enum TermResolveFrame<'a> {
    Visit(&'a mneme_datalog::TermExpr),
    Assemble {
        constructor: &'a str,
        arg_count: usize,
    },
}

fn resolve_extract_target(
    expr: &mneme_datalog::TermExpr,
    resolve: &ExtractResolve<'_>,
) -> Option<mneme_core::Value> {
    TermResolver::new(expr, resolve).resolve()
}

/// Explicit post-order worklist; the term's leaves bound the value stack.
struct TermResolver<'a, 'r, 's> {
    frames: Vec<TermResolveFrame<'a>>,
    resolved: Vec<mneme_core::Value>,
    resolve: &'r ExtractResolve<'s>,
}

impl<'a, 'r, 's> TermResolver<'a, 'r, 's> {
    fn new(expr: &'a mneme_datalog::TermExpr, resolve: &'r ExtractResolve<'s>) -> Self {
        Self {
            frames: Vec::from([TermResolveFrame::Visit(expr)]),
            resolved: Vec::new(),
            resolve,
        }
    }

    fn resolve(mut self) -> Option<mneme_core::Value> {
        while let Some(frame) = self.frames.pop() {
            self.step(frame)?;
        }
        let value = self.resolved.pop();
        value.filter(|_| self.resolved.is_empty())
    }

    fn step(&mut self, frame: TermResolveFrame<'a>) -> Option<()> {
        if let TermResolveFrame::Assemble {
            constructor,
            arg_count,
        } = frame
        {
            return self.assemble(constructor, arg_count);
        }
        let TermResolveFrame::Visit(term) = frame else {
            return Some(());
        };
        self.step_visit(term)
    }

    fn step_visit(&mut self, term: &'a mneme_datalog::TermExpr) -> Option<()> {
        match term {
            mneme_datalog::TermExpr::Leaf(mneme_datalog::Term::Variable(_)) => None,
            mneme_datalog::TermExpr::Leaf(mneme_datalog::Term::Constant(value)) => {
                self.resolved
                    .push(resolve_constant_target(value, self.resolve));
                Some(())
            }
            mneme_datalog::TermExpr::Apply { constructor, args } => {
                self.push_children(constructor, args);
                Some(())
            }
        }
    }

    fn push_children(&mut self, constructor: &'a str, args: &'a [mneme_datalog::TermExpr]) {
        self.frames.push(TermResolveFrame::Assemble {
            constructor,
            arg_count: args.len(),
        });
        self.frames
            .extend(args.iter().rev().map(TermResolveFrame::Visit));
    }

    fn assemble(&mut self, constructor: &str, arg_count: usize) -> Option<()> {
        let start = self.resolved.len().checked_sub(arg_count)?;
        let arguments: Vec<mneme_core::Value> = self
            .resolved
            .drain(start..)
            .map(|raw| self.resolve.canonical(&raw))
            .collect();
        self.resolved.push(assemble_extract_value(
            constructor,
            &arguments,
            self.resolve,
        ));
        Some(())
    }
}

fn assemble_extract_value(
    constructor: &str,
    resolved_args: &[mneme_core::Value],
    resolve: &ExtractResolve<'_>,
) -> mneme_core::Value {
    for stored in resolve.enodes {
        if enode_matches(stored, constructor, resolved_args, resolve) {
            return stored.eclass.clone();
        }
    }
    mneme_datalog::skolem_eclass_id(constructor, resolved_args)
}

type EClassMembers =
    std::collections::BTreeMap<mneme_core::Value, std::collections::BTreeSet<mneme_core::Value>>;

fn resolve_constant_target(
    val: &mneme_core::Value,
    resolve: &ExtractResolve<'_>,
) -> mneme_core::Value {
    let Some(sym) = val.as_symbol() else {
        return val.clone();
    };
    let proposed_classes = resolve.table.proposed_classes();
    if let Some(direct) = direct_symbol_value(val, resolve, &proposed_classes) {
        return direct;
    }
    let key = format!("{}:{}", resolve.scope, sym.as_str());
    let entity_val =
        super::compiler::deterministic_record_id("dsl-entity", super::compiler::DomainKey(&key))
            .to_value();
    if proposed_classes
        .values()
        .any(|members| members.contains(&entity_val))
    {
        entity_val
    } else {
        val.clone()
    }
}

fn direct_symbol_value(
    val: &mneme_core::Value,
    resolve: &ExtractResolve<'_>,
    proposed_classes: &EClassMembers,
) -> Option<mneme_core::Value> {
    let is_known_direct = proposed_classes
        .values()
        .any(|members| members.contains(val))
        || resolve
            .enodes
            .iter()
            .any(|enode| &enode.eclass == val || enode.node.args.contains(val));
    is_known_direct.then(|| val.clone())
}

fn enode_matches(
    stored: &mneme_datalog::StoredENode,
    constructor: &str,
    resolved_args: &[mneme_core::Value],
    resolve: &ExtractResolve<'_>,
) -> bool {
    stored_status_matches(stored, resolve.stratum)
        && stored.node.constructor.as_str() == constructor
        && stored.node.args.len() == resolved_args.len()
        && stored_arguments_match(stored, resolved_args, resolve)
}

fn stored_status_matches(
    stored: &mneme_datalog::StoredENode,
    stratum: mneme_datalog::EpistemicStatus,
) -> bool {
    stratum != mneme_datalog::EpistemicStatus::Accepted
        || stored.status == mneme_datalog::EpistemicStatus::Accepted
}

fn stored_arguments_match(
    stored: &mneme_datalog::StoredENode,
    resolved_args: &[mneme_core::Value],
    resolve: &ExtractResolve<'_>,
) -> bool {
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
