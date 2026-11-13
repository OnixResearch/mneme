//! Datalog rule, completeness, and limit suites over committed snapshots.
//!
//! Every suite in this file declares the case ids it implements. A fixture that
//! adds, drops, duplicates, or misroutes a case is a fixture defect reported
//! before any case runs, and every assertion compares the observed production
//! behaviour with the expectation the case's own fixture authors.

/// Read the fixture-authored expectation object of one case.
///
/// A case without an expectation cannot check anything, so it fails instead of
/// passing on a Rust literal that no fixture mutation can reach.
pub(crate) fn expectation(case: &crate::cases::Case) -> Result<&serde_json::Value, String> {
    crate::suites::required(case.value.as_ref(), "value", case)
}

/// Read one member of a fixture-authored expectation object.
pub(crate) fn member<'a>(
    object: &'a serde_json::Value,
    name: &str,
    case: &crate::cases::Case,
) -> Result<&'a serde_json::Value, String> {
    object
        .get(name)
        .ok_or_else(|| format!("fixture case {} is missing value.{name}", case.id))
}

/// Read one expected string.
pub(crate) fn expected_text(
    object: &serde_json::Value,
    name: &str,
    case: &crate::cases::Case,
) -> Result<String, String> {
    let value = member(object, name, case)?;
    value
        .as_str()
        .map(str::to_owned)
        .ok_or_else(|| format!("fixture case {} value.{name} must be a string", case.id))
}

/// Read one expected non-negative integer.
pub(crate) fn expected_count(
    object: &serde_json::Value,
    name: &str,
    case: &crate::cases::Case,
) -> Result<usize, String> {
    member(object, name, case)?
        .as_u64()
        .and_then(|value| usize::try_from(value).ok())
        .ok_or_else(|| {
            format!(
                "fixture case {} value.{name} must be a non-negative integer",
                case.id
            )
        })
}

/// Read one expected boolean.
pub(crate) fn expected_flag(
    object: &serde_json::Value,
    name: &str,
    case: &crate::cases::Case,
) -> Result<bool, String> {
    member(object, name, case)?
        .as_bool()
        .ok_or_else(|| format!("fixture case {} value.{name} must be a boolean", case.id))
}

/// Read one expected unsigned 64-bit count.
pub(crate) fn expected_u64(
    object: &serde_json::Value,
    name: &str,
    case: &crate::cases::Case,
) -> Result<u64, String> {
    member(object, name, case)?.as_u64().ok_or_else(|| {
        format!(
            "fixture case {} value.{name} must be a non-negative integer",
            case.id
        )
    })
}

/// Read one expected record identity written as lowercase hexadecimal.
pub(crate) fn expected_record(
    object: &serde_json::Value,
    name: &str,
    case: &crate::cases::Case,
) -> Result<mneme_core::RecordId, String> {
    let text = expected_text(object, name, case)?;
    mneme_core::RecordId::from_hex(&text)
        .map_err(|_| format!("fixture case {} value.{name} is not a record id", case.id))
}

/// Parse a `<class>:<local>` scope label.
fn scope_label(label: &str) -> Result<mneme_core::ScopeId, String> {
    let (class, local) = label
        .split_once(':')
        .ok_or_else(|| format!("scope label {label:?} must be <class>:<local>"))?;
    let class = mneme_core::ScopeClass::parse(class)
        .ok_or_else(|| format!("scope label {label:?} names an unknown scope class"))?;
    mneme_core::ScopeId::new(class, local)
        .map_err(|_| format!("scope label {label:?} has an invalid local name"))
}

fn rid(byte: u8) -> mneme_core::RecordId {
    mneme_core::RecordId::from_bytes([byte; 16])
}

fn rev(byte: u8) -> mneme_core::RevisionId {
    mneme_core::RevisionId::from_bytes([byte; 16])
}

fn store_text(error: mneme_store::Failure) -> String {
    error.to_string()
}

fn structured_text(error: mneme_datalog::Error) -> String {
    error.to_string()
}

fn memory_text(error: mneme_memory::EvidenceError) -> String {
    error.to_string()
}

fn retention_text(error: mneme_retention::PolicyError) -> String {
    error.to_string()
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
            mneme_store::WorkspaceConfig::new(
                Box::new(mneme_store::FixedClock::new(
                    mneme_core::Timestamp::from_nanos(1_000),
                )),
                Box::new(mneme_store::NoFaults),
            ),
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
            .ok_or_else(|| format!("fixture batch {key} has no records"))?;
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
        cancellation: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
    ) -> Result<mneme_datalog::Build, String> {
        let revision = self.workspace.current_revision().map_err(store_text)?;
        let mut service = mneme_datalog::Service::new(&mut self.workspace);
        service
            .build(mneme_datalog::BuildRequest {
                actor: "evaluation-runner".to_owned(),
                scope: scope_label(DEFAULT_SCOPE)?,
                revision,
                bundle,
                limits,
                publish: false,
                incomplete_extents: incomplete,
                cancellation,
                access: mneme_memory::Access::Operator,
                at: None,
            })
            .map_err(structured_text)
    }

    fn query(
        &mut self,
        build: &mneme_datalog::Build,
        query: mneme_datalog::Query,
    ) -> Result<mneme_datalog::QueryResult, String> {
        self.query_raw(build, query).map_err(structured_text)
    }

    fn query_raw(
        &mut self,
        build: &mneme_datalog::Build,
        query: mneme_datalog::Query,
    ) -> Result<mneme_datalog::QueryResult, mneme_datalog::Error> {
        let mut service = mneme_datalog::Service::new(&mut self.workspace);
        service.query_build(build, query)
    }
}

