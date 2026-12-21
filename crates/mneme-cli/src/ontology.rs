//! OWL-EL-to-SHACL constraint rewriting into `mneme-datalog` validation shapes
//! (`#79`, `arXiv:2608.14324`) and Warded Datalog+- expressivity classification
//! (`#78`, `arXiv:1807.08709`).
//!
//! Compiles a declarative OWL-EL axiom subset (`subclass`, `disjoint`, `domain`,
//! `range`, `subproperty`) directly into a validated, deterministic
//! `mneme_datalog::RuleBundle` over Mneme's canonical `entity/3` and
//! `relation/3` extents, emitting typed `shape_violation/4` facts without any
//! external OWL/SHACL reasoner.

use std::collections::{BTreeMap, BTreeSet};

/// Schema identifier for OWL-EL ontology axiom input documents.
pub const ONTOLOGY_SCHEMA: &str = "mneme.owl-el-ontology.v1";
/// Schema identifier for ontology validation reports.
pub const ONTOLOGY_VALIDATION_SCHEMA: &str = "mneme.ontology-validation.v1";

/// Derived predicate holding transitive class memberships `(EntityId, ClassSymbol)`.
pub const INFERRED_CLASS_PREDICATE: &str = "inferred_class";
/// Derived predicate holding transitive relation memberships `(PropSymbol, FromId, ToId)`.
pub const INFERRED_RELATION_PREDICATE: &str = "inferred_relation";
/// Derived predicate holding SHACL-style violations `(ViolationKind, FocusId, TargetSym, AxiomRef)`.
pub const SHAPE_VIOLATION_PREDICATE: &str = "shape_violation";

const MAX_ONTOLOGY_AXIOMS: usize = 4_096;
const MAX_IDENTIFIER_BYTES: usize = 128;
const DEFAULT_VIOLATION_QUERY_LIMIT: usize = 1_000;

/// Errors returned while validating, compiling, encoding, or evaluating an ontology.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OntologyError {
    /// Input ontology schema or identifier failed validation.
    InvalidSpec(String),
    /// Compiled `RuleBundle` failed `mneme-datalog` registration checks.
    InvalidBundle(String),
    /// Preserves/JSON serialization error.
    Encode(String),
    /// Workspace or Datalog evaluation error.
    Evaluation(String),
}

impl std::fmt::Display for OntologyError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidSpec(msg) => write!(f, "invalid ontology spec: {msg}"),
            Self::InvalidBundle(msg) => write!(f, "compiled rule bundle invalid: {msg}"),
            Self::Encode(msg) => write!(f, "ontology encoding error: {msg}"),
            Self::Evaluation(msg) => write!(f, "ontology evaluation error: {msg}"),
        }
    }
}

impl std::error::Error for OntologyError {}

/// Declarative OWL-EL axiom supported by the local-first SHACL shape compiler.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub enum OwlElAxiom {
    /// Class subsumption (`sub ⊑ sup`): every entity of type `sub` inherits `sup`.
    Subclass { sub: String, sup: String },
    /// Class disjointness (`left ⊓ right ⊑ ⊥`): no entity may hold both classes.
    Disjoint { left: String, right: String },
    /// Property domain (`∃property.⊤ ⊑ class`): every subject of `property` must hold `class`.
    Domain { property: String, class: String },
    /// Property range (`⊤ ⊑ ∀property.class`): every object of `property` must hold `class`.
    Range { property: String, class: String },
    /// Property subsumption (`sub ⊑ sup`): every `sub` edge implies a `sup` edge.
    Subproperty { sub: String, sup: String },
}

/// Versioned OWL-EL ontology specification compiled into `mneme-datalog` shapes.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct OntologySpec {
    pub schema: String,
    pub id: String,
    pub version: String,
    pub axioms: Vec<OwlElAxiom>,
}

/// Result of compiling an [`OntologySpec`] into a validated [`mneme_datalog::RuleBundle`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CompiledOntology {
    pub bundle: mneme_datalog::RuleBundle,
    pub canonical_axioms: Vec<OwlElAxiom>,
    pub has_violation_rules: bool,
}

/// One typed ontology shape violation emitted by `shape_violation/4`.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize)]
pub struct ShapeViolation {
    pub kind: String,
    pub focus: String,
    pub expected: String,
    pub axiom: String,
}

/// Read-only ontology validation report evaluated over one workspace revision.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OntologyValidationReport {
    pub schema: String,
    pub ontology_id: String,
    pub ontology_version: String,
    pub revision: String,
    pub scope: String,
    pub status: String,
    pub is_complete: bool,
    pub work: u64,
    pub rule_count: usize,
    pub valid: bool,
    pub violation_count: usize,
    pub violations: Vec<ShapeViolation>,
}

