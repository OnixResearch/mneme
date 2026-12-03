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
                eclasses: None,
                extractions: Vec::new(),
            });
        }
    };

    let (base_snapshot, base_root, base_history, mut base_sequences, base_suppressions) =
        load_base_readonly(options.vault.as_deref())?;

    let default_scope = mneme_core::ScopeId::new(mneme_core::ScopeClass::Workspace, "default")
        .map_err(|err| format!("failed to construct default scope: {err}"))?;
    let compile_opts = super::compiler::CompileOptions {
        file: file.to_owned(),
        source_bytes: text.as_bytes().to_vec(),
        actor: "mneme-check".to_owned(),
        default_scope,
        base_revision: base_snapshot.revision,
        base_sequence: base_snapshot.sequence,
        ratification: options.ratification,
    };
    let compiled = super::compiler::compile(&statements, &compile_opts);
    let mut diagnostics = compiled.diagnostics.clone();

    let mut merged_records: std::collections::BTreeMap<
        mneme_core::RecordId,
        mneme_core::RecordEnvelope,
    > = base_snapshot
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

    let mut reported_ids: std::collections::BTreeSet<mneme_core::RecordId> =
        std::collections::BTreeSet::new();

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
    }

    let (eclasses, extractions) = evaluate_egraph(&compiled, &mut diagnostics)?;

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
        eclasses,
        extractions,
    })
}

fn evaluate_egraph(
    compiled: &super::compiler::CompiledProgram,
    diagnostics: &mut Vec<super::parser::DslDiagnostic>,
) -> Result<(Option<DslEClassSummary>, Vec<DslExtractionReport>), String> {
    let Some(bundle) = compiled.rule_bundle.as_ref() else {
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
    {
        if let Err(err) = commit_compiled_batch(&mut ephemeral, &compiled.batch) {
            diagnostics.push(super::parser::DslDiagnostic::syntax(
                &default_loc("dsl-egraph"),
                "egraph-overlay-commit",
                format!("ephemeral e-graph overlay commit failed: {err}"),
            ));
            return Ok((None, Vec::new()));
        }
    }
    let revision = ephemeral
        .current_revision()
        .map_err(|err| format!("failed to read ephemeral revision: {err}"))?;
    let mut service = mneme_datalog::Service::new(&mut ephemeral);
    let build = match service.build(mneme_datalog::BuildRequest {
        actor: "mneme-check".to_owned(),
        scope: compiled.scope.clone(),
        revision,
        bundle: bundle.clone(),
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
        access: mneme_memory::Access::Operator,
        at: None,
    }) {
        Ok(b) => b,
        Err(err) => {
            diagnostics.push(super::parser::DslDiagnostic::syntax(
                &default_loc("dsl-egraph"),
                "egraph-eval-error",
                format!("e-graph evaluation failed: {err}"),
            ));
            return Ok((None, Vec::new()));
        }
    };

    let table = build.eclasses();
    let summary = DslEClassSummary {
        accepted_unions: table.accepted_unions(),
        proposed_unions: table.proposed_unions(),
        rebuild_rounds: table.rebuild_rounds(),
        enode_count: table.enode_count(),
        accepted_classes: table.accepted_classes().len() as u64,
        proposed_classes: table.proposed_classes().len() as u64,
    };

    let mut extractions = Vec::with_capacity(compiled.extractions.len());
    for req in &compiled.extractions {
        let Some(target_val) =
            resolve_extract_target(&req.target, table, req.stratum, &compiled.scope)
        else {
            diagnostics.push(super::parser::DslDiagnostic::syntax(
                &req.loc,
                "invalid-extract-target",
                format!(
                    "extract target `{}` must be ground (no unbound variables)",
                    req.target.display_call()
                ),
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
            target: req.target.display_call(),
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

    Ok((Some(summary), extractions))
}

/// Commit a compiled DSL batch into a workspace, staging base proposals first
/// and then applying each `(Decision, promoted Assertion revision)` pair under
/// its decision actor so lifecycle transition policies hold.
pub fn commit_compiled_batch(
    workspace: &mut mneme_store::Workspace,
    batch: &mneme_memory::Batch,
) -> Result<(), String> {
    let mut base_records = Vec::with_capacity(batch.records.len());
    let mut promotions: Vec<Vec<mneme_store::RecordDraft>> =
        Vec::with_capacity(batch.records.len());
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

fn resolve_extract_target(
    expr: &mneme_datalog::TermExpr,
    table: &mneme_datalog::EClassTable,
    stratum: mneme_datalog::EpistemicStatus,
    scope: &mneme_core::ScopeId,
) -> Option<mneme_core::Value> {
    match expr {
        mneme_datalog::TermExpr::Leaf(mneme_datalog::Term::Variable(_)) => None,
        mneme_datalog::TermExpr::Leaf(mneme_datalog::Term::Constant(val)) => {
            if let Some(sym) = val.as_symbol() {
                let is_known_direct = table.proposed_classes().values().any(|m| m.contains(val))
                    || table
                        .enodes()
                        .iter()
                        .any(|e| &e.eclass == val || e.node.args.contains(val));
                if !is_known_direct {
                    let key = format!("{scope}:{}", sym.as_str());
                    let entity_val =
                        super::compiler::deterministic_record_id("dsl-entity", &key).to_value();
                    if table
                        .proposed_classes()
                        .values()
                        .any(|m| m.contains(&entity_val))
                    {
                        return Some(entity_val);
                    }
                }
            }
            Some(val.clone())
        }
        mneme_datalog::TermExpr::Apply { constructor, args } => {
            let mut resolved_args = Vec::with_capacity(args.len());
            for arg in args {
                let raw = resolve_extract_target(arg, table, stratum, scope)?;
                let canon = if stratum == mneme_datalog::EpistemicStatus::Accepted {
                    table.find_accepted(&raw).clone()
                } else {
                    table.find_proposed(&raw).clone()
                };
                resolved_args.push(canon);
            }
            for stored in table.enodes() {
                if stratum == mneme_datalog::EpistemicStatus::Accepted
                    && stored.status != mneme_datalog::EpistemicStatus::Accepted
                {
                    continue;
                }
                if stored.node.constructor != *constructor
                    || stored.node.args.len() != resolved_args.len()
                {
                    continue;
                }
                let is_args_match =
                    stored
                        .node
                        .args
                        .iter()
                        .zip(resolved_args.iter())
                        .all(|(a, b)| {
                            if stratum == mneme_datalog::EpistemicStatus::Accepted {
                                table.find_accepted(a) == b
                            } else {
                                table.find_proposed(a) == b
                            }
                        });
                if is_args_match {
                    return Some(stored.eclass.clone());
                }
            }
            Some(mneme_datalog::skolem_eclass_id(constructor, &resolved_args))
        }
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
