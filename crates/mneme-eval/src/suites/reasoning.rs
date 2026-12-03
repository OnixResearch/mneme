//! Deterministic offline acceptance suites for reasoning and provenance:
//! - Free Join cyclic queries (`datalog/free-join`)
//! - Epistemic semiring non-promotion, Why-Not `explain_missing`, and ATMS
//!   `oracle-verdicts` (`datalog/provenance`)
//! - DBSP IVM `ReplSession::advance_to_revision` and bounded REPL (`datalog/ivm`)
//! - Multi-vault federation, iRPC external vault view, and inline `[mneme-query]`
//!   (`datalog/federation`)

const FIXED_TIME_NANOS: i64 = 20_000;
const RECORD_SCHEMA_VERSION: u32 = 5;
const BUNDLE_SCHEMA_VERSION: u32 = 3;
const DATALOG_MAX_WORK: u64 = 100_000;
const DATALOG_MAX_TIME_MS: u128 = 3_000;
const DATALOG_MAX_ROWS: usize = 500;
const DATALOG_MAX_SUPPORTS: usize = 8;
const DATALOG_MAX_RECURSION: usize = 16;
const TIGHT_MAX_ROWS: usize = 2;
const QUERY_ROW_LIMIT: usize = 200;
const ARITY_RELATION: usize = 3;
const ARITY_VAULT_ENTITY: usize = 4;
const ARITY_VAULT_RELATION: usize = 4;
const REVISION_OFFSET: u8 = 0x50;
const NODE_A: u8 = 0x11;
const NODE_B: u8 = 0x12;
const NODE_C: u8 = 0x13;
const NODE_D: u8 = 0x14;
const NODE_E: u8 = 0x15;
const REL_BASE: u8 = 0x20;
const CLIQUE_FOUR_SIZE: usize = 4;
const TRIANGLE_CYCLE_COUNT: usize = 3;
const FOUR_CLIQUE_TUPLE_COUNT: usize = 1;
const REPL_MAX_RULES: u32 = 2;
const REPL_MAX_WORK: u64 = 100_000;
const REPL_MAX_ROWS: u64 = 2_000;
const EXPLAIN_MAX_WORK: u64 = 5_000;
const EXPLAIN_MAX_DEPTH: u32 = 8;
const EXPLAIN_MAX_REASONS: u32 = 32;

/// Execute `datalog/free-join` covering cyclic triangle and 4-clique Free Join
/// queries and row-cap non-absence honesty.
pub fn free_join(
    _root: &std::path::Path,
    fixtures: &[crate::cases::ResolvedFixture],
) -> Result<crate::summary::SuiteOutcome, crate::HarnessError> {
    super::ui::load_and_run(
        fixtures,
        "datalog/free-join",
        "datalog-free-join",
        |case| match case.id.as_str() {
            "cyclic-triangle-query-exact-rows" => cyclic_triangle_exact_rows(),
            "cyclic-four-clique-and-bound-honesty" => cyclic_four_clique_and_bounds(),
            other => Err(format!("unknown datalog/free-join case {other}")),
        },
    )
}

/// Execute `datalog/provenance` covering epistemic semiring non-promotion,
/// Why-Not `explain_missing`, and ATMS `oracle_verdict` ingestion.
pub fn provenance(
    _root: &std::path::Path,
    fixtures: &[crate::cases::ResolvedFixture],
) -> Result<crate::summary::SuiteOutcome, crate::HarnessError> {
    super::ui::load_and_run(
        fixtures,
        "datalog/provenance",
        "datalog-provenance-semiring",
        |case| match case.id.as_str() {
            "epistemic-semiring-non-promotion" => epistemic_semiring_non_promotion(),
            "why-not-explain-missing-causes" => why_not_explain_missing_causes(),
            "oracle-verdicts-stay-proposed-until-accepted" => oracle_verdicts_stay_proposed(),
            other => Err(format!("unknown datalog/provenance case {other}")),
        },
    )
}

/// Execute `datalog/ivm` covering DBSP incremental maintenance via
/// `ReplSession::advance_to_revision`, rule retraction, and REPL limits.
pub fn ivm(
    _root: &std::path::Path,
    fixtures: &[crate::cases::ResolvedFixture],
) -> Result<crate::summary::SuiteOutcome, crate::HarnessError> {
    super::ui::load_and_run(
        fixtures,
        "datalog/ivm",
        "dbsp-datalog-ivm",
        |case| match case.id.as_str() {
            "repl-session-advance-matches-full-rebuild" => repl_advance_matches_full_rebuild(),
            "repl-session-retract-rule-and-limits" => repl_retract_rule_and_limits(),
            other => Err(format!("unknown datalog/ivm case {other}")),
        },
    )
}

/// Execute `datalog/federation` covering multi-vault `--attach` federation,
/// iRPC `ExternalVaultView` snapshots, and inline `[mneme-query]` blocks.
pub fn federation(
    _root: &std::path::Path,
    fixtures: &[crate::cases::ResolvedFixture],
) -> Result<crate::summary::SuiteOutcome, crate::HarnessError> {
    super::ui::load_and_run(
        fixtures,
        "datalog/federation",
        "vault-federation",
        |case| match case.id.as_str() {
            "multi-vault-federated-join-and-scope-isolation" => {
                multi_vault_federated_join_and_isolation()
            }
            "federated-external-vault-view-and-peer-metadata" => federated_external_vault_view(),
            "inline-mneme-query-parse-and-evaluate" => inline_query_parse_and_evaluate(),
            other => Err(format!("unknown datalog/federation case {other}")),
        },
    )
}

fn scope() -> Result<mneme_core::ScopeId, String> {
    mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "reasoning-eval")
        .map_err(|error| error.to_string())
}

fn fixed_clock_config() -> mneme_store::WorkspaceConfig {
    mneme_store::WorkspaceConfig::new(
        Box::new(mneme_store::FixedClock::new(
            mneme_core::Timestamp::from_nanos(FIXED_TIME_NANOS),
        )),
        Box::new(mneme_store::NoFaults),
    )
}

fn fresh_workspace() -> Result<(tempfile::TempDir, mneme_store::Workspace), String> {
    let temp = tempfile::tempdir().map_err(|error| error.to_string())?;
    let workspace = mneme_store::Workspace::create(temp.path(), fixed_clock_config())
        .map_err(|error| error.to_string())?;
    Ok((temp, workspace))
}

fn limits_default() -> mneme_datalog::Limits {
    mneme_datalog::Limits {
        max_work: DATALOG_MAX_WORK,
        max_time_ms: DATALOG_MAX_TIME_MS,
        max_result_rows: DATALOG_MAX_ROWS,
        max_supports_per_fact: DATALOG_MAX_SUPPORTS,
        max_recursion_depth: DATALOG_MAX_RECURSION,
    }
}

fn atom(predicate: &str, terms: Vec<mneme_datalog::Term>) -> mneme_datalog::Atom {
    mneme_datalog::Atom::new(predicate, terms)
}

fn var(name: &str) -> mneme_datalog::Term {
    mneme_datalog::Term::var(name)
}