/// The scope every Datalog fixture builds in.
const DEFAULT_SCOPE: &str = "project:cedar";
/// The scope the excluded-content fixtures write to.
const EXCLUDED_SCOPE: &str = "project:birch";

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
    mneme_datalog::RuleBundle::new(mneme_datalog::RuleBundleOptions {
        id: "base".to_owned(),
        version: "1".to_owned(),
        schema_version: 3,
        base_predicates: std::collections::BTreeMap::from([
            ("entity".to_owned(), 3),
            ("relation".to_owned(), 3),
        ]),
        complete_predicates: complete.iter().map(|name| (*name).to_owned()).collect(),
        rules,
    })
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

/// The fixture graph: a three-node chain inside the scope.
fn add_graph(harness: &mut Harness) -> Result<(), String> {
    let scope = scope_label(DEFAULT_SCOPE)?;
    harness.add_entity("entity-a", rid(0x10), &scope, "A")?;
    harness.add_entity("entity-b", rid(0x11), &scope, "B")?;
    harness.add_entity("entity-c", rid(0x12), &scope, "C")?;
    harness.add_relation("edge-ab", rid(0x20), &scope, rid(0x10), rid(0x11))?;
    harness.add_relation("edge-bc", rid(0x21), &scope, rid(0x11), rid(0x12))?;
    Ok(())
}

/// A self-loop on the third node, so a negation has something to exclude.
fn add_self_loop(harness: &mut Harness) -> Result<(), String> {
    harness.add_relation(
        "edge-cc",
        rid(0x22),
        &scope_label(DEFAULT_SCOPE)?,
        rid(0x12),
        rid(0x12),
    )
}

fn add_excluded_node(harness: &mut Harness) -> Result<(), String> {
    let excluded = scope_label(EXCLUDED_SCOPE)?;
    harness.add_entity("entity-d", rid(0x13), &excluded, "D")?;
    harness.add_relation("edge-cd", rid(0x23), &excluded, rid(0x12), rid(0x13))?;
    Ok(())
}

fn test_limits() -> mneme_datalog::Limits {
    mneme_datalog::Limits {
        max_work: 100_000,
        max_time_ms: 2_000,
        max_result_rows: 1_000,
        max_supports_per_fact: 8,
        max_recursion_depth: 32,
    }
}

fn positive_recursive(case: &crate::cases::Case) -> Result<(), String> {
    let expectation = expectation(case)?;
    let expected_scope = scope_label(&expected_text(expectation, "scope", case)?)?;
    let expected_rows = expected_count(expectation, "rows", case)?;
    let expected_status = expected_text(expectation, "status", case)?;
    let mut harness = Harness::new()?;
    add_graph(&mut harness)?;
    add_excluded_node(&mut harness)?;
    let build = harness.build(
        path_bundle(),
        std::collections::BTreeSet::new(),
        test_limits(),
        None,
    )?;
    if build.status().name() != expected_status || build.context().scope != expected_scope {
        return Err(format!(
            "build reported status {:?} in scope {}",
            build.status().name(),
            build.context().scope
        ));
    }
    let result = harness.query(&build, mneme_datalog::Query::all("path", 100))?;
    if result.rows.len() != expected_rows || !result.exhaustive {
        return Err(format!(
            "expected {expected_rows} exhaustive path rows, observed {} (exhaustive {})",
            result.rows.len(),
            result.exhaustive
        ));
    }
    let excluded_id = expected_record(expectation, "excluded-entity", case)?;
    if result.rows.iter().any(|row| {
        row.values
            .iter()
            .any(|value| value == &excluded_id.to_value())
    }) {
        return Err("an excluded-scope record entered the derived rows".to_owned());
    }
    if expected_flag(expectation, "require-canonical-ancestry", case)?
        && result.rows.iter().any(|row| {
            row.supports.iter().any(|support| {
                support.premises.iter().any(|premise| {
                    premise.canonical.is_none() && premise.canonical_roots.is_empty()
                })
            })
        })
    {
        return Err("a derived premise named no canonical record".to_owned());
    }
    Ok(())
}

fn generative_head(case: &crate::cases::Case) -> Result<(), String> {
    let expectation = expectation(case)?;
    let expected = expected_text(expectation, "diagnostic", case)?;
    let rule_id = expected_text(expectation, "rule", case)?;
    let variable = expected_text(expectation, "variable", case)?;
    let generated = mneme_datalog::Rule::new(
        rule_id.clone(),
        atom("grow", vec![var(&variable)]),
        vec![mneme_datalog::Literal::Positive(atom(
            "relation",
            vec![
                constant(mneme_core::Value::symbol("depends")),
                var("x"),
                var("y"),
            ],
        ))],
    );
    let diagnostics = match bundle(vec![generated], &[]).validate() {
        Ok(_) => return Err("a generative rule head was registered".to_owned()),
        Err(diagnostics) => diagnostics,
    };
    let found = diagnostics.iter().find(|diagnostic| {
        diagnostic.code == expected.as_str()
            && diagnostic.rule.as_deref() == Some(rule_id.as_str())
            && diagnostic.message.contains(&variable)
    });
    if found.is_none() {
        return Err(format!(
            "expected diagnostic {expected:?} for rule {rule_id} and variable {variable}, saw {diagnostics:?}"
        ));
    }
    Ok(())
}

