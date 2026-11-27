//! Zero-write ephemeral overlay evaluator for `mneme check` and `mneme_check_dsl`.
//!
//! Opens `--vault` strictly via `mneme_store::Workspace::open_read_only` and
//! evaluates `.mneme` / `[mneme]` blocks in memory without touching disk state.

use std::collections::{BTreeMap, BTreeSet};

use super::compiler::{CompileOptions, RatificationMode, compile};
use super::parser::{DslDiagnostic, SourceFormat, SourceLoc, parse_source};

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
    pub ratification: RatificationMode,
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
    pub diagnostics: Vec<DslDiagnostic>,
}

/// Evaluate a DSL file on disk (`.mneme` or `.adoc`) without mutating any vault.
pub fn check_path(path: &std::path::Path, options: &CheckOptions) -> Result<CheckReport, String> {
    let text = std::fs::read_to_string(path)
        .map_err(|err| format!("failed to read `{}`: {err}", path.display()))?;
    let format = SourceFormat::from_path(path);
    check_text(&path.display().to_string(), &text, format, options)
}

/// Evaluate DSL source text in memory against an optional read-only vault.
pub fn check_text(
    file: &str,
    text: &str,
    format: SourceFormat,
    options: &CheckOptions,
) -> Result<CheckReport, String> {
    let statements = match parse_source(file, text, format) {
        Ok(stmts) => stmts,
        Err(diagnostics) => {
            return Ok(CheckReport {
                consistent: false,
                file: file.to_owned(),
                scope: "workspace:default".to_owned(),
                layer: options.layer.name().to_owned(),
                statements: 0,
                assertions: 0,
                inertial_fluents: 0,
                rules: 0,
                diagnostics,
            });
        }
    };

    let (base_snapshot, base_root, base_history, mut base_sequences, base_suppressions) =
        load_base_readonly(options.vault.as_deref())?;

    let default_scope = mneme_core::ScopeId::new(mneme_core::ScopeClass::Workspace, "default")
        .map_err(|err| format!("failed to construct default scope: {err}"))?;
    let compile_opts = CompileOptions {
        file: file.to_owned(),
        source_bytes: text.as_bytes().to_vec(),
        actor: "mneme-check".to_owned(),
        default_scope,
        base_revision: base_snapshot.revision,
        base_sequence: base_snapshot.sequence,
        ratification: options.ratification,
    };
    let compiled = compile(&statements, &compile_opts);
    let mut diagnostics = compiled.diagnostics.clone();

    let mut merged_records: BTreeMap<mneme_core::RecordId, mneme_core::RecordEnvelope> =
        base_snapshot
            .records
            .into_iter()
            .map(|r| (r.record_id, r))
            .collect();
    for env in &compiled.overlay_envelopes {
        merged_records.insert(env.record_id, env.clone());
    }
    let records_vec: Vec<mneme_core::RecordEnvelope> = merged_records.into_values().collect();
    let overlay_seq = base_snapshot.sequence.saturating_add(1);
    let overlay_rev = mneme_core::WorkspaceRevisionId::from_bytes({
        let d = mneme_core::ContentDigest::of_source_bytes(text.as_bytes());
        let mut b = [0_u8; 16];
        b.copy_from_slice(&d.as_bytes()[..16]);
        b
    });
    base_sequences.extend(
        compiled
            .overlay_revision_sequences
            .iter()
            .map(|(k, v)| (*k, *v)),
    );
    base_sequences.insert(overlay_rev, overlay_seq);

    let overlay_snapshot = mneme_store::Snapshot {
        revision: overlay_rev,
        sequence: overlay_seq,
        parent: Some(base_snapshot.revision),
        manifest_digest: mneme_core::ContentDigest::of_source_bytes(text.as_bytes()),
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

    let mut reported_ids: BTreeSet<mneme_core::RecordId> = BTreeSet::new();

    // 1. Functional-predicate overlaps across half-open ValidTime.
    let violations = view
        .functional_violations(&compiled.scope, options.layer)
        .map_err(|err| format!("functional check failed: {err}"))?;
    for violation in violations {
        reported_ids.insert(violation.left);
        reported_ids.insert(violation.right);
        let loc = compiled
            .record_locs
            .get(&violation.right)
            .or_else(|| compiled.record_locs.get(&violation.left))
            .cloned()
            .unwrap_or_else(|| default_loc(file));
        let antichains = collect_antichains(&view, &[violation.left, violation.right]);
        diagnostics.push(DslDiagnostic {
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

    // 2. Unresolved Accepted conflicts and strict UNDEC grounding violations.
    let assertions = view
        .assertions()
        .map_err(|err| format!("assertion scan failed: {err}"))?;
    for assertion in &assertions {
        if assertion.record.scope != compiled.scope {
            continue;
        }
        if assertion.predicate == mneme_memory::PREDICATE_TRAIT_PREDICATE {
            continue;
        }
        if reported_ids.contains(&assertion.record.record_id) {
            continue;
        }
        let is_in_layer = match options.layer {
            mneme_memory::QueryLayer::Certain => {
                matches!(assertion.lifecycle, mneme_core::Lifecycle::Accepted)
                    && view.accepted_decision(assertion).unwrap_or(false)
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
        let Ok(verdict) = view.argumentation_verdict(assertion.record.record_id) else {
            continue;
        };
        if !matches!(verdict.status, mneme_memory::ArgumentationStatus::Undec) {
            continue;
        }
        let is_accepted = matches!(assertion.lifecycle, mneme_core::Lifecycle::Accepted);
        if is_accepted || matches!(options.strict, StrictMode::Strict) {
            let loc = compiled
                .record_locs
                .get(&assertion.record.record_id)
                .cloned()
                .unwrap_or_else(|| default_loc(file));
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
            let antichains = collect_antichains(&view, &[assertion.record.record_id]);
            diagnostics.push(DslDiagnostic {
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
    }

    let overlay_assertion_count = compiled
        .overlay_envelopes
        .iter()
        .filter(|env| env.kind == mneme_core::RecordKind::Assertion)
        .count();
    let rule_count = compiled
        .rule_bundle
        .as_ref()
        .map_or(0_usize, |bundle| bundle.rules.len());

    Ok(CheckReport {
        consistent: diagnostics.is_empty(),
        file: file.to_owned(),
        scope: compiled.scope.to_string(),
        layer: options.layer.name().to_owned(),
        statements: statements.len() as u64,
        assertions: overlay_assertion_count as u64,
        inertial_fluents: compiled.inertial_fluents.len() as u64,
        rules: rule_count as u64,
        diagnostics,
    })
}

type ReadonlyBase = (
    mneme_store::Snapshot,
    std::path::PathBuf,
    BTreeMap<(mneme_core::RecordId, mneme_core::RevisionId), mneme_core::RecordEnvelope>,
    BTreeMap<mneme_core::WorkspaceRevisionId, u64>,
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
            BTreeMap::new(),
            BTreeMap::from([(genesis, 0)]),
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
    let mut raw_sets = Vec::new();
    for id in ids {
        if let Ok(expl) = view.explain(*id, mneme_memory::Policy::default()) {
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

fn default_loc(file: &str) -> SourceLoc {
    SourceLoc {
        file: file.to_owned(),
        line: 1,
        col: 1,
    }
}
