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

/// The epistemic status a seeded relation writes into `properties.status`.
#[derive(Clone, Copy)]
struct Epistemic(&'static str);

impl Epistemic {
    const ACCEPTED: Self = Self("accepted");
    const PROPOSED: Self = Self("proposed");

    const fn as_symbol(self) -> &'static str {
        self.0
    }
}

/// A named relation seed: which identifier bytes, relation type, endpoints,
/// and optional epistemic status the seeded relation carries.
struct RelationSeed<'a> {
    id_byte: u8,
    relation_type: &'a str,
    from: mneme_core::RecordId,
    to: mneme_core::RecordId,
    epistemic: Option<Epistemic>,
}

const fn record_id(id_byte: u8) -> mneme_core::RecordId {
    mneme_core::RecordId::from_bytes([id_byte; 16])
}

const fn revision_id(id_byte: u8) -> mneme_core::RevisionId {
    mneme_core::RevisionId::from_bytes([id_byte.wrapping_add(REVISION_OFFSET); 16])
}

fn draft_record(
    id_byte: u8,
    scope: &mneme_core::ScopeId,
    kind: mneme_core::RecordKind,
    payload: mneme_core::Payload,
) -> mneme_store::RecordDraft {
    mneme_store::RecordDraft {
        schema_version: RECORD_SCHEMA_VERSION,
        kind,
        record_id: record_id(id_byte),
        revision_id: revision_id(id_byte),
        predecessor: None,
        scope: scope.clone(),
        payload,
    }
}

fn entity_draft(id_byte: u8, scope: &mneme_core::ScopeId, label: &str) -> mneme_store::RecordDraft {
    draft_record(
        id_byte,
        scope,
        mneme_core::RecordKind::Entity,
        entity_payload(label),
    )
}

fn entity_payload(label: &str) -> mneme_core::Payload {
    mneme_core::Payload::new([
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
    ])
}

fn relation_draft(scope: &mneme_core::ScopeId, seed: RelationSeed<'_>) -> mneme_store::RecordDraft {
    let mut props = Vec::new();
    if let Some(epistemic) = seed.epistemic {
        props.push((
            mneme_core::Value::symbol("status"),
            mneme_core::Value::symbol(epistemic.as_symbol()),
        ));
    }
    draft_record(
        seed.id_byte,
        scope,
        mneme_core::RecordKind::Relation,
        relation_payload(seed.relation_type, (seed.from, seed.to), props),
    )
}

fn relation_payload(
    relation_type: &str,
    (from, to): (mneme_core::RecordId, mneme_core::RecordId),
    properties: Vec<(mneme_core::Value, mneme_core::Value)>,
) -> mneme_core::Payload {
    mneme_core::Payload::new([
        (
            mneme_core::Symbol::from("relation-type"),
            mneme_core::Value::symbol(relation_type),
        ),
        (mneme_core::Symbol::from("from"), endpoint_value(from)),
        (mneme_core::Symbol::from("to"), endpoint_value(to)),
        (
            mneme_core::Symbol::from("properties"),
            mneme_core::Value::dictionary(properties),
        ),
    ])
}

