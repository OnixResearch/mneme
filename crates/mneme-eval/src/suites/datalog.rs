//! Datalog rule, completeness, and limit suites over committed snapshots.

// The suite uses constant fixture identities; a failure is a harness defect.
#![allow(unknown_lints, no_unwrap)] // test/fixture code fails by panic, not a production path
#![allow(clippy::expect_used)]

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use mneme_core::{
    Lifecycle, Origin, RecordId, Reference, RevisionId, ScopeClass, ScopeId, SourceSpan, Timestamp,
    ValidTime, Value,
};
use mneme_datalog::{
    Atom, BuildRequest, CoverageStatus, DatalogError, DatalogService, ExecutionStatus, Limits,
    Literal, Query, Rule, RuleBundle, Term,
};
use mneme_memory::{
    DecisionKind, Stance, build_assertion_revision, build_decision, build_evidence,
    build_proposed_assertion, build_source,
};
use mneme_retention::{OperationKind, Retention, RetentionRequest, Selector};
use mneme_store::{
    CommitCommand, FixedClock, NoFaults, RecordDraft, StoreError, Workspace, WorkspaceConfig,
};
use tempfile::TempDir;

use crate::HarnessError;
use crate::fixture::{Case, ResolvedFixture};
use crate::report::SuiteOutcome;
use crate::suites::{finish, load_cases};

fn scope() -> ScopeId {
    ScopeId::new(ScopeClass::Project, "cedar").expect("scope")
}

fn other_scope() -> ScopeId {
    ScopeId::new(ScopeClass::Project, "birch").expect("scope")
}

fn rid(byte: u8) -> RecordId {
    RecordId::from_bytes([byte; 16])
}

fn rev(byte: u8) -> RevisionId {
    RevisionId::from_bytes([byte; 16])
}

struct Harness {
    _temp: TempDir,
    workspace: Workspace,
}

