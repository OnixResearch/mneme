//! Tier 2 standing `mneme-datalog` closure, validation, and stratified-negation gap views
//! (`OnixResearch/mneme#82`).
//!
//! Derives over canonical `entity/3` and `relation/3` extents (both complete):
//! - Co-reference & bridge views: `shared_artifact/3`, `co_author/3`, `topic_cooccurs/3`,
//!   and bounded transitive `connected/2`.
//! - SHACL-style graph integrity violation flags: `relation_violation/3`.
//! - Stratified-negation gap views: `unlinked_entity/3`.

/// Summary of the built-in Tier 2 Datalog evaluation over a committed workspace revision.
#[derive(Clone, Debug)]
pub(crate) struct DatalogClosureReport {
    pub(crate) shared_artifact_rows: usize,
    pub(crate) shared_artifact_status: String,
    pub(crate) co_author_rows: usize,
    pub(crate) co_author_status: String,
    pub(crate) topic_cooccurs_rows: usize,
    pub(crate) topic_cooccurs_status: String,
    pub(crate) connected_rows: usize,
    pub(crate) connected_status: String,
    pub(crate) violation_rows: usize,
    pub(crate) violation_status: String,
    pub(crate) unlinked_entity_rows: usize,
    pub(crate) unlinked_entity_status: String,
}

impl DatalogClosureReport {
    /// Render the report in JSON, preserving existing field names for backward compatibility.
    #[must_use]
    pub(crate) fn to_json(&self) -> serde_json::Value {
        serde_json::json!({
            "sharedArtifactRows": self.shared_artifact_rows,
            "sharedArtifactStatus": self.shared_artifact_status,
            "coAuthorRows": self.co_author_rows,
            "coAuthorStatus": self.co_author_status,
            "topicCooccursRows": self.topic_cooccurs_rows,
            "topicCooccursStatus": self.topic_cooccurs_status,
            "connectedRows": self.connected_rows,
            "connectedStatus": self.connected_status,
            "violationRows": self.violation_rows,
            "violationStatus": self.violation_status,
            "unlinkedEntityRows": self.unlinked_entity_rows,
            "unlinkedEntityStatus": self.unlinked_entity_status,
        })
    }
}

/// Evaluate the built-in Tier 2 Datalog rule bundle within declared resource limits.
pub(crate) fn run_builtin_datalog(
    workspace: &mut mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
    revision: mneme_core::WorkspaceRevisionId,
    limits: &crate::DatalogLimits,
) -> Result<DatalogClosureReport, crate::CliError> {
    let bundle = builtin_closure_bundle()?;
    let mut service = mneme_datalog::Service::new(workspace);
    let request = datalog_build_request(scope, revision, bundle, limits);
    // Auto-discovered relations are strictly `proposed`, so gap views (`not has_relation`)
    // use `NegationSemantics::Strict` to treat any active (`Accepted | Proposed`) relation
    // as linking the entity, surfacing only truly unlinked/unfiled entities.
    let eval_config = mneme_datalog::EvaluationConfig {
        negation: mneme_datalog::NegationSemantics::Strict,
        ..mneme_datalog::EvaluationConfig::default()
    };
    let build = service
        .build_with_config(request, eval_config)
        .map_err(|error| crate::CliError::Message(error.to_string()))?;

    let shared = query_datalog(&mut service, &build, "shared_artifact")?;
    let co_author = query_datalog(&mut service, &build, "co_author")?;
    let topic_cooccurs = query_datalog(&mut service, &build, "topic_cooccurs")?;
    let connected = query_datalog(&mut service, &build, "connected")?;
    let violations = query_datalog(&mut service, &build, "relation_violation")?;
    let unlinked = query_datalog(&mut service, &build, "unlinked_entity")?;

    Ok(DatalogClosureReport {
        shared_artifact_rows: shared.rows.len(),
        shared_artifact_status: shared.status.name().to_owned(),
        co_author_rows: co_author.rows.len(),
        co_author_status: co_author.status.name().to_owned(),
        topic_cooccurs_rows: topic_cooccurs.rows.len(),
        topic_cooccurs_status: topic_cooccurs.status.name().to_owned(),
        connected_rows: connected.rows.len(),
        connected_status: connected.status.name().to_owned(),
        violation_rows: violations.rows.len(),
        violation_status: violations.status.name().to_owned(),
        unlinked_entity_rows: unlinked.rows.len(),
        unlinked_entity_status: unlinked.status.name().to_owned(),
    })
}