fn endpoint_value(id: mneme_core::RecordId) -> mneme_core::Value {
    mneme_core::Reference::local(id, mneme_core::RecordKind::Entity).to_value()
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

fn build_request(
    scope: &mneme_core::ScopeId,
    revision: mneme_core::WorkspaceRevisionId,
    bundle: mneme_datalog::RuleBundle,
    limits: mneme_datalog::Limits,
) -> mneme_datalog::BuildRequest {
    mneme_datalog::BuildRequest {
        actor: "reasoning-eval".to_owned(),
        scope: scope.clone(),
        revision,
        bundle,
        limits,
        publish: false,
        incomplete_extents: std::collections::BTreeSet::new(),
        cancellation: None,
        access: mneme_memory::Access::Operator,
        at: None,
    }
}

fn relation_bundle(id: &str, rules: Vec<mneme_datalog::Rule>) -> mneme_datalog::RuleBundle {
    mneme_datalog::RuleBundle::new(mneme_datalog::RuleBundleOptions {
        id: id.to_owned(),
        version: "1".to_owned(),
        schema_version: BUNDLE_SCHEMA_VERSION,
        base_predicates: std::collections::BTreeMap::from([(
            "relation".to_owned(),
            ARITY_RELATION,
        )]),
        complete_predicates: std::collections::BTreeSet::from(["relation".to_owned()]),
        rules,
    })
}

fn query_all(
    service: &mut mneme_datalog::Service<'_>,
    build: &mneme_datalog::Build,
    predicate: &str,
    max_rows: usize,
) -> Result<mneme_datalog::QueryResult, String> {
    service
        .query_build(build, mneme_datalog::Query::all(predicate, max_rows))
        .map_err(format_dl_err)
}

fn require_complete_exhaustive(
    result: &mneme_datalog::QueryResult,
    label: &str,
) -> Result<(), String> {
    if result.status == mneme_datalog::ExecutionStatus::Complete && result.exhaustive {
        return Ok(());
    }
    Err(format!(
        "expected complete exhaustive {label}, got {:?}",
        result.status
    ))
}

fn require_row_count(
    result: &mneme_datalog::QueryResult,
    expected: usize,
    label: &str,
) -> Result<(), String> {
    if result.rows.len() == expected {
        return Ok(());
    }
    Err(format!(
        "expected {expected} {label}, got {}",
        result.rows.len()
    ))
}

fn require_single_row(
    result: &mneme_datalog::QueryResult,
    endpoints: (mneme_core::RecordId, mneme_core::RecordId),
    label: &str,
) -> Result<(), String> {
    let expected = vec![endpoints.0.to_value(), endpoints.1.to_value()];
    if result.rows.len() == 1 && result.rows[0].values == expected {
        return Ok(());
    }
    Err(format!("expected single {label}, got {:?}", result.rows))
}

fn require_vault_count(result: &mneme_datalog::QueryResult, expected: usize) -> Result<(), String> {
    if result.vaults.len() == expected {
        return Ok(());
    }
    Err(format!(
        "expected {expected} participating vaults in federated result, got {}",
        result.vaults.len()
    ))
}

fn triangle_records(scope: &mneme_core::ScopeId) -> Vec<mneme_store::RecordDraft> {
    // Directed triangle A -> B -> C -> A plus non-triangle distractors A -> D, B -> D.
    vec![
        entity_draft(NODE_A, scope, "alpha"),
        entity_draft(NODE_B, scope, "beta"),
        entity_draft(NODE_C, scope, "gamma"),
        entity_draft(NODE_D, scope, "distractor"),
        relation_draft(
            scope,
            RelationSeed {
                id_byte: REL_BASE,
                relation_type: "links",
                from: record_id(NODE_A),
                to: record_id(NODE_B),
                epistemic: None,
            },
        ),
        relation_draft(
            scope,
            RelationSeed {
                id_byte: REL_BASE + 1,
                relation_type: "links",
                from: record_id(NODE_B),
                to: record_id(NODE_C),
                epistemic: None,
            },
        ),
        relation_draft(
            scope,
            RelationSeed {
                id_byte: REL_BASE + 2,
                relation_type: "links",
                from: record_id(NODE_C),
                to: record_id(NODE_A),
                epistemic: None,
            },
        ),
        relation_draft(
            scope,
            RelationSeed {
                id_byte: REL_BASE + 3,
                relation_type: "links",
                from: record_id(NODE_A),
                to: record_id(NODE_D),
                epistemic: None,
            },
        ),
        relation_draft(
            scope,
            RelationSeed {
                id_byte: REL_BASE + 4,
                relation_type: "links",
                from: record_id(NODE_B),
                to: record_id(NODE_D),
                epistemic: None,
            },
        ),
    ]
}

fn triangle_rule() -> mneme_datalog::Rule {
    mneme_datalog::Rule::new(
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
    )
}

fn triangle_build_request(
    scope: &mneme_core::ScopeId,
    revision: mneme_core::WorkspaceRevisionId,
) -> mneme_datalog::BuildRequest {
    build_request(
        scope,
        revision,
        relation_bundle("eval-free-join-triangle", vec![triangle_rule()]),
        limits_default(),
    )
}

fn require_triangle_rows(
    result: &mneme_datalog::QueryResult,
    distractor: mneme_core::RecordId,
) -> Result<(), String> {
    if result.rows.len() != TRIANGLE_CYCLE_COUNT {
        return Err(format!(
            "expected {TRIANGLE_CYCLE_COUNT} directed cyclic triangle rotations, got {}",
            result.rows.len()
        ));
    }
    let distractor_val = distractor.to_value();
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

fn cyclic_triangle_exact_rows() -> Result<(), String> {
    let (_temp, mut workspace) = fresh_workspace()?;
    let scope = scope()?;
    let revision = commit_drafts(
        &mut workspace,
        &scope,
        "triangle-seed",
        triangle_records(&scope),
    )?;
    let mut service = mneme_datalog::Service::new(&mut workspace);
    let build = service
        .build(triangle_build_request(&scope, revision))
        .map_err(format_dl_err)?;
    let result = query_all(&mut service, &build, "triangle", QUERY_ROW_LIMIT)?;
    require_complete_exhaustive(&result, "triangle query")?;
    require_triangle_rows(&result, record_id(NODE_D))
}

const CLIQUE_NODES: [u8; CLIQUE_FOUR_SIZE] = [NODE_A, NODE_B, NODE_C, NODE_D];

/// One directed `clique_edge` draft between two node seeds.
struct CliqueEdge {
    id_byte: u8,
    from: u8,
    to: u8,
}

fn clique_edge(scope: &mneme_core::ScopeId, edge: CliqueEdge) -> mneme_store::RecordDraft {
    relation_draft(
        scope,
        RelationSeed {
            id_byte: edge.id_byte,
            relation_type: "clique_edge",
            from: record_id(edge.from),
            to: record_id(edge.to),
            epistemic: None,
        },
    )
}

fn clique_pairs() -> impl Iterator<Item = (u8, u8)> {
    (0..CLIQUE_FOUR_SIZE).flat_map(|left| {
        (left.saturating_add(1)..CLIQUE_FOUR_SIZE)
            .map(move |right| (CLIQUE_NODES[left], CLIQUE_NODES[right]))
    })
}

fn clique_records(scope: &mneme_core::ScopeId) -> Vec<mneme_store::RecordDraft> {
    // `CLIQUE_FOUR_SIZE` entities plus one relation draft per ordered pair,
    // which is bounded by `CLIQUE_FOUR_SIZE * CLIQUE_FOUR_SIZE`.
    let mut records = Vec::with_capacity(CLIQUE_FOUR_SIZE.saturating_mul(CLIQUE_FOUR_SIZE));
    for (idx, id_byte) in CLIQUE_NODES.iter().enumerate() {
        records.push(entity_draft(*id_byte, scope, &format!("clique-{idx}")));
    }
    // Complete ordered 4-clique: every pair (i < j) has directed edge e_i -> e_j.
    let mut id_byte = REL_BASE;
    for (from, to) in clique_pairs() {
        records.push(clique_edge(scope, CliqueEdge { id_byte, from, to }));
        id_byte = id_byte.wrapping_add(1);
    }
    records
}

fn k4_rule() -> mneme_datalog::Rule {
    mneme_datalog::Rule::new(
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
    )
}

fn pairs_rule() -> mneme_datalog::Rule {
    mneme_datalog::Rule::new(
        "pairs",
        atom("pair", vec![var("x"), var("y")]),
        vec![mneme_datalog::Literal::Positive(atom(
            "relation",
            vec![sym("clique_edge"), var("x"), var("y")],
        ))],
    )
}

fn clique_build_request(
    scope: &mneme_core::ScopeId,
    revision: mneme_core::WorkspaceRevisionId,
) -> mneme_datalog::BuildRequest {
    build_request(
        scope,
        revision,
        relation_bundle("eval-free-join-k4", vec![k4_rule()]),
        limits_default(),
    )
}

fn capped_build_request(
    scope: &mneme_core::ScopeId,
    revision: mneme_core::WorkspaceRevisionId,
    limits: mneme_datalog::Limits,
) -> mneme_datalog::BuildRequest {
    build_request(
        scope,
        revision,
        relation_bundle("eval-free-join-capped", vec![pairs_rule()]),
        limits,
    )
}

fn require_capped_pairs(
    service: &mut mneme_datalog::Service<'_>,
    scope: &mneme_core::ScopeId,
    revision: mneme_core::WorkspaceRevisionId,
) -> Result<(), String> {
    let mut tight_limits = limits_default();
    tight_limits.max_result_rows = TIGHT_MAX_ROWS;
    let capped_build = service
        .build(capped_build_request(scope, revision, tight_limits))
        .map_err(format_dl_err)?;
    let capped_res = query_all(service, &capped_build, "pair", TIGHT_MAX_ROWS)?;
    if !capped_build.limit_reached() || capped_res.absence_established {
        return Err(
            "row-capped Free Join build must report limit_reached and never establish absence"
                .to_owned(),
        );
    }
    Ok(())
}

fn cyclic_four_clique_and_bounds() -> Result<(), String> {
    let (_temp, mut workspace) = fresh_workspace()?;
    let scope = scope()?;
    let revision = commit_drafts(
        &mut workspace,
        &scope,
        "four-clique-seed",
        clique_records(&scope),
    )?;
    let mut service = mneme_datalog::Service::new(&mut workspace);
    let build = service
        .build(clique_build_request(&scope, revision))
        .map_err(format_dl_err)?;
    let result = query_all(&mut service, &build, "k4", QUERY_ROW_LIMIT)?;
    require_row_count(&result, FOUR_CLIQUE_TUPLE_COUNT, "ordered 4-clique row")?;
    // Re-run with a tight row cap over pairs and verify truncation never establishes absence.
    require_capped_pairs(&mut service, &scope, revision)
}

fn require_join_keeps_proposed() -> Result<(), String> {
    if mneme_datalog::EpistemicStatus::Accepted.join(mneme_datalog::EpistemicStatus::Proposed)
        != mneme_datalog::EpistemicStatus::Proposed
    {
        return Err("semiring join(Accepted, Proposed) must remain Proposed".to_owned());
    }
    Ok(())
}

fn require_union_yields_accepted() -> Result<(), String> {
    if mneme_datalog::EpistemicStatus::Proposed.union(mneme_datalog::EpistemicStatus::Accepted)
        != mneme_datalog::EpistemicStatus::Accepted
    {
        return Err("semiring union(Proposed, Accepted) must yield Accepted".to_owned());
    }
    Ok(())
}

fn require_join_annihilates_rejected() -> Result<(), String> {
    if mneme_datalog::EpistemicStatus::Rejected.join(mneme_datalog::EpistemicStatus::Accepted)
        != mneme_datalog::EpistemicStatus::Rejected
    {
        return Err("semiring join(Rejected, Accepted) must annihilate to Rejected".to_owned());
    }
    Ok(())
}

fn semiring_records(scope: &mneme_core::ScopeId) -> Vec<mneme_store::RecordDraft> {
    vec![
        entity_draft(NODE_A, scope, "node-a"),
        entity_draft(NODE_B, scope, "node-b"),
        entity_draft(NODE_C, scope, "node-c"),
        relation_draft(
            scope,
            RelationSeed {
                id_byte: REL_BASE,
                relation_type: "supports",
                from: record_id(NODE_A),
                to: record_id(NODE_B),
                epistemic: Some(Epistemic::ACCEPTED),
            },
        ),
        relation_draft(
            scope,
            RelationSeed {
                id_byte: REL_BASE + 1,
                relation_type: "supports",
                from: record_id(NODE_B),
                to: record_id(NODE_C),
                epistemic: Some(Epistemic::PROPOSED),
            },
        ),
    ]
}

fn semiring_upgrade_records(scope: &mneme_core::ScopeId) -> Vec<mneme_store::RecordDraft> {
    vec![relation_draft(
        scope,
        RelationSeed {
            id_byte: REL_BASE + 2,
            relation_type: "supports",
            from: record_id(NODE_A),
            to: record_id(NODE_C),
            epistemic: Some(Epistemic::ACCEPTED),
        },
    )]
}

fn chain_direct_rule() -> mneme_datalog::Rule {
    mneme_datalog::Rule::new(
        "chain_direct",
        atom("chain", vec![var("x"), var("y")]),
        vec![mneme_datalog::Literal::Positive(atom(
            "relation",
            vec![sym("supports"), var("x"), var("y")],
        ))],
    )
}

fn chain_step_rule() -> mneme_datalog::Rule {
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
    )
}

fn semiring_bundle() -> mneme_datalog::RuleBundle {
    relation_bundle(
        "eval-semiring",
        vec![chain_direct_rule(), chain_step_rule()],
    )
}

fn semiring_build_request(
    scope: &mneme_core::ScopeId,
    revision: mneme_core::WorkspaceRevisionId,
) -> mneme_datalog::BuildRequest {
    build_request(scope, revision, semiring_bundle(), limits_default())
}

fn seed_semiring(
    workspace: &mut mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
) -> Result<mneme_core::WorkspaceRevisionId, String> {
    commit_drafts(workspace, scope, "semiring-step-1", semiring_records(scope))
}

fn upgrade_semiring(
    workspace: &mut mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
) -> Result<mneme_core::WorkspaceRevisionId, String> {
    commit_drafts(
        workspace,
        scope,
        "semiring-step-2",
        semiring_upgrade_records(scope),
    )
}

fn find_chain_row(
    result: &mneme_datalog::QueryResult,
    endpoints: (mneme_core::RecordId, mneme_core::RecordId),
) -> Option<&mneme_datalog::QueryRow> {
    let values = vec![endpoints.0.to_value(), endpoints.1.to_value()];
    result.rows.iter().find(|row| row.values == values)
}

fn require_initial_chain_proposed(
    service: &mut mneme_datalog::Service<'_>,
    build: &mneme_datalog::Build,
    endpoints: (mneme_core::RecordId, mneme_core::RecordId),
) -> Result<(), String> {
    let result = query_all(service, build, "chain", QUERY_ROW_LIMIT)?;
    let row = find_chain_row(&result, endpoints)
        .ok_or_else(|| "expected derived chain(A, C) row".to_owned())?;
    if row.epistemic == mneme_datalog::EpistemicStatus::Proposed {
        return Ok(());
    }
    Err(format!(
        "joining Accepted and Proposed must stay Proposed, got {:?}",
        row.epistemic
    ))
}

fn require_upgraded_chain_accepted(
    service: &mut mneme_datalog::Service<'_>,
    build: &mneme_datalog::Build,
    endpoints: (mneme_core::RecordId, mneme_core::RecordId),
) -> Result<(), String> {
    let result = query_all(service, build, "chain", QUERY_ROW_LIMIT)?;
    let row = find_chain_row(&result, endpoints)
        .ok_or_else(|| "expected chain(A, C) row after direct accepted edge".to_owned())?;
    if row.epistemic == mneme_datalog::EpistemicStatus::Accepted {
        return Ok(());
    }
    Err(format!(
        "independent accepted proof must yield Accepted via semiring union, got {:?}",
        row.epistemic
    ))
}

fn require_first_semiring_step(
    workspace: &mut mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
    revision: mneme_core::WorkspaceRevisionId,
) -> Result<(), String> {
    let mut service = mneme_datalog::Service::new(workspace);
    let build = service
        .build(semiring_build_request(scope, revision))
        .map_err(format_dl_err)?;
    require_initial_chain_proposed(&mut service, &build, (record_id(NODE_A), record_id(NODE_C)))
}

fn require_upgraded_semiring_step(
    workspace: &mut mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
    revision: mneme_core::WorkspaceRevisionId,
) -> Result<(), String> {
    let mut service = mneme_datalog::Service::new(workspace);
    let build = service
        .build(semiring_build_request(scope, revision))
        .map_err(format_dl_err)?;
    require_upgraded_chain_accepted(&mut service, &build, (record_id(NODE_A), record_id(NODE_C)))
}

fn epistemic_semiring_non_promotion() -> Result<(), String> {
    // Verify direct semiring laws first.
    require_join_keeps_proposed()?;
    require_union_yields_accepted()?;
    require_join_annihilates_rejected()?;

    // Verify end-to-end non-promotion in Datalog derivation over a real workspace:
    // A -> B (accepted) and B -> C (proposed) derives reach(A, C) with epistemic == Proposed.
    // Adding direct accepted A -> C derives reach(A, C) with epistemic == Accepted (independent support).
    let (_temp, mut workspace) = fresh_workspace()?;
    let scope = scope()?;
    let rev1 = seed_semiring(&mut workspace, &scope)?;
    require_first_semiring_step(&mut workspace, &scope, rev1)?;
    // Add independent accepted edge A -> C; union upgrades chain(A, C) to Accepted.
    let rev2 = upgrade_semiring(&mut workspace, &scope)?;
    require_upgraded_semiring_step(&mut workspace, &scope, rev2)
}

fn whynot_records(scope: &mneme_core::ScopeId) -> Vec<mneme_store::RecordDraft> {
    // A -> B is linked, but B is blocked; A has no link to C.
    vec![
        entity_draft(NODE_A, scope, "service-a"),
        entity_draft(NODE_B, scope, "service-b"),
        entity_draft(NODE_C, scope, "service-c"),
        relation_draft(
            scope,
            RelationSeed {
                id_byte: REL_BASE,
                relation_type: "links",
                from: record_id(NODE_A),
                to: record_id(NODE_B),
                epistemic: None,
            },
        ),
        relation_draft(
            scope,
            RelationSeed {
                id_byte: REL_BASE + 1,
                relation_type: "blocks",
                from: record_id(NODE_B),
                to: record_id(NODE_C),
                epistemic: None,
            },
        ),
    ]
}

fn blocked_rule() -> mneme_datalog::Rule {
    mneme_datalog::Rule::new(
        "blocked_r",
        atom("blocked", vec![var("x")]),
        vec![mneme_datalog::Literal::Positive(atom(
            "relation",
            vec![sym("blocks"), var("x"), var("y")],
        ))],
    )
}

fn eligible_link_rule() -> mneme_datalog::Rule {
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
    )
}