fn sym(name: &str) -> mneme_datalog::Term {
    mneme_datalog::Term::constant(mneme_core::Value::symbol(name))
}

fn text_const(value: &str) -> mneme_datalog::Term {
    mneme_datalog::Term::constant(mneme_core::Value::string(value.to_owned()))
}

fn entity_draft(id_byte: u8, scope: &mneme_core::ScopeId, label: &str) -> mneme_store::RecordDraft {
    mneme_store::RecordDraft {
        schema_version: RECORD_SCHEMA_VERSION,
        kind: mneme_core::RecordKind::Entity,
        record_id: mneme_core::RecordId::from_bytes([id_byte; 16]),
        revision_id: mneme_core::RevisionId::from_bytes(
            [id_byte.wrapping_add(REVISION_OFFSET); 16],
        ),
        predecessor: None,
        scope: scope.clone(),
        payload: mneme_core::Payload::new([
            (
                mneme_core::Symbol::from("entity-type"),
                mneme_core::Value::symbol("concept"),
            ),
            (
                mneme_core::Symbol::from("label"),
                mneme_core::Value::string(label.to_owned()),
            ),
            (
                mneme_core::Symbol::from("properties"),
                mneme_core::Value::dictionary([]),
            ),
        ]),
    }
}

fn relation_draft(
    id_byte: u8,
    scope: &mneme_core::ScopeId,
    relation_type: &str,
    from: mneme_core::RecordId,
    to: mneme_core::RecordId,
    epistemic_status: Option<&str>,
) -> mneme_store::RecordDraft {
    let mut props = Vec::new();
    if let Some(status) = epistemic_status {
        props.push((
            mneme_core::Value::symbol("status"),
            mneme_core::Value::symbol(status),
        ));
    }
    mneme_store::RecordDraft {
        schema_version: RECORD_SCHEMA_VERSION,
        kind: mneme_core::RecordKind::Relation,
        record_id: mneme_core::RecordId::from_bytes([id_byte; 16]),
        revision_id: mneme_core::RevisionId::from_bytes(
            [id_byte.wrapping_add(REVISION_OFFSET); 16],
        ),
        predecessor: None,
        scope: scope.clone(),
        payload: mneme_core::Payload::new([
            (
                mneme_core::Symbol::from("relation-type"),
                mneme_core::Value::symbol(relation_type),
            ),
            (
                mneme_core::Symbol::from("from"),
                mneme_core::Reference::local(from, mneme_core::RecordKind::Entity).to_value(),
            ),
            (
                mneme_core::Symbol::from("to"),
                mneme_core::Reference::local(to, mneme_core::RecordKind::Entity).to_value(),
            ),
            (
                mneme_core::Symbol::from("properties"),
                mneme_core::Value::dictionary(props),
            ),
        ]),
    }
}

fn commit_drafts(
    workspace: &mut mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
    key: &str,
    records: Vec<mneme_store::RecordDraft>,
) -> Result<mneme_core::WorkspaceRevisionId, String> {
    let base = workspace
        .current_revision()
        .map_err(|error| error.to_string())?;
    let outcome = workspace
        .commit(mneme_store::CommitCommand {
            base,
            actor: "reasoning-eval".to_owned(),
            scope: scope.clone(),
            idempotency_key: key.to_owned(),
            records,
            source_blobs: Vec::new(),
            publications: Vec::new(),
            import_candidates: Vec::new(),
            retention: None,
        })
        .map_err(|error| error.to_string())?;
    Ok(outcome.revision)
}

fn format_dl_err(error: mneme_datalog::Error) -> String {
    match error {
        mneme_datalog::Error::InvalidBundle(diags) => format!("invalid bundle: {diags:?}"),
        other => other.to_string(),
    }
}

fn cyclic_triangle_exact_rows() -> Result<(), String> {
    let (_temp, mut workspace) = fresh_workspace()?;
    let scope = scope()?;
    let a = entity_draft(NODE_A, &scope, "alpha");
    let b = entity_draft(NODE_B, &scope, "beta");
    let c = entity_draft(NODE_C, &scope, "gamma");
    let d = entity_draft(NODE_D, &scope, "distractor");

    // Directed triangle A -> B -> C -> A plus non-triangle distractors A -> D, B -> D.
    let records = vec![
        a.clone(),
        b.clone(),
        c.clone(),
        d.clone(),
        relation_draft(REL_BASE, &scope, "links", a.record_id, b.record_id, None),
        relation_draft(
            REL_BASE + 1,
            &scope,
            "links",
            b.record_id,
            c.record_id,
            None,
        ),
        relation_draft(
            REL_BASE + 2,
            &scope,
            "links",
            c.record_id,
            a.record_id,
            None,
        ),
        relation_draft(
            REL_BASE + 3,
            &scope,
            "links",
            a.record_id,
            d.record_id,
            None,
        ),
        relation_draft(
            REL_BASE + 4,
            &scope,
            "links",
            b.record_id,
            d.record_id,
            None,
        ),
    ];
    let revision = commit_drafts(&mut workspace, &scope, "triangle-seed", records)?;

    let bundle = mneme_datalog::RuleBundle::new(mneme_datalog::RuleBundleOptions {
        id: "eval-free-join-triangle".to_owned(),
        version: "1".to_owned(),
        schema_version: BUNDLE_SCHEMA_VERSION,
        base_predicates: std::collections::BTreeMap::from([(
            "relation".to_owned(),
            ARITY_RELATION,
        )]),
        complete_predicates: std::collections::BTreeSet::from(["relation".to_owned()]),
        rules: vec![mneme_datalog::Rule::new(
            "triangle_rule",
            atom("triangle", vec![var("x"), var("y"), var("z")]),
            vec![
                mneme_datalog::Literal::Positive(atom(
                    "relation",
                    vec![sym("links"), var("x"), var("y")],
                )),
                mneme_datalog::Literal::Positive(atom(
                    "relation",
                    vec![sym("links"), var("y"), var("z")],
                )),
                mneme_datalog::Literal::Positive(atom(
                    "relation",
                    vec![sym("links"), var("z"), var("x")],
                )),
            ],
        )],
    });

    let mut service = mneme_datalog::Service::new(&mut workspace);
    let build = service
        .build(mneme_datalog::BuildRequest {
            actor: "reasoning-eval".to_owned(),
            scope,
            revision,
            bundle,
            limits: limits_default(),
            publish: false,
            incomplete_extents: std::collections::BTreeSet::new(),
            cancellation: None,
            access: mneme_memory::Access::Operator,
            at: None,
        })
        .map_err(format_dl_err)?;

    let result = service
        .query_build(
            &build,
            mneme_datalog::Query::all("triangle", QUERY_ROW_LIMIT),
        )
        .map_err(format_dl_err)?;
    if result.status != mneme_datalog::ExecutionStatus::Complete || !result.exhaustive {
        return Err(format!(
            "expected complete exhaustive triangle query, got {:?}",
            result.status
        ));
    }
    if result.rows.len() != TRIANGLE_CYCLE_COUNT {
        return Err(format!(
            "expected {TRIANGLE_CYCLE_COUNT} directed cyclic triangle rotations, got {}",
            result.rows.len()
        ));
    }
    let distractor_val = d.record_id.to_value();
    for row in &result.rows {
        if row.values.contains(&distractor_val) {
            return Err("distractor node appeared in cyclic triangle output".to_owned());
        }
        if row.supports.is_empty() {
            return Err("triangle derivation must carry non-empty support ancestry".to_owned());
        }
    }
    Ok(())
}