/// Expressivity classification under Bellomarini-Sallinger-Gottlob Warded Datalog+- (`arXiv:1807.08709`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub enum WardedClass {
    /// Every head variable is bound in a positive body atom (admitted by `mneme-datalog`).
    MnemeDatalogSafe,
    /// Contains existential head variables, and every rule satisfies the Vadalog wardedness condition (PTIME data complexity).
    WardedExistential,
    /// Contains existential head variables and violates wardedness (dangerous join across atoms or non-harmless shared variable).
    NonWarded,
}

/// Static wardedness analysis result for one Datalog+- rule bundle.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WardedAnalysis {
    pub class: WardedClass,
    pub affected_positions: Vec<(String, usize)>,
    pub existential_rules: Vec<String>,
    pub non_warded_rules: Vec<String>,
}

/// Parse an [`OntologySpec`] from JSON text and validate its schema envelope.
pub fn parse_ontology_spec(text: &str) -> Result<OntologySpec, OntologyError> {
    let spec: OntologySpec = serde_json::from_str(text)
        .map_err(|err| OntologyError::InvalidSpec(format!("malformed JSON: {err}")))?;
    validate_spec(&spec)?;
    Ok(spec)
}

/// Compile a declarative OWL-EL [`OntologySpec`] into a validated `mneme-datalog`
/// [`mneme_datalog::RuleBundle`] enforcing taxonomy closure and SHACL-style
/// violation shapes over `entity/3` and `relation/3`.
pub fn compile_owl_el_to_shapes(spec: &OntologySpec) -> Result<CompiledOntology, OntologyError> {
    validate_spec(spec)?;
    let canonical_axioms = canonicalize_axioms(&spec.axioms);
    let mut rules = Vec::with_capacity(canonical_axioms.len().saturating_add(2));
    rules.push(base_class_seed_rule());
    rules.push(base_relation_seed_rule());

    let mut has_violation_rules = false;
    for (index, axiom) in canonical_axioms.iter().enumerate() {
        let (rule, is_violation) = compile_axiom_rule(index, axiom);
        if is_violation {
            has_violation_rules = true;
        }
        rules.push(rule);
    }

    let base_predicates = BTreeMap::from([("entity".to_owned(), 3), ("relation".to_owned(), 3)]);
    let complete_predicates = BTreeSet::from([
        "entity".to_owned(),
        "relation".to_owned(),
        INFERRED_CLASS_PREDICATE.to_owned(),
        INFERRED_RELATION_PREDICATE.to_owned(),
    ]);

    let bundle = mneme_datalog::RuleBundle::new(mneme_datalog::RuleBundleOptions {
        id: spec.id.clone(),
        version: spec.version.clone(),
        schema_version: mneme_api::RULE_BUNDLE_SCHEMA_VERSION,
        base_predicates,
        complete_predicates,
        rules,
    });

    if let Err(diagnostics) = bundle.validate() {
        let summary = diagnostics
            .into_iter()
            .map(|d| format!("[{}] {}", d.code, d.message))
            .collect::<Vec<_>>()
            .join("; ");
        return Err(OntologyError::InvalidBundle(summary));
    }

    Ok(CompiledOntology {
        bundle,
        canonical_axioms,
        has_violation_rules,
    })
}

/// Encode a compiled [`mneme_datalog::RuleBundle`] into Mneme's canonical
/// `mneme.preserves-tagged-json` document format accepted by `mneme memory query`.
pub fn encode_rule_bundle_tagged_json(
    bundle: &mneme_datalog::RuleBundle,
) -> Result<String, OntologyError> {
    let value = rule_bundle_to_preserves_value(bundle)?;
    let doc = mneme_core::encode_document(&value);
    serde_json::to_string_pretty(&doc).map_err(|err| OntologyError::Encode(err.to_string()))
}