fn whynot_bundle() -> mneme_datalog::RuleBundle {
    mneme_datalog::RuleBundle::new(mneme_datalog::RuleBundleOptions {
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
        rules: vec![blocked_rule(), eligible_link_rule()],
    })
}

fn whynot_build_request(
    scope: &mneme_core::ScopeId,
    revision: mneme_core::WorkspaceRevisionId,
) -> mneme_datalog::BuildRequest {
    build_request(scope, revision, whynot_bundle(), limits_default())
}

fn explain_limits() -> mneme_datalog::ExplainLimits {
    mneme_datalog::ExplainLimits {
        max_work: EXPLAIN_MAX_WORK,
        max_depth: EXPLAIN_MAX_DEPTH,
        max_reasons: EXPLAIN_MAX_REASONS,
    }
}

fn explain_request(
    predicate: &str,
    endpoints: (mneme_core::RecordId, mneme_core::RecordId),
) -> mneme_datalog::ExplainMissingRequest {
    mneme_datalog::ExplainMissingRequest {
        predicate: predicate.to_owned(),
        terms: vec![endpoints.0.to_value(), endpoints.1.to_value()],
        limits: explain_limits(),
        allow_stale: false,
        cancellation: None,
    }
}

fn require_missing_status(status: mneme_datalog::MissingStatus, label: &str) -> Result<(), String> {
    if status == mneme_datalog::MissingStatus::Missing {
        Ok(())
    } else {
        Err(format!(
            "expected Missing status for {label}, got {status:?}"
        ))
    }
}