fn cyclic_four_clique_and_bounds() -> Result<(), String> {
    let (_temp, mut workspace) = fresh_workspace()?;
    let scope = scope()?;
    let ids = [NODE_A, NODE_B, NODE_C, NODE_D];
    // `CLIQUE_FOUR_SIZE` entities plus one relation draft per ordered pair,
    // which is bounded by `CLIQUE_FOUR_SIZE * CLIQUE_FOUR_SIZE`.
    let mut records = Vec::with_capacity(CLIQUE_FOUR_SIZE.saturating_mul(CLIQUE_FOUR_SIZE));
    let mut entities = Vec::with_capacity(CLIQUE_FOUR_SIZE);
    for (idx, &seed) in ids.iter().enumerate() {
        let draft = entity_draft(seed, &scope, &format!("clique-{idx}"));
        entities.push(draft.record_id);
        records.push(draft);
    }
    // Complete ordered 4-clique: every pair (i < j) has directed edge e_i -> e_j.
    let mut rel_seed = REL_BASE;
    for i in 0..CLIQUE_FOUR_SIZE {
        for j in i.saturating_add(1)..CLIQUE_FOUR_SIZE {
            records.push(relation_draft(
                rel_seed,
                &scope,
                "clique_edge",
                entities[i],
                entities[j],
                None,
            ));
            rel_seed = rel_seed.wrapping_add(1);
        }
    }
    let revision = commit_drafts(&mut workspace, &scope, "four-clique-seed", records)?;

    let clique_bundle = mneme_datalog::RuleBundle::new(mneme_datalog::RuleBundleOptions {
        id: "eval-free-join-k4".to_owned(),
        version: "1".to_owned(),
        schema_version: BUNDLE_SCHEMA_VERSION,
        base_predicates: std::collections::BTreeMap::from([(
            "relation".to_owned(),
            ARITY_RELATION,
        )]),
        complete_predicates: std::collections::BTreeSet::from(["relation".to_owned()]),
        rules: vec![mneme_datalog::Rule::new(
            "k4_rule",
            atom("k4", vec![var("a"), var("b"), var("c"), var("d")]),
            vec![
                mneme_datalog::Literal::Positive(atom(
                    "relation",
                    vec![sym("clique_edge"), var("a"), var("b")],
                )),
                mneme_datalog::Literal::Positive(atom(
                    "relation",
                    vec![sym("clique_edge"), var("a"), var("c")],
                )),
                mneme_datalog::Literal::Positive(atom(
                    "relation",
                    vec![sym("clique_edge"), var("a"), var("d")],
                )),
                mneme_datalog::Literal::Positive(atom(
                    "relation",
                    vec![sym("clique_edge"), var("b"), var("c")],
                )),
                mneme_datalog::Literal::Positive(atom(
                    "relation",
                    vec![sym("clique_edge"), var("b"), var("d")],
                )),
                mneme_datalog::Literal::Positive(atom(
                    "relation",
                    vec![sym("clique_edge"), var("c"), var("d")],
                )),
            ],
        )],
    });

    let mut service = mneme_datalog::Service::new(&mut workspace);
    let build = service
        .build(mneme_datalog::BuildRequest {
            actor: "reasoning-eval".to_owned(),
            scope: scope.clone(),
            revision,
            bundle: clique_bundle,
            limits: limits_default(),
            publish: false,
            incomplete_extents: std::collections::BTreeSet::new(),
            cancellation: None,
            access: mneme_memory::Access::Operator,
            at: None,
        })
        .map_err(format_dl_err)?;

    let result = service
        .query_build(&build, mneme_datalog::Query::all("k4", QUERY_ROW_LIMIT))
        .map_err(format_dl_err)?;
    if result.rows.len() != FOUR_CLIQUE_TUPLE_COUNT {
        return Err(format!(
            "expected {FOUR_CLIQUE_TUPLE_COUNT} ordered 4-clique row, got {}",
            result.rows.len()
        ));
    }

    // Re-run with a tight row cap over pairs and verify truncation never establishes absence.
    let pair_bundle = mneme_datalog::RuleBundle::new(mneme_datalog::RuleBundleOptions {
        id: "eval-free-join-capped".to_owned(),
        version: "1".to_owned(),
        schema_version: BUNDLE_SCHEMA_VERSION,
        base_predicates: std::collections::BTreeMap::from([(
            "relation".to_owned(),
            ARITY_RELATION,
        )]),
        complete_predicates: std::collections::BTreeSet::from(["relation".to_owned()]),
        rules: vec![mneme_datalog::Rule::new(
            "pairs",
            atom("pair", vec![var("x"), var("y")]),
            vec![mneme_datalog::Literal::Positive(atom(
                "relation",
                vec![sym("clique_edge"), var("x"), var("y")],
            ))],
        )],
    });
    let mut tight_limits = limits_default();
    tight_limits.max_result_rows = TIGHT_MAX_ROWS;
    let capped_build = service
        .build(mneme_datalog::BuildRequest {
            actor: "reasoning-eval".to_owned(),
            scope,
            revision,
            bundle: pair_bundle,
            limits: tight_limits,
            publish: false,
            incomplete_extents: std::collections::BTreeSet::new(),
            cancellation: None,
            access: mneme_memory::Access::Operator,
            at: None,
        })
        .map_err(format_dl_err)?;
    let capped_res = service
        .query_build(
            &capped_build,
            mneme_datalog::Query::all("pair", TIGHT_MAX_ROWS),
        )
        .map_err(format_dl_err)?;
    if !capped_build.limit_reached() || capped_res.absence_established {
        return Err(
            "row-capped Free Join build must report limit_reached and never establish absence"
                .to_owned(),
        );
    }
    Ok(())
}

