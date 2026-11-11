//! Datalog rule, completeness, and limit suites over committed snapshots.
#![allow(path_segment_repetition)]
// Octet structural exception: domain-qualified names and macro-only imports are intentional

// The suite uses constant fixture identities; a failure is a harness defect.
#![allow(no_unwrap)] // test/fixture code fails by panic, not a production path
#![allow(clippy::expect_used)]

fn scope() -> mneme_core::ScopeId {
    mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "cedar").expect("scope")
}

fn other_scope() -> mneme_core::ScopeId {
    mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "birch").expect("scope")
}

fn rid(byte: u8) -> mneme_core::RecordId {
    mneme_core::RecordId::from_bytes([byte; 16])
}

fn rev(byte: u8) -> mneme_core::RevisionId {
    mneme_core::RevisionId::from_bytes([byte; 16])
}

struct Harness {
    _temp: tempfile::TempDir,
    workspace: mneme_store::Workspace,
}

impl Harness {
    fn new() -> Result<Self, String> {
        let temp = tempfile::tempdir().map_err(|error| error.to_string())?;
        let workspace = mneme_store::Workspace::create(
            temp.path(),
            mneme_store::WorkspaceConfig {
                clock: Box::new(mneme_store::FixedClock::new(
                    mneme_core::Timestamp::from_nanos(1_000),
                )),
                faults: Box::new(mneme_store::NoFaults),
            },
        )
        .map_err(store_text)?;
        Ok(Harness {
            _temp: temp,
            workspace,
        })
    }

    fn commit(
        &mut self,
        key: &str,
        records: Vec<mneme_store::RecordDraft>,
        blobs: Vec<mneme_store::SourceBlobDraft>,
    ) -> Result<(), String> {
        let scope = records
            .first()
            .map(|record| record.scope.clone())
            .unwrap_or_else(scope);
        self.workspace
            .commit(mneme_store::CommitCommand {
                base: self.workspace.current_revision().map_err(store_text)?,
                actor: "evaluation-runner".to_owned(),
                scope,
                idempotency_key: key.to_owned(),
                records,
                source_blobs: blobs,
                publications: Vec::new(),
                import_candidates: Vec::new(),
                retention: None,
            })
            .map(|_| ())
            .map_err(store_text)
    }

    fn add_entity(
        &mut self,
        key: &str,
        id: mneme_core::RecordId,
        scope: &mneme_core::ScopeId,
        label: &str,
    ) -> Result<(), String> {
        self.commit(
            key,
            vec![mneme_store::RecordDraft {
                schema_version: 1,
                kind: mneme_core::RecordKind::Entity,
                record_id: id,
                revision_id: rev(id.as_bytes()[0]),
                predecessor: None,
                scope: scope.clone(),
                payload: entity_payload(label),
            }],
            Vec::new(),
        )
    }

    fn add_relation(
        &mut self,
        key: &str,
        id: mneme_core::RecordId,
        scope: &mneme_core::ScopeId,
        from: mneme_core::RecordId,
        to: mneme_core::RecordId,
    ) -> Result<(), String> {
        self.commit(
            key,
            vec![mneme_store::RecordDraft {
                schema_version: 1,
                kind: mneme_core::RecordKind::Relation,
                record_id: id,
                revision_id: rev(id.as_bytes()[0].wrapping_add(0x40)),
                predecessor: None,
                scope: scope.clone(),
                payload: relation_payload(from, to),
            }],
            Vec::new(),
        )
    }

    fn build(
        &mut self,
        bundle: mneme_datalog::RuleBundle,
        incomplete: std::collections::BTreeSet<String>,
        limits: mneme_datalog::Limits,
    ) -> Result<mneme_datalog::DatalogBuild, String> {
        let revision = self.workspace.current_revision().map_err(store_text)?;
        let mut service = mneme_datalog::DatalogService::new(&mut self.workspace);
        service
            .build(mneme_datalog::BuildRequest {
                actor: "evaluation-runner".to_owned(),
                scope: scope(),
                revision,
                bundle,
                limits,
                publish: false,
                incomplete_extents: incomplete,
                cancellation: None,
            })
            .map_err(datalog_text)
    }