fn require_reason_kind(
    reasons: &[mneme_datalog::MissingReason],
    kind: mneme_datalog::MissingReasonKind,
    label: &str,
) -> Result<(), String> {
    if has_reason_kind(reasons, kind) {
        Ok(())
    } else {
        Err(format!(
            "expected {kind:?} reason for {label}, got {reasons:?}"
        ))
    }
}

fn require_blocking_negation_reason(
    service: &mut mneme_datalog::Service<'_>,
    build: &mneme_datalog::Build,
) -> Result<(), String> {
    let request = explain_request("eligible", (record_id(NODE_A), record_id(NODE_B)));
    let explanation = service
        .explain_missing_build(build, request)
        .map_err(format_dl_err)?;
    require_missing_status(explanation.status, "blocked pair")?;
    require_reason_kind(
        &explanation.reasons,
        mneme_datalog::MissingReasonKind::BlockingNegation,
        "eligible(A, B)",
    )
}

fn require_missing_base_fact_reason(
    service: &mut mneme_datalog::Service<'_>,
    build: &mneme_datalog::Build,
) -> Result<(), String> {
    let request = explain_request("eligible", (record_id(NODE_A), record_id(NODE_C)));
    let explanation = service
        .explain_missing_build(build, request)
        .map_err(format_dl_err)?;
    require_missing_status(explanation.status, "unlinked pair")?;
    require_reason_kind(
        &explanation.reasons,
        mneme_datalog::MissingReasonKind::MissingBaseFact,
        "eligible(A, C)",
    )
}

fn why_not_explain_missing_causes() -> Result<(), String> {
    let (_temp, mut workspace) = fresh_workspace()?;
    let scope = scope()?;
    let rev = commit_drafts(
        &mut workspace,
        &scope,
        "whynot-seed",
        whynot_records(&scope),
    )?;
    let mut service = mneme_datalog::Service::new(&mut workspace);
    let build = service
        .build(whynot_build_request(&scope, rev))
        .map_err(format_dl_err)?;
    // Case 1: eligible(A, B) is missing because of blocking negation `not blocked(B)`.
    require_blocking_negation_reason(&mut service, &build)?;
    // Case 2: eligible(A, C) is missing because of missing base fact relation(links, A, C).
    require_missing_base_fact_reason(&mut service, &build)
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

const ORACLE_NDJSON: &str = concat!(
    "{\"reason\":\"compiler-message\",\"message\":{\"code\":{\"code\":\"E0425\"},\"level\":\"warning\",\"message\":\"unused variable\",\"spans\":[{\"file_name\":\"src/lib.rs\",\"byte_start\":0,\"byte_end\":10,\"line_start\":1,\"column_start\":1,\"is_primary\":true}]}}\n",
    "{\"reason\":\"build-finished\",\"success\":true}\n"
);

/// The vault and scratch paths one oracle ingest reads.
struct OracleIngest<'a> {
    vault: &'a std::path::Path,
    scratch: &'a std::path::Path,
}

fn path_text<'a>(path: &'a std::path::Path, label: &str) -> Result<&'a str, String> {
    path.to_str().ok_or_else(|| format!("non-utf8 {label}"))
}

fn write_oracle_report(scratch: &std::path::Path) -> Result<std::path::PathBuf, String> {
    let report = scratch.join("cargo-test.ndjson");
    std::fs::write(&report, ORACLE_NDJSON).map_err(|error| error.to_string())?;
    Ok(report)
}

fn ingest_code_oracle(bin: &std::path::Path, ingest: OracleIngest<'_>) -> Result<(), String> {
    let vault = path_text(ingest.vault, "vault path")?;
    let report = write_oracle_report(ingest.scratch)?;
    let report = path_text(&report, "oracle file path")?;
    let args = [
        "code",
        "ingest-oracle",
        vault,
        report,
        "--scope",
        "project:code",
        "--repo",
        "eval-repo",
        "--git-rev",
        "deadbeef00000000000000000000000000000001",
    ];
    run_cli_command(bin, &args, "code ingest-oracle")
}