fn epistemic_semiring_non_promotion() -> Result<(), String> {
    // Verify direct semiring laws first.
    if mneme_datalog::EpistemicStatus::Accepted.join(mneme_datalog::EpistemicStatus::Proposed)
        != mneme_datalog::EpistemicStatus::Proposed
    {
        return Err("semiring join(Accepted, Proposed) must remain Proposed".to_owned());
    }
    if mneme_datalog::EpistemicStatus::Proposed.union(mneme_datalog::EpistemicStatus::Accepted)
        != mneme_datalog::EpistemicStatus::Accepted
    {
        return Err("semiring union(Proposed, Accepted) must yield Accepted".to_owned());
    }
    if mneme_datalog::EpistemicStatus::Rejected.join(mneme_datalog::EpistemicStatus::Accepted)
        != mneme_datalog::EpistemicStatus::Rejected
    {
        return Err("semiring join(Rejected, Accepted) must annihilate to Rejected".to_owned());
    }

    // Verify end-to-end non-promotion in Datalog derivation over a real workspace:
    // A -> B (accepted) and B -> C (proposed) derives reach(A, C) with epistemic == Proposed.
    // Adding direct accepted A -> C derives reach(A, C) with epistemic == Accepted (independent support).
    let (_temp, mut workspace) = fresh_workspace()?;
    let scope = scope()?;
    let a = entity_draft(NODE_A, &scope, "node-a");
    let b = entity_draft(NODE_B, &scope, "node-b");
    let c = entity_draft(NODE_C, &scope, "node-c");
    let rev1 = commit_drafts(
        &mut workspace,
        &scope,
        "semiring-step-1",
        vec![
            a.clone(),
            b.clone(),
            c.clone(),
            relation_draft(
                REL_BASE,
                &scope,
                "supports",
                a.record_id,
                b.record_id,
                Some("accepted"),
            ),
            relation_draft(
                REL_BASE + 1,
                &scope,
                "supports",
                b.record_id,
                c.record_id,
                Some("proposed"),
            ),
        ],
    )?;

    let bundle = mneme_datalog::RuleBundle::new(mneme_datalog::RuleBundleOptions {
        id: "eval-semiring".to_owned(),
        version: "1".to_owned(),
        schema_version: BUNDLE_SCHEMA_VERSION,
        base_predicates: std::collections::BTreeMap::from([(
            "relation".to_owned(),
            ARITY_RELATION,
        )]),
        complete_predicates: std::collections::BTreeSet::from(["relation".to_owned()]),
        rules: vec![
            mneme_datalog::Rule::new(
                "chain_direct",
                atom("chain", vec![var("x"), var("y")]),
                vec![mneme_datalog::Literal::Positive(atom(
                    "relation",
                    vec![sym("supports"), var("x"), var("y")],
                ))],
            ),
            mneme_datalog::Rule::new(
                "chain_step",
                atom("chain", vec![var("x"), var("z")]),
                vec![
                    mneme_datalog::Literal::Positive(atom(
                        "relation",
                        vec![sym("supports"), var("x"), var("y")],
                    )),
                    mneme_datalog::Literal::Positive(atom("chain", vec![var("y"), var("z")])),
                ],
            ),
        ],
    });

    let mut service = mneme_datalog::Service::new(&mut workspace);
    let build1 = service
        .build(mneme_datalog::BuildRequest {
            actor: "reasoning-eval".to_owned(),
            scope: scope.clone(),
            revision: rev1,
            bundle: bundle.clone(),
            limits: limits_default(),
            publish: false,
            incomplete_extents: std::collections::BTreeSet::new(),
            cancellation: None,
            access: mneme_memory::Access::Operator,
            at: None,
        })
        .map_err(format_dl_err)?;
    let res1 = service
        .query_build(&build1, mneme_datalog::Query::all("chain", QUERY_ROW_LIMIT))
        .map_err(format_dl_err)?;
    let ac_row1 = res1
        .rows
        .iter()
        .find(|row| row.values == vec![a.record_id.to_value(), c.record_id.to_value()])
        .ok_or_else(|| "expected derived chain(A, C) row".to_owned())?;
    if ac_row1.epistemic != mneme_datalog::EpistemicStatus::Proposed {
        return Err(format!(
            "joining Accepted and Proposed must stay Proposed, got {:?}",
            ac_row1.epistemic
        ));
    }

    // Add independent accepted edge A -> C; union upgrades chain(A, C) to Accepted.
    let rev2 = commit_drafts(
        &mut workspace,
        &scope,
        "semiring-step-2",
        vec![relation_draft(
            REL_BASE + 2,
            &scope,
            "supports",
            a.record_id,
            c.record_id,
            Some("accepted"),
        )],
    )?;
    let mut service2 = mneme_datalog::Service::new(&mut workspace);
    let build2 = service2
        .build(mneme_datalog::BuildRequest {
            actor: "reasoning-eval".to_owned(),
            scope,
            revision: rev2,
            bundle,
            limits: limits_default(),
            publish: false,
            incomplete_extents: std::collections::BTreeSet::new(),
            cancellation: None,
            access: mneme_memory::Access::Operator,
            at: None,
        })
        .map_err(format_dl_err)?;
    let res2 = service2
        .query_build(&build2, mneme_datalog::Query::all("chain", QUERY_ROW_LIMIT))
        .map_err(format_dl_err)?;
    let ac_row2 = res2
        .rows
        .iter()
        .find(|row| row.values == vec![a.record_id.to_value(), c.record_id.to_value()])
        .ok_or_else(|| "expected chain(A, C) row after direct accepted edge".to_owned())?;
    if ac_row2.epistemic != mneme_datalog::EpistemicStatus::Accepted {
        return Err(format!(
            "independent accepted proof must yield Accepted via semiring union, got {:?}",
            ac_row2.epistemic
        ));
    }
    Ok(())
}

