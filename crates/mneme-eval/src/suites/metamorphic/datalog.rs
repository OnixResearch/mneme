//! Metamorphic and Ternary Logic Partitioning (TLP) suites for `mneme-datalog`:
//! 4. Conjunct/Rule Permutation & alpha-Renaming Invariance (naive/semi-naive & Free Join)
//! 5. Ternary Logic Partitioning (TLP) under `Complete` coverage
//! 6. Federation Sharding Invariance (single vault vs primary + attached vaults)

const SCOPE: &str = "project:cedar";
const ACTOR: &str = "metamorphic-datalog";
const QUERY_LIMIT: usize = 500;
const DATALOG_MAX_WORK: u64 = 200_000;
const DATALOG_MAX_TIME_MS: u128 = 4_000;
const DATALOG_MAX_ROWS: usize = 2_000;
const DATALOG_MAX_SUPPORTS: usize = 8;
const DATALOG_MAX_RECURSION: usize = 32;

fn limits() -> mneme_datalog::Limits {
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

fn int_const(val: i64) -> mneme_datalog::Term {
    mneme_datalog::Term::constant(mneme_core::Value::integer(val))
}

fn commit_records(
    workspace: &mut mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
    key: &str,
    records: Vec<mneme_store::RecordDraft>,
    source_blobs: Vec<mneme_store::SourceBlobDraft>,
) -> Result<(), String> {
    if records.is_empty() && source_blobs.is_empty() {
        return Ok(());
    }
    let base = workspace
        .current_revision()
        .map_err(|error| error.to_string())?;
    workspace
        .commit(mneme_store::CommitCommand {
            base,
            actor: ACTOR.to_owned(),
            scope: scope.clone(),
            idempotency_key: key.to_owned(),
            records,
            source_blobs,
            publications: Vec::new(),
            import_candidates: Vec::new(),
            retention: None,
        })
        .map(|_| ())
        .map_err(|error| error.to_string())
}

fn format_error(error: mneme_datalog::Error) -> String {
    match error {
        mneme_datalog::Error::InvalidBundle(diagnostics) => {
            format!("rule bundle is invalid: {diagnostics:?}")
        }
        other => other.to_string(),
    }
}

fn build_projection(
    workspace: &mut mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
    bundle: mneme_datalog::RuleBundle,
    incomplete_extents: std::collections::BTreeSet<String>,
) -> Result<mneme_datalog::Build, String> {
    let revision = workspace
        .current_revision()
        .map_err(|error| error.to_string())?;
    let mut service = mneme_datalog::Service::new(workspace);
    service
        .build(mneme_datalog::BuildRequest {
            actor: ACTOR.to_owned(),
            scope: scope.clone(),
            revision,
            bundle,
            limits: limits(),
            publish: false,
            incomplete_extents,
            cancellation: None,
            access: mneme_memory::Access::Operator,
            at: None,
        })
        .map_err(format_error)
}

fn query_tuples(
    workspace: &mut mneme_store::Workspace,
    build: &mneme_datalog::Build,
    predicate: &str,
) -> Result<
    (
        mneme_datalog::QueryResult,
        std::collections::BTreeSet<Vec<mneme_core::Value>>,
    ),
    String,
> {
    let mut service = mneme_datalog::Service::new(workspace);
    let result = service
        .query_build(build, mneme_datalog::Query::all(predicate, QUERY_LIMIT))
        .map_err(|error| error.to_string())?;
    let tuples = result
        .rows
        .iter()
        .map(|row| row.values.clone())
        .collect::<std::collections::BTreeSet<_>>();
    Ok((result, tuples))
}

fn rename_term(
    term: &mneme_datalog::Term,
    mapping: &std::collections::BTreeMap<String, String>,
) -> mneme_datalog::Term {
    match term {
        mneme_datalog::Term::Variable(name) => {
            let renamed = mapping.get(name).cloned().unwrap_or_else(|| name.clone());
            mneme_datalog::Term::Variable(renamed)
        }
        mneme_datalog::Term::Constant(value) => mneme_datalog::Term::Constant(value.clone()),
    }
}

fn rename_atom(
    target: &mneme_datalog::Atom,
    mapping: &std::collections::BTreeMap<String, String>,
) -> mneme_datalog::Atom {
    mneme_datalog::Atom::new(
        target.predicate.clone(),
        target
            .terms
            .iter()
            .map(|term| rename_term(term, mapping))
            .collect(),
    )
}

fn collect_atom_vars(target: &mneme_datalog::Atom, vars: &mut std::collections::BTreeSet<String>) {
    for term in &target.terms {
        if let mneme_datalog::Term::Variable(name) = term {
            vars.insert(name.clone());
        }
    }
}

fn collect_rule_vars(rule: &mneme_datalog::Rule) -> std::collections::BTreeSet<String> {
    let mut vars = std::collections::BTreeSet::new();
    collect_atom_vars(&rule.head, &mut vars);
    for lit in &rule.body {
        match lit {
            mneme_datalog::Literal::Positive(a)
            | mneme_datalog::Literal::Negative(a)
            | mneme_datalog::Literal::DiamondMinus { atom: a, .. }
            | mneme_datalog::Literal::BoxMinus { atom: a, .. } => {
                collect_atom_vars(a, &mut vars);
            }
            mneme_datalog::Literal::Since {
                maintained,
                trigger,
                ..
            } => {
                collect_atom_vars(maintained, &mut vars);
                collect_atom_vars(trigger, &mut vars);
            }
            mneme_datalog::Literal::Allen { left, right, .. } => {
                collect_atom_vars(left, &mut vars);
                collect_atom_vars(right, &mut vars);
            }
            mneme_datalog::Literal::Compare { left, right, .. } => {
                if let mneme_datalog::Term::Variable(name) = left {
                    vars.insert(name.clone());
                }
                if let mneme_datalog::Term::Variable(name) = right {
                    vars.insert(name.clone());
                }
            }
            mneme_datalog::Literal::Aggregate { input, output, .. } => {
                if let mneme_datalog::Term::Variable(name) = input {
                    vars.insert(name.clone());
                }
                vars.insert(output.clone());
            }
            mneme_datalog::Literal::Forbidden(_) => {}
        }
    }
    vars
}

fn permute_and_alpha_rename_bundle(
    original: &mneme_datalog::RuleBundle,
    rng: &mut super::SeededRng,
    fault: super::FaultInjection,
) -> mneme_datalog::RuleBundle {
    let mut rules = Vec::with_capacity(original.rules.len());
    for (rule_idx, rule) in original.rules.iter().enumerate() {
        let orig_vars: Vec<String> = collect_rule_vars(rule).into_iter().collect();
        let mut fresh_names: Vec<String> = (0..orig_vars.len())
            .map(|i| format!("alpha_{rule_idx}_{i}"))
            .collect();
        rng.shuffle(&mut fresh_names);
        let mapping: std::collections::BTreeMap<String, String> =
            orig_vars.into_iter().zip(fresh_names).collect();

        let mut head = rename_atom(&rule.head, &mapping);
        if fault == super::FaultInjection::JoinColumnSwap
            && head.predicate == "tri"
            && head.terms.len() >= 2
        {
            head.terms.swap(0, 1);
        }

        let mut body: Vec<mneme_datalog::Literal> = rule
            .body
            .iter()
            .map(|lit| match lit {
                mneme_datalog::Literal::Positive(a) => {
                    mneme_datalog::Literal::Positive(rename_atom(a, &mapping))
                }
                mneme_datalog::Literal::Negative(a) => {
                    mneme_datalog::Literal::Negative(rename_atom(a, &mapping))
                }
                mneme_datalog::Literal::Compare { op, left, right } => {
                    mneme_datalog::Literal::Compare {
                        op: *op,
                        left: rename_term(left, &mapping),
                        right: rename_term(right, &mapping),
                    }
                }
                mneme_datalog::Literal::Aggregate {
                    function,
                    input,
                    output,
                } => mneme_datalog::Literal::Aggregate {
                    function: *function,
                    input: rename_term(input, &mapping),
                    output: mapping
                        .get(output)
                        .cloned()
                        .unwrap_or_else(|| output.clone()),
                },
                mneme_datalog::Literal::DiamondMinus {
                    atom,
                    lower_ns,
                    upper_ns,
                } => mneme_datalog::Literal::DiamondMinus {
                    atom: rename_atom(atom, &mapping),
                    lower_ns: *lower_ns,
                    upper_ns: *upper_ns,
                },
                mneme_datalog::Literal::BoxMinus {
                    atom,
                    lower_ns,
                    upper_ns,
                } => mneme_datalog::Literal::BoxMinus {
                    atom: rename_atom(atom, &mapping),
                    lower_ns: *lower_ns,
                    upper_ns: *upper_ns,
                },
                mneme_datalog::Literal::Since {
                    maintained,
                    trigger,
                    lower_ns,
                    upper_ns,
                } => mneme_datalog::Literal::Since {
                    maintained: rename_atom(maintained, &mapping),
                    trigger: rename_atom(trigger, &mapping),
                    lower_ns: *lower_ns,
                    upper_ns: *upper_ns,
                },
                mneme_datalog::Literal::Allen {
                    relation,
                    left,
                    right,
                } => mneme_datalog::Literal::Allen {
                    relation: *relation,
                    left: rename_atom(left, &mapping),
                    right: rename_atom(right, &mapping),
                },
                mneme_datalog::Literal::Forbidden(name) => {
                    mneme_datalog::Literal::Forbidden(name.clone())
                }
            })
            .collect();
        rng.shuffle(&mut body);
        rules.push(mneme_datalog::Rule::new(
            format!("{}_perm", rule.id),
            head,
            body,
        ));
    }
    rng.shuffle(&mut rules);
    mneme_datalog::RuleBundle::new(mneme_datalog::RuleBundleOptions {
        id: format!("{}-permuted", original.id),
        version: original.version.clone(),
        schema_version: original.schema_version,
        base_predicates: original.base_predicates.clone(),
        complete_predicates: original.complete_predicates.clone(),
        rules,
    })
}

fn graph_rule_bundle() -> mneme_datalog::RuleBundle {
    mneme_datalog::RuleBundle::new(mneme_datalog::RuleBundleOptions {
        id: "mr4-graph".to_owned(),
        version: "1".to_owned(),
        schema_version: 3,
        base_predicates: std::collections::BTreeMap::from([
            ("entity".to_owned(), 3),
            ("relation".to_owned(), 3),
        ]),
        complete_predicates: std::collections::BTreeSet::from([
            "entity".to_owned(),
            "relation".to_owned(),
            "blocked".to_owned(),
        ]),
        rules: vec![
            // Single-atom rule (planned/naive evaluation path).
            mneme_datalog::Rule::new(
                "base_edge",
                atom("edge", vec![var("x"), var("y")]),
                vec![mneme_datalog::Literal::Positive(atom(
                    "relation",
                    vec![sym("depends"), var("x"), var("y")],
                ))],
            ),
            mneme_datalog::Rule::new(
                "blocked_node",
                atom("blocked", vec![var("x")]),
                vec![mneme_datalog::Literal::Positive(atom(
                    "relation",
                    vec![sym("blocks"), var("x"), var("y")],
                ))],
            ),
            // Recursive reachability (semi-naive + 2-way Free Join).
            mneme_datalog::Rule::new(
                "path_base",
                atom("path", vec![var("x"), var("y")]),
                vec![mneme_datalog::Literal::Positive(atom(
                    "edge",
                    vec![var("x"), var("y")],
                ))],
            ),
            mneme_datalog::Rule::new(
                "path_step",
                atom("path", vec![var("x"), var("y")]),
                vec![
                    mneme_datalog::Literal::Positive(atom("path", vec![var("x"), var("z")])),
                    mneme_datalog::Literal::Positive(atom("edge", vec![var("z"), var("y")])),
                ],
            ),
            // 3-way cyclic triangle join (worst-case optimal Free Join trie intersection).
            mneme_datalog::Rule::new(
                "triangle",
                atom("tri", vec![var("x"), var("y"), var("z")]),
                vec![
                    mneme_datalog::Literal::Positive(atom("edge", vec![var("x"), var("y")])),
                    mneme_datalog::Literal::Positive(atom("edge", vec![var("y"), var("z")])),
                    mneme_datalog::Literal::Positive(atom("edge", vec![var("z"), var("x")])),
                    mneme_datalog::Literal::Compare {
                        op: mneme_datalog::CompareOp::Ne,
                        left: var("x"),
                        right: var("y"),
                    },
                ],
            ),
            // Stratified negation + inequality over recursive relation.
            mneme_datalog::Rule::new(
                "open_reach",
                atom("open_reach", vec![var("x"), var("y")]),
                vec![
                    mneme_datalog::Literal::Positive(atom("path", vec![var("x"), var("y")])),
                    mneme_datalog::Literal::Negative(atom("blocked", vec![var("y")])),
                    mneme_datalog::Literal::Compare {
                        op: mneme_datalog::CompareOp::Ne,
                        left: var("x"),
                        right: var("y"),
                    },
                ],
            ),
        ],
    })
}

/// MR4: Permuting rule order, permuting body conjuncts, and alpha-renaming
/// variables must preserve derived tuple sets and coverage across naive,
/// semi-naive recursive, and 3-way cyclic Free Join rules.
pub fn verify_permutation_and_alpha_renaming(
    seeds: u64,
    fault: super::FaultInjection,
) -> Result<super::RelationReport, String> {
    let scope = super::scope_label(SCOPE)?;
    let base_bundle = graph_rule_bundle();

    for seed in 0..seeds {
        let mut rng = super::SeededRng::new(seed.wrapping_mul(53).wrapping_add(4));
        let (_temp, mut workspace) = super::fresh_workspace()?;
        let node_count = rng.range_usize(5, 8);
        let mut nodes = Vec::with_capacity(node_count);
        // Entity drafts plus at most 13 seeded edge drafts and 2 blocking edge drafts.
        let mut drafts = Vec::with_capacity(node_count.saturating_add(15));
        for idx in 0..node_count {
            let idx_u32 = u32::try_from(idx).map_err(|_| "node overflow".to_owned())?;
            let id = super::seeded_record_id(seed, 0x10, idx_u32);
            nodes.push(id);
            drafts.push(mneme_store::RecordDraft {
                schema_version: 1,
                kind: mneme_core::RecordKind::Entity,
                record_id: id,
                revision_id: super::seeded_revision_id(seed, 0x11, idx_u32),
                predecessor: None,
                scope: scope.clone(),
                payload: super::entity_payload("node", &format!("N{idx}")),
            });
        }

        // Seed at least one directed triangle (0 -> 1 -> 2 -> 0) so Free Join `tri` is non-empty,
        // plus seeded random edges and blocking edges.
        let mut edges = vec![(0_usize, 1_usize), (1, 2), (2, 0)];
        let extra_edges = rng.range_usize(5, 11);
        for _ in 0..extra_edges {
            let a = rng.range_usize(0, node_count);
            let b = rng.range_usize(0, node_count);
            edges.push((a, b));
        }
        let mut edge_ord = 0_u32;
        for (a, b) in edges {
            drafts.push(mneme_store::RecordDraft {
                schema_version: 1,
                kind: mneme_core::RecordKind::Relation,
                record_id: super::seeded_record_id(seed, 0x20, edge_ord),
                revision_id: super::seeded_revision_id(seed, 0x21, edge_ord),
                predecessor: None,
                scope: scope.clone(),
                payload: super::relation_payload("depends", nodes[a], nodes[b]),
            });
            edge_ord += 1;
        }
        let block_count = rng.range_usize(1, 3);
        for _ in 0..block_count {
            let a = rng.range_usize(0, node_count);
            let b = rng.range_usize(0, node_count);
            drafts.push(mneme_store::RecordDraft {
                schema_version: 1,
                kind: mneme_core::RecordKind::Relation,
                record_id: super::seeded_record_id(seed, 0x22, edge_ord),
                revision_id: super::seeded_revision_id(seed, 0x23, edge_ord),
                predecessor: None,
                scope: scope.clone(),
                payload: super::relation_payload("blocks", nodes[a], nodes[b]),
            });
            edge_ord += 1;
        }
        commit_records(&mut workspace, &scope, "mr4-graph", drafts, Vec::new())?;

        let transformed = permute_and_alpha_rename_bundle(&base_bundle, &mut rng, fault);
        let build_a = build_projection(
            &mut workspace,
            &scope,
            base_bundle.clone(),
            std::collections::BTreeSet::new(),
        )?;
        let build_b = build_projection(
            &mut workspace,
            &scope,
            transformed,
            std::collections::BTreeSet::new(),
        )?;

        for pred in ["edge", "path", "tri", "open_reach"] {
            let (res_a, set_a) = query_tuples(&mut workspace, &build_a, pred)?;
            let (res_b, set_b) = query_tuples(&mut workspace, &build_b, pred)?;
            if res_a.status != res_b.status {
                return Err(format!(
                    "MR4 status mismatch on seed {seed} pred {pred}: {:?} vs {:?}",
                    res_a.status, res_b.status
                ));
            }
            if set_a != set_b {
                return Err(format!(
                    "MR4 permutation/alpha-renaming violated on seed {seed} pred {pred}: base={} tuples vs transformed={} tuples",
                    set_a.len(),
                    set_b.len()
                ));
            }
        }
    }

    Ok(super::RelationReport {
        relation: "datalog/permutation-and-alpha-renaming",
        seeds_run: seeds,
    })
}

fn tlp_rule_bundle(threshold: i64, fault: super::FaultInjection) -> mneme_datalog::RuleBundle {
    let pos_op = match fault {
        super::FaultInjection::TlpBoundaryDrop => mneme_datalog::CompareOp::Gt,
        _ => mneme_datalog::CompareOp::Ge,
    };
    mneme_datalog::RuleBundle::new(mneme_datalog::RuleBundleOptions {
        id: "mr5-tlp".to_owned(),
        version: "1".to_owned(),
        schema_version: 3,
        base_predicates: std::collections::BTreeMap::from([
            ("entity".to_owned(), 3),
            ("assertion".to_owned(), 4),
        ]),
        complete_predicates: std::collections::BTreeSet::from([
            "entity".to_owned(),
            "assertion".to_owned(),
            "has_priority".to_owned(),
        ]),
        rules: vec![
            // Q(true): complete domain of item entities.
            mneme_datalog::Rule::new(
                "domain",
                atom("q_true", vec![var("x")]),
                vec![mneme_datalog::Literal::Positive(atom(
                    "entity",
                    vec![var("x"), sym("item"), var("label")],
                ))],
            ),
            // Predicate definedness: entity has at least one accepted `priority` assertion.
            mneme_datalog::Rule::new(
                "has_p",
                atom("has_priority", vec![var("x")]),
                vec![mneme_datalog::Literal::Positive(atom(
                    "assertion",
                    vec![var("x"), sym("priority"), var("v"), var("aid")],
                ))],
            ),
            // Q(P): priority >= threshold
            mneme_datalog::Rule::new(
                "q_pos",
                atom("q_pos", vec![var("x")]),
                vec![
                    mneme_datalog::Literal::Positive(atom("q_true", vec![var("x")])),
                    mneme_datalog::Literal::Positive(atom(
                        "assertion",
                        vec![var("x"), sym("priority"), var("v"), var("aid")],
                    )),
                    mneme_datalog::Literal::Compare {
                        op: pos_op,
                        left: var("v"),
                        right: int_const(threshold),
                    },
                ],
            ),
            // Q(!P): priority < threshold (defined and does not satisfy P)
            mneme_datalog::Rule::new(
                "q_neg",
                atom("q_neg", vec![var("x")]),
                vec![
                    mneme_datalog::Literal::Positive(atom("q_true", vec![var("x")])),
                    mneme_datalog::Literal::Positive(atom(
                        "assertion",
                        vec![var("x"), sym("priority"), var("v"), var("aid")],
                    )),
                    mneme_datalog::Literal::Compare {
                        op: mneme_datalog::CompareOp::Lt,
                        left: var("v"),
                        right: int_const(threshold),
                    },
                ],
            ),
            // Q(P missing): no priority assertion present
            mneme_datalog::Rule::new(
                "q_missing",
                atom("q_missing", vec![var("x")]),
                vec![
                    mneme_datalog::Literal::Positive(atom("q_true", vec![var("x")])),
                    mneme_datalog::Literal::Negative(atom("has_priority", vec![var("x")])),
                ],
            ),
        ],
    })
}

/// MR5: Ternary Logic Partitioning (TLP) under `Complete` coverage:
/// `Q(P) U Q(!P) U Q(P missing) == Q(true)` and all three partitions are
/// pairwise disjoint; when `assertion` is marked incomplete, negated partitions
/// must NOT claim `Complete` coverage.
pub fn verify_ternary_logic_partitioning(
    seeds: u64,
    fault: super::FaultInjection,
) -> Result<super::RelationReport, String> {
    let scope = super::scope_label(SCOPE)?;

    for seed in 0..seeds {
        let mut rng = super::SeededRng::new(seed.wrapping_mul(71).wrapping_add(5));
        let (_temp, mut workspace) = super::fresh_workspace()?;
        let threshold = rng.range_i64(2, 6);
        let entity_count = rng.range_usize(6, 11);

        let source_text = "Seeded TLP priority attributes source.";
        let source_id = super::seeded_record_id(seed, 0x05, 0);
        let source_rev = super::seeded_revision_id(seed, 0x06, 0);
        let (source_rec, source_blob) = mneme_memory::build_source(
            source_id,
            source_rev,
            &scope,
            mneme_memory::SourceOptions {
                bytes: source_text.as_bytes(),
                media_type: "text/plain",
                entity: None,
                path_hint: Some("tlp/source.txt"),
            },
        )
        .map_err(|error| error.to_string())?;

        let mut initial_records = vec![source_rec];
        // At most one proposed assertion per entity.
        let mut assertions_to_accept = Vec::with_capacity(entity_count);

        for idx in 0..entity_count {
            let idx_u32 = u32::try_from(idx).map_err(|_| "entity overflow".to_owned())?;
            let entity_id = super::seeded_record_id(seed, 0x10, idx_u32);
            initial_records.push(mneme_store::RecordDraft {
                schema_version: 1,
                kind: mneme_core::RecordKind::Entity,
                record_id: entity_id,
                revision_id: super::seeded_revision_id(seed, 0x11, idx_u32),
                predecessor: None,
                scope: scope.clone(),
                payload: super::entity_payload("item", &format!("Item-{idx}")),
            });

            // Guarantee boundary value (`== threshold`), below-threshold, above-threshold,
            // and missing-attribute entities so all 3 TLP slices are actively exercised.
            let assigned_score: Option<i64> = match idx {
                0 => Some(threshold),
                1 => Some(threshold - 1),
                2 => None,
                _ => {
                    let roll = rng.range_usize(0, 3);
                    if roll == 0 {
                        None
                    } else {
                        Some(rng.range_i64(0, 9))
                    }
                }
            };

            if let Some(score) = assigned_score {
                let ev_id = super::seeded_record_id(seed, 0x30, idx_u32);
                let asrt_id = super::seeded_record_id(seed, 0x40, idx_u32);
                initial_records.push(mneme_memory::build_evidence(
                    ev_id,
                    super::seeded_revision_id(seed, 0x31, idx_u32),
                    &scope,
                    mneme_memory::EvidenceOptions {
                        assertion: asrt_id,
                        source: source_id,
                        source_revision: source_rev,
                        span: Some(super::full_text_span(source_text)?),
                        anchor: Some("score"),
                        relation: mneme_memory::SupportRelation::Supports,
                        origin: mneme_core::Origin::AuthoredStatement,
                        ancestry: &[],
                    },
                ));
                initial_records.push(mneme_memory::build_proposed_assertion(
                    asrt_id,
                    super::seeded_revision_id(seed, 0x41, idx_u32),
                    &scope,
                    mneme_memory::ProposedAssertionOptions {
                        subject: entity_id,
                        predicate: "priority",
                        value: mneme_core::Value::integer(score),
                        stance: mneme_memory::Stance::Affirm,
                        origin: mneme_core::Origin::AuthoredStatement,
                        asserted_by: ACTOR,
                        valid_time: mneme_core::ValidTime::always(),
                        evidence: &[mneme_core::Reference::local(
                            ev_id,
                            mneme_core::RecordKind::Evidence,
                        )],
                        extraction: None,
                        superseded_by: None,
                    },
                ));
                assertions_to_accept.push((idx_u32, asrt_id));
            }
        }

        commit_records(
            &mut workspace,
            &scope,
            "tlp-initial",
            initial_records,
            vec![source_blob],
        )?;

        if !assertions_to_accept.is_empty() {
            let base = workspace
                .current_revision()
                .map_err(|error| error.to_string())?;
            let mut accept_batch = Vec::with_capacity(assertions_to_accept.len() * 2);
            for (idx_u32, asrt_id) in assertions_to_accept {
                let current = workspace
                    .record_revisions(asrt_id)
                    .map_err(|error| error.to_string())?
                    .into_iter()
                    .next_back()
                    .ok_or_else(|| "missing proposed assertion".to_owned())?;
                let dec_id = super::seeded_record_id(seed, 0x50, idx_u32);
                accept_batch.push(mneme_memory::build_decision(
                    dec_id,
                    super::seeded_revision_id(seed, 0x51, idx_u32),
                    &scope,
                    mneme_memory::DecisionOptions {
                        kind: mneme_memory::DecisionKind::Acceptance,
                        target: asrt_id,
                        actor: ACTOR,
                        policy: "tlp/v1",
                        input_revision: base,
                        outcome: "accepted",
                        rationale: "tlp acceptance",
                        evidence: &[],
                        related: &[],
                    },
                ));
                accept_batch.push(mneme_memory::build_assertion_revision(
                    &current,
                    super::seeded_revision_id(seed, 0x42, idx_u32),
                    mneme_core::Lifecycle::Accepted,
                    mneme_core::Reference::local(dec_id, mneme_core::RecordKind::Decision),
                    None,
                ));
            }
            commit_records(
                &mut workspace,
                &scope,
                "tlp-accept",
                accept_batch,
                Vec::new(),
            )?;
        }

        let bundle = tlp_rule_bundle(threshold, fault);
        let build = build_projection(
            &mut workspace,
            &scope,
            bundle.clone(),
            std::collections::BTreeSet::new(),
        )?;
        let (r_true, q_true) = query_tuples(&mut workspace, &build, "q_true")?;
        let (r_pos, q_pos) = query_tuples(&mut workspace, &build, "q_pos")?;
        let (r_neg, q_neg) = query_tuples(&mut workspace, &build, "q_neg")?;
        let (r_miss, q_miss) = query_tuples(&mut workspace, &build, "q_missing")?;

        for (name, res) in [
            ("q_true", &r_true),
            ("q_pos", &r_pos),
            ("q_neg", &r_neg),
            ("q_missing", &r_miss),
        ] {
            if res.status != mneme_datalog::ExecutionStatus::Complete {
                return Err(format!(
                    "MR5 TLP seed {seed} {name} status was {:?}, expected Complete",
                    res.status
                ));
            }
            if res.coverage.is_empty()
                || res
                    .coverage
                    .iter()
                    .any(|cov| cov.status != mneme_datalog::CoverageStatus::Complete)
            {
                return Err(format!(
                    "MR5 TLP seed {seed} {name} coverage was {:?}, expected all Complete",
                    res.coverage
                ));
            }
        }

        // Pairwise disjointness:
        if !q_pos.is_disjoint(&q_neg) {
            return Err(format!("MR5 TLP seed {seed}: q_pos and q_neg overlap"));
        }
        if !q_pos.is_disjoint(&q_miss) {
            return Err(format!("MR5 TLP seed {seed}: q_pos and q_missing overlap"));
        }
        if !q_neg.is_disjoint(&q_miss) {
            return Err(format!("MR5 TLP seed {seed}: q_neg and q_missing overlap"));
        }

        // Exact union identity: Q(P) U Q(!P) U Q(P missing) == Q(true).
        let mut union = std::collections::BTreeSet::new();
        union.extend(q_pos.iter().cloned());
        union.extend(q_neg.iter().cloned());
        union.extend(q_miss.iter().cloned());
        if union != q_true {
            return Err(format!(
                "MR5 TLP partition identity violated on seed {seed}: |Q(true)|={} vs |union|={} (pos={}, neg={}, missing={})",
                q_true.len(),
                union.len(),
                q_pos.len(),
                q_neg.len(),
                q_miss.len()
            ));
        }

        // Epistemic honesty under Incomplete extent: marking `assertion` incomplete
        // must prevent `q_missing` from claiming Complete coverage.
        let incomplete_build = build_projection(
            &mut workspace,
            &scope,
            bundle,
            std::collections::BTreeSet::from(["assertion".to_owned()]),
        )?;
        let (r_inc_miss, _) = query_tuples(&mut workspace, &incomplete_build, "q_missing")?;
        if !r_inc_miss.coverage.is_empty()
            && r_inc_miss
                .coverage
                .iter()
                .all(|cov| cov.status == mneme_datalog::CoverageStatus::Complete)
        {
            return Err(format!(
                "MR5 TLP incomplete honesty violated on seed {seed}: q_missing claimed Complete despite incomplete assertion extent"
            ));
        }
    }

    Ok(super::RelationReport {
        relation: "datalog/ternary-logic-partitioning",
        seeds_run: seeds,
    })
}

fn federated_label_bundle() -> mneme_datalog::RuleBundle {
    mneme_datalog::RuleBundle::new(mneme_datalog::RuleBundleOptions {
        id: "mr6-federated".to_owned(),
        version: "1".to_owned(),
        schema_version: 3,
        base_predicates: std::collections::BTreeMap::from([
            ("entity".to_owned(), 3),
            ("relation".to_owned(), 3),
        ]),
        complete_predicates: std::collections::BTreeSet::from([
            "entity".to_owned(),
            "relation".to_owned(),
            "blocked_label".to_owned(),
        ]),
        rules: vec![
            // Project local entity edges onto shared logical service labels so
            // paths and triangles seamlessly span primary and attached vaults.
            mneme_datalog::Rule::new(
                "label_edge",
                atom("label_edge", vec![var("la"), var("lb")]),
                vec![
                    mneme_datalog::Literal::Positive(atom(
                        "relation",
                        vec![sym("depends"), var("a"), var("b")],
                    )),
                    mneme_datalog::Literal::Positive(atom(
                        "entity",
                        vec![var("a"), sym("service"), var("la")],
                    )),
                    mneme_datalog::Literal::Positive(atom(
                        "entity",
                        vec![var("b"), sym("service"), var("lb")],
                    )),
                ],
            ),
            mneme_datalog::Rule::new(
                "blocked_label",
                atom("blocked_label", vec![var("la")]),
                vec![
                    mneme_datalog::Literal::Positive(atom(
                        "relation",
                        vec![sym("blocks"), var("a"), var("b")],
                    )),
                    mneme_datalog::Literal::Positive(atom(
                        "entity",
                        vec![var("a"), sym("service"), var("la")],
                    )),
                ],
            ),
            mneme_datalog::Rule::new(
                "label_path_base",
                atom("label_path", vec![var("x"), var("y")]),
                vec![mneme_datalog::Literal::Positive(atom(
                    "label_edge",
                    vec![var("x"), var("y")],
                ))],
            ),
            mneme_datalog::Rule::new(
                "label_path_step",
                atom("label_path", vec![var("x"), var("y")]),
                vec![
                    mneme_datalog::Literal::Positive(atom("label_path", vec![var("x"), var("z")])),
                    mneme_datalog::Literal::Positive(atom("label_edge", vec![var("z"), var("y")])),
                ],
            ),
            mneme_datalog::Rule::new(
                "label_tri",
                atom("label_tri", vec![var("x"), var("y"), var("z")]),
                vec![
                    mneme_datalog::Literal::Positive(atom("label_edge", vec![var("x"), var("y")])),
                    mneme_datalog::Literal::Positive(atom("label_edge", vec![var("y"), var("z")])),
                    mneme_datalog::Literal::Positive(atom("label_edge", vec![var("z"), var("x")])),
                    mneme_datalog::Literal::Compare {
                        op: mneme_datalog::CompareOp::Ne,
                        left: var("x"),
                        right: var("y"),
                    },
                ],
            ),
            mneme_datalog::Rule::new(
                "open_label",
                atom("open_label", vec![var("x"), var("y")]),
                vec![
                    mneme_datalog::Literal::Positive(atom("label_path", vec![var("x"), var("y")])),
                    mneme_datalog::Literal::Negative(atom("blocked_label", vec![var("y")])),
                    mneme_datalog::Literal::Compare {
                        op: mneme_datalog::CompareOp::Ne,
                        left: var("x"),
                        right: var("y"),
                    },
                ],
            ),
        ],
    })
}

/// Build locally-valid entity + relation drafts for one vault shard given
/// logical `(relation_type, from_label, to_label)` edges.
fn build_shard_drafts(
    seed: u64,
    shard_tag: u8,
    scope: &mneme_core::ScopeId,
    edges: &[(&'static str, String, String)],
) -> Result<Vec<mneme_store::RecordDraft>, String> {
    let mut labels = std::collections::BTreeSet::new();
    for (_, from_lbl, to_lbl) in edges {
        labels.insert(from_lbl.clone());
        labels.insert(to_lbl.clone());
    }
    let mut label_ids = std::collections::BTreeMap::new();
    // One entity draft per label plus one relation draft per edge; each edge
    // contributes at most two new labels.
    let mut drafts = Vec::with_capacity(edges.len().saturating_mul(3));
    for (idx, lbl) in labels.into_iter().enumerate() {
        let idx_u32 = u32::try_from(idx).map_err(|_| "shard entity overflow".to_owned())?;
        let id = super::seeded_record_id(seed, shard_tag, idx_u32);
        label_ids.insert(lbl.clone(), id);
        drafts.push(mneme_store::RecordDraft {
            schema_version: 1,
            kind: mneme_core::RecordKind::Entity,
            record_id: id,
            revision_id: super::seeded_revision_id(seed, shard_tag.wrapping_add(1), idx_u32),
            predecessor: None,
            scope: scope.clone(),
            payload: super::entity_payload("service", &lbl),
        });
    }
    for (idx, (rel_type, from_lbl, to_lbl)) in edges.iter().enumerate() {
        let idx_u32 = u32::try_from(idx).map_err(|_| "shard edge overflow".to_owned())?;
        let from_id = label_ids[from_lbl];
        let to_id = label_ids[to_lbl];
        drafts.push(mneme_store::RecordDraft {
            schema_version: 1,
            kind: mneme_core::RecordKind::Relation,
            record_id: super::seeded_record_id(seed, shard_tag.wrapping_add(2), idx_u32),
            revision_id: super::seeded_revision_id(seed, shard_tag.wrapping_add(3), idx_u32),
            predecessor: None,
            scope: scope.clone(),
            payload: super::relation_payload(rel_type, from_id, to_id),
        });
    }
    Ok(drafts)
}

/// MR6: Splitting one vault's logical scope graph across primary + attached
/// vaults must yield identical derived tuples and epistemic/coverage status as
/// a single consolidated vault.
pub fn verify_federation_sharding_invariance(
    seeds: u64,
    fault: super::FaultInjection,
) -> Result<super::RelationReport, String> {
    let scope = super::scope_label(SCOPE)?;
    let bundle = federated_label_bundle();

    for seed in 0..seeds {
        let mut rng = super::SeededRng::new(seed.wrapping_mul(109).wrapping_add(6));
        let node_count = rng.range_usize(5, 8);
        let labels: Vec<String> = (0..node_count).map(|i| format!("svc-{i}")).collect();

        // Build logical edges spanning a cross-shard triangle (0->1->2->0) plus random edges.
        let mut all_edges: Vec<(&'static str, String, String)> = vec![
            ("depends", labels[0].clone(), labels[1].clone()),
            ("depends", labels[1].clone(), labels[2].clone()),
            ("depends", labels[2].clone(), labels[0].clone()),
            ("depends", labels[2].clone(), labels[3].clone()),
            ("depends", labels[3].clone(), labels[4].clone()),
        ];
        let extra = rng.range_usize(4, 8);
        for _ in 0..extra {
            let a = rng.range_usize(0, node_count);
            let b = rng.range_usize(0, node_count);
            all_edges.push(("depends", labels[a].clone(), labels[b].clone()));
        }
        all_edges.push(("blocks", labels[node_count - 1].clone(), labels[0].clone()));

        // Single consolidated vault holds all logical edges in one vault.
        let (_tmp_single, mut ws_single) = super::fresh_workspace()?;
        let single_drafts = build_shard_drafts(seed, 0x10, &scope, &all_edges)?;
        commit_records(
            &mut ws_single,
            &scope,
            "single-all",
            single_drafts,
            Vec::new(),
        )?;

        // Partition logical edges across Primary + Shard-A + Shard-B so the
        // triangle 0->1->2->0 spans all three vaults!
        let mut primary_edges = Vec::with_capacity(all_edges.len().div_ceil(3));
        let mut shard_a_edges = Vec::with_capacity(all_edges.len().div_ceil(3));
        let mut shard_b_edges = Vec::with_capacity(all_edges.len().div_ceil(3));
        for (idx, edge) in all_edges.into_iter().enumerate() {
            match idx % 3 {
                0 => primary_edges.push(edge),
                1 => shard_a_edges.push(edge),
                _ => shard_b_edges.push(edge),
            }
        }

        let (_tmp_p, mut ws_primary) = super::fresh_workspace()?;
        let (tmp_s1, mut ws_shard1) = super::fresh_workspace()?;
        let (tmp_s2, mut ws_shard2) = super::fresh_workspace()?;

        let primary_drafts = build_shard_drafts(seed, 0x20, &scope, &primary_edges)?;
        let shard1_drafts = build_shard_drafts(seed, 0x30, &scope, &shard_a_edges)?;
        let shard2_drafts = build_shard_drafts(seed, 0x40, &scope, &shard_b_edges)?;

        commit_records(&mut ws_primary, &scope, "fed-p", primary_drafts, Vec::new())?;
        commit_records(&mut ws_shard1, &scope, "fed-s1", shard1_drafts, Vec::new())?;
        commit_records(&mut ws_shard2, &scope, "fed-s2", shard2_drafts, Vec::new())?;

        let single_build = build_projection(
            &mut ws_single,
            &scope,
            bundle.clone(),
            std::collections::BTreeSet::new(),
        )?;

        let primary_rev = ws_primary
            .current_revision()
            .map_err(|error| error.to_string())?;
        let mut attachments = vec![mneme_datalog::VaultAttachment {
            alias: "shard-a".to_owned(),
            root: tmp_s1.path().to_path_buf(),
            revision: None,
        }];
        if fault != super::FaultInjection::FederationShardDrop {
            attachments.push(mneme_datalog::VaultAttachment {
                alias: "shard-b".to_owned(),
                root: tmp_s2.path().to_path_buf(),
                revision: None,
            });
        }
        let mut fed_service = mneme_datalog::Service::new(&mut ws_primary);
        let fed_build = fed_service
            .build_federated(mneme_datalog::FederatedBuildRequest {
                request: mneme_datalog::BuildRequest {
                    actor: ACTOR.to_owned(),
                    scope: scope.clone(),
                    revision: primary_rev,
                    bundle: bundle.clone(),
                    limits: limits(),
                    publish: false,
                    incomplete_extents: std::collections::BTreeSet::new(),
                    cancellation: None,
                    access: mneme_memory::Access::Operator,
                    at: None,
                },
                attachments,
            })
            .map_err(format_error)?;

        for pred in ["label_edge", "label_path", "label_tri", "open_label"] {
            let (s_res, s_set) = query_tuples(&mut ws_single, &single_build, pred)?;
            let f_res = fed_service
                .query_build(&fed_build, mneme_datalog::Query::all(pred, QUERY_LIMIT))
                .map_err(format_error)?;
            let f_set: std::collections::BTreeSet<Vec<mneme_core::Value>> =
                f_res.rows.iter().map(|row| row.values.clone()).collect();

            if s_res.status != f_res.status {
                return Err(format!(
                    "MR6 federation status mismatch on seed {seed} pred {pred}: {:?} vs {:?}",
                    s_res.status, f_res.status
                ));
            }
            if s_res.coverage != f_res.coverage {
                return Err(format!(
                    "MR6 federation coverage mismatch on seed {seed} pred {pred}: {:?} vs {:?}",
                    s_res.coverage, f_res.coverage
                ));
            }
            if s_set != f_set {
                return Err(format!(
                    "MR6 federation sharding invariance violated on seed {seed} pred {pred}: single={} tuples vs federated={} tuples",
                    s_set.len(),
                    f_set.len()
                ));
            }
        }
    }

    Ok(super::RelationReport {
        relation: "datalog/federation-sharding-invariance",
        seeds_run: seeds,
    })
}