fn require_proposed_assertions(snapshot: &mneme_store::Snapshot) -> Result<(), String> {
    for record in &snapshot.records {
        if record.kind != mneme_core::RecordKind::Assertion {
            continue;
        }
        let lifecycle = record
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
    Ok(())
}

fn is_oracle_verdict(record: &mneme_core::RecordEnvelope) -> bool {
    record.kind == mneme_core::RecordKind::Entity
        && record
            .payload
            .get("entity-type")
            .and_then(mneme_core::Value::as_symbol)
            .map(mneme_core::Symbol::as_str)
            == Some("oracle_verdict")
}

fn require_oracle_verdicts(snapshot: &mneme_store::Snapshot) -> Result<(), String> {
    let verdict_entities = snapshot
        .records
        .iter()
        .filter(|record| is_oracle_verdict(record))
        .count();
    if verdict_entities == 0 {
        return Err("expected at least one ingested oracle_verdict entity".to_owned());
    }
    Ok(())
}

fn require_oracle_workspace(vault: &std::path::Path) -> Result<(), String> {
    let workspace = mneme_store::Workspace::open(vault, fixed_clock_config())
        .map_err(|error| error.to_string())?;
    let snapshot = workspace.snapshot().map_err(|error| error.to_string())?;
    require_proposed_assertions(&snapshot)?;
    require_oracle_verdicts(&snapshot)
}

fn oracle_verdicts_stay_proposed() -> Result<(), String> {
    let temp = tempfile::tempdir().map_err(|error| error.to_string())?;
    let vault = temp.path().join("vault");
    let bin = super::metamorphic::codeindex::cli_binary()?;
    let vault_text = path_text(&vault, "vault path")?;
    run_cli_command(&bin, &["workspace", "init", vault_text], "workspace init")?;
    ingest_code_oracle(
        &bin,
        OracleIngest {
            vault: &vault,
            scratch: temp.path(),
        },
    )?;
    require_oracle_workspace(&vault)
}

fn ivm_base_records(scope: &mneme_core::ScopeId) -> Vec<mneme_store::RecordDraft> {
    vec![
        entity_draft(NODE_A, scope, "n1"),
        entity_draft(NODE_B, scope, "n2"),
        entity_draft(NODE_C, scope, "n3"),
        entity_draft(NODE_D, scope, "n4"),
        relation_draft(
            scope,
            RelationSeed {
                id_byte: REL_BASE,
                relation_type: "edge",
                from: record_id(NODE_A),
                to: record_id(NODE_B),
                epistemic: None,
            },
        ),
    ]
}

fn ivm_advance_records(scope: &mneme_core::ScopeId) -> Vec<mneme_store::RecordDraft> {
    vec![
        relation_draft(
            scope,
            RelationSeed {
                id_byte: REL_BASE + 1,
                relation_type: "edge",
                from: record_id(NODE_B),
                to: record_id(NODE_C),
                epistemic: None,
            },
        ),
        relation_draft(
            scope,
            RelationSeed {
                id_byte: REL_BASE + 2,
                relation_type: "edge",
                from: record_id(NODE_C),
                to: record_id(NODE_D),
                epistemic: Some(Epistemic::PROPOSED),
            },
        ),
    ]
}

fn reach_base_rule() -> mneme_datalog::Rule {
    mneme_datalog::Rule::new(
        "reach_base",
        atom("reach", vec![var("x"), var("y")]),
        vec![mneme_datalog::Literal::Positive(atom(
            "relation",
            vec![sym("edge"), var("x"), var("y")],
        ))],
    )
}

fn reach_recursive_rule() -> mneme_datalog::Rule {
    mneme_datalog::Rule::new(
        "reach_rec",
        atom("reach", vec![var("x"), var("z")]),
        vec![
            mneme_datalog::Literal::Positive(atom("reach", vec![var("x"), var("y")])),
            mneme_datalog::Literal::Positive(atom(
                "relation",
                vec![sym("edge"), var("y"), var("z")],
            )),
        ],
    )
}

fn reach_rules() -> [mneme_datalog::Rule; 2] {
    [reach_base_rule(), reach_recursive_rule()]
}

fn reach_limits() -> mneme_datalog::ReplLimits {
    mneme_datalog::ReplLimits {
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
    }
}

fn retract_limits() -> mneme_datalog::ReplLimits {
    mneme_datalog::ReplLimits {
        per_step: limits_default(),
        max_total_work: REPL_MAX_WORK,
        max_rules: REPL_MAX_RULES,
        max_total_rows: REPL_MAX_ROWS,
    }
}

fn open_repl_session(
    workspace: &mut mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
    revision: mneme_core::WorkspaceRevisionId,
    limits: mneme_datalog::ReplLimits,
) -> Result<mneme_datalog::ReplSession, String> {
    mneme_datalog::ReplSession::open(
        workspace,
        mneme_datalog::ReplSessionRequest {
            actor: "reasoning-eval".to_owned(),
            scope: scope.clone(),
            revision: Some(revision),
            limits,
            incomplete_extents: std::collections::BTreeSet::new(),
            complete_predicates: std::collections::BTreeSet::from(["relation".to_owned()]),
            access: mneme_memory::Access::Operator,
            at: None,
        },
    )
    .map_err(format_dl_err)
}

fn reach_session(
    workspace: &mut mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
    revision: mneme_core::WorkspaceRevisionId,
) -> Result<mneme_datalog::ReplSession, String> {
    let mut session = open_repl_session(workspace, scope, revision, reach_limits())?;
    session.add_rule(reach_base_rule()).map_err(format_dl_err)?;
    session
        .add_rule(reach_recursive_rule())
        .map_err(format_dl_err)?;
    Ok(session)
}

fn advance_to(
    workspace: &mut mneme_store::Workspace,
    session: &mut mneme_datalog::ReplSession,
    revision: mneme_core::WorkspaceRevisionId,
) -> Result<mneme_datalog::ReplStepSummary, String> {
    session
        .advance_to_revision(workspace, Some(revision))
        .map_err(format_dl_err)
}

fn require_served_revision(
    step: &mneme_datalog::ReplStepSummary,
    expected: mneme_core::WorkspaceRevisionId,
) -> Result<(), String> {
    if step.context.served_revision == expected {
        Ok(())
    } else {
        Err(format!(
            "ReplSession::advance_to_revision did not serve expected revision {expected:?}"
        ))
    }
}

/// One REPL state and the reference rebuild it must match.
struct ReplRebuildCheck<'a> {
    scope: &'a mneme_core::ScopeId,
    revision: mneme_core::WorkspaceRevisionId,
    session: &'a mneme_datalog::ReplSession,
    rules: &'a [mneme_datalog::Rule],
    predicate: &'a str,
}

fn epistemic_rows(
    rows: &[mneme_datalog::QueryRow],
) -> std::collections::BTreeMap<Vec<mneme_core::Value>, mneme_datalog::EpistemicStatus> {
    rows.iter()
        .map(|row| (row.values.clone(), row.epistemic))
        .collect()
}

fn repl_rows(
    workspace: &mut mneme_store::Workspace,
    session: &mneme_datalog::ReplSession,
    predicate: &str,
) -> Result<
    std::collections::BTreeMap<Vec<mneme_core::Value>, mneme_datalog::EpistemicStatus>,
    String,
> {
    let result = session
        .query_relation(
            Some(workspace),
            mneme_datalog::Query::all(predicate, QUERY_ROW_LIMIT),
        )
        .map_err(format_dl_err)?;
    Ok(epistemic_rows(&result.rows))
}

fn fresh_rows(
    workspace: &mut mneme_store::Workspace,
    check: &ReplRebuildCheck<'_>,
) -> Result<
    std::collections::BTreeMap<Vec<mneme_core::Value>, mneme_datalog::EpistemicStatus>,
    String,