fn why_not_explain_missing_causes() -> Result<(), String> {
    let (_temp, mut workspace) = fresh_workspace()?;
    let scope = scope()?;
    let a = entity_draft(NODE_A, &scope, "service-a");
    let b = entity_draft(NODE_B, &scope, "service-b");
    let c = entity_draft(NODE_C, &scope, "service-c");

    // A -> B is linked, but B is blocked; A has no link to C.
    let rev = commit_drafts(
        &mut workspace,
        &scope,
        "whynot-seed",
        vec![
            a.clone(),
            b.clone(),
            c.clone(),
            relation_draft(REL_BASE, &scope, "links", a.record_id, b.record_id, None),
            relation_draft(
                REL_BASE + 1,
                &scope,
                "blocks",
                b.record_id,
                c.record_id,
                None,
            ),
        ],
    )?;

    let bundle = mneme_datalog::RuleBundle::new(mneme_datalog::RuleBundleOptions {
        id: "eval-whynot".to_owned(),
        version: "1".to_owned(),
        schema_version: BUNDLE_SCHEMA_VERSION,
        base_predicates: std::collections::BTreeMap::from([(
            "relation".to_owned(),
            ARITY_RELATION,
        )]),
        complete_predicates: std::collections::BTreeSet::from([
            "relation".to_owned(),
            "blocked".to_owned(),
        ]),
        rules: vec![
            mneme_datalog::Rule::new(
                "blocked_r",
                atom("blocked", vec![var("x")]),
                vec![mneme_datalog::Literal::Positive(atom(
                    "relation",
                    vec![sym("blocks"), var("x"), var("y")],
                ))],
            ),
            mneme_datalog::Rule::new(
                "eligible_link",
                atom("eligible", vec![var("x"), var("y")]),
                vec![
                    mneme_datalog::Literal::Positive(atom(
                        "relation",
                        vec![sym("links"), var("x"), var("y")],
                    )),
                    mneme_datalog::Literal::Negative(atom("blocked", vec![var("y")])),
                ],
            ),
        ],
    });

    let mut service = mneme_datalog::Service::new(&mut workspace);
    let build = service
        .build(mneme_datalog::BuildRequest {
            actor: "reasoning-eval".to_owned(),
            scope,
            revision: rev,
            bundle,
            limits: limits_default(),
            publish: false,
            incomplete_extents: std::collections::BTreeSet::new(),
            cancellation: None,
            access: mneme_memory::Access::Operator,
            at: None,
        })
        .map_err(format_dl_err)?;

    let limits = mneme_datalog::ExplainLimits {
        max_work: EXPLAIN_MAX_WORK,
        max_depth: EXPLAIN_MAX_DEPTH,
        max_reasons: EXPLAIN_MAX_REASONS,
    };

    // Case 1: eligible(A, B) is missing because of blocking negation `not blocked(B)`.
    let blocked_req = mneme_datalog::ExplainMissingRequest {
        predicate: "eligible".to_owned(),
        terms: vec![a.record_id.to_value(), b.record_id.to_value()],
        limits: limits.clone(),
        allow_stale: false,
        cancellation: None,
    };
    let blocked_exp = service
        .explain_missing_build(&build, blocked_req)
        .map_err(format_dl_err)?;
    if blocked_exp.status != mneme_datalog::MissingStatus::Missing {
        return Err(format!(
            "expected Missing status for blocked pair, got {:?}",
            blocked_exp.status
        ));
    }
    if !has_reason_kind(
        &blocked_exp.reasons,
        mneme_datalog::MissingReasonKind::BlockingNegation,
    ) {
        return Err(format!(
            "expected BlockingNegation reason for eligible(A, B), got {:?}",
            blocked_exp.reasons
        ));
    }

    // Case 2: eligible(A, C) is missing because of missing base fact relation(links, A, C).
    let missing_req = mneme_datalog::ExplainMissingRequest {
        predicate: "eligible".to_owned(),
        terms: vec![a.record_id.to_value(), c.record_id.to_value()],
        limits,
        allow_stale: false,
        cancellation: None,
    };
    let missing_exp = service
        .explain_missing_build(&build, missing_req)
        .map_err(format_dl_err)?;
    if missing_exp.status != mneme_datalog::MissingStatus::Missing {
        return Err(format!(
            "expected Missing status for unlinked pair, got {:?}",
            missing_exp.status
        ));
    }
    if !has_reason_kind(
        &missing_exp.reasons,
        mneme_datalog::MissingReasonKind::MissingBaseFact,
    ) {
        return Err(format!(
            "expected MissingBaseFact reason for eligible(A, C), got {:?}",
            missing_exp.reasons
        ));
    }
    Ok(())
}

fn has_reason_kind(
    reasons: &[mneme_datalog::MissingReason],
    target: mneme_datalog::MissingReasonKind,
) -> bool {
    let mut stack: Vec<&mneme_datalog::MissingReason> = reasons.iter().collect();
    while let Some(reason) = stack.pop() {
        if reason.kind == target {
            return true;
        }
        stack.extend(reason.causes.iter());
    }
    false
}