/// Compile `spec` and evaluate its validation shapes strictly read-only against
/// one workspace revision, returning typed `shape_violation/4` findings.
pub fn validate_vault_with_ontology(
    workspace: &mut mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
    pinned_revision: Option<mneme_core::WorkspaceRevisionId>,
    spec: &OntologySpec,
    limits: mneme_datalog::Limits,
) -> Result<OntologyValidationReport, OntologyError> {
    let compiled = compile_owl_el_to_shapes(spec)?;
    let revision = match pinned_revision {
        Some(rev) => rev,
        None => workspace
            .current_revision()
            .map_err(|err| OntologyError::Evaluation(err.to_string()))?,
    };
    let rule_count = compiled.bundle.rules.len();
    let request = mneme_datalog::BuildRequest {
        actor: "ontology-validator".to_owned(),
        scope: scope.clone(),
        revision,
        bundle: compiled.bundle,
        limits,
        publish: false,
        incomplete_extents: BTreeSet::new(),
        cancellation: None,
        access: mneme_memory::Access::Operator,
        at: None,
    };

    let mut service = mneme_datalog::Service::new(workspace);
    let build = service
        .build(request)
        .map_err(|err| OntologyError::Evaluation(err.to_string()))?;
    let status_name = build.status().name().to_owned();
    let is_complete = matches!(build.status(), mneme_datalog::ExecutionStatus::Complete);
    let work = build.work();

    let violations = if compiled.has_violation_rules {
        let mut query = mneme_datalog::Query::all(
            SHAPE_VIOLATION_PREDICATE.to_owned(),
            DEFAULT_VIOLATION_QUERY_LIMIT,
        );
        query.allow_stale = pinned_revision.is_some();
        let result = service
            .query_build(&build, query)
            .map_err(|err| OntologyError::Evaluation(err.to_string()))?;
        extract_violations(&result)
    } else {
        Vec::new()
    };

    let violation_count = violations.len();
    let valid = is_complete && violation_count == 0;
    Ok(OntologyValidationReport {
        schema: ONTOLOGY_VALIDATION_SCHEMA.to_owned(),
        ontology_id: spec.id.clone(),
        ontology_version: spec.version.clone(),
        revision: revision.to_hex(),
        scope: scope.to_string(),
        status: status_name,
        is_complete,
        work,
        rule_count,
        valid,
        violation_count,
        violations,
    })
}

/// Statically classify a [`mneme_datalog::RuleBundle`] along the Warded Datalog+-
/// expressivity boundary (Bellomarini, Sallinger & Gottlob, `arXiv:1807.08709`).
///
/// Computes the affected-position fixpoint for existential head variables and
/// checks whether every dangerous variable in each rule is contained within a
/// single ward atom whose variables shared with the remaining body are harmless.
pub fn analyze_wardedness(bundle: &mneme_datalog::RuleBundle) -> WardedAnalysis {
    let mut existential_rules = Vec::new();
    let mut affected: BTreeSet<(String, usize)> = BTreeSet::new();

    for rule in &bundle.rules {
        let body_vars = positive_body_variables(rule);
        let mut has_existential = false;
        for (pos, term) in rule.head.terms.iter().enumerate() {
            if let mneme_datalog::Term::Variable(name) = term
                && !body_vars.contains(name)
            {
                has_existential = true;
                affected.insert((rule.head.predicate.clone(), pos));
            }
        }
        if has_existential {
            existential_rules.push(rule.id.clone());
        }
    }

    if existential_rules.is_empty() {
        return WardedAnalysis {
            class: WardedClass::MnemeDatalogSafe,
            affected_positions: Vec::new(),
            existential_rules,
            non_warded_rules: Vec::new(),
        };
    }

    propagate_affected_positions(&bundle.rules, &mut affected);

    let mut non_warded_rules = Vec::new();
    for rule in &bundle.rules {
        if !rule_is_warded(rule, &affected) {
            non_warded_rules.push(rule.id.clone());
        }
    }

    let class = if non_warded_rules.is_empty() {
        WardedClass::WardedExistential
    } else {
        WardedClass::NonWarded
    };

    WardedAnalysis {
        class,
        affected_positions: affected.into_iter().collect(),
        existential_rules,
        non_warded_rules,
    }
}

fn validate_spec(spec: &OntologySpec) -> Result<(), OntologyError> {
    if spec.schema != ONTOLOGY_SCHEMA {
        return Err(OntologyError::InvalidSpec(format!(
            "unsupported schema {:?}; expected {:?}",
            spec.schema, ONTOLOGY_SCHEMA
        )));
    }
    validate_non_empty_text("id", &spec.id)?;
    validate_non_empty_text("version", &spec.version)?;
    if spec.axioms.len() > MAX_ONTOLOGY_AXIOMS {
        return Err(OntologyError::InvalidSpec(format!(
            "axiom count {} exceeds bound {MAX_ONTOLOGY_AXIOMS}",
            spec.axioms.len()
        )));
    }
    for axiom in &spec.axioms {
        validate_axiom(axiom)?;
    }
    Ok(())
}