fn datalog_build_request(
    scope: &mneme_core::ScopeId,
    revision: mneme_core::WorkspaceRevisionId,
    bundle: mneme_datalog::RuleBundle,
    limits: &crate::DatalogLimits,
) -> mneme_datalog::BuildRequest {
    mneme_datalog::BuildRequest {
        actor: "auto-relation-discovery".to_owned(),
        scope: scope.clone(),
        revision,
        bundle,
        limits: limits.limits(),
        publish: false,
        incomplete_extents: std::collections::BTreeSet::new(),
        cancellation: None,
        access: mneme_memory::Access::Operator,
        at: None,
    }
}

fn query_datalog(
    service: &mut mneme_datalog::Service<'_>,
    build: &mneme_datalog::Build,
    predicate: &str,
) -> Result<mneme_datalog::QueryResult, crate::CliError> {
    service
        .query_build(build, mneme_datalog::Query::all(predicate, 256))
        .map_err(|error| crate::CliError::Message(error.to_string()))
}

pub(crate) fn builtin_closure_bundle() -> Result<mneme_datalog::RuleBundle, crate::CliError> {
    let bundle_val = builtin_bundle_value();
    mneme_api::parse_bundle(&bundle_val, &mneme_core::Path::root())
        .map_err(|error| crate::CliError::Message(crate::api_error_text(&error)))
}

fn builtin_bundle_value() -> mneme_core::Value {
    mneme_core::Value::symbol_dictionary([
        symbol_entry("id", mneme_core::Value::string("builtin-auto-relations")),
        symbol_entry("version", mneme_core::Value::string("2")),
        symbol_entry("schema-version", mneme_core::Value::integer(3)),
        symbol_entry("base-predicates", builtin_base_predicates()),
        symbol_entry("complete-predicates", builtin_complete_predicates()),
        symbol_entry("rules", mneme_core::Value::sequence(builtin_rules())),
    ])
}

fn symbol_entry(key: &str, value: mneme_core::Value) -> (mneme_core::Symbol, mneme_core::Value) {
    (mneme_core::Symbol::from(key), value)
}

fn builtin_base_predicates() -> mneme_core::Value {
    mneme_core::Value::symbol_dictionary([
        symbol_entry("entity", mneme_core::Value::integer(3)),
        symbol_entry("relation", mneme_core::Value::integer(3)),
    ])
}

fn builtin_complete_predicates() -> mneme_core::Value {
    mneme_core::Value::sequence(vec![
        mneme_core::Value::string("entity"),
        mneme_core::Value::string("relation"),
        mneme_core::Value::string("has_relation"),
    ])
}

fn builtin_rules() -> Vec<mneme_core::Value> {
    let mut rules = vec![
        shared_relation_rule("shared-repo", "shared_artifact", "links_repo", "Target"),
        shared_relation_rule("shared-paper", "shared_artifact", "cites_arxiv", "Target"),
        shared_relation_rule("shared-doi", "shared_artifact", "cites_doi", "Target"),
        shared_relation_rule("co-author", "co_author", "authored_by", "Author"),
    ];
    rules.extend(topic_cooccurs_rules());
    rules.extend(connected_rules());
    rules.extend(violation_rules());
    rules.extend(gap_view_rules());
    rules
}