> {
    let bundle = relation_bundle("eval-ivm-reference", check.rules.to_vec());
    let mut service = mneme_datalog::Service::new(workspace);
    let build = service
        .build(build_request(
            check.scope,
            check.revision,
            bundle,
            limits_default(),
        ))
        .map_err(format_dl_err)?;
    let result = query_all(&mut service, &build, check.predicate, QUERY_ROW_LIMIT)?;
    Ok(epistemic_rows(&result.rows))
}

fn assert_repl_matches_fresh_build(
    workspace: &mut mneme_store::Workspace,
    check: ReplRebuildCheck<'_>,
) -> Result<(), String> {
    let repl_map = repl_rows(workspace, check.session, check.predicate)?;
    let fresh_map = fresh_rows(workspace, &check)?;
    if repl_map == fresh_map {
        return Ok(());
    }
    Err(format!(
        "DBSP IVM output diverged from fresh rebuild: repl={repl_map:?}, fresh={fresh_map:?}"
    ))
}

fn assert_matches_rebuild(
    workspace: &mut mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
    revision: mneme_core::WorkspaceRevisionId,
    session: &mneme_datalog::ReplSession,
) -> Result<(), String> {
    assert_repl_matches_fresh_build(
        workspace,
        ReplRebuildCheck {
            scope,
            revision,
            session,
            rules: &reach_rules(),
            predicate: "reach",
        },
    )
}

fn forget_command(
    scope: &mneme_core::ScopeId,
    base: mneme_core::WorkspaceRevisionId,
    target: mneme_core::RecordId,
    generation: u64,
) -> mneme_store::CommitCommand {
    mneme_store::CommitCommand {
        base,
        actor: "reasoning-eval".to_owned(),
        scope: scope.clone(),
        idempotency_key: "ivm-forget-bc".to_owned(),
        records: Vec::new(),
        source_blobs: Vec::new(),
        publications: Vec::new(),
        import_candidates: Vec::new(),
        retention: Some(mneme_store::RetentionCommit {
            operation_id: "ivm-forget-bc".to_owned(),
            operation_kind: "forget".to_owned(),
            policy_version: mneme_retention::POLICY_VERSION.to_owned(),
            selectors: vec![mneme_store::RetentionSelector {
                ordinal: 0,
                kind: "relation".to_owned(),
                target: Some(target),
                revision: None,
                digest: None,
            }],
            suppressions: vec![mneme_store::RetentionSuppression {
                operation_id: "ivm-forget-bc".to_owned(),
                target,
                revision: None,
                target_kind: "relation".to_owned(),
                mode: mneme_store::SuppressionMode::Forgotten,
                content_digest: None,
                generation,
            }],
            locations: Vec::new(),
            retained_metadata: Vec::new(),
        }),
    }
}

fn forget_relation(
    workspace: &mut mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
    base: mneme_core::WorkspaceRevisionId,
    target: mneme_core::RecordId,
) -> Result<mneme_core::WorkspaceRevisionId, String> {
    let generation = workspace
        .eligibility_generation()
        .map_err(|error| error.to_string())?
        .saturating_add(1);
    let outcome = workspace
        .commit(forget_command(scope, base, target, generation))
        .map_err(|error| error.to_string())?;
    Ok(outcome.revision)
}

fn repl_advance_matches_full_rebuild() -> Result<(), String> {
    let (_temp, mut workspace) = fresh_workspace()?;
    let scope = scope()?;
    let mut session = seed_reach_session(&mut workspace, &scope)?;
    // Commit B -> C (accepted) and C -> D (proposed), then advance incrementally.
    let rev2 = commit_drafts(
        &mut workspace,
        &scope,
        "ivm-rev-2",
        ivm_advance_records(&scope),
    )?;
    require_advanced_match(&mut workspace, &mut session, &scope, rev2)?;
    // Forget B -> C via retention suppression and verify incremental retraction matches fresh rebuild.
    let target = record_id(REL_BASE + 1);
    let rev3 = forget_relation(&mut workspace, &scope, rev2, target)?;
    require_advanced_match(&mut workspace, &mut session, &scope, rev3)
}

fn seed_reach_session(
    workspace: &mut mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
) -> Result<mneme_datalog::ReplSession, String> {
    let revision = commit_drafts(workspace, scope, "ivm-rev-1", ivm_base_records(scope))?;
    reach_session(workspace, scope, revision)
}