fn validate_non_empty_text(field: &str, value: &str) -> Result<(), OntologyError> {
    let trimmed = value.trim();
    if trimmed.is_empty() || trimmed.len() > MAX_IDENTIFIER_BYTES {
        return Err(OntologyError::InvalidSpec(format!(
            "field {field:?} must be 1..={MAX_IDENTIFIER_BYTES} bytes"
        )));
    }
    Ok(())
}

fn validate_symbol_name(field: &str, value: &str) -> Result<(), OntologyError> {
    if value.is_empty() || value.len() > MAX_IDENTIFIER_BYTES {
        return Err(OntologyError::InvalidSpec(format!(
            "identifier {field:?} must be 1..={MAX_IDENTIFIER_BYTES} bytes"
        )));
    }
    let valid_chars = value
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b':'));
    let valid_start = value
        .as_bytes()
        .first()
        .is_some_and(|b| b.is_ascii_alphanumeric() || *b == b'_');
    if !valid_chars || !valid_start {
        return Err(OntologyError::InvalidSpec(format!(
            "identifier {field:?} ({value:?}) must match [A-Za-z0-9_][A-Za-z0-9_:-]*"
        )));
    }
    Ok(())
}

fn validate_axiom(axiom: &OwlElAxiom) -> Result<(), OntologyError> {
    match axiom {
        OwlElAxiom::Subclass { sub, sup } => {
            validate_symbol_name("sub", sub)?;
            validate_symbol_name("sup", sup)
        }
        OwlElAxiom::Disjoint { left, right } => {
            validate_symbol_name("left", left)?;
            validate_symbol_name("right", right)
        }
        OwlElAxiom::Domain { property, class } | OwlElAxiom::Range { property, class } => {
            validate_symbol_name("property", property)?;
            validate_symbol_name("class", class)
        }
        OwlElAxiom::Subproperty { sub, sup } => {
            validate_symbol_name("sub", sub)?;
            validate_symbol_name("sup", sup)
        }
    }
}

fn canonicalize_axioms(axioms: &[OwlElAxiom]) -> Vec<OwlElAxiom> {
    let mut set = BTreeSet::new();
    for axiom in axioms {
        let normalized = match axiom {
            OwlElAxiom::Disjoint { left, right } if left > right => OwlElAxiom::Disjoint {
                left: right.clone(),
                right: left.clone(),
            },
            other => other.clone(),
        };
        set.insert(normalized);
    }
    set.into_iter().collect()
}

fn base_class_seed_rule() -> mneme_datalog::Rule {
    mneme_datalog::Rule::new(
        "owl_el_seed_class",
        mneme_datalog::Atom::new(
            INFERRED_CLASS_PREDICATE,
            vec![mneme_datalog::Term::var("E"), mneme_datalog::Term::var("C")],
        ),
        vec![mneme_datalog::Literal::Positive(mneme_datalog::Atom::new(
            "entity",
            vec![
                mneme_datalog::Term::var("E"),
                mneme_datalog::Term::var("C"),
                mneme_datalog::Term::var("L"),
            ],
        ))],
    )
}

fn base_relation_seed_rule() -> mneme_datalog::Rule {
    mneme_datalog::Rule::new(
        "owl_el_seed_relation",
        mneme_datalog::Atom::new(
            INFERRED_RELATION_PREDICATE,
            vec![
                mneme_datalog::Term::var("P"),
                mneme_datalog::Term::var("X"),
                mneme_datalog::Term::var("Y"),
            ],
        ),
        vec![mneme_datalog::Literal::Positive(mneme_datalog::Atom::new(
            "relation",
            vec![
                mneme_datalog::Term::var("P"),
                mneme_datalog::Term::var("X"),
                mneme_datalog::Term::var("Y"),
            ],
        ))],
    )
}

fn compile_axiom_rule(index: usize, axiom: &OwlElAxiom) -> (mneme_datalog::Rule, bool) {
    match axiom {
        OwlElAxiom::Subclass { sub, sup } => (compile_subclass_rule(index, sub, sup), false),
        OwlElAxiom::Subproperty { sub, sup } => (compile_subproperty_rule(index, sub, sup), false),
        OwlElAxiom::Disjoint { left, right } => (compile_disjoint_rule(index, left, right), true),
        OwlElAxiom::Domain { property, class } => {
            (compile_domain_rule(index, property, class), true)
        }
        OwlElAxiom::Range { property, class } => (compile_range_rule(index, property, class), true),
    }
}