fn shared_relation_rule(
    rule_name: &str,
    head_predicate: &str,
    relation_kind: &str,
    shared_var: &str,
) -> mneme_core::Value {
    datalog_rule(
        rule_name,
        datalog_atom(
            head_predicate,
            vec![
                datalog_variable("A"),
                datalog_variable("B"),
                datalog_variable(shared_var),
            ],
        ),
        vec![
            datalog_positive(datalog_atom(
                "relation",
                vec![
                    datalog_constant(relation_kind),
                    datalog_variable("A"),
                    datalog_variable(shared_var),
                ],
            )),
            datalog_positive(datalog_atom(
                "relation",
                vec![
                    datalog_constant(relation_kind),
                    datalog_variable("B"),
                    datalog_variable(shared_var),
                ],
            )),
        ],
    )
}

fn topic_cooccurs_rules() -> Vec<mneme_core::Value> {
    vec![
        datalog_rule(
            "topic-cooccurs-mentions",
            datalog_atom(
                "topic_cooccurs",
                vec![
                    datalog_variable("A"),
                    datalog_variable("B"),
                    datalog_variable("Topic"),
                ],
            ),
            vec![
                datalog_positive(datalog_atom(
                    "relation",
                    vec![
                        datalog_constant("mentions"),
                        datalog_variable("A"),
                        datalog_variable("Topic"),
                    ],
                )),
                datalog_positive(datalog_atom(
                    "relation",
                    vec![
                        datalog_constant("mentions"),
                        datalog_variable("B"),
                        datalog_variable("Topic"),
                    ],
                )),
                datalog_compare("ne", datalog_variable("A"), datalog_variable("B")),
            ],
        ),
        datalog_rule(
            "topic-cooccurs-wikilink",
            datalog_atom(
                "topic_cooccurs",
                vec![
                    datalog_variable("A"),
                    datalog_variable("B"),
                    datalog_variable("Topic"),
                ],
            ),
            vec![
                datalog_positive(datalog_atom(
                    "relation",
                    vec![
                        datalog_constant("wikilink"),
                        datalog_variable("A"),
                        datalog_variable("Topic"),
                    ],
                )),
                datalog_positive(datalog_atom(
                    "relation",
                    vec![
                        datalog_constant("wikilink"),
                        datalog_variable("B"),
                        datalog_variable("Topic"),
                    ],
                )),
                datalog_positive(datalog_atom(
                    "entity",
                    vec![
                        datalog_variable("Topic"),
                        datalog_constant("topic"),
                        datalog_variable("Label"),
                    ],
                )),
                datalog_compare("ne", datalog_variable("A"), datalog_variable("B")),
            ],
        ),
    ]
}

fn connected_rules() -> Vec<mneme_core::Value> {
    vec![
        datalog_rule(
            "direct-link-forward",
            datalog_atom(
                "direct_link",
                vec![datalog_variable("A"), datalog_variable("B")],
            ),
            vec![
                datalog_positive(datalog_atom(
                    "relation",
                    vec![
                        datalog_variable("Type"),
                        datalog_variable("A"),
                        datalog_variable("B"),
                    ],
                )),
                datalog_compare("ne", datalog_variable("A"), datalog_variable("B")),
            ],
        ),
        datalog_rule(
            "direct-link-reverse",
            datalog_atom(
                "direct_link",
                vec![datalog_variable("B"), datalog_variable("A")],
            ),
            vec![
                datalog_positive(datalog_atom(
                    "relation",
                    vec![
                        datalog_variable("Type"),
                        datalog_variable("A"),
                        datalog_variable("B"),
                    ],
                )),
                datalog_compare("ne", datalog_variable("A"), datalog_variable("B")),
            ],
        ),
        datalog_rule(
            "connected-base",
            datalog_atom(
                "connected",
                vec![datalog_variable("A"), datalog_variable("B")],
            ),
            vec![datalog_positive(datalog_atom(
                "direct_link",
                vec![datalog_variable("A"), datalog_variable("B")],
            ))],
        ),
        datalog_rule(
            "connected-step",
            datalog_atom(
                "connected",
                vec![datalog_variable("A"), datalog_variable("C")],
            ),
            vec![
                datalog_positive(datalog_atom(
                    "connected",
                    vec![datalog_variable("A"), datalog_variable("B")],
                )),
                datalog_positive(datalog_atom(
                    "direct_link",
                    vec![datalog_variable("B"), datalog_variable("C")],
                )),
                datalog_compare("ne", datalog_variable("A"), datalog_variable("C")),
            ],
        ),
    ]
}