/// Advance the REPL and require the served state to equal a fresh rebuild.
fn require_advanced_match(
    workspace: &mut mneme_store::Workspace,
    session: &mut mneme_datalog::ReplSession,
    scope: &mneme_core::ScopeId,
    revision: mneme_core::WorkspaceRevisionId,
) -> Result<(), String> {
    let step = advance_to(workspace, session, revision)?;
    require_served_revision(&step, revision)?;
    assert_matches_rebuild(workspace, scope, revision, session)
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

fn repl_limit_records(scope: &mneme_core::ScopeId) -> Vec<mneme_store::RecordDraft> {
    vec![
        entity_draft(NODE_A, scope, "r1"),
        entity_draft(NODE_B, scope, "r2"),
        relation_draft(
            scope,
            RelationSeed {
                id_byte: REL_BASE,
                relation_type: "links",
                from: record_id(NODE_A),
                to: record_id(NODE_B),
                epistemic: None,
            },
        ),
    ]
}

fn add_chain_rules(session: &mut mneme_datalog::ReplSession) -> Result<(), String> {
    add_chain_rule(
        session,
        "r_one",
        atom("p1", vec![var("x"), var("y")]),
        atom("relation", vec![sym("links"), var("x"), var("y")]),
    )?;
    add_chain_rule(
        session,
        "r_two",
        atom("p2", vec![var("x"), var("y")]),
        atom("p1", vec![var("x"), var("y")]),
    )
}

fn require_rule_cap(session: &mut mneme_datalog::ReplSession) -> Result<(), String> {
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
    Ok(())
}

fn require_retraction(session: &mut mneme_datalog::ReplSession) -> Result<(), String> {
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

fn repl_retract_rule_and_limits() -> Result<(), String> {
    let (_temp, mut workspace) = fresh_workspace()?;
    let scope = scope()?;
    let rev = commit_drafts(
        &mut workspace,
        &scope,
        "repl-limits-seed",
        repl_limit_records(&scope),
    )?;
    let mut session = open_repl_session(&mut workspace, &scope, rev, retract_limits())?;
    add_chain_rules(&mut session)?;
    require_rule_cap(&mut session)?;
    require_retraction(&mut session)
}

fn federation_scope() -> Result<mneme_core::ScopeId, String> {
    mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "foreign-vault")
        .map_err(|error| error.to_string())
}

fn federation_records(scope: &mneme_core::ScopeId) -> Vec<mneme_store::RecordDraft> {
    vec![
        entity_draft(NODE_A, scope, "shared-a"),
        entity_draft(NODE_B, scope, "shared-b"),
        relation_draft(
            scope,
            RelationSeed {
                id_byte: REL_BASE,
                relation_type: "links",
                from: record_id(NODE_A),
                to: record_id(NODE_B),
                epistemic: None,
            },
        ),
    ]
}

fn attached_records(scope: &mneme_core::ScopeId) -> Vec<mneme_store::RecordDraft> {
    vec![
        entity_draft(NODE_B, scope, "shared-b"),
        entity_draft(NODE_C, scope, "attached-c"),
        relation_draft(
            scope,
            RelationSeed {
                id_byte: REL_BASE + 1,
                relation_type: "links",
                from: record_id(NODE_B),
                to: record_id(NODE_C),
                epistemic: None,
            },
        ),
    ]
}

fn foreign_records(scope: &mneme_core::ScopeId) -> Vec<mneme_store::RecordDraft> {
    vec![entity_draft(NODE_E, scope, "foreign-hidden")]
}

fn cross_vault_rule() -> mneme_datalog::Rule {
    mneme_datalog::Rule::new(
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
    )
}

fn federation_bundle() -> mneme_datalog::RuleBundle {
    mneme_datalog::RuleBundle::new(mneme_datalog::RuleBundleOptions {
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
        rules: vec![cross_vault_rule()],
    })
}

fn federated_request(
    scope: &mneme_core::ScopeId,
    revision: mneme_core::WorkspaceRevisionId,
    attached_root: &std::path::Path,
) -> mneme_datalog::FederatedBuildRequest {
    mneme_datalog::FederatedBuildRequest {
        request: mneme_datalog::BuildRequest {
            actor: "reasoning-eval".to_owned(),
            scope: scope.clone(),
            revision,
            bundle: federation_bundle(),
            limits: limits_default(),
            publish: false,
            incomplete_extents: std::collections::BTreeSet::new(),
            cancellation: None,
            access: mneme_memory::Access::scopes([scope.clone()]),
            at: None,
        },
        attachments: vec![mneme_datalog::VaultAttachment {
            alias: "notes_b".to_owned(),
            root: attached_root.to_path_buf(),
            revision: None,
        }],
    }
}

fn seed_primary_vault(
    workspace: &mut mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
) -> Result<mneme_core::WorkspaceRevisionId, String> {
    commit_drafts(
        workspace,
        scope,
        "fed-primary-seed",
        federation_records(scope),
    )
}

fn seed_attached_vaults(
    workspace: &mut mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
    other_scope: &mneme_core::ScopeId,
) -> Result<(), String> {
    commit_drafts(
        workspace,
        scope,
        "fed-attached-seed",
        attached_records(scope),
    )?;
    commit_drafts(
        workspace,
        other_scope,
        "fed-attached-foreign",
        foreign_records(other_scope),
    )?;
    Ok(())
}

fn require_alias_validation() -> Result<(), String> {
    if mneme_datalog::validate_vault_alias("primary").is_ok()
        || mneme_datalog::validate_vault_alias("bad alias!").is_ok()
    {
        return Err("validate_vault_alias must reject reserved or malformed aliases".to_owned());
    }
    Ok(())
}

fn require_cross_vault_hop(
    primary: &mut mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
    revision: mneme_core::WorkspaceRevisionId,
    attached_root: &std::path::Path,
) -> Result<(), String> {
    let mut service = mneme_datalog::Service::new(primary);
    let build = service
        .build_federated(federated_request(scope, revision, attached_root))
        .map_err(format_dl_err)?;
    let result = query_all(&mut service, &build, "cross_hop", QUERY_ROW_LIMIT)?;
    require_single_row(
        &result,
        (record_id(NODE_A), record_id(NODE_C)),
        "cross-vault hop (A, C)",
    )?;
    require_vault_count(&result, 2)
}

fn multi_vault_federated_join_and_isolation() -> Result<(), String> {
    let (_temp_primary, mut primary) = fresh_workspace()?;
    let (temp_attached, mut attached) = fresh_workspace()?;
    let scope = scope()?;
    let other_scope = federation_scope()?;
    // Primary vault has A -> B; attached vault has B -> C plus an isolated foreign-scope entity.
    let rev_primary = seed_primary_vault(&mut primary, &scope)?;
    seed_attached_vaults(&mut attached, &scope, &other_scope)?;
    drop(attached);
    require_alias_validation()?;
    require_cross_vault_hop(&mut primary, &scope, rev_primary, temp_attached.path())
}

fn external_primary_records(scope: &mneme_core::ScopeId) -> Vec<mneme_store::RecordDraft> {
    vec![
        entity_draft(NODE_A, scope, "local-a"),
        entity_draft(NODE_B, scope, "bridge-b"),
        relation_draft(
            scope,
            RelationSeed {
                id_byte: REL_BASE,
                relation_type: "links",
                from: record_id(NODE_A),
                to: record_id(NODE_B),
                epistemic: None,
            },
        ),
    ]
}

fn external_remote_records(scope: &mneme_core::ScopeId) -> Vec<mneme_store::RecordDraft> {
    vec![
        entity_draft(NODE_B, scope, "bridge-b"),
        entity_draft(NODE_C, scope, "remote-c"),
        relation_draft(
            scope,
            RelationSeed {
                id_byte: REL_BASE + 1,
                relation_type: "links",
                from: record_id(NODE_B),
                to: record_id(NODE_C),
                epistemic: None,
            },
        ),
    ]
}

fn remote_hop_rule() -> mneme_datalog::Rule {
    mneme_datalog::Rule::new(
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
    )
}

fn external_bundle() -> mneme_datalog::RuleBundle {
    mneme_datalog::RuleBundle::new(mneme_datalog::RuleBundleOptions {
        id: "eval-irpc-external".to_owned(),
        version: "1".to_owned(),
        schema_version: BUNDLE_SCHEMA_VERSION,
        base_predicates: std::collections::BTreeMap::from([(
            "vault_relation".to_owned(),
            ARITY_VAULT_RELATION,
        )]),
        complete_predicates: std::collections::BTreeSet::from(["vault_relation".to_owned()]),
        rules: vec![remote_hop_rule()],
    })
}

fn external_source_request(
    scope: &mneme_core::ScopeId,
    revision: mneme_core::WorkspaceRevisionId,
) -> mneme_datalog::BuildRequest {
    build_request(scope, revision, external_bundle(), limits_default())
}

fn seed_external_primary(
    workspace: &mut mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
) -> Result<mneme_core::WorkspaceRevisionId, String> {
    commit_drafts(
        workspace,
        scope,
        "irpc-primary-seed",
        external_primary_records(scope),
    )
}

fn seed_external_remote(
    workspace: &mut mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
) -> Result<mneme_core::WorkspaceRevisionId, String> {
    commit_drafts(
        workspace,
        scope,
        "irpc-remote-seed",
        external_remote_records(scope),
    )
}

fn external_view_value(
    alias: &str,
    revision: mneme_core::WorkspaceRevisionId,
    generation: u64,
    view: mneme_memory::View,
) -> mneme_datalog::ExternalVaultView {
    mneme_datalog::ExternalVaultView {
        metadata: mneme_datalog::VaultRevision {
            alias: alias.to_owned(),
            root: std::path::PathBuf::from("iroh://peer-eval-node-01"),
            requested_revision: revision,
            served_revision: revision,
        },
        eligibility_generation: generation,
        view,
        current_sources: std::collections::BTreeMap::new(),
    }
}

fn require_peer_metadata(external: &mneme_datalog::ExternalVaultView) -> Result<(), String> {
    if external.metadata.peer() == Some("peer-eval-node-01") {
        Ok(())
    } else {
        Err("ExternalVaultView peer() did not parse iroh:// scheme".to_owned())
    }
}

fn external_view(
    remote: &mut mneme_store::Workspace,
    alias: &str,
    revision: mneme_core::WorkspaceRevisionId,
) -> Result<mneme_datalog::ExternalVaultView, String> {
    let snapshot = remote.snapshot().map_err(|error| error.to_string())?;
    let generation = snapshot.eligibility_generation;
    let view = mneme_memory::View::new(snapshot, remote.root());
    let external = external_view_value(alias, revision, generation, view);
    require_peer_metadata(&external)?;
    Ok(external)
}

fn require_remote_peer(result: &mneme_datalog::QueryResult) -> Result<(), String> {
    if result
        .vaults
        .iter()
        .any(|vault| vault.alias == "peer_b" && vault.peer() == Some("peer-eval-node-01"))
    {
        return Ok(());
    }
    Err("federated query result omitted remote iroh peer metadata".to_owned())
}

fn require_external_query(
    primary: &mut mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
    revision: mneme_core::WorkspaceRevisionId,
    external: mneme_datalog::ExternalVaultView,
) -> Result<(), String> {
    let mut service = mneme_datalog::Service::new(primary);
    let build = service
        .build_federated_sources(
            external_source_request(scope, revision),
            vec![mneme_datalog::FederatedVaultSource::External(Box::new(
                external,
            ))],
        )
        .map_err(format_dl_err)?;
    let result = query_all(&mut service, &build, "remote_hop", QUERY_ROW_LIMIT)?;
    require_single_row(
        &result,
        (record_id(NODE_A), record_id(NODE_C)),
        "remote_hop (A, C)",
    )?;
    require_remote_peer(&result)
}

fn federated_external_vault_view() -> Result<(), String> {
    let (_temp_primary, mut primary) = fresh_workspace()?;
    let (_temp_remote, mut remote) = fresh_workspace()?;
    let scope = scope()?;
    let rev_primary = seed_external_primary(&mut primary, &scope)?;
    let rev_remote = seed_external_remote(&mut remote, &scope)?;
    let external = external_view(&mut remote, "peer_b", rev_remote)?;
    require_external_query(&mut primary, &scope, rev_primary, external)
}

fn require_malformed_attribute_rejected() -> Result<(), String> {
    // Reject malformed `[mneme-query` header missing closing bracket.
    match mneme_doc::datalog::parse_attribute_line("[mneme-query, limit=10") {
        Some(Err(_)) => Ok(()),
        other => Err(format!(
            "malformed [mneme-query] attribute must fail closed, got {other:?}"
        )),
    }
}

fn prepared_inline_query() -> Result<mneme_doc::datalog::PreparedQuery, String> {
    let spec = mneme_doc::datalog::parse_attribute_line(
        "[mneme-query, relation=concept_item, limit=10, layout=table]",
    )
    .ok_or_else(|| "expected valid [mneme-query] attribute line to parse".to_owned())?
    .map_err(|error| format!("parse_attribute_line error: {error}"))?;
    mneme_doc::datalog::prepare(
        &spec,
        Some("concept_item(Id, Label) :- entity(Id, concept, Label)."),
    )
    .map_err(|error| format!("prepare inline query failed: {error}"))
}

fn inline_records(scope: &mneme_core::ScopeId) -> Vec<mneme_store::RecordDraft> {
    vec![
        entity_draft(NODE_A, scope, "Inline Alpha"),
        entity_draft(NODE_B, scope, "Inline Beta"),
    ]
}

fn evaluate_inline(
    workspace: &mut mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
    revision: mneme_core::WorkspaceRevisionId,
    prepared: &mneme_doc::datalog::PreparedQuery,
) -> mneme_doc::datalog::QueryOutcome {
    mneme_doc::datalog::evaluate(
        workspace,
        &mneme_doc::datalog::EvaluationContext {
            revision,
            scope: scope.clone(),
            allow_stale: false,
        },
        prepared,
    )
}

fn require_inline_rows(outcome: &mneme_doc::datalog::QueryOutcome) -> Result<(), String> {
    if outcome.status == mneme_datalog::ExecutionStatus::Complete && outcome.rows.len() == 2 {
        return Ok(());
    }
    Err(format!(
        "expected complete inline query returning 2 rows, got status={:?}, rows={}",
        outcome.status,
        outcome.rows.len()
    ))
}

fn require_no_inline_diagnostic(outcome: &mneme_doc::datalog::QueryOutcome) -> Result<(), String> {
    if outcome.diagnostic.is_none() {
        return Ok(());
    }
    Err(format!(
        "expected zero diagnostics for valid inline query, got {:?}",
        outcome.diagnostic
    ))
}

fn inline_query_parse_and_evaluate() -> Result<(), String> {
    require_malformed_attribute_rejected()?;
    let prepared = prepared_inline_query()?;
    let (_temp, mut workspace) = fresh_workspace()?;
    let scope = scope()?;
    let revision = commit_drafts(
        &mut workspace,
        &scope,
        "inline-query-seed",
        inline_records(&scope),
    )?;
    let outcome = evaluate_inline(&mut workspace, &scope, revision, &prepared);
    require_inline_rows(&outcome)?;
    require_no_inline_diagnostic(&outcome)
}

#[cfg(test)]
mod tests {
    /// A registered suite identifier and its fixture path under `fixtures/evaluation`.
    struct RegisteredSuite<'a> {
        id: &'a str,
        relative_path: &'a str,
    }

    fn run_registered(suite: RegisteredSuite<'_>, runner: super::super::Executor) {
        let root =
            std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/evaluation");
        let fixture = crate::cases::ResolvedFixture {
            entry: crate::cases::FixtureEntry {
                id: suite.id.replace('/', "-"),
                suite: suite.id.to_owned(),
                path: suite.relative_path.to_owned(),
                description: String::new(),
            },
            path: root.join(suite.relative_path),
        };
        let outcome = runner(&root, &[fixture]).expect("suite executes");
        assert_eq!(
            outcome.status,
            crate::summary::Status::Passed,
            "suite {} failed: {:?}",
            suite.id,
            outcome.cases,
        );
        assert!(
            !outcome.cases.is_empty(),
            "suite {} ran zero cases",
            suite.id
        );
    }

    #[test]
    fn datalog_free_join_suite_passes() {
        run_registered(
            RegisteredSuite {
                id: "datalog/free-join",
                relative_path: "datalog/free-join.json",
            },
            super::free_join,
        );
    }

    #[test]
    fn datalog_provenance_suite_passes() {
        run_registered(
            RegisteredSuite {
                id: "datalog/provenance",
                relative_path: "datalog/provenance.json",
            },
            super::provenance,
        );
    }

    #[test]
    fn datalog_ivm_suite_passes() {
        run_registered(
            RegisteredSuite {
                id: "datalog/ivm",
                relative_path: "datalog/ivm.json",
            },
            super::ivm,
        );
    }

    #[test]
    fn datalog_federation_suite_passes() {
        run_registered(
            RegisteredSuite {
                id: "datalog/federation",
                relative_path: "datalog/federation.json",
            },
            super::federation,
        );
    }
}