fn compile_subclass_rule(index: usize, sub: &str, sup: &str) -> mneme_datalog::Rule {
    mneme_datalog::Rule::new(
        format!("owl_el_subclass_{index:04}"),
        mneme_datalog::Atom::new(
            INFERRED_CLASS_PREDICATE,
            vec![
                mneme_datalog::Term::var("E"),
                mneme_datalog::Term::constant(mneme_core::Value::symbol(sup)),
            ],
        ),
        vec![mneme_datalog::Literal::Positive(mneme_datalog::Atom::new(
            INFERRED_CLASS_PREDICATE,
            vec![
                mneme_datalog::Term::var("E"),
                mneme_datalog::Term::constant(mneme_core::Value::symbol(sub)),
            ],
        ))],
    )
}

fn compile_subproperty_rule(index: usize, sub: &str, sup: &str) -> mneme_datalog::Rule {
    mneme_datalog::Rule::new(
        format!("owl_el_subproperty_{index:04}"),
        mneme_datalog::Atom::new(
            INFERRED_RELATION_PREDICATE,
            vec![
                mneme_datalog::Term::constant(mneme_core::Value::symbol(sup)),
                mneme_datalog::Term::var("X"),
                mneme_datalog::Term::var("Y"),
            ],
        ),
        vec![mneme_datalog::Literal::Positive(mneme_datalog::Atom::new(
            INFERRED_RELATION_PREDICATE,
            vec![
                mneme_datalog::Term::constant(mneme_core::Value::symbol(sub)),
                mneme_datalog::Term::var("X"),
                mneme_datalog::Term::var("Y"),
            ],
        ))],
    )
}

fn compile_disjoint_rule(index: usize, left: &str, right: &str) -> mneme_datalog::Rule {
    let axiom_ref = format!("disjoint:{left}:{right}");
    mneme_datalog::Rule::new(
        format!("owl_el_disjoint_{index:04}"),
        mneme_datalog::Atom::new(
            SHAPE_VIOLATION_PREDICATE,
            vec![
                mneme_datalog::Term::constant(mneme_core::Value::symbol("disjoint_classes")),
                mneme_datalog::Term::var("E"),
                mneme_datalog::Term::constant(mneme_core::Value::symbol(right)),
                mneme_datalog::Term::constant(mneme_core::Value::string(axiom_ref)),
            ],
        ),
        vec![
            mneme_datalog::Literal::Positive(mneme_datalog::Atom::new(
                INFERRED_CLASS_PREDICATE,
                vec![
                    mneme_datalog::Term::var("E"),
                    mneme_datalog::Term::constant(mneme_core::Value::symbol(left)),
                ],
            )),
            mneme_datalog::Literal::Positive(mneme_datalog::Atom::new(
                INFERRED_CLASS_PREDICATE,
                vec![
                    mneme_datalog::Term::var("E"),
                    mneme_datalog::Term::constant(mneme_core::Value::symbol(right)),
                ],
            )),
        ],
    )
}

fn compile_domain_rule(index: usize, property: &str, class: &str) -> mneme_datalog::Rule {
    let axiom_ref = format!("domain:{property}:{class}");
    mneme_datalog::Rule::new(
        format!("owl_el_domain_{index:04}"),
        mneme_datalog::Atom::new(
            SHAPE_VIOLATION_PREDICATE,
            vec![
                mneme_datalog::Term::constant(mneme_core::Value::symbol("domain_mismatch")),
                mneme_datalog::Term::var("X"),
                mneme_datalog::Term::constant(mneme_core::Value::symbol(class)),
                mneme_datalog::Term::constant(mneme_core::Value::string(axiom_ref)),
            ],
        ),
        vec![
            mneme_datalog::Literal::Positive(mneme_datalog::Atom::new(
                INFERRED_RELATION_PREDICATE,
                vec![
                    mneme_datalog::Term::constant(mneme_core::Value::symbol(property)),
                    mneme_datalog::Term::var("X"),
                    mneme_datalog::Term::var("Y"),
                ],
            )),
            mneme_datalog::Literal::Negative(mneme_datalog::Atom::new(
                INFERRED_CLASS_PREDICATE,
                vec![
                    mneme_datalog::Term::var("X"),
                    mneme_datalog::Term::constant(mneme_core::Value::symbol(class)),
                ],
            )),
        ],
    )
}