fn computed_body(case: &crate::cases::Case) -> Result<(), String> {
    let expectation = expectation(case)?;
    let compare_code = expected_text(expectation, "compare-diagnostic", case)?;
    let aggregate_code = expected_text(expectation, "aggregate-diagnostic", case)?;
    // A head variable the body only compares cannot be computed: the positive
    // literals never bind it, so registration must refuse it by name.
    let compared = mneme_datalog::Rule::new(
        "compare",
        atom("grow", vec![var("next")]),
        vec![
            mneme_datalog::Literal::Positive(atom(
                "relation",
                vec![
                    constant(mneme_core::Value::symbol("depends")),
                    var("x"),
                    var("y"),
                ],
            )),
            mneme_datalog::Literal::Compare {
                op: mneme_datalog::CompareOp::Lt,
                left: var("y"),
                right: var("next"),
            },
        ],
    );
    let diagnostics = match bundle(vec![compared], &["relation"]).validate() {
        Ok(_) => return Err("a compare-computed head was registered".to_owned()),
        Err(diagnostics) => diagnostics,
    };
    if !diagnostics.iter().any(|diagnostic| {
        diagnostic.code == compare_code.as_str() && diagnostic.message.contains("next")
    }) {
        return Err(format!(
            "compare-computed head was not refused with {compare_code}: {diagnostics:?}"
        ));
    }
    // An aggregate computes a new value, so it may only be registered over a
    // declared-complete body. With no predicate declared complete this body is
    // incomplete by the bundle's own declaration, and registration must refuse
    // it by name instead of deferring the refusal to evaluation.
    let incomplete = aggregate_rule();
    let diagnostics = match bundle(vec![incomplete.clone()], &[]).validate() {
        Ok(_) => return Err("an aggregate over an incomplete extent was registered".to_owned()),
        Err(diagnostics) => diagnostics,
    };
    if !diagnostics
        .iter()
        .any(|diagnostic| diagnostic.code == aggregate_code.as_str())
    {
        return Err(format!(
            "aggregate over an incomplete extent was not refused with {aggregate_code}: {diagnostics:?}"
        ));
    }
    // The positive control: the same computation over a complete extent
    // registers, so the refusals above are about computation and coverage, not
    // about aggregates as such.
    if expected_flag(expectation, "accepted-control", case)?
        && bundle(vec![incomplete], &["relation"]).validate().is_err()
    {
        return Err("a coverage-complete aggregate was refused".to_owned());
    }
    Ok(())
}

fn aggregate_rule() -> mneme_datalog::Rule {
    mneme_datalog::Rule::new(
        "totals",
        atom("totals", vec![var("x"), var("n")]),
        vec![
            mneme_datalog::Literal::Positive(atom(
                "relation",
                vec![
                    constant(mneme_core::Value::symbol("depends")),
                    var("x"),
                    var("y"),
                ],
            )),
            mneme_datalog::Literal::Aggregate {
                function: mneme_datalog::AggregateFunction::Count,
                input: constant(mneme_core::Value::integer(1)),
                output: "n".to_owned(),
            },
        ],
    )
}

fn publication_recheck(case: &crate::cases::Case) -> Result<(), String> {
    let expectation = expectation(case)?;
    let invalid_code = expected_text(expectation, "invalid-bundle-error", case)?;
    let stale_code = expected_text(expectation, "stale-error", case)?;
    let mut harness = Harness::new()?;
    add_graph(&mut harness)?;
    let projection_name = format!("datalog:base:{}", scope_label(DEFAULT_SCOPE)?);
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
    let revision = harness.workspace.current_revision().map_err(store_text)?;
    let invalid_result = {
        let mut service = mneme_datalog::Service::new(&mut harness.workspace);
        service.build(mneme_datalog::BuildRequest {
            actor: "evaluation-runner".to_owned(),
            scope: scope_label(DEFAULT_SCOPE)?,
            revision,
            bundle: invalid,
            limits: test_limits(),
            publish: true,
            incomplete_extents: std::collections::BTreeSet::new(),
            cancellation: None,
            access: mneme_memory::Access::Operator,
            at: None,
        })
    };
    if error_name(&invalid_result) != Some(invalid_code.clone()) {
        return Err(format!(
            "invalid bundle did not fail as {invalid_code}: {:?}",
            error_name(&invalid_result)
        ));
    }
    if harness
        .workspace
        .projection(&projection_name)
        .map_err(store_text)?
        .is_some()
    {
        return Err("an invalid bundle published a projection".to_owned());
    }
    let build = publish_and_barrier(harness, projection_name, revision, &stale_code)?;
    if build.status() != mneme_datalog::ExecutionStatus::Complete {
        return Err("the valid build did not complete".to_owned());
    }
    Ok(())
}

fn error_name<T>(result: &Result<T, mneme_datalog::Error>) -> Option<String> {
    match result {
        Ok(_) => None,
        Err(mneme_datalog::Error::InvalidBundle(_)) => Some("invalid-bundle".to_owned()),
        Err(mneme_datalog::Error::Store(mneme_store::Failure::BarrierAdvanced { .. })) => {
            Some("barrier-advanced".to_owned())
        }
        Err(other) => Some(other.to_string()),
    }
}