    fn query(
        &mut self,
        build: &mneme_datalog::DatalogBuild,
        query: mneme_datalog::Query,
    ) -> Result<mneme_datalog::QueryResult, String> {
        self.query_raw(build, query).map_err(datalog_text)
    }

    fn query_raw(
        &mut self,
        build: &mneme_datalog::DatalogBuild,
        query: mneme_datalog::Query,
    ) -> Result<mneme_datalog::QueryResult, mneme_datalog::DatalogError> {
        let mut service = mneme_datalog::DatalogService::new(&mut self.workspace);
        service.query_build(build, query)
    }
}

fn entity_payload(label: &str) -> mneme_core::Payload {
    mneme_core::Payload::new([
        (
            mneme_core::Symbol::from("entity-type"),
            mneme_core::Value::symbol("project"),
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

fn relation_payload(from: mneme_core::RecordId, to: mneme_core::RecordId) -> mneme_core::Payload {
    mneme_core::Payload::new([
        (
            mneme_core::Symbol::from("relation-type"),
            mneme_core::Value::symbol("depends"),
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
            mneme_core::Value::dictionary([]),
        ),
    ])
}

fn atom(predicate: &str, terms: Vec<mneme_datalog::Term>) -> mneme_datalog::Atom {
    mneme_datalog::Atom::new(predicate, terms)
}

fn var(name: &str) -> mneme_datalog::Term {
    mneme_datalog::Term::var(name)
}

fn constant(value: mneme_core::Value) -> mneme_datalog::Term {
    mneme_datalog::Term::constant(value)
}

fn bundle(rules: Vec<mneme_datalog::Rule>, complete: &[&str]) -> mneme_datalog::RuleBundle {
    mneme_datalog::RuleBundle::new(
        "base",
        "1",
        3,
        std::collections::BTreeMap::from([("entity".to_owned(), 3), ("relation".to_owned(), 3)]),
        complete.iter().map(|name| (*name).to_owned()).collect(),
        rules,
    )
}

fn path_bundle() -> mneme_datalog::RuleBundle {
    bundle(
        vec![
            mneme_datalog::Rule::new(
                "edge",
                atom("path", vec![var("x"), var("y")]),
                vec![mneme_datalog::Literal::Positive(atom(
                    "relation",
                    vec![
                        constant(mneme_core::Value::symbol("depends")),
                        var("x"),
                        var("y"),
                    ],
                ))],
            ),
            mneme_datalog::Rule::new(
                "reach",
                atom("path", vec![var("x"), var("y")]),
                vec![
                    mneme_datalog::Literal::Positive(atom("path", vec![var("x"), var("z")])),
                    mneme_datalog::Literal::Positive(atom(
                        "relation",
                        vec![
                            constant(mneme_core::Value::symbol("depends")),
                            var("z"),
                            var("y"),
                        ],
                    )),
                ],
            ),
        ],
        &["relation"],
    )
}

fn add_graph(harness: &mut Harness) -> Result<(), String> {
    harness.add_entity("entity-a", rid(0x10), &scope(), "A")?;
    harness.add_entity("entity-b", rid(0x11), &scope(), "B")?;
    harness.add_entity("entity-c", rid(0x12), &scope(), "C")?;
    harness.add_relation("edge-ab", rid(0x20), &scope(), rid(0x10), rid(0x11))?;
    harness.add_relation("edge-bc", rid(0x21), &scope(), rid(0x11), rid(0x12))?;
    Ok(())
}

#[allow(unknown_lints, function_length)] // Octet structural exception: cohesive state-machine code; split tracked separately
fn add_assertion_support(harness: &mut Harness) -> Result<(), String> {
    harness.add_entity("assertion-entity", rid(0x10), &scope(), "A")?;
    let source_bytes = b"= Source A\n\nExact source A.\n";
    let (source_record, source_blob) = mneme_memory::build_source(
        rid(0x20),
        rev(0x21),
        &scope(),
        source_bytes,
        "text/asciidoc",
        Some(rid(0x10)),
        Some("a.adoc"),
    )
    .map_err(memory_text)?;
    harness.commit("sources", vec![source_record], vec![source_blob])?;
    let span = mneme_core::SourceSpan::new(0, 10).expect("span");
    let evidence = mneme_memory::build_evidence(
        rid(0x30),
        rev(0x31),
        &scope(),
        rid(0x40),
        rid(0x20),
        rev(0x21),
        Some(span),
        Some("a"),
        mneme_memory::SupportRelation::Supports,
        mneme_core::Origin::AuthoredStatement,
        &[],
    );
    let evidence_ref =
        mneme_core::Reference::local(evidence.record_id, mneme_core::RecordKind::Evidence);
    let assertion = mneme_memory::build_proposed_assertion(
        rid(0x40),
        rev(0x41),
        &scope(),
        rid(0x10),
        "claim",
        mneme_core::Value::string("retained"),
        mneme_memory::Stance::Affirm,
        mneme_core::Origin::AuthoredStatement,
        "author",
        mneme_core::ValidTime::always(),
        &[evidence_ref],
        None,
        None,
    );
    harness.commit("evidence", vec![evidence, assertion], Vec::new())?;
    let current = harness
        .workspace
        .record_revisions(rid(0x40))
        .map_err(store_text)?
        .into_iter()
        .last()
        .expect("assertion revision");
    let decision = mneme_memory::build_decision(
        rid(0x50),
        rev(0x51),
        &scope(),
        mneme_memory::DecisionKind::Acceptance,
        rid(0x40),
        "author",
        "datalog-policy/v1",
        harness.workspace.current_revision().map_err(store_text)?,
        "accepted",
        "datalog fixture",
        &[],
        &[],
    );
    let accepted = mneme_memory::build_assertion_revision(
        &current,
        rev(0x42),
        mneme_core::Lifecycle::Accepted,
        mneme_core::Reference::local(rid(0x50), mneme_core::RecordKind::Decision),
        None,
    );
    harness.commit("accept", vec![decision, accepted], Vec::new())
}

fn claim_bundle() -> mneme_datalog::RuleBundle {
    mneme_datalog::RuleBundle::new(
        "base",
        "1",
        3,
        std::collections::BTreeMap::from([("assertion".to_owned(), 4)]),
        std::collections::BTreeSet::from(["assertion".to_owned()]),
        vec![mneme_datalog::Rule::new(
            "claim",
            atom("claim", vec![var("subject"), var("value")]),
            vec![mneme_datalog::Literal::Positive(atom(
                "assertion",
                vec![
                    var("subject"),
                    constant(mneme_core::Value::symbol("claim")),
                    var("value"),
                    var("id"),
                ],
            ))],
        )],
    )
}

#[allow(unknown_lints, function_length)] // Octet structural exception: cohesive state-machine code; split tracked separately
fn run_rules(_root: &std::path::Path, case: &crate::fixture::Case) -> Result<(), String> {
    match case.expect.as_str() {
        "positive-recursive-and-scoped" => {
            let mut harness = Harness::new()?;
            add_graph(&mut harness)?;
            harness.add_entity("entity-d", rid(0x13), &other_scope(), "D")?;
            harness.add_relation("edge-cd", rid(0x22), &other_scope(), rid(0x12), rid(0x13))?;
            let build = harness.build(
                path_bundle(),
                std::collections::BTreeSet::new(),
                mneme_datalog::Limits {
                    max_work: 100_000,
                    max_time_ms: 2_000,
                    max_result_rows: 1_000,
                    max_supports_per_fact: 8,
                    max_recursion_depth: 32,
                },
            )?;
            if build.status != mneme_datalog::ExecutionStatus::Complete
                || build.context.scope != scope()
            {
                return Err("build did not complete in the authorized scope".to_owned());
            }
            let result = harness.query(&build, mneme_datalog::Query::all("path", 100))?;
            if result.rows.len() != 3 || !result.exhaustive {
                return Err(format!("unexpected path rows: {}", result.rows.len()));
            }
            if result
                .rows
                .iter()
                .any(|row| row.values == vec![rid(0x10).to_value(), rid(0x13).to_value()])
            {
                return Err("excluded-scope relation leaked into derived rows".to_owned());
            }
            if result.rows.iter().any(|row| {
                row.supports.iter().any(|support| {
                    support
                        .premises
                        .iter()
                        .any(|premise| premise.canonical.is_none())
                })
            }) {
                return Err("derived support lacks canonical ancestry".to_owned());
            }
            Ok(())
        }
        "generative-head-rejected" => {
            let generated = mneme_datalog::Rule::new(
                "grow",
                atom("grow", vec![var("next")]),
                vec![mneme_datalog::Literal::Positive(atom(
                    "relation",
                    vec![
                        constant(mneme_core::Value::symbol("depends")),
                        var("x"),
                        var("y"),
                    ],
                ))],
            );
            let diagnostics = bundle(vec![generated], &[])
                .validate()
                .expect_err("generative head must be rejected");
            if !diagnostics
                .iter()
                .any(|diagnostic| diagnostic.code == "unsafe-head-variable")
            {
                return Err("unbound generative head was not rejected".to_owned());
            }
            Ok(())
        }
        "computed-body-recursion-refused" => {
            let generated = mneme_datalog::Rule::new(
                "grow",
                atom("grow", vec![var("next")]),
                vec![
                    mneme_datalog::Literal::Positive(atom("grow", vec![var("current")])),
                    mneme_datalog::Literal::Compare {
                        op: mneme_datalog::CompareOp::Lt,
                        left: var("current"),
                        right: constant(mneme_core::Value::string("aaaaa")),
                    },
                ],
            );
            let diagnostics = bundle(vec![generated], &[])
                .validate()
                .expect_err("computed head must be rejected");
            if !diagnostics
                .iter()
                .any(|diagnostic| diagnostic.code == "unsafe-head-variable")
            {
                return Err("computed-body recursion was not refused".to_owned());
            }
            Ok(())
        }
        "publication-recheck-rejects-stale-and-invalid" => {
            let mut harness = Harness::new()?;
            add_graph(&mut harness)?;
            let projection_name = format!("datalog:base:{}", scope());
            let revision = harness.workspace.current_revision().map_err(store_text)?;
            let invalid = bundle(
                vec![mneme_datalog::Rule::new(
                    "unsafe",
                    atom("out", vec![var("unbound")]),
                    vec![mneme_datalog::Literal::Positive(atom(
                        "relation",
                        vec![
                            constant(mneme_core::Value::symbol("depends")),
                            var("x"),
                            var("y"),
                        ],
                    ))],
                )],
                &[],
            );
            let invalid_result = {
                let mut service = mneme_datalog::DatalogService::new(&mut harness.workspace);
                service.build(mneme_datalog::BuildRequest {
                    actor: "evaluation-runner".to_owned(),
                    scope: scope(),
                    revision,
                    bundle: invalid,
                    limits: mneme_datalog::Limits {
                        max_work: 100_000,
                        max_time_ms: 2_000,
                        max_result_rows: 1_000,
                        max_supports_per_fact: 8,
                        max_recursion_depth: 32,
                    },
                    publish: true,
                    incomplete_extents: std::collections::BTreeSet::new(),
                    cancellation: None,
                })
            };
            if !matches!(
                invalid_result,
                Err(mneme_datalog::DatalogError::InvalidBundle(_))
            ) {
                return Err("invalid bundle did not fail before publication".to_owned());
            }
            if harness
                .workspace
                .projection(&projection_name)
                .map_err(store_text)?
                .is_some()
            {
                return Err("invalid build published a projection".to_owned());
            }
            let build = {
                let mut service = mneme_datalog::DatalogService::new(&mut harness.workspace);
                let build = service
                    .build(mneme_datalog::BuildRequest {
                        actor: "evaluation-runner".to_owned(),
                        scope: scope(),
                        revision,
                        bundle: path_bundle(),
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
                    })
                    .map_err(datalog_text)?;
                service.publish_build(&build).map_err(datalog_text)?;
                build
            };
            let published = harness
                .workspace
                .projection(&projection_name)
                .map_err(store_text)?
                .expect("published projection");
            if published.revision != build.context.served_revision {
                return Err("published projection names another revision".to_owned());
            }
            harness
                .workspace
                .advance_eligibility_barrier()
                .map_err(store_text)?;
            let stale = {
                let mut service = mneme_datalog::DatalogService::new(&mut harness.workspace);
                service.publish_build(&build)
            };
            if !matches!(
                stale,
                Err(mneme_datalog::DatalogError::Store(
                    mneme_store::StoreError::BarrierAdvanced { .. }
                ))
            ) {
                return Err("stale build was republished across a barrier".to_owned());
            }
            let unchanged = harness
                .workspace
                .projection(&projection_name)
                .map_err(store_text)?
                .expect("existing projection");
            if unchanged.revision != published.revision {
                return Err("stale publication replaced the prior projection".to_owned());
            }
            Ok(())
        }
        other => Err(format!("unknown datalog/rules expectation {other:?}")),
    }
}

#[allow(unknown_lints, function_length)] // Octet structural exception: cohesive state-machine code; split tracked separately
fn run_completeness(_root: &std::path::Path, case: &crate::fixture::Case) -> Result<(), String> {
    match case.expect.as_str() {
        "negative-requires-complete-extent" => {
            let mut harness = Harness::new()?;
            add_graph(&mut harness)?;
            let negation_rule = mneme_datalog::Rule::new(
                "isolated",
                atom("isolated", vec![var("x")]),
                vec![
                    mneme_datalog::Literal::Positive(atom(
                        "entity",
                        vec![var("x"), var("t"), var("l")],
                    )),
                    mneme_datalog::Literal::Negative(atom(
                        "relation",
                        vec![
                            constant(mneme_core::Value::symbol("depends")),
                            var("x"),
                            var("x"),
                        ],
                    )),
                ],
            );
            let rules = bundle(vec![negation_rule], &["relation"]);
            let build = harness.build(
                rules.clone(),
                std::collections::BTreeSet::new(),
                mneme_datalog::Limits {
                    max_work: 100_000,
                    max_time_ms: 2_000,
                    max_result_rows: 1_000,
                    max_supports_per_fact: 8,
                    max_recursion_depth: 32,
                },
            )?;
            let complete = harness.query(
                &build,
                mneme_datalog::Query {
                    predicate: "isolated".to_owned(),
                    constants: vec![Some(rid(0x99).to_value())],
                    limit: 10,
                    allow_stale: false,
                    cancellation: None,
                },
            )?;
            if !complete.rows.is_empty() || !complete.absence_established {
                return Err("complete absent result did not establish absence".to_owned());
            }
            let incomplete = harness.build(
                rules,
                std::collections::BTreeSet::from(["relation".to_owned()]),
                mneme_datalog::Limits {
                    max_work: 100_000,
                    max_time_ms: 2_000,
                    max_result_rows: 1_000,
                    max_supports_per_fact: 8,
                    max_recursion_depth: 32,
                },
            )?;
            let result = harness.query(
                &incomplete,
                mneme_datalog::Query {
                    predicate: "isolated".to_owned(),
                    constants: vec![Some(rid(0x99).to_value())],
                    limit: 10,
                    allow_stale: false,
                    cancellation: None,
                },
            )?;
            if !result.rows.is_empty() || result.absence_established || result.exhaustive {
                return Err("incomplete extent established absence".to_owned());
            }
            if !result.coverage.iter().any(|coverage| {
                coverage.predicate == "isolated"
                    && coverage.status == mneme_datalog::CoverageStatus::Incomplete
            }) {
                return Err("incomplete coverage was not reported".to_owned());
            }
            Ok(())
        }
        "forget-invalidates-projection" => {
            let mut harness = Harness::new()?;
            add_assertion_support(&mut harness)?;
            let old = harness.build(
                claim_bundle(),
                std::collections::BTreeSet::new(),
                mneme_datalog::Limits {
                    max_work: 100_000,
                    max_time_ms: 2_000,
                    max_result_rows: 1_000,
                    max_supports_per_fact: 8,
                    max_recursion_depth: 32,
                },
            )?;
            let before = harness.query(
                &old,
                mneme_datalog::Query {
                    predicate: "claim".to_owned(),
                    constants: vec![
                        Some(rid(0x10).to_value()),
                        Some(mneme_core::Value::string("retained")),
                    ],
                    limit: 10,
                    allow_stale: false,
                    cancellation: None,
                },
            )?;
            if before.rows.len() != 1 {
                return Err("accepted claim was not projected".to_owned());
            }
            let request = mneme_retention::RetentionRequest {
                actor: "evaluation-runner".to_owned(),
                scope: scope(),
                base_revision: harness.workspace.current_revision().map_err(store_text)?,
                idempotency_key: "forget-source-a".to_owned(),
                operation: mneme_retention::OperationKind::Forget,
                selector: mneme_retention::Selector::Source(rid(0x20)),
                effective: None,
                policy: mneme_retention::RetentionPolicy {
                    version: mneme_retention::POLICY_VERSION.to_owned(),
                    retain_assertion_after_prune: true,
                    block_content_replay: true,
                    retain_withdrawn_evidence_metadata: true,
                },
            };
            mneme_retention::Retention::new(&mut harness.workspace)
                .execute(request)
                .map_err(retention_text)?;
            let rebuilt = harness.build(
                claim_bundle(),
                std::collections::BTreeSet::new(),
                mneme_datalog::Limits {
                    max_work: 100_000,
                    max_time_ms: 2_000,
                    max_result_rows: 1_000,
                    max_supports_per_fact: 8,
                    max_recursion_depth: 32,
                },
            )?;
            let after = harness.query(&rebuilt, mneme_datalog::Query::all("claim", 10))?;
            if !after.rows.is_empty() {
                return Err("forgotten source still produced projection rows".to_owned());
            }
            let publish = {
                let mut service = mneme_datalog::DatalogService::new(&mut harness.workspace);
                service.publish_build(&old)
            };
            if !matches!(
                publish,
                Err(mneme_datalog::DatalogError::Store(
                    mneme_store::StoreError::BarrierAdvanced { .. }
                ))
            ) {
                return Err("forgotten source build was published".to_owned());
            }
            let stale = harness.query_raw(&old, mneme_datalog::Query::all("claim", 10));
            if !matches!(
                stale,
                Err(mneme_datalog::DatalogError::Store(
                    mneme_store::StoreError::BarrierAdvanced { .. }
                ))
            ) {
                return Err("stale projection was served across a forget barrier".to_owned());
            }
            Ok(())
        }
        "serialization-distinguishes-empty-incomplete-truncated" => {
            let mut harness = Harness::new()?;
            add_graph(&mut harness)?;
            let complete_build = harness.build(
                path_bundle(),
                std::collections::BTreeSet::new(),
                mneme_datalog::Limits {
                    max_work: 100_000,
                    max_time_ms: 2_000,
                    max_result_rows: 1_000,
                    max_supports_per_fact: 8,
                    max_recursion_depth: 32,
                },
            )?;
            let empty = harness.query(
                &complete_build,
                mneme_datalog::Query {
                    predicate: "path".to_owned(),
                    constants: vec![Some(rid(0x99).to_value()), Some(rid(0x98).to_value())],
                    limit: 10,
                    allow_stale: false,
                    cancellation: None,
                },
            )?;
            if !empty.absence_established {
                return Err("complete empty result did not establish absence".to_owned());
            }
            let truncated = harness.query(&complete_build, mneme_datalog::Query::all("path", 1))?;
            if !truncated.truncated || truncated.exhaustive {
                return Err("row-limited result was not marked truncated".to_owned());
            }
            let negation_rule = mneme_datalog::Rule::new(
                "isolated",
                atom("isolated", vec![var("x")]),
                vec![
                    mneme_datalog::Literal::Positive(atom(
                        "entity",
                        vec![var("x"), var("t"), var("l")],
                    )),
                    mneme_datalog::Literal::Negative(atom(
                        "relation",
                        vec![
                            constant(mneme_core::Value::symbol("depends")),
                            var("x"),
                            var("x"),
                        ],
                    )),
                ],
            );
            let rules = bundle(vec![negation_rule], &["relation"]);
            let incomplete = harness.build(
                rules,
                std::collections::BTreeSet::from(["relation".to_owned()]),
                mneme_datalog::Limits {
                    max_work: 100_000,
                    max_time_ms: 2_000,
                    max_result_rows: 1_000,
                    max_supports_per_fact: 8,
                    max_recursion_depth: 32,
                },
            )?;
            let incomplete =
                harness.query(&incomplete, mneme_datalog::Query::all("isolated", 10))?;
            if incomplete.exhaustive || incomplete.absence_established {
                return Err("incomplete result claimed exhaustiveness or absence".to_owned());
            }
            let encoded = [
                mneme_core::binary::encode(&empty.summary_value()),
                mneme_core::binary::encode(&incomplete.summary_value()),
                mneme_core::binary::encode(&truncated.summary_value()),
            ];
            if encoded[0] == encoded[1] || encoded[0] == encoded[2] || encoded[1] == encoded[2] {
                return Err("result summaries are not distinguishable".to_owned());
            }
            Ok(())
        }
        other => Err(format!(
            "unknown datalog/completeness expectation {other:?}"
        )),
    }
}

#[allow(unknown_lints, function_length)] // Octet structural exception: cohesive state-machine code; split tracked separately
fn run_limits(_root: &std::path::Path, case: &crate::fixture::Case) -> Result<(), String> {
    match case.expect.as_str() {
        "timeout-and-row-cap-no-absence" => {
            let mut harness = Harness::new()?;
            add_graph(&mut harness)?;
            let timed = harness.build(
                path_bundle(),
                std::collections::BTreeSet::new(),
                mneme_datalog::Limits {
                    max_work: 0,
                    ..mneme_datalog::Limits {
                        max_work: 100_000,
                        max_time_ms: 2_000,
                        max_result_rows: 1_000,
                        max_supports_per_fact: 8,
                        max_recursion_depth: 32,
                    }
                },
            )?;
            if timed.status != mneme_datalog::ExecutionStatus::Timeout {
                return Err(format!("expected timeout build, got {:?}", timed.status));
            }
            if timed.limits.max_work != 0 || timed.work == 0 {
                return Err(format!(
                    "timeout envelope is not truthful: work {} limit {}",
                    timed.work, timed.limits.max_work
                ));
            }
            let absent = harness.query(
                &timed,
                mneme_datalog::Query {
                    predicate: "path".to_owned(),
                    constants: vec![Some(rid(0x99).to_value()), Some(rid(0x98).to_value())],
                    limit: 10,
                    allow_stale: false,
                    cancellation: None,
                },
            )?;
            if !absent.rows.is_empty() || absent.absence_established || absent.exhaustive {
                return Err("timed-out query established absence".to_owned());
            }
            if absent.work != timed.work {
                return Err("timed-out query reported different work than its build".to_owned());
            }
            let build = harness.build(
                path_bundle(),
                std::collections::BTreeSet::new(),
                mneme_datalog::Limits {
                    max_work: 100_000,
                    max_time_ms: 2_000,
                    max_result_rows: 1_000,
                    max_supports_per_fact: 8,
                    max_recursion_depth: 32,
                },
            )?;
            let capped = harness.query(&build, mneme_datalog::Query::all("path", 1))?;
            if capped.rows.len() != 1
                || !capped.truncated
                || capped.exhaustive
                || capped.absence_established
            {
                return Err("row cap did not remain non-exhaustive".to_owned());
            }
            if capped.work != build.work || capped.work > build.limits.max_work {
                return Err("row-cap query work escaped its build envelope".to_owned());
            }
            Ok(())
        }
        "cancellation-is-not-completion" => {
            let mut harness = Harness::new()?;
            add_graph(&mut harness)?;
            let cancellation = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
            let revision = harness.workspace.current_revision().map_err(store_text)?;
            let build = {
                let mut service = mneme_datalog::DatalogService::new(&mut harness.workspace);
                service
                    .build(mneme_datalog::BuildRequest {
                        actor: "evaluation-runner".to_owned(),
                        scope: scope(),
                        revision,
                        bundle: path_bundle(),
                        limits: mneme_datalog::Limits {
                            max_work: 100_000,
                            max_time_ms: 2_000,
                            max_result_rows: 1_000,
                            max_supports_per_fact: 8,
                            max_recursion_depth: 32,
                        },
                        publish: false,
                        incomplete_extents: std::collections::BTreeSet::new(),
                        cancellation: Some(cancellation),
                    })
                    .map_err(datalog_text)?
            };
            if build.status != mneme_datalog::ExecutionStatus::Cancelled
                || build.work > build.limits.max_work
            {
                return Err(format!(
                    "cancelled build was not bounded: status {:?}, work {}",
                    build.status, build.work
                ));
            }
            let result = harness.query(&build, mneme_datalog::Query::all("path", 10))?;
            if result.status != mneme_datalog::ExecutionStatus::Cancelled
                || !result.rows.is_empty()
                || result.exhaustive
                || result.absence_established
                || result.work != build.work
            {
                return Err("cancelled build produced a successful query".to_owned());
            }
            Ok(())
        }
        "recursion-depth-exhaustion-no-absence" => {
            let mut harness = Harness::new()?;
            add_graph(&mut harness)?;
            let build = harness.build(
                path_bundle(),
                std::collections::BTreeSet::new(),
                mneme_datalog::Limits {
                    max_recursion_depth: 0,
                    ..mneme_datalog::Limits {
                        max_work: 100_000,
                        max_time_ms: 2_000,
                        max_result_rows: 1_000,
                        max_supports_per_fact: 8,
                        max_recursion_depth: 32,
                    }
                },
            )?;
            if build.status != mneme_datalog::ExecutionStatus::Partial {
                return Err(format!(
                    "expected partial depth exhaustion, got {:?}",
                    build.status
                ));
            }
            let result = harness.query(&build, mneme_datalog::Query::all("path", 10))?;
            if result.exhaustive || result.absence_established {
                return Err("depth exhaustion claimed completeness or absence".to_owned());
            }
            if !result.coverage.iter().any(|coverage| {
                coverage.predicate == "path"
                    && coverage.status == mneme_datalog::CoverageStatus::Incomplete
            }) {
                return Err("depth exhaustion did not mark path coverage incomplete".to_owned());
            }
            Ok(())
        }
        other => Err(format!("unknown datalog/limits expectation {other:?}")),
    }
}

fn store_text(error: mneme_store::StoreError) -> String {
    error.to_string()
}

fn datalog_text(error: mneme_datalog::DatalogError) -> String {
    error.to_string()
}

fn memory_text(error: mneme_memory::MemoryError) -> String {
    error.to_string()
}

fn retention_text(error: mneme_retention::RetentionError) -> String {
    error.to_string()
}

#[allow(unknown_lints, unbounded_collection_growth)] // Octet structural exception: cohesive state-machine code; split tracked separately
fn load_and_run(
    root: &std::path::Path,
    fixtures: &[crate::fixture::ResolvedFixture],
    suite: &str,
    capability: &str,
    run: fn(&std::path::Path, &crate::fixture::Case) -> Result<(), String>,
) -> Result<crate::report::SuiteOutcome, crate::HarnessError> {
    let mut outcomes = Vec::new();
    for fixture in fixtures {
        for case in crate::suites::load_cases(&fixture.path, &fixture.entry.suite)? {
            outcomes.push(crate::suites::finish(&case, run(root, &case)));
        }
    }
    Ok(crate::report::SuiteOutcome::from_cases(
        suite, capability, outcomes,
    ))
}

/// Rule safety, recursion, scope, and support suite.
pub fn rules(
    root: &std::path::Path,
    fixtures: &[crate::fixture::ResolvedFixture],
) -> Result<crate::report::SuiteOutcome, crate::HarnessError> {
    load_and_run(root, fixtures, "datalog/rules", "datalog-views", run_rules)
}

/// Complete-extent and deletion barrier suite.
pub fn completeness(
    root: &std::path::Path,
    fixtures: &[crate::fixture::ResolvedFixture],
) -> Result<crate::report::SuiteOutcome, crate::HarnessError> {
    load_and_run(
        root,
        fixtures,
        "datalog/completeness",
        "datalog-views",
        run_completeness,
    )
}

/// Timeout, cancellation, and row-bound suite.
pub fn limits(
    root: &std::path::Path,
    fixtures: &[crate::fixture::ResolvedFixture],
) -> Result<crate::report::SuiteOutcome, crate::HarnessError> {
    load_and_run(
        root,
        fixtures,
        "datalog/limits",
        "datalog-views",
        run_limits,
    )
}