fn violation_rules() -> Vec<mneme_core::Value> {
    vec![
        datalog_rule(
            "violation-self-loop",
            datalog_atom(
                "relation_violation",
                vec![
                    datalog_constant("self_loop"),
                    datalog_variable("A"),
                    datalog_variable("B"),
                ],
            ),
            vec![
                datalog_positive(datalog_atom(
                    "relation",
                    vec![
                        datalog_variable("Type"),
                        datalog_variable("A"),
                        datalog_variable("B"),
                    ],
                )),
                datalog_compare("eq", datalog_variable("A"), datalog_variable("B")),
            ],
        ),
        pair_conflict_violation_rule(
            "violation-contradicts-supports",
            "contradicts_and_supports",
            "contradicts",
            "supports",
        ),
        pair_conflict_violation_rule(
            "violation-contradicts-same-concept",
            "contradicts_same_concept",
            "contradicts",
            "same_concept",
        ),
        symmetric_cycle_violation_rule(
            "violation-supersedes-cycle",
            "supersedes_cycle",
            "supersedes",
        ),
        symmetric_cycle_violation_rule("violation-extends-cycle", "extends_cycle", "extends"),
    ]
}

fn pair_conflict_violation_rule(
    rule_name: &str,
    violation_kind: &str,
    rel_a: &str,
    rel_b: &str,
) -> mneme_core::Value {
    datalog_rule(
        rule_name,
        datalog_atom(
            "relation_violation",
            vec![
                datalog_constant(violation_kind),
                datalog_variable("A"),
                datalog_variable("B"),
            ],
        ),
        vec![
            datalog_positive(datalog_atom(
                "relation",
                vec![
                    datalog_constant(rel_a),
                    datalog_variable("A"),
                    datalog_variable("B"),
                ],
            )),
            datalog_positive(datalog_atom(
                "relation",
                vec![
                    datalog_constant(rel_b),
                    datalog_variable("A"),
                    datalog_variable("B"),
                ],
            )),
        ],
    )
}

fn symmetric_cycle_violation_rule(
    rule_name: &str,
    violation_kind: &str,
    rel_kind: &str,
) -> mneme_core::Value {
    datalog_rule(
        rule_name,
        datalog_atom(
            "relation_violation",
            vec![
                datalog_constant(violation_kind),
                datalog_variable("A"),
                datalog_variable("B"),
            ],
        ),
        vec![
            datalog_positive(datalog_atom(
                "relation",
                vec![
                    datalog_constant(rel_kind),
                    datalog_variable("A"),
                    datalog_variable("B"),
                ],
            )),
            datalog_positive(datalog_atom(
                "relation",
                vec![
                    datalog_constant(rel_kind),
                    datalog_variable("B"),
                    datalog_variable("A"),
                ],
            )),
        ],
    )
}