fn compile_range_rule(index: usize, property: &str, class: &str) -> mneme_datalog::Rule {
    let axiom_ref = format!("range:{property}:{class}");
    mneme_datalog::Rule::new(
        format!("owl_el_range_{index:04}"),
        mneme_datalog::Atom::new(
            SHAPE_VIOLATION_PREDICATE,
            vec![
                mneme_datalog::Term::constant(mneme_core::Value::symbol("range_mismatch")),
                mneme_datalog::Term::var("Y"),
                mneme_datalog::Term::constant(mneme_core::Value::symbol(class)),
                mneme_datalog::Term::constant(mneme_core::Value::string(axiom_ref)),
            ],
        ),
        vec![
            mneme_datalog::Literal::Positive(mneme_datalog::Atom::new(
                INFERRED_RELATION_PREDICATE,
                vec![
                    mneme_datalog::Term::constant(mneme_core::Value::symbol(property)),
                    mneme_datalog::Term::var("X"),
                    mneme_datalog::Term::var("Y"),
                ],
            )),
            mneme_datalog::Literal::Negative(mneme_datalog::Atom::new(
                INFERRED_CLASS_PREDICATE,
                vec![
                    mneme_datalog::Term::var("Y"),
                    mneme_datalog::Term::constant(mneme_core::Value::symbol(class)),
                ],
            )),
        ],
    )
}

fn extract_violations(result: &mneme_datalog::QueryResult) -> Vec<ShapeViolation> {
    let mut violations = Vec::with_capacity(result.rows.len());
    for row in &result.rows {
        let [kind_v, focus_v, expected_v, axiom_v] = row.values.as_slice() else {
            continue;
        };
        violations.push(ShapeViolation {
            kind: display_term(kind_v),
            focus: display_record_or_term(focus_v),
            expected: display_term(expected_v),
            axiom: display_term(axiom_v),
        });
    }
    violations.sort();
    violations.dedup();
    violations
}

fn display_term(value: &mneme_core::Value) -> String {
    if let Some(sym) = value.as_symbol() {
        sym.as_str().to_owned()
    } else if let Some(text) = value.as_string() {
        text.to_owned()
    } else {
        value.to_text()
    }
}

fn display_record_or_term(value: &mneme_core::Value) -> String {
    if let Some(record) = value.as_record()
        && record.label() == &mneme_core::Value::symbol("record-id")
        && let Some(hex) = record
            .fields()
            .first()
            .and_then(mneme_core::Value::as_string)
    {
        return hex.to_owned();
    }
    display_term(value)
}

fn rule_bundle_to_preserves_value(
    bundle: &mneme_datalog::RuleBundle,
) -> Result<mneme_core::Value, OntologyError> {
    let base_entries = bundle
        .base_predicates
        .iter()
        .map(|(pred, arity)| {
            let arity_i64 = i64::try_from(*arity).map_err(|_| {
                OntologyError::Encode(format!("predicate arity overflow for {pred}"))
            })?;
            Ok((
                mneme_core::Symbol::from(pred.as_str()),
                mneme_core::Value::integer(arity_i64),
            ))
        })
        .collect::<Result<Vec<_>, OntologyError>>()?;
    let complete_items = bundle
        .complete_predicates
        .iter()
        .map(|pred| mneme_core::Value::string(pred.clone()))
        .collect::<Vec<_>>();
    let rule_items = bundle
        .rules
        .iter()
        .map(rule_to_preserves_value)
        .collect::<Result<Vec<_>, OntologyError>>()?;

    Ok(mneme_core::Value::symbol_dictionary([
        (
            mneme_core::Symbol::from("id"),
            mneme_core::Value::string(bundle.id.clone()),
        ),
        (
            mneme_core::Symbol::from("version"),
            mneme_core::Value::string(bundle.version.clone()),
        ),
        (
            mneme_core::Symbol::from("schema-version"),
            mneme_core::Value::integer(i64::from(bundle.schema_version)),
        ),
        (
            mneme_core::Symbol::from("base-predicates"),
            mneme_core::Value::symbol_dictionary(base_entries),
        ),
        (
            mneme_core::Symbol::from("complete-predicates"),
            mneme_core::Value::sequence(complete_items),
        ),
        (
            mneme_core::Symbol::from("rules"),
            mneme_core::Value::sequence(rule_items),
        ),
    ]))
}

fn rule_to_preserves_value(rule: &mneme_datalog::Rule) -> Result<mneme_core::Value, OntologyError> {
    let body_items = rule
        .body
        .iter()
        .map(literal_to_preserves_value)
        .collect::<Result<Vec<_>, OntologyError>>()?;
    Ok(mneme_core::Value::symbol_dictionary([
        (
            mneme_core::Symbol::from("id"),
            mneme_core::Value::string(rule.id.clone()),
        ),
        (
            mneme_core::Symbol::from("head"),
            atom_to_preserves_value(&rule.head),
        ),
        (
            mneme_core::Symbol::from("body"),
            mneme_core::Value::sequence(body_items),
        ),
    ]))
}