fn publish_and_barrier(
    mut harness: Harness,
    projection_name: String,
    revision: mneme_core::WorkspaceRevisionId,
    stale_code: &str,
) -> Result<mneme_datalog::Build, String> {
    let build = {
        let mut service = mneme_datalog::Service::new(&mut harness.workspace);
        let build = service
            .build(mneme_datalog::BuildRequest {
                actor: "evaluation-runner".to_owned(),
                scope: scope_label(DEFAULT_SCOPE)?,
                revision,
                bundle: path_bundle(),
                limits: test_limits(),
                publish: false,
                incomplete_extents: std::collections::BTreeSet::new(),
                cancellation: None,
                access: mneme_memory::Access::Operator,
                at: None,
            })
            .map_err(structured_text)?;
        service.publish_build(&build).map_err(structured_text)?;
        build
    };
    let published = harness
        .workspace
        .projection(&projection_name)
        .map_err(store_text)?
        .ok_or_else(|| "the valid build published no projection".to_owned())?;
    if published.revision != build.context().served_revision {
        return Err("the published projection names another revision".to_owned());
    }
    harness
        .workspace
        .advance_eligibility_barrier()
        .map_err(store_text)?;
    let stale = {
        let mut service = mneme_datalog::Service::new(&mut harness.workspace);
        service.publish_build(&build)
    };
    if error_name(&stale).as_deref() != Some(stale_code) {
        return Err(format!(
            "a stale build was not refused as {stale_code}: {:?}",
            error_name(&stale)
        ));
    }
    let unchanged = harness
        .workspace
        .projection(&projection_name)
        .map_err(store_text)?
        .ok_or_else(|| "the prior projection disappeared".to_owned())?;
    if unchanged.revision != published.revision {
        return Err("a stale publication replaced the prior projection".to_owned());
    }
    Ok(build)
}