fn gap_view_rules() -> Vec<mneme_core::Value> {
    vec![
        datalog_rule(
            "has-relation-outgoing",
            datalog_atom("has_relation", vec![datalog_variable("Entity")]),
            vec![datalog_positive(datalog_atom(
                "relation",
                vec![
                    datalog_variable("Type"),
                    datalog_variable("Entity"),
                    datalog_variable("Other"),
                ],
            ))],
        ),
        datalog_rule(
            "has-relation-incoming",
            datalog_atom("has_relation", vec![datalog_variable("Entity")]),
            vec![datalog_positive(datalog_atom(
                "relation",
                vec![
                    datalog_variable("Type"),
                    datalog_variable("Other"),
                    datalog_variable("Entity"),
                ],
            ))],
        ),
        datalog_rule(
            "unlinked-entity-gap",
            datalog_atom(
                "unlinked_entity",
                vec![
                    datalog_variable("Entity"),
                    datalog_variable("Type"),
                    datalog_variable("Label"),
                ],
            ),
            vec![
                datalog_positive(datalog_atom(
                    "entity",
                    vec![
                        datalog_variable("Entity"),
                        datalog_variable("Type"),
                        datalog_variable("Label"),
                    ],
                )),
                datalog_negative(datalog_atom(
                    "has_relation",
                    vec![datalog_variable("Entity")],
                )),
            ],
        ),
    ]
}

fn datalog_variable(name: &str) -> mneme_core::Value {
    mneme_core::Value::symbol_dictionary([
        (
            mneme_core::Symbol::from("kind"),
            mneme_core::Value::symbol("variable"),
        ),
        (
            mneme_core::Symbol::from("name"),
            mneme_core::Value::string(name),
        ),
    ])
}

fn datalog_constant(value: &str) -> mneme_core::Value {
    mneme_core::Value::symbol_dictionary([
        (
            mneme_core::Symbol::from("kind"),
            mneme_core::Value::symbol("constant"),
        ),
        (
            mneme_core::Symbol::from("value"),
            mneme_core::Value::symbol(value),
        ),
    ])
}

fn datalog_atom(predicate: &str, terms: Vec<mneme_core::Value>) -> mneme_core::Value {
    mneme_core::Value::symbol_dictionary([
        (
            mneme_core::Symbol::from("predicate"),
            mneme_core::Value::string(predicate),
        ),
        (
            mneme_core::Symbol::from("terms"),
            mneme_core::Value::sequence(terms),
        ),
    ])
}

fn datalog_positive(atom: mneme_core::Value) -> mneme_core::Value {
    mneme_core::Value::symbol_dictionary([
        (
            mneme_core::Symbol::from("kind"),
            mneme_core::Value::symbol("positive"),
        ),
        (mneme_core::Symbol::from("atom"), atom),
    ])
}

fn datalog_negative(atom: mneme_core::Value) -> mneme_core::Value {
    mneme_core::Value::symbol_dictionary([
        (
            mneme_core::Symbol::from("kind"),
            mneme_core::Value::symbol("negative"),
        ),
        (mneme_core::Symbol::from("atom"), atom),
    ])
}

fn datalog_compare(
    op: &str,
    left: mneme_core::Value,
    right: mneme_core::Value,
) -> mneme_core::Value {
    mneme_core::Value::symbol_dictionary([
        (
            mneme_core::Symbol::from("kind"),
            mneme_core::Value::symbol("compare"),
        ),
        (
            mneme_core::Symbol::from("op"),
            mneme_core::Value::symbol(op),
        ),
        (mneme_core::Symbol::from("left"), left),
        (mneme_core::Symbol::from("right"), right),
    ])
}

fn datalog_rule(
    id: &str,
    head: mneme_core::Value,
    body: Vec<mneme_core::Value>,
) -> mneme_core::Value {
    mneme_core::Value::symbol_dictionary([
        (
            mneme_core::Symbol::from("id"),
            mneme_core::Value::string(id),
        ),
        (mneme_core::Symbol::from("head"), head),
        (
            mneme_core::Symbol::from("body"),
            mneme_core::Value::sequence(body),
        ),
    ])
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn builtin_bundle_parses_and_validates() {
        let bundle = builtin_closure_bundle().expect("valid tier-2 datalog bundle");
        assert_eq!(bundle.id, "builtin-auto-relations");
        assert_eq!(bundle.version, "2");
        assert!(bundle.rules.len() >= 15);
        bundle.validate().expect("builtin Tier 2 bundle validates");
    }
}