fn atom_to_preserves_value(atom: &mneme_datalog::Atom) -> mneme_core::Value {
    let terms = atom
        .terms
        .iter()
        .map(term_to_preserves_value)
        .collect::<Vec<_>>();
    mneme_core::Value::symbol_dictionary([
        (
            mneme_core::Symbol::from("predicate"),
            mneme_core::Value::string(atom.predicate.clone()),
        ),
        (
            mneme_core::Symbol::from("terms"),
            mneme_core::Value::sequence(terms),
        ),
    ])
}

fn term_to_preserves_value(term: &mneme_datalog::Term) -> mneme_core::Value {
    match term {
        mneme_datalog::Term::Variable(name) => mneme_core::Value::symbol_dictionary([
            (
                mneme_core::Symbol::from("kind"),
                mneme_core::Value::symbol("variable"),
            ),
            (
                mneme_core::Symbol::from("name"),
                mneme_core::Value::string(name.clone()),
            ),
        ]),
        mneme_datalog::Term::Constant(value) => mneme_core::Value::symbol_dictionary([
            (
                mneme_core::Symbol::from("kind"),
                mneme_core::Value::symbol("constant"),
            ),
            (mneme_core::Symbol::from("value"), value.clone()),
        ]),
    }
}

fn literal_to_preserves_value(
    literal: &mneme_datalog::Literal,
) -> Result<mneme_core::Value, OntologyError> {
    match literal {
        mneme_datalog::Literal::Positive(atom) => Ok(mneme_core::Value::symbol_dictionary([
            (
                mneme_core::Symbol::from("kind"),
                mneme_core::Value::symbol("positive"),
            ),
            (
                mneme_core::Symbol::from("atom"),
                atom_to_preserves_value(atom),
            ),
        ])),
        mneme_datalog::Literal::Negative(atom) => Ok(mneme_core::Value::symbol_dictionary([
            (
                mneme_core::Symbol::from("kind"),
                mneme_core::Value::symbol("negative"),
            ),
            (
                mneme_core::Symbol::from("atom"),
                atom_to_preserves_value(atom),
            ),
        ])),
        mneme_datalog::Literal::Compare { op, left, right } => {
            Ok(mneme_core::Value::symbol_dictionary([
                (
                    mneme_core::Symbol::from("kind"),
                    mneme_core::Value::symbol("compare"),
                ),
                (
                    mneme_core::Symbol::from("op"),
                    mneme_core::Value::symbol(compare_op_symbol(*op)),
                ),
                (
                    mneme_core::Symbol::from("left"),
                    term_to_preserves_value(left),
                ),
                (
                    mneme_core::Symbol::from("right"),
                    term_to_preserves_value(right),
                ),
            ]))
        }
        mneme_datalog::Literal::Aggregate {
            function,
            input,
            output,
        } => Ok(mneme_core::Value::symbol_dictionary([
            (
                mneme_core::Symbol::from("kind"),
                mneme_core::Value::symbol("aggregate"),
            ),
            (
                mneme_core::Symbol::from("function"),
                mneme_core::Value::symbol(aggregate_symbol(*function)),
            ),
            (
                mneme_core::Symbol::from("input"),
                term_to_preserves_value(input),
            ),
            (
                mneme_core::Symbol::from("output"),
                mneme_core::Value::string(output.clone()),
            ),
        ])),
        mneme_datalog::Literal::DiamondMinus { .. }
        | mneme_datalog::Literal::BoxMinus { .. }
        | mneme_datalog::Literal::Since { .. }
        | mneme_datalog::Literal::Allen { .. }
        | mneme_datalog::Literal::Forbidden(_) => Err(OntologyError::Encode(
            "temporal or forbidden literal is outside the OWL-EL shape bundle profile".to_owned(),
        )),
    }
}

const fn compare_op_symbol(op: mneme_datalog::CompareOp) -> &'static str {
    match op {
        mneme_datalog::CompareOp::Eq => "eq",
        mneme_datalog::CompareOp::Ne => "ne",
        mneme_datalog::CompareOp::Lt => "lt",
        mneme_datalog::CompareOp::Le => "le",
        mneme_datalog::CompareOp::Gt => "gt",
        mneme_datalog::CompareOp::Ge => "ge",
    }
}