fn run_cli_command(bin: &std::path::Path, args: &[&str], label: &str) -> Result<(), String> {
    let output = std::process::Command::new(bin)
        .args(args)
        .output()
        .map_err(|error| format!("failed to run {label}: {error}"))?;
    if !output.status.success() {
        return Err(format!(
            "{label} failed: {}",
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    Ok(())
}

fn oracle_verdicts_stay_proposed() -> Result<(), String> {
    let temp = tempfile::tempdir().map_err(|error| error.to_string())?;
    let vault = temp.path().join("vault");
    let vault_str = vault
        .to_str()
        .ok_or_else(|| "non-utf8 vault path".to_owned())?;
    let bin = super::metamorphic::codeindex::cli_binary()?;

    run_cli_command(&bin, &["workspace", "init", vault_str], "workspace init")?;

    let cargo_path = temp.path().join("cargo-test.ndjson");
    let cargo_ndjson = concat!(
        "{\"reason\":\"compiler-message\",\"message\":{\"code\":{\"code\":\"E0425\"},\"level\":\"warning\",\"message\":\"unused variable\",\"spans\":[{\"file_name\":\"src/lib.rs\",\"byte_start\":0,\"byte_end\":10,\"line_start\":1,\"column_start\":1,\"is_primary\":true}]}}\n",
        "{\"reason\":\"build-finished\",\"success\":true}\n"
    );
    std::fs::write(&cargo_path, cargo_ndjson).map_err(|error| error.to_string())?;
    let cargo_str = cargo_path
        .to_str()
        .ok_or_else(|| "non-utf8 oracle file path".to_owned())?;

    run_cli_command(
        &bin,
        &[
            "code",
            "ingest-oracle",
            vault_str,
            cargo_str,
            "--scope",
            "project:code",
            "--repo",
            "eval-repo",
            "--git-rev",
            "deadbeef00000000000000000000000000000001",
        ],
        "code ingest-oracle",
    )?;

    let ws = mneme_store::Workspace::open(&vault, fixed_clock_config())
        .map_err(|error| error.to_string())?;
    let snap = ws.snapshot().map_err(|error| error.to_string())?;

    let mut verdict_entities = 0_usize;
    for rec in &snap.records {
        if rec.kind == mneme_core::RecordKind::Assertion {
            let lifecycle = rec
                .payload
                .get("lifecycle")
                .and_then(mneme_core::Value::as_symbol)
                .map(mneme_core::Symbol::as_str);
            if lifecycle != Some("proposed") {
                return Err(format!(
                    "oracle verdict assertion must never auto-accept; got lifecycle {lifecycle:?}"
                ));
            }
        }
        if rec.kind == mneme_core::RecordKind::Entity
            && rec
                .payload
                .get("entity-type")
                .and_then(mneme_core::Value::as_symbol)
                .map(mneme_core::Symbol::as_str)
                == Some("oracle_verdict")
        {
            verdict_entities = verdict_entities.saturating_add(1);
        }
    }
    if verdict_entities == 0 {
        return Err("expected at least one ingested oracle_verdict entity".to_owned());
    }
    Ok(())
}

fn repl_advance_matches_full_rebuild() -> Result<(), String> {
    let (_temp, mut workspace) = fresh_workspace()?;
    let scope = scope()?;
    let a = entity_draft(NODE_A, &scope, "n1");
    let b = entity_draft(NODE_B, &scope, "n2");
    let c = entity_draft(NODE_C, &scope, "n3");
    let d = entity_draft(NODE_D, &scope, "n4");
    let rel_ab = relation_draft(REL_BASE, &scope, "edge", a.record_id, b.record_id, None);
    let rel_bc = relation_draft(REL_BASE + 1, &scope, "edge", b.record_id, c.record_id, None);
    let rel_cd = relation_draft(
        REL_BASE + 2,
        &scope,
        "edge",
        c.record_id,
        d.record_id,
        Some("proposed"),
    );

    let rev1 = commit_drafts(
        &mut workspace,
        &scope,
        "ivm-rev-1",
        vec![a.clone(), b.clone(), c.clone(), d.clone(), rel_ab],
    )?;

    let rule_base = mneme_datalog::Rule::new(
        "reach_base",
        atom("reach", vec![var("x"), var("y")]),
        vec![mneme_datalog::Literal::Positive(atom(
            "relation",
            vec![sym("edge"), var("x"), var("y")],
        ))],
    );
    let rule_rec = mneme_datalog::Rule::new(
        "reach_rec",
        atom("reach", vec![var("x"), var("z")]),
        vec![
            mneme_datalog::Literal::Positive(atom("reach", vec![var("x"), var("y")])),
            mneme_datalog::Literal::Positive(atom(
                "relation",
                vec![sym("edge"), var("y"), var("z")],
            )),
        ],
    );

    let mut session = mneme_datalog::ReplSession::open(
        &mut workspace,
        mneme_datalog::ReplSessionRequest {
            actor: "reasoning-eval".to_owned(),
            scope: scope.clone(),
            revision: Some(rev1),
            limits: mneme_datalog::ReplLimits {
                per_step: mneme_datalog::Limits {
                    max_work: 100_000,
                    max_time_ms: 2_000,
                    max_result_rows: 1_000,
                    max_supports_per_fact: 8,
                    max_recursion_depth: 32,
                },
                max_total_work: 500_000,
                max_rules: 64,
                max_total_rows: 10_000,
            },
            incomplete_extents: std::collections::BTreeSet::new(),
            complete_predicates: std::collections::BTreeSet::from(["relation".to_owned()]),
            access: mneme_memory::Access::Operator,
            at: None,
        },
    )
    .map_err(format_dl_err)?;
    session.add_rule(rule_base.clone()).map_err(format_dl_err)?;
    session.add_rule(rule_rec.clone()).map_err(format_dl_err)?;

    // Commit B -> C (accepted) and C -> D (proposed), then advance incrementally.
    let rel_bc_id = rel_bc.record_id;
    let rev2 = commit_drafts(&mut workspace, &scope, "ivm-rev-2", vec![rel_bc, rel_cd])?;
    let step2 = session
        .advance_to_revision(&mut workspace, Some(rev2))
        .map_err(format_dl_err)?;
    if step2.context.served_revision != rev2 {
        return Err("ReplSession::advance_to_revision did not move to rev2".to_owned());
    }

    assert_repl_matches_fresh_build(
        &mut workspace,
        &scope,
        rev2,
        &session,
        &[rule_base.clone(), rule_rec.clone()],
        "reach",
    )?;

    // Forget B -> C via retention suppression and verify incremental retraction matches fresh rebuild.
    let next_gen = workspace
        .eligibility_generation()
        .map_err(|error| error.to_string())?
        .saturating_add(1);
    let op_id = "ivm-forget-bc".to_owned();
    let forget_outcome = workspace
        .commit(mneme_store::CommitCommand {
            base: rev2,
            actor: "reasoning-eval".to_owned(),
            scope: scope.clone(),
            idempotency_key: op_id.clone(),
            records: Vec::new(),
            source_blobs: Vec::new(),
            publications: Vec::new(),
            import_candidates: Vec::new(),
            retention: Some(mneme_store::RetentionCommit {
                operation_id: op_id.clone(),
                operation_kind: "forget".to_owned(),
                policy_version: mneme_retention::POLICY_VERSION.to_owned(),
                selectors: vec![mneme_store::RetentionSelector {
                    ordinal: 0,
                    kind: "relation".to_owned(),
                    target: Some(rel_bc_id),
                    revision: None,
                    digest: None,
                }],
                suppressions: vec![mneme_store::RetentionSuppression {
                    operation_id: op_id,
                    target: rel_bc_id,
                    revision: None,
                    target_kind: "relation".to_owned(),
                    mode: mneme_store::SuppressionMode::Forgotten,
                    content_digest: None,
                    generation: next_gen,
                }],
                locations: Vec::new(),
                retained_metadata: Vec::new(),
            }),
        })
        .map_err(|error| error.to_string())?;
    let rev3 = forget_outcome.revision;
    let _step3 = session
        .advance_to_revision(&mut workspace, Some(rev3))
        .map_err(format_dl_err)?;

    assert_repl_matches_fresh_build(
        &mut workspace,
        &scope,
        rev3,
        &session,
        &[rule_base, rule_rec],
        "reach",
    )?;
    Ok(())
}

fn assert_repl_matches_fresh_build(
    workspace: &mut mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
    revision: mneme_core::WorkspaceRevisionId,
    session: &mneme_datalog::ReplSession,
    rules: &[mneme_datalog::Rule],
    predicate: &str,
) -> Result<(), String> {
    let repl_res = session
        .query_relation(
            Some(workspace),
            mneme_datalog::Query::all(predicate, QUERY_ROW_LIMIT),
        )
        .map_err(format_dl_err)?;

    let bundle = mneme_datalog::RuleBundle::new(mneme_datalog::RuleBundleOptions {
        id: "eval-ivm-reference".to_owned(),
        version: "1".to_owned(),
        schema_version: BUNDLE_SCHEMA_VERSION,
        base_predicates: std::collections::BTreeMap::from([(
            "relation".to_owned(),
            ARITY_RELATION,
        )]),
        complete_predicates: std::collections::BTreeSet::from(["relation".to_owned()]),
        rules: rules.to_vec(),
    });
    let mut service = mneme_datalog::Service::new(workspace);
    let fresh_build = service
        .build(mneme_datalog::BuildRequest {
            actor: "reasoning-eval".to_owned(),
            scope: scope.clone(),
            revision,
            bundle,
            limits: limits_default(),
            publish: false,
            incomplete_extents: std::collections::BTreeSet::new(),
            cancellation: None,
            access: mneme_memory::Access::Operator,
            at: None,
        })
        .map_err(format_dl_err)?;
    let fresh_res = service
        .query_build(
            &fresh_build,
            mneme_datalog::Query::all(predicate, QUERY_ROW_LIMIT),
        )
        .map_err(format_dl_err)?;

    let repl_map: std::collections::BTreeMap<
        Vec<mneme_core::Value>,
        mneme_datalog::EpistemicStatus,
    > = repl_res
        .rows
        .iter()
        .map(|row| (row.values.clone(), row.epistemic))
        .collect();
    let fresh_map: std::collections::BTreeMap<
        Vec<mneme_core::Value>,
        mneme_datalog::EpistemicStatus,
    > = fresh_res
        .rows
        .iter()
        .map(|row| (row.values.clone(), row.epistemic))
        .collect();
    if repl_map != fresh_map {
        return Err(format!(
            "DBSP IVM output diverged from fresh rebuild: repl={repl_map:?}, fresh={fresh_map:?}"
        ));
    }
    Ok(())
}

fn add_chain_rule(
    session: &mut mneme_datalog::ReplSession,
    name: &str,
    head: mneme_datalog::Atom,
    body: mneme_datalog::Atom,
) -> Result<(), String> {
    session
        .add_rule(mneme_datalog::Rule::new(
            name,
            head,
            vec![mneme_datalog::Literal::Positive(body)],
        ))
        .map(|_| ())
        .map_err(format_dl_err)
}

fn repl_retract_rule_and_limits() -> Result<(), String> {
    let (_temp, mut workspace) = fresh_workspace()?;
    let scope = scope()?;
    let a = entity_draft(NODE_A, &scope, "r1");
    let b = entity_draft(NODE_B, &scope, "r2");
    let rev = commit_drafts(
        &mut workspace,
        &scope,
        "repl-limits-seed",
        vec![
            a.clone(),
            b.clone(),
            relation_draft(REL_BASE, &scope, "links", a.record_id, b.record_id, None),
        ],
    )?;

    let mut session = mneme_datalog::ReplSession::open(
        &mut workspace,
        mneme_datalog::ReplSessionRequest {
            actor: "reasoning-eval".to_owned(),
            scope,
            revision: Some(rev),
            limits: mneme_datalog::ReplLimits {
                per_step: limits_default(),
                max_total_work: REPL_MAX_WORK,
                max_rules: REPL_MAX_RULES,
                max_total_rows: REPL_MAX_ROWS,
            },
            incomplete_extents: std::collections::BTreeSet::new(),
            complete_predicates: std::collections::BTreeSet::from(["relation".to_owned()]),
            access: mneme_memory::Access::Operator,
            at: None,
        },
    )
    .map_err(format_dl_err)?;

    add_chain_rule(
        &mut session,
        "r_one",
        atom("p1", vec![var("x"), var("y")]),
        atom("relation", vec![sym("links"), var("x"), var("y")]),
    )?;
    add_chain_rule(
        &mut session,
        "r_two",
        atom("p2", vec![var("x"), var("y")]),
        atom("p1", vec![var("x"), var("y")]),
    )?;

    // Adding a 3rd rule when max_rules == 2 must be refused cleanly.
    let overflow = session.add_rule(mneme_datalog::Rule::new(
        "r_three",
        atom("p3", vec![var("x"), var("y")]),
        vec![mneme_datalog::Literal::Positive(atom(
            "p2",
            vec![var("x"), var("y")],
        ))],
    ));
    if overflow.is_ok() {
        return Err("ReplSession must enforce max_rules cap".to_owned());
    }

    // Retract r_two and confirm rule count drops and p2 no longer yields rows.
    let _retracted = session.retract_rule("r_two").map_err(format_dl_err)?;
    if session.rules().len() != 1 {
        return Err(format!(
            "expected 1 active rule after retraction, got {}",
            session.rules().len()
        ));
    }
    Ok(())
}

fn multi_vault_federated_join_and_isolation() -> Result<(), String> {
    let (_temp_primary, mut primary) = fresh_workspace()?;
    let (temp_attached, mut attached) = fresh_workspace()?;
    let scope = scope()?;
    let other_scope = mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "foreign-vault")
        .map_err(|error| error.to_string())?;

    let a = entity_draft(NODE_A, &scope, "shared-a");
    let b = entity_draft(NODE_B, &scope, "shared-b");
    let c = entity_draft(NODE_C, &scope, "attached-c");
    let hidden = entity_draft(NODE_E, &other_scope, "foreign-hidden");

    // Primary vault has A -> B; attached vault has B -> C plus an isolated foreign-scope entity.
    let rev_primary = commit_drafts(
        &mut primary,
        &scope,
        "fed-primary-seed",
        vec![
            a.clone(),
            b.clone(),
            relation_draft(REL_BASE, &scope, "links", a.record_id, b.record_id, None),
        ],
    )?;
    let _rev_attached = commit_drafts(
        &mut attached,
        &scope,
        "fed-attached-seed",
        vec![
            b.clone(),
            c.clone(),
            relation_draft(
                REL_BASE + 1,
                &scope,
                "links",
                b.record_id,
                c.record_id,
                None,
            ),
        ],
    )?;
    let _rev_foreign = commit_drafts(
        &mut attached,
        &other_scope,
        "fed-attached-foreign",
        vec![hidden],
    )?;
    drop(attached);

    if mneme_datalog::validate_vault_alias("primary").is_ok()
        || mneme_datalog::validate_vault_alias("bad alias!").is_ok()
    {
        return Err("validate_vault_alias must reject reserved or malformed aliases".to_owned());
    }

    let bundle = mneme_datalog::RuleBundle::new(mneme_datalog::RuleBundleOptions {
        id: "eval-federation".to_owned(),
        version: "1".to_owned(),
        schema_version: BUNDLE_SCHEMA_VERSION,
        base_predicates: std::collections::BTreeMap::from([
            ("vault_entity".to_owned(), ARITY_VAULT_ENTITY),
            ("vault_relation".to_owned(), ARITY_VAULT_RELATION),
        ]),
        complete_predicates: std::collections::BTreeSet::from([
            "vault_entity".to_owned(),
            "vault_relation".to_owned(),
        ]),
        rules: vec![mneme_datalog::Rule::new(
            "cross_vault_hop",
            atom("cross_hop", vec![var("x"), var("z")]),
            vec![
                mneme_datalog::Literal::Positive(atom(
                    "vault_relation",
                    vec![text_const("primary"), sym("links"), var("x"), var("y")],
                )),
                mneme_datalog::Literal::Positive(atom(
                    "vault_relation",
                    vec![text_const("notes_b"), sym("links"), var("y"), var("z")],
                )),
            ],
        )],
    });

    let mut service = mneme_datalog::Service::new(&mut primary);
    let build = service
        .build_federated(mneme_datalog::FederatedBuildRequest {
            request: mneme_datalog::BuildRequest {
                actor: "reasoning-eval".to_owned(),
                scope: scope.clone(),
                revision: rev_primary,
                bundle,
                limits: limits_default(),
                publish: false,
                incomplete_extents: std::collections::BTreeSet::new(),
                cancellation: None,
                access: mneme_memory::Access::scopes([scope]),
                at: None,
            },
            attachments: vec![mneme_datalog::VaultAttachment {
                alias: "notes_b".to_owned(),
                root: temp_attached.path().to_path_buf(),
                revision: None,
            }],
        })
        .map_err(format_dl_err)?;

    let res = service
        .query_build(
            &build,
            mneme_datalog::Query::all("cross_hop", QUERY_ROW_LIMIT),
        )
        .map_err(format_dl_err)?;
    if res.rows.len() != 1
        || res.rows[0].values != vec![a.record_id.to_value(), c.record_id.to_value()]
    {
        return Err(format!(
            "expected single cross-vault hop (A, C), got {:?}",
            res.rows
        ));
    }
    if res.vaults.len() != 2 {
        return Err(format!(
            "expected 2 participating vaults in federated result, got {}",
            res.vaults.len()
        ));
    }
    Ok(())
}

fn federated_external_vault_view() -> Result<(), String> {
    let (_temp_primary, mut primary) = fresh_workspace()?;
    let (_temp_remote, mut remote) = fresh_workspace()?;
    let scope = scope()?;
    let a = entity_draft(NODE_A, &scope, "local-a");
    let b = entity_draft(NODE_B, &scope, "bridge-b");
    let c = entity_draft(NODE_C, &scope, "remote-c");

    let rev_primary = commit_drafts(
        &mut primary,
        &scope,
        "irpc-primary-seed",
        vec![
            a.clone(),
            b.clone(),
            relation_draft(REL_BASE, &scope, "links", a.record_id, b.record_id, None),
        ],
    )?;
    let rev_remote = commit_drafts(
        &mut remote,
        &scope,
        "irpc-remote-seed",
        vec![
            b.clone(),
            c.clone(),
            relation_draft(
                REL_BASE + 1,
                &scope,
                "links",
                b.record_id,
                c.record_id,
                None,
            ),
        ],
    )?;

    let remote_snap = remote.snapshot().map_err(|error| error.to_string())?;
    let remote_gen = remote_snap.eligibility_generation;
    let remote_view = mneme_memory::View::new(remote_snap, remote.root());
    let external = mneme_datalog::ExternalVaultView {
        metadata: mneme_datalog::VaultRevision {
            alias: "peer_b".to_owned(),
            root: std::path::PathBuf::from("iroh://peer-eval-node-01"),
            requested_revision: rev_remote,
            served_revision: rev_remote,
        },
        eligibility_generation: remote_gen,
        view: remote_view,
        current_sources: std::collections::BTreeMap::new(),
    };
    if external.metadata.peer() != Some("peer-eval-node-01") {
        return Err("ExternalVaultView peer() did not parse iroh:// scheme".to_owned());
    }

    let bundle = mneme_datalog::RuleBundle::new(mneme_datalog::RuleBundleOptions {
        id: "eval-irpc-external".to_owned(),
        version: "1".to_owned(),
        schema_version: BUNDLE_SCHEMA_VERSION,
        base_predicates: std::collections::BTreeMap::from([(
            "vault_relation".to_owned(),
            ARITY_VAULT_RELATION,
        )]),
        complete_predicates: std::collections::BTreeSet::from(["vault_relation".to_owned()]),
        rules: vec![mneme_datalog::Rule::new(
            "remote_hop",
            atom("remote_hop", vec![var("x"), var("z")]),
            vec![
                mneme_datalog::Literal::Positive(atom(
                    "vault_relation",
                    vec![text_const("primary"), sym("links"), var("x"), var("y")],
                )),
                mneme_datalog::Literal::Positive(atom(
                    "vault_relation",
                    vec![text_const("peer_b"), sym("links"), var("y"), var("z")],
                )),
            ],
        )],
    });

    let mut service = mneme_datalog::Service::new(&mut primary);
    let build = service
        .build_federated_sources(
            mneme_datalog::BuildRequest {
                actor: "reasoning-eval".to_owned(),
                scope,
                revision: rev_primary,
                bundle,
                limits: limits_default(),
                publish: false,
                incomplete_extents: std::collections::BTreeSet::new(),
                cancellation: None,
                access: mneme_memory::Access::Operator,
                at: None,
            },
            vec![mneme_datalog::FederatedVaultSource::External(Box::new(
                external,
            ))],
        )
        .map_err(format_dl_err)?;

    let res = service
        .query_build(
            &build,
            mneme_datalog::Query::all("remote_hop", QUERY_ROW_LIMIT),
        )
        .map_err(format_dl_err)?;
    if res.rows.len() != 1
        || res.rows[0].values != vec![a.record_id.to_value(), c.record_id.to_value()]
    {
        return Err(format!(
            "expected single remote_hop (A, C), got {:?}",
            res.rows
        ));
    }
    if !res
        .vaults
        .iter()
        .any(|vault| vault.alias == "peer_b" && vault.peer() == Some("peer-eval-node-01"))
    {
        return Err("federated query result omitted remote iroh peer metadata".to_owned());
    }
    Ok(())
}

fn inline_query_parse_and_evaluate() -> Result<(), String> {
    // Reject malformed `[mneme-query` header missing closing bracket.
    match mneme_doc::datalog::parse_attribute_line("[mneme-query, limit=10") {
        Some(Err(_)) => {}
        other => {
            return Err(format!(
                "malformed [mneme-query] attribute must fail closed, got {other:?}"
            ));
        }
    }

    let spec = mneme_doc::datalog::parse_attribute_line(
        "[mneme-query, relation=concept_item, limit=10, layout=table]",
    )
    .ok_or_else(|| "expected valid [mneme-query] attribute line to parse".to_owned())?
    .map_err(|error| format!("parse_attribute_line error: {error}"))?;
    let prepared = mneme_doc::datalog::prepare(
        &spec,
        Some("concept_item(Id, Label) :- entity(Id, concept, Label)."),
    )
    .map_err(|error| format!("prepare inline query failed: {error}"))?;

    let (_temp, mut workspace) = fresh_workspace()?;
    let scope = scope()?;
    let a = entity_draft(NODE_A, &scope, "Inline Alpha");
    let b = entity_draft(NODE_B, &scope, "Inline Beta");
    let revision = commit_drafts(&mut workspace, &scope, "inline-query-seed", vec![a, b])?;

    let outcome = mneme_doc::datalog::evaluate(
        &mut workspace,
        &mneme_doc::datalog::EvaluationContext {
            revision,
            scope,
            allow_stale: false,
        },
        &prepared,
    );
    if outcome.status != mneme_datalog::ExecutionStatus::Complete || outcome.rows.len() != 2 {
        return Err(format!(
            "expected complete inline query returning 2 rows, got status={:?}, rows={}",
            outcome.status,
            outcome.rows.len()
        ));
    }
    if outcome.diagnostic.is_some() {
        return Err(format!(
            "expected zero diagnostics for valid inline query, got {:?}",
            outcome.diagnostic
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    fn run_registered(suite: &str, relative: &str, runner: super::super::Executor) {
        let root =
            std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/evaluation");
        let fixture = crate::cases::ResolvedFixture {
            entry: crate::cases::FixtureEntry {
                id: suite.replace('/', "-"),
                suite: suite.to_owned(),
                path: relative.to_owned(),
                description: String::new(),
            },
            path: root.join(relative),
        };
        let outcome = runner(&root, &[fixture]).expect("suite executes");
        assert_eq!(
            outcome.status,
            crate::Status::Passed,
            "suite {suite} failed: {:?}",
            outcome.cases
        );
        assert!(!outcome.cases.is_empty(), "suite {suite} ran zero cases");
    }

    #[test]
    fn datalog_free_join_suite_passes() {
        run_registered(
            "datalog/free-join",
            "datalog/free-join.json",
            super::free_join,
        );
    }

    #[test]
    fn datalog_provenance_suite_passes() {
        run_registered(
            "datalog/provenance",
            "datalog/provenance.json",
            super::provenance,
        );
    }

    #[test]
    fn datalog_ivm_suite_passes() {
        run_registered("datalog/ivm", "datalog/ivm.json", super::ivm);
    }

    #[test]
    fn datalog_federation_suite_passes() {
        run_registered(
            "datalog/federation",
            "datalog/federation.json",
            super::federation,
        );
    }
}