fn isolated_bundle() -> mneme_datalog::RuleBundle {
    let negation_rule = mneme_datalog::Rule::new(
        "isolated",
        atom("isolated", vec![var("x")]),
        vec![
            mneme_datalog::Literal::Positive(atom("entity", vec![var("x"), var("t"), var("l")])),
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
    bundle(vec![negation_rule], &["relation"])
}

fn negative_complete(case: &crate::cases::Case) -> Result<(), String> {
    let expectation = expectation(case)?;
    let expected_rows = entity_list(expectation, "row-entities", case)?;
    let excluded = expected_record(expectation, "excluded-entity", case)?;
    let absent = expected_record(expectation, "absent-entity", case)?;
    let mut harness = Harness::new()?;
    add_graph(&mut harness)?;
    add_self_loop(&mut harness)?;
    let rules = isolated_bundle();
    let complete = harness.build(
        rules.clone(),
        std::collections::BTreeSet::new(),
        test_limits(),
        None,
    )?;
    let rows = harness.query(&complete, mneme_datalog::Query::all("isolated", 10))?;
    // The negative literal decides the answer: the self-loop node is excluded
    // and every other entity is returned.
    if !rows.exhaustive {
        return Err("a complete isolated query was not exhaustive".to_owned());
    }
    let observed = rows
        .rows
        .iter()
        .filter_map(|row| row.values.first())
        .filter_map(record_of_value)
        .collect::<std::collections::BTreeSet<_>>();
    let expected = expected_rows
        .iter()
        .copied()
        .collect::<std::collections::BTreeSet<_>>();
    if observed != expected {
        return Err(format!(
            "isolated rows differed: expected {} entities, observed {}",
            expected.len(),
            observed.len()
        ));
    }
    if observed.contains(&excluded) {
        return Err("the negated self-loop node was returned".to_owned());
    }
    require_absent_established(&mut harness, &complete, absent, expectation, case)?;
    require_incomplete_reported(&mut harness, rules, absent, expectation, case)
}

/// A complete extent must establish the absent entity's negation.
fn require_absent_established(
    harness: &mut Harness,
    complete: &mneme_datalog::Build,
    absent: mneme_core::RecordId,
    expectation: &serde_json::Value,
    case: &crate::cases::Case,
) -> Result<(), String> {
    let absent_result = harness.query(
        complete,
        mneme_datalog::Query {
            predicate: "isolated".to_owned(),
            constants: vec![Some(absent.to_value())],
            limit: 10,
            allow_stale: false,
            cancellation: None,
        },
    )?;
    let is_absence_expected = expected_flag(expectation, "absent-established", case)?;
    if !absent_result.rows.is_empty() || absent_result.absence_established != is_absence_expected {
        return Err("a complete absent answer did not establish absence".to_owned());
    }
    Ok(())
}

/// An incomplete extent must report its own incompleteness, not absence.
fn require_incomplete_reported(
    harness: &mut Harness,
    rules: mneme_datalog::RuleBundle,
    absent: mneme_core::RecordId,
    expectation: &serde_json::Value,
    case: &crate::cases::Case,
) -> Result<(), String> {
    let incomplete = harness.build(
        rules,
        std::collections::BTreeSet::from(["relation".to_owned()]),
        test_limits(),
        None,
    )?;
    let result = harness.query(
        &incomplete,
        mneme_datalog::Query {
            predicate: "isolated".to_owned(),
            constants: vec![Some(absent.to_value())],
            limit: 10,
            allow_stale: false,
            cancellation: None,
        },
    )?;
    if result.exhaustive != expected_flag(expectation, "incomplete-exhaustive", case)?
        || result.absence_established
            != expected_flag(expectation, "incomplete-absence-established", case)?
    {
        return Err("an incomplete extent reported completeness".to_owned());
    }
    let coverage = expected_text(expectation, "incomplete-coverage", case)?;
    if !result
        .coverage
        .iter()
        .any(|entry| entry.predicate == "isolated" && entry.status.name() == coverage)
    {
        return Err(format!(
            "incomplete coverage was not reported as {coverage}"
        ));
    }
    Ok(())
}

fn entity_list(
    object: &serde_json::Value,
    name: &str,
    case: &crate::cases::Case,
) -> Result<Vec<mneme_core::RecordId>, String> {
    let items = member(object, name, case)?
        .as_array()
        .ok_or_else(|| format!("fixture case {} value.{name} must be an array", case.id))?;
    items
        .iter()
        .map(|item| {
            let text = item.as_str().ok_or_else(|| {
                format!("fixture case {} value.{name} must hold strings", case.id)
            })?;
            mneme_core::RecordId::from_hex(text)
                .map_err(|_| format!("fixture case {} value.{name} holds a non-id", case.id))
        })
        .collect()
}

fn record_of_value(value: &mneme_core::Value) -> Option<mneme_core::RecordId> {
    mneme_core::RecordId::from_value(value, &mneme_core::Path::root()).ok()
}

fn claim_bundle() -> mneme_datalog::RuleBundle {
    mneme_datalog::RuleBundle::new(mneme_datalog::RuleBundleOptions {
        id: "base".to_owned(),
        version: "1".to_owned(),
        schema_version: 3,
        base_predicates: std::collections::BTreeMap::from([("assertion".to_owned(), 4)]),
        complete_predicates: std::collections::BTreeSet::from(["assertion".to_owned()]),
        rules: vec![mneme_datalog::Rule::new(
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
    })
}

/// The evidence and proposed-assertion records of the retained claim fixture.
fn claim_records(
    scope: &mneme_core::ScopeId,
) -> Result<(mneme_store::RecordDraft, mneme_store::RecordDraft), String> {
    let evidence = mneme_memory::build_evidence(
        rid(0x30),
        rev(0x31),
        scope,
        mneme_memory::EvidenceOptions {
            assertion: rid(0x40),
            source: rid(0x20),
            source_revision: rev(0x21),
            span: Some(mneme_core::SourceSpan::new(0, 10).map_err(|error| error.to_owned())?),
            anchor: Some("a"),
            relation: mneme_memory::SupportRelation::Supports,
            origin: mneme_core::Origin::AuthoredStatement,
            ancestry: &[],
        },
    );
    let evidence_ref =
        mneme_core::Reference::local(evidence.record_id, mneme_core::RecordKind::Evidence);
    let assertion = mneme_memory::build_proposed_assertion(
        rid(0x40),
        rev(0x41),
        scope,
        mneme_memory::ProposedAssertionOptions {
            subject: rid(0x10),
            predicate: "claim",
            value: mneme_core::Value::string("retained"),
            stance: mneme_memory::Stance::Affirm,
            origin: mneme_core::Origin::AuthoredStatement,
            asserted_by: "author",
            valid_time: mneme_core::ValidTime::always(),
            evidence: &[evidence_ref],
            extraction: None,
            superseded_by: None,
        },
    );
    Ok((evidence, assertion))
}

fn add_accepted_claim(harness: &mut Harness) -> Result<(), String> {
    let scope = scope_label(DEFAULT_SCOPE)?;
    harness.add_entity("assertion-entity", rid(0x10), &scope, "A")?;
    let source_bytes = b"= Source A\n\nExact source A.\n";
    let (source_record, source_blob) = mneme_memory::build_source(
        rid(0x20),
        rev(0x21),
        &scope,
        mneme_memory::SourceOptions {
            bytes: source_bytes,
            media_type: "text/asciidoc",
            entity: Some(rid(0x10)),
            path_hint: Some("a.adoc"),
        },
    )
    .map_err(memory_text)?;
    harness.commit("sources", vec![source_record], vec![source_blob])?;
    let (evidence, assertion) = claim_records(&scope)?;
    harness.commit("evidence", vec![evidence, assertion], Vec::new())?;
    let current = harness
        .workspace
        .record_revisions(rid(0x40))
        .map_err(store_text)?
        .into_iter()
        .next_back()
        .ok_or_else(|| "the fixture assertion has no revision".to_owned())?;
    let decision = mneme_memory::build_decision(
        rid(0x50),
        rev(0x51),
        &scope,
        mneme_memory::DecisionOptions {
            kind: mneme_memory::DecisionKind::Acceptance,
            target: rid(0x40),
            // The lifecycle rule admits a decision only from the principal
            // that commits the same batch.
            actor: "evaluation-runner",
            policy: "datalog-policy/v1",
            input_revision: harness.workspace.current_revision().map_err(store_text)?,
            outcome: "accepted",
            rationale: "datalog fixture",
            evidence: &[],
            related: &[],
        },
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

fn forget_invalidates(case: &crate::cases::Case) -> Result<(), String> {
    let expectation = expectation(case)?;
    let before_rows = expected_count(expectation, "before-rows", case)?;
    let after_rows = expected_count(expectation, "after-rows", case)?;
    let publication_code = expected_text(expectation, "publication-error", case)?;
    let query_code = expected_text(expectation, "query-error", case)?;
    let mut harness = Harness::new()?;
    add_accepted_claim(&mut harness)?;
    let old = harness.build(
        claim_bundle(),
        std::collections::BTreeSet::new(),
        test_limits(),
        None,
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
    if before.rows.len() != before_rows {
        return Err(format!(
            "expected {before_rows} accepted claim rows, observed {}",
            before.rows.len()
        ));
    }
    forget_source_a(&mut harness)?;
    let rebuilt = harness.build(
        claim_bundle(),
        std::collections::BTreeSet::new(),
        test_limits(),
        None,
    )?;
    let after = harness.query(&rebuilt, mneme_datalog::Query::all("claim", 10))?;
    if after.rows.len() != after_rows {
        return Err(format!(
            "expected {after_rows} rows after the forget, observed {}",
            after.rows.len()
        ));
    }
    let publish = {
        let mut service = mneme_datalog::Service::new(&mut harness.workspace);
        service.publish_build(&old)
    };
    if error_name(&publish).as_deref() != Some(publication_code.as_str()) {
        return Err(format!(
            "a build past the forget barrier was not refused as {publication_code}"
        ));
    }
    let stale = harness.query_raw(&old, mneme_datalog::Query::all("claim", 10));
    if error_name(&stale).as_deref() != Some(query_code.as_str()) {
        return Err(format!(
            "a stale projection was not refused as {query_code}"
        ));
    }
    Ok(())
}

/// Forget the retained claim's source through the retention engine.
fn forget_source_a(harness: &mut Harness) -> Result<(), String> {
    let request = mneme_retention::Request {
        actor: "evaluation-runner".to_owned(),
        scope: scope_label(DEFAULT_SCOPE)?,
        base_revision: harness.workspace.current_revision().map_err(store_text)?,
        idempotency_key: "forget-source-a".to_owned(),
        operation: mneme_retention::OperationKind::Forget,
        selector: mneme_retention::Selector::Source(rid(0x20)),
        effective: None,
        policy: retention_policy(),
    };
    mneme_retention::Engine::new(&mut harness.workspace)
        .execute(request)
        .map(|_outcome| ())
        .map_err(retention_text)
}

fn retention_policy() -> mneme_retention::Policy {
    mneme_retention::Policy {
        version: mneme_retention::POLICY_VERSION.to_owned(),
        retain_assertion_after_prune: true,
        block_content_replay: true,
        retain_withdrawn_evidence_metadata: true,
    }
}

fn serialization(case: &crate::cases::Case) -> Result<(), String> {
    let expectation = expectation(case)?;
    let summaries = member(expectation, "summaries", case)?
        .as_array()
        .ok_or_else(|| format!("fixture case {} value.summaries must be an array", case.id))?;
    if summaries.len() != 3 {
        return Err("the serialization case expects exactly three summaries".to_owned());
    }
    let mut harness = Harness::new()?;
    add_graph(&mut harness)?;
    let complete_build = harness.build(
        path_bundle(),
        std::collections::BTreeSet::new(),
        test_limits(),
        None,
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
    let truncated = harness.query(&complete_build, mneme_datalog::Query::all("path", 1))?;
    let incomplete_build = harness.build(
        isolated_bundle(),
        std::collections::BTreeSet::from(["relation".to_owned()]),
        test_limits(),
        None,
    )?;
    let incomplete = harness.query(&incomplete_build, mneme_datalog::Query::all("isolated", 10))?;
    let observed = [&empty, &incomplete, &truncated];
    let mut encoded = Vec::with_capacity(observed.len());
    for (index, result) in observed.iter().enumerate() {
        let expected = &summaries[index];
        check_summary(result, expected, case)?;
        encoded.push(mneme_core::binary::encode(&result.summary_value()));
    }
    // Distinctness alone would also hold if the flags were dropped entirely,
    // so the flag comparison above is the primary assertion and this is the
    // additional one the case is named for.
    if encoded[0] == encoded[1] || encoded[0] == encoded[2] || encoded[1] == encoded[2] {
        return Err("result summaries are not distinguishable".to_owned());
    }
    Ok(())
}

fn check_summary(
    result: &mneme_datalog::QueryResult,
    expected: &serde_json::Value,
    case: &crate::cases::Case,
) -> Result<(), String> {
    let summary = result.summary_value();
    for name in [
        "exhaustive",
        "truncated",
        "absence-established",
        "status",
        "row-count",
    ] {
        let expected_value = member(expected, name, case)?;
        let serialized =
            summary_member(&summary, name).ok_or_else(|| format!("summary is missing {name}"))?;
        let serialized = summary_json(&serialized);
        if &serialized != expected_value {
            return Err(format!(
                "summary {name} serialized as {serialized:?}, fixture expects {expected_value:?}"
            ));
        }
    }
    Ok(())
}

fn summary_member(summary: &mneme_core::Value, name: &str) -> Option<mneme_core::Value> {
    summary
        .as_dictionary()
        .and_then(|entries| entries.get(&mneme_core::Value::symbol(name)).cloned())
}

/// Decode one summary member back into the fixture's JSON vocabulary.
fn summary_json(value: &mneme_core::Value) -> serde_json::Value {
    if let Some(flag) = value.as_boolean() {
        return serde_json::Value::Bool(flag);
    }
    if let Some(symbol) = value.as_symbol() {
        return serde_json::Value::String(symbol.as_str().to_owned());
    }
    if let Some(text) = value.as_string() {
        return serde_json::Value::String(text.to_owned());
    }
    if let Some(integer) = value.as_integer().and_then(|integer| integer.to_i64()) {
        return serde_json::Value::from(integer);
    }
    serde_json::Value::String(value.to_text())
}

fn timeout_and_row_cap(case: &crate::cases::Case) -> Result<(), String> {
    let expectation = expectation(case)?;
    let work_limit = expected_u64(expectation, "work-limit", case)?;
    let expected_status = expected_text(expectation, "build-status", case)?;
    let row_limit = expected_count(expectation, "row-limit", case)?;
    let mut harness = Harness::new()?;
    add_graph(&mut harness)?;
    let timed = harness.build(
        path_bundle(),
        std::collections::BTreeSet::new(),
        mneme_datalog::Limits {
            max_work: work_limit,
            ..test_limits()
        },
        None,
    )?;
    if timed.status().name() != expected_status {
        return Err(format!(
            "expected a {expected_status} build, observed {:?}",
            timed.status().name()
        ));
    }
    if timed.limits().max_work != work_limit {
        return Err("the timeout envelope does not report the requested work limit".to_owned());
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
        return Err("a timed-out query established absence".to_owned());
    }
    if absent.work != timed.work() {
        return Err("a timed-out query reported different work than its build".to_owned());
    }
    let build = harness.build(
        path_bundle(),
        std::collections::BTreeSet::new(),
        test_limits(),
        None,
    )?;
    let capped = harness.query(&build, mneme_datalog::Query::all("path", row_limit))?;
    if capped.rows.len() != expected_count(expectation, "capped-rows", case)?
        || capped.truncated != expected_flag(expectation, "capped-truncated", case)?
        || capped.exhaustive != expected_flag(expectation, "capped-exhaustive", case)?
        || capped.absence_established
            != expected_flag(expectation, "capped-absence-established", case)?
    {
        return Err(format!(
            "row cap reported {} rows, truncated {}, exhaustive {}, absence {}",
            capped.rows.len(),
            capped.truncated,
            capped.exhaustive,
            capped.absence_established
        ));
    }
    if capped.work != build.work() || capped.work > build.limits().max_work {
        return Err("row-cap query work escaped its build envelope".to_owned());
    }
    Ok(())
}

fn cancellation(case: &crate::cases::Case) -> Result<(), String> {
    let expectation = expectation(case)?;
    let build_status = expected_text(expectation, "build-status", case)?;
    let query_status = expected_text(expectation, "query-status", case)?;
    let reason = expected_text(expectation, "reason", case)?;
    let mut harness = Harness::new()?;
    add_graph(&mut harness)?;
    let cancel = || std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
    let cancelled = harness.build(
        path_bundle(),
        std::collections::BTreeSet::new(),
        test_limits(),
        Some(cancel()),
    )?;
    if cancelled.status().name() != build_status || cancelled.work() > cancelled.limits().max_work {
        return Err(format!(
            "a pre-cancelled build reported status {:?} and work {}",
            cancelled.status().name(),
            cancelled.work()
        ));
    }
    let result = harness.query(&cancelled, mneme_datalog::Query::all("path", 10))?;
    if result.status.name() != query_status
        || !result.rows.is_empty()
        || result.exhaustive
        || result.absence_established
    {
        return Err("a cancelled build produced a successful query".to_owned());
    }
    // A cancelled answer reports exactly the work its build was charged; a
    // different figure would be work the build never accounted for.
    if result.work != cancelled.work() {
        return Err(format!(
            "a cancelled query reported work {}, but its build reported {}",
            result.work,
            cancelled.work()
        ));
    }
    // Cancellation of the query itself, not only of its build, must also be
    // reported as cancelled and carry no rows.
    let build = harness.build(
        path_bundle(),
        std::collections::BTreeSet::new(),
        test_limits(),
        None,
    )?;
    let cancelled_query = harness.query(
        &build,
        mneme_datalog::Query {
            predicate: "path".to_owned(),
            constants: Vec::new(),
            limit: 10,
            allow_stale: false,
            cancellation: Some(cancel()),
        },
    )?;
    if cancelled_query.status.name() != query_status
        || !cancelled_query.rows.is_empty()
        || cancelled_query.exhaustive
        || cancelled_query.absence_established
        || cancelled_query.reason.as_deref() != Some(reason.as_str())
    {
        return Err("a cancelled query did not report its cancellation".to_owned());
    }
    Ok(())
}

fn depth_exhaustion(case: &crate::cases::Case) -> Result<(), String> {
    let expectation = expectation(case)?;
    let depth = expected_count(expectation, "max-recursion-depth", case)?;
    let expected_status = expected_text(expectation, "build-status", case)?;
    let predicate = expected_text(expectation, "coverage-predicate", case)?;
    let coverage = expected_text(expectation, "coverage-status", case)?;
    let mut harness = Harness::new()?;
    add_graph(&mut harness)?;
    let build = harness.build(
        path_bundle(),
        std::collections::BTreeSet::new(),
        mneme_datalog::Limits {
            max_recursion_depth: depth,
            ..test_limits()
        },
        None,
    )?;
    if build.status().name() != expected_status {
        return Err(format!(
            "expected a {expected_status} depth exhaustion, observed {:?}",
            build.status().name()
        ));
    }
    let result = harness.query(&build, mneme_datalog::Query::all("path", 10))?;
    if result.exhaustive || result.absence_established {
        return Err("depth exhaustion claimed completeness or absence".to_owned());
    }
    if !result
        .coverage
        .iter()
        .any(|entry| entry.predicate == predicate && entry.status.name() == coverage)
    {
        return Err(format!(
            "depth exhaustion did not mark {predicate} coverage {coverage}"
        ));
    }
    Ok(())
}

/// One declared case: the fixture id it implements, the expectation the fixture
/// must declare for it, and the check that runs.
///
/// The expectation is a separate member so a fixture whose `expect` is swapped
/// or corrupted fails the case instead of exercising whatever scenario the id
/// happens to name. The suites that run case functions of this shape share the
/// declaration and the runner below.
pub(crate) struct Scenario {
    pub(crate) id: &'static str,
    pub(crate) expect: &'static str,
    pub(crate) run: fn(&crate::cases::Case) -> Result<(), String>,
}

/// Run every fixture case against the scenario its id declares.
///
/// An undeclared id or a fixture expectation that differs from the declared one
/// fails that case; a duplicated or missing scenario is a fixture defect that
/// aborts the suite, because a suite must not pass with coverage it lost.
pub(crate) fn run_scenarios(
    fixtures: &[crate::cases::ResolvedFixture],
    suite: &str,
    capability: &str,
    scenarios: &[Scenario],
) -> Result<crate::summary::SuiteOutcome, crate::HarnessError> {
    let mut seen = std::collections::BTreeSet::new();
    let mut outcomes = Vec::new();
    for fixture in fixtures {
        let cases = crate::suites::load_cases(&fixture.path, &fixture.entry.suite)?;
        outcomes.reserve(cases.len());
        for case in cases {
            let Some(scenario) = scenarios.iter().find(|scenario| scenario.id == case.id) else {
                outcomes.push(crate::summary::CaseOutcome::failed(
                    &case.id,
                    format!("no scenario is declared for case id {:?}", case.id),
                ));
                continue;
            };
            if case.expect != scenario.expect {
                outcomes.push(crate::summary::CaseOutcome::failed(
                    &case.id,
                    format!(
                        "fixture declares expectation {:?} but this case implements {:?}",
                        case.expect, scenario.expect
                    ),
                ));
                continue;
            }
            if !seen.insert(scenario.id) {
                outcomes.push(crate::summary::CaseOutcome::failed(
                    &case.id,
                    format!("suite {suite} declares scenario {:?} twice", scenario.id),
                ));
                continue;
            }
            outcomes.push(crate::summary::CaseOutcome::resolved(
                &case.id,
                case.declared_skip(),
                (scenario.run)(&case),
            ));
        }
    }
    outcomes.reserve(scenarios.len());
    for scenario in scenarios {
        if !seen.contains(scenario.id) {
            outcomes.push(crate::summary::CaseOutcome::failed(
                scenario.id,
                "no fixture case implements this declared scenario".to_owned(),
            ));
        }
    }
    Ok(crate::summary::SuiteOutcome::from_cases(
        suite, capability, outcomes,
    ))
}

/// The datalog/rules scenarios this runner implements.
const RULES_SCENARIOS: &[Scenario] = &[
    Scenario {
        id: "positive-recursive-and-scoped",
        expect: "scoped-recursion",
        run: positive_recursive,
    },
    Scenario {
        id: "generative-head-rejected",
        expect: "generative-head",
        run: generative_head,
    },
    Scenario {
        id: "computed-body-recursion-refused",
        expect: "computed-body",
        run: computed_body,
    },
    Scenario {
        id: "publication-recheck-rejects-stale-and-invalid",
        expect: "publication-barrier",
        run: publication_recheck,
    },
];

/// The datalog/completeness scenarios this runner implements.
const COMPLETENESS_SCENARIOS: &[Scenario] = &[
    Scenario {
        id: "negative-requires-complete-extent",
        expect: "negation-coverage",
        run: negative_complete,
    },
    Scenario {
        id: "forget-invalidates-projection",
        expect: "forget-barrier",
        run: forget_invalidates,
    },
    Scenario {
        id: "serialization-distinguishes-empty-incomplete-truncated",
        expect: "summary-encodings",
        run: serialization,
    },
];

/// The datalog/limits scenarios this runner implements.
const LIMITS_SCENARIOS: &[Scenario] = &[
    Scenario {
        id: "timeout-and-row-cap-no-absence",
        expect: "work-and-row-limits",
        run: timeout_and_row_cap,
    },
    Scenario {
        id: "cancellation-is-not-completion",
        expect: "cancellation",
        run: cancellation,
    },
    Scenario {
        id: "recursion-depth-exhaustion-no-absence",
        expect: "depth-bound",
        run: depth_exhaustion,
    },
];

/// Rule safety, recursion, scope, and support suite.
pub fn rules(
    _root: &std::path::Path,
    fixtures: &[crate::cases::ResolvedFixture],
) -> Result<crate::summary::SuiteOutcome, crate::HarnessError> {
    run_scenarios(fixtures, "datalog/rules", "datalog-views", RULES_SCENARIOS)
}

/// Complete-extent and deletion barrier suite.
pub fn completeness(
    _root: &std::path::Path,
    fixtures: &[crate::cases::ResolvedFixture],
) -> Result<crate::summary::SuiteOutcome, crate::HarnessError> {
    run_scenarios(
        fixtures,
        "datalog/completeness",
        "datalog-views",
        COMPLETENESS_SCENARIOS,
    )
}

/// Timeout, cancellation, and row-bound suite.
pub fn limits(
    _root: &std::path::Path,
    fixtures: &[crate::cases::ResolvedFixture],
) -> Result<crate::summary::SuiteOutcome, crate::HarnessError> {
    run_scenarios(
        fixtures,
        "datalog/limits",
        "datalog-views",
        LIMITS_SCENARIOS,
    )
}