const fn aggregate_symbol(function: mneme_datalog::AggregateFunction) -> &'static str {
    match function {
        mneme_datalog::AggregateFunction::Count => "count",
        mneme_datalog::AggregateFunction::Sum => "sum",
        mneme_datalog::AggregateFunction::Min => "min",
        mneme_datalog::AggregateFunction::Max => "max",
    }
}

fn positive_body_atoms(rule: &mneme_datalog::Rule) -> Vec<&mneme_datalog::Atom> {
    rule.body
        .iter()
        .filter_map(|lit| match lit {
            mneme_datalog::Literal::Positive(atom) => Some(atom),
            mneme_datalog::Literal::Negative(_)
            | mneme_datalog::Literal::Compare { .. }
            | mneme_datalog::Literal::Aggregate { .. }
            | mneme_datalog::Literal::Allen { .. }
            | mneme_datalog::Literal::Since { .. }
            | mneme_datalog::Literal::DiamondMinus { .. }
            | mneme_datalog::Literal::BoxMinus { .. }
            | mneme_datalog::Literal::Forbidden(_) => None,
        })
        .collect()
}

fn positive_body_variables(rule: &mneme_datalog::Rule) -> BTreeSet<String> {
    let mut vars = BTreeSet::new();
    for atom in positive_body_atoms(rule) {
        for term in &atom.terms {
            if let mneme_datalog::Term::Variable(name) = term {
                vars.insert(name.clone());
            }
        }
    }
    vars
}

fn affected_body_variables(
    rule: &mneme_datalog::Rule,
    affected: &BTreeSet<(String, usize)>,
) -> BTreeSet<String> {
    let mut seen_any = BTreeSet::new();
    let mut seen_harmless = BTreeSet::new();
    for atom in positive_body_atoms(rule) {
        for (pos, term) in atom.terms.iter().enumerate() {
            if let mneme_datalog::Term::Variable(name) = term {
                seen_any.insert(name.clone());
                if !affected.contains(&(atom.predicate.clone(), pos)) {
                    seen_harmless.insert(name.clone());
                }
            }
        }
    }
    seen_any.difference(&seen_harmless).cloned().collect()
}

fn propagate_affected_positions(
    rules: &[mneme_datalog::Rule],
    affected: &mut BTreeSet<(String, usize)>,
) {
    let max_rounds = rules.len().saturating_mul(8).saturating_add(16);
    for _ in 0..max_rounds {
        let mut changed = false;
        for rule in rules {
            let rule_affected_vars = affected_body_variables(rule, affected);
            for (pos, term) in rule.head.terms.iter().enumerate() {
                if let mneme_datalog::Term::Variable(name) = term
                    && rule_affected_vars.contains(name)
                    && affected.insert((rule.head.predicate.clone(), pos))
                {
                    changed = true;
                }
            }
        }
        if !changed {
            break;
        }
    }
}

fn rule_is_warded(rule: &mneme_datalog::Rule, affected: &BTreeSet<(String, usize)>) -> bool {
    let affected_vars = affected_body_variables(rule, affected);
    let head_vars: BTreeSet<String> = rule
        .head
        .terms
        .iter()
        .filter_map(|term| match term {
            mneme_datalog::Term::Variable(name) => Some(name.clone()),
            mneme_datalog::Term::Constant(_) => None,
        })
        .collect();
    let dangerous: BTreeSet<String> = affected_vars.intersection(&head_vars).cloned().collect();
    if dangerous.is_empty() {
        return true;
    }

    let atoms = positive_body_atoms(rule);
    let atom_vars: Vec<BTreeSet<String>> = atoms
        .iter()
        .map(|atom| {
            atom.terms
                .iter()
                .filter_map(|term| match term {
                    mneme_datalog::Term::Variable(name) => Some(name.clone()),
                    mneme_datalog::Term::Constant(_) => None,
                })
                .collect()
        })
        .collect();

    // A ward atom must contain every dangerous variable and share only harmless
    // (non-affected) variables with every other positive body atom.
    for (ward_idx, ward_vars) in atom_vars.iter().enumerate() {
        if !dangerous.is_subset(ward_vars) {
            continue;
        }
        let shared_only_harmless = atom_vars
            .iter()
            .enumerate()
            .filter(|(idx, _)| *idx != ward_idx)
            .all(|(_, other_vars)| {
                ward_vars
                    .intersection(other_vars)
                    .all(|shared| !affected_vars.contains(shared))
            });
        if shared_only_harmless {
            return true;
        }
    }
    false
}