impl Harness {
    fn new() -> Result<Self, String> {
        let temp = tempfile::tempdir().map_err(|error| error.to_string())?;
        let workspace = Workspace::create(
            temp.path(),
            WorkspaceConfig {
                clock: Box::new(FixedClock::new(Timestamp::from_nanos(1_000))),
                faults: Box::new(NoFaults),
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
        records: Vec<RecordDraft>,
        blobs: Vec<mneme_store::SourceBlobDraft>,
    ) -> Result<(), String> {
        let scope = records
            .first()
            .map(|record| record.scope.clone())
            .unwrap_or_else(scope);
        self.workspace
            .commit(CommitCommand {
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
        id: RecordId,
        scope: &ScopeId,
        label: &str,
    ) -> Result<(), String> {
        self.commit(
            key,
            vec![RecordDraft {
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
        id: RecordId,
        scope: &ScopeId,
        from: RecordId,
        to: RecordId,
    ) -> Result<(), String> {
        self.commit(
            key,
            vec![RecordDraft {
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
        bundle: RuleBundle,
        incomplete: BTreeSet<String>,
        limits: Limits,
    ) -> Result<mneme_datalog::DatalogBuild, String> {
        let revision = self.workspace.current_revision().map_err(store_text)?;
        let mut service = DatalogService::new(&mut self.workspace);
        service
            .build(BuildRequest {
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
        query: Query,
    ) -> Result<mneme_datalog::QueryResult, String> {
        self.query_raw(build, query).map_err(datalog_text)
    }

    fn query_raw(
        &mut self,
        build: &mneme_datalog::DatalogBuild,
        query: Query,
    ) -> Result<mneme_datalog::QueryResult, DatalogError> {
        let mut service = DatalogService::new(&mut self.workspace);
        service.query_build(build, query)
    }
}

fn entity_payload(label: &str) -> mneme_core::Payload {
    mneme_core::Payload::new([
        (
            mneme_core::Symbol::from("entity-type"),
            Value::symbol("project"),
        ),
        (
            mneme_core::Symbol::from("label"),
            Value::string(label.to_owned()),
        ),
        (
            mneme_core::Symbol::from("properties"),
            Value::dictionary([]),
        ),
    ])
}

fn relation_payload(from: RecordId, to: RecordId) -> mneme_core::Payload {
    mneme_core::Payload::new([
        (
            mneme_core::Symbol::from("relation-type"),
            Value::symbol("depends"),
        ),
        (
            mneme_core::Symbol::from("from"),
            Reference::local(from, mneme_core::RecordKind::Entity).to_value(),
        ),
        (
            mneme_core::Symbol::from("to"),
            Reference::local(to, mneme_core::RecordKind::Entity).to_value(),
        ),
        (
            mneme_core::Symbol::from("properties"),
            Value::dictionary([]),
        ),
    ])
}

fn atom(predicate: &str, terms: Vec<Term>) -> Atom {
    Atom::new(predicate, terms)
}

fn var(name: &str) -> Term {
    Term::var(name)
}

fn constant(value: Value) -> Term {
    Term::constant(value)
}

fn bundle(rules: Vec<Rule>, complete: &[&str]) -> RuleBundle {
    RuleBundle::new(
        "base",
        "1",
        3,
        BTreeMap::from([("entity".to_owned(), 3), ("relation".to_owned(), 3)]),
        complete.iter().map(|name| (*name).to_owned()).collect(),
        rules,
    )
}

fn path_bundle() -> RuleBundle {
    bundle(
        vec![
            Rule::new(
                "edge",
                atom("path", vec![var("x"), var("y")]),
                vec![Literal::Positive(atom(
                    "relation",
                    vec![constant(Value::symbol("depends")), var("x"), var("y")],
                ))],
            ),
            Rule::new(
                "reach",
                atom("path", vec![var("x"), var("y")]),
                vec![
                    Literal::Positive(atom("path", vec![var("x"), var("z")])),
                    Literal::Positive(atom(
                        "relation",
                        vec![constant(Value::symbol("depends")), var("z"), var("y")],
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

fn add_assertion_support(harness: &mut Harness) -> Result<(), String> {
    harness.add_entity("assertion-entity", rid(0x10), &scope(), "A")?;
    let source_bytes = b"= Source A\n\nExact source A.\n";
    let (source_record, source_blob) = build_source(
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
    let span = SourceSpan::new(0, 10).expect("span");
    let evidence = build_evidence(
        rid(0x30),
        rev(0x31),
        &scope(),
        rid(0x40),
        rid(0x20),
        rev(0x21),
        Some(span),
        Some("a"),
        mneme_memory::SupportRelation::Supports,
        Origin::AuthoredStatement,
        &[],
    );
    let evidence_ref = Reference::local(evidence.record_id, mneme_core::RecordKind::Evidence);
    let assertion = build_proposed_assertion(
        rid(0x40),
        rev(0x41),
        &scope(),
        rid(0x10),
        "claim",
        Value::string("retained"),
        Stance::Affirm,
        Origin::AuthoredStatement,
        "author",
        ValidTime::always(),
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
    let decision = build_decision(
        rid(0x50),
        rev(0x51),
        &scope(),
        DecisionKind::Acceptance,
        rid(0x40),
        "author",
        "datalog-policy/v1",
        harness.workspace.current_revision().map_err(store_text)?,
        "accepted",
        "datalog fixture",
        &[],
        &[],
    );
    let accepted = build_assertion_revision(
        &current,
        rev(0x42),
        Lifecycle::Accepted,
        Reference::local(rid(0x50), mneme_core::RecordKind::Decision),
        None,
    );
    harness.commit("accept", vec![decision, accepted], Vec::new())
}

fn claim_bundle() -> RuleBundle {
    RuleBundle::new(
        "base",
        "1",
        3,
        BTreeMap::from([("assertion".to_owned(), 4)]),
        BTreeSet::from(["assertion".to_owned()]),
        vec![Rule::new(
            "claim",
            atom("claim", vec![var("subject"), var("value")]),
            vec![Literal::Positive(atom(
                "assertion",
                vec![
                    var("subject"),
                    constant(Value::symbol("claim")),
                    var("value"),
                    var("id"),
                ],
            ))],
        )],
    )
}

fn run_rules(_root: &Path, case: &Case) -> Result<(), String> {
    match case.expect.as_str() {
        "positive-recursive-and-scoped" => {
            let mut harness = Harness::new()?;
            add_graph(&mut harness)?;
            harness.add_entity("entity-d", rid(0x13), &other_scope(), "D")?;
            harness.add_relation("edge-cd", rid(0x22), &other_scope(), rid(0x12), rid(0x13))?;
            let build = harness.build(path_bundle(), BTreeSet::new(), Limits::default())?;
            if build.status != ExecutionStatus::Complete || build.context.scope != scope() {
                return Err("build did not complete in the authorized scope".to_owned());
            }
            let result = harness.query(&build, Query::all("path", 100))?;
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
            let generated = Rule::new(
                "grow",
                atom("grow", vec![var("next")]),
                vec![Literal::Positive(atom(
                    "relation",
                    vec![constant(Value::symbol("depends")), var("x"), var("y")],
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
            let generated = Rule::new(
                "grow",
                atom("grow", vec![var("next")]),
                vec![
                    Literal::Positive(atom("grow", vec![var("current")])),
                    Literal::Compare {
                        op: mneme_datalog::CompareOp::Lt,
                        left: var("current"),
                        right: constant(Value::string("aaaaa")),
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
                vec![Rule::new(
                    "unsafe",
                    atom("out", vec![var("unbound")]),
                    vec![Literal::Positive(atom(
                        "relation",
                        vec![constant(Value::symbol("depends")), var("x"), var("y")],
                    ))],
                )],
                &[],
            );
            let invalid_result = {
                let mut service = DatalogService::new(&mut harness.workspace);
                service.build(BuildRequest {
                    actor: "evaluation-runner".to_owned(),
                    scope: scope(),
                    revision,
                    bundle: invalid,
                    limits: Limits::default(),
                    publish: true,
                    incomplete_extents: BTreeSet::new(),
                    cancellation: None,
                })
            };
            if !matches!(invalid_result, Err(DatalogError::InvalidBundle(_))) {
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
                let mut service = DatalogService::new(&mut harness.workspace);
                let build = service
                    .build(BuildRequest {
                        actor: "evaluation-runner".to_owned(),
                        scope: scope(),
                        revision,
                        bundle: path_bundle(),
                        limits: Limits::default(),
                        publish: false,
                        incomplete_extents: BTreeSet::new(),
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
                let mut service = DatalogService::new(&mut harness.workspace);
                service.publish_build(&build)
            };
            if !matches!(
                stale,
                Err(DatalogError::Store(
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

fn run_completeness(_root: &Path, case: &Case) -> Result<(), String> {
    match case.expect.as_str() {
        "negative-requires-complete-extent" => {
            let mut harness = Harness::new()?;
            add_graph(&mut harness)?;
            let negation_rule = Rule::new(
                "isolated",
                atom("isolated", vec![var("x")]),
                vec![
                    Literal::Positive(atom("entity", vec![var("x"), var("t"), var("l")])),
                    Literal::Negative(atom(
                        "relation",
                        vec![constant(Value::symbol("depends")), var("x"), var("x")],
                    )),
                ],
            );
            let rules = bundle(vec![negation_rule], &["relation"]);
            let build = harness.build(rules.clone(), BTreeSet::new(), Limits::default())?;
            let complete = harness.query(
                &build,
                Query {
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
                BTreeSet::from(["relation".to_owned()]),
                Limits::default(),
            )?;
            let result = harness.query(
                &incomplete,
                Query {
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
                coverage.predicate == "isolated" && coverage.status == CoverageStatus::Incomplete
            }) {
                return Err("incomplete coverage was not reported".to_owned());
            }
            Ok(())
        }
        "forget-invalidates-projection" => {
            let mut harness = Harness::new()?;
            add_assertion_support(&mut harness)?;
            let old = harness.build(claim_bundle(), BTreeSet::new(), Limits::default())?;
            let before = harness.query(
                &old,
                Query {
                    predicate: "claim".to_owned(),
                    constants: vec![Some(rid(0x10).to_value()), Some(Value::string("retained"))],
                    limit: 10,
                    allow_stale: false,
                    cancellation: None,
                },
            )?;
            if before.rows.len() != 1 {
                return Err("accepted claim was not projected".to_owned());
            }
            let request = RetentionRequest {
                actor: "evaluation-runner".to_owned(),
                scope: scope(),
                base_revision: harness.workspace.current_revision().map_err(store_text)?,
                idempotency_key: "forget-source-a".to_owned(),
                operation: OperationKind::Forget,
                selector: Selector::Source(rid(0x20)),
                effective: None,
                policy: mneme_retention::RetentionPolicy {
                    version: mneme_retention::POLICY_VERSION.to_owned(),
                    retain_assertion_after_prune: true,
                    block_content_replay: true,
                    retain_withdrawn_evidence_metadata: true,
                },
            };
            Retention::new(&mut harness.workspace)
                .execute(request)
                .map_err(retention_text)?;
            let rebuilt = harness.build(claim_bundle(), BTreeSet::new(), Limits::default())?;
            let after = harness.query(&rebuilt, Query::all("claim", 10))?;
            if !after.rows.is_empty() {
                return Err("forgotten source still produced projection rows".to_owned());
            }
            let publish = {
                let mut service = DatalogService::new(&mut harness.workspace);
                service.publish_build(&old)
            };
            if !matches!(
                publish,
                Err(DatalogError::Store(
                    mneme_store::StoreError::BarrierAdvanced { .. }
                ))
            ) {
                return Err("forgotten source build was published".to_owned());
            }
            let stale = harness.query_raw(&old, Query::all("claim", 10));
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
            let complete_build =
                harness.build(path_bundle(), BTreeSet::new(), Limits::default())?;
            let empty = harness.query(
                &complete_build,
                Query {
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
            let truncated = harness.query(&complete_build, Query::all("path", 1))?;
            if !truncated.truncated || truncated.exhaustive {
                return Err("row-limited result was not marked truncated".to_owned());
            }
            let negation_rule = Rule::new(
                "isolated",
                atom("isolated", vec![var("x")]),
                vec![
                    Literal::Positive(atom("entity", vec![var("x"), var("t"), var("l")])),
                    Literal::Negative(atom(
                        "relation",
                        vec![constant(Value::symbol("depends")), var("x"), var("x")],
                    )),
                ],
            );
            let rules = bundle(vec![negation_rule], &["relation"]);
            let incomplete = harness.build(
                rules,
                BTreeSet::from(["relation".to_owned()]),
                Limits::default(),
            )?;
            let incomplete = harness.query(&incomplete, Query::all("isolated", 10))?;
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

fn run_limits(_root: &Path, case: &Case) -> Result<(), String> {
    match case.expect.as_str() {
        "timeout-and-row-cap-no-absence" => {
            let mut harness = Harness::new()?;
            add_graph(&mut harness)?;
            let timed = harness.build(
                path_bundle(),
                BTreeSet::new(),
                Limits {
                    max_work: 0,
                    ..Limits::default()
                },
            )?;
            if timed.status != ExecutionStatus::Timeout {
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
                Query {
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
            let build = harness.build(path_bundle(), BTreeSet::new(), Limits::default())?;
            let capped = harness.query(&build, Query::all("path", 1))?;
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
                let mut service = DatalogService::new(&mut harness.workspace);
                service
                    .build(BuildRequest {
                        actor: "evaluation-runner".to_owned(),
                        scope: scope(),
                        revision,
                        bundle: path_bundle(),
                        limits: Limits::default(),
                        publish: false,
                        incomplete_extents: BTreeSet::new(),
                        cancellation: Some(cancellation),
                    })
                    .map_err(datalog_text)?
            };
            if build.status != ExecutionStatus::Cancelled || build.work > build.limits.max_work {
                return Err(format!(
                    "cancelled build was not bounded: status {:?}, work {}",
                    build.status, build.work
                ));
            }
            let result = harness.query(&build, Query::all("path", 10))?;
            if result.status != ExecutionStatus::Cancelled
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
                BTreeSet::new(),
                Limits {
                    max_recursion_depth: 0,
                    ..Limits::default()
                },
            )?;
            if build.status != ExecutionStatus::Partial {
                return Err(format!(
                    "expected partial depth exhaustion, got {:?}",
                    build.status
                ));
            }
            let result = harness.query(&build, Query::all("path", 10))?;
            if result.exhaustive || result.absence_established {
                return Err("depth exhaustion claimed completeness or absence".to_owned());
            }
            if !result.coverage.iter().any(|coverage| {
                coverage.predicate == "path" && coverage.status == CoverageStatus::Incomplete
            }) {
                return Err("depth exhaustion did not mark path coverage incomplete".to_owned());
            }
            Ok(())
        }
        other => Err(format!("unknown datalog/limits expectation {other:?}")),
    }
}

fn store_text(error: StoreError) -> String {
    error.to_string()
}

fn datalog_text(error: DatalogError) -> String {
    error.to_string()
}

fn memory_text(error: mneme_memory::MemoryError) -> String {
    error.to_string()
}

fn retention_text(error: mneme_retention::RetentionError) -> String {
    error.to_string()
}

fn load_and_run(
    root: &Path,
    fixtures: &[ResolvedFixture],
    suite: &str,
    capability: &str,
    run: fn(&Path, &Case) -> Result<(), String>,
) -> Result<SuiteOutcome, HarnessError> {
    let mut outcomes = Vec::new();
    for fixture in fixtures {
        for case in load_cases(&fixture.path, &fixture.entry.suite)? {
            outcomes.push(finish(&case, run(root, &case)));
        }
    }
    Ok(SuiteOutcome::from_cases(suite, capability, outcomes))
}

/// Rule safety, recursion, scope, and support suite.
pub fn rules(root: &Path, fixtures: &[ResolvedFixture]) -> Result<SuiteOutcome, HarnessError> {
    load_and_run(root, fixtures, "datalog/rules", "datalog-views", run_rules)
}

/// Complete-extent and deletion barrier suite.
pub fn completeness(
    root: &Path,
    fixtures: &[ResolvedFixture],
) -> Result<SuiteOutcome, HarnessError> {
    load_and_run(
        root,
        fixtures,
        "datalog/completeness",
        "datalog-views",
        run_completeness,
    )
}

/// Timeout, cancellation, and row-bound suite.
pub fn limits(root: &Path, fixtures: &[ResolvedFixture]) -> Result<SuiteOutcome, HarnessError> {
    load_and_run(
        root,
        fixtures,
        "datalog/limits",
        "datalog-views",
        run_limits,
    )
}
