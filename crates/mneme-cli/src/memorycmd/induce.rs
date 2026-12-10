//! Read-only, proposed-only iterative Prolog Horn-clause rule induction (`#104` ALBI).
//!
//! Combines erasure-aware ground facts from a scope-limited snapshot view with
//! optional caller-supplied background facts and positive/negative examples,
//! wrapping [`mneme_prolog::induce::induce_horn_rules`] with strict
//! zero-falsification over negative examples and `proposed`-only outputs.

pub(crate) const SCHEMA: &str = "mneme.memory-induce-rules.v1";
const MAX_EXAMPLES_FILE_BYTES: u64 = 1024 * 1024;

/// CLI options for `mneme memory induce-rules`.
#[derive(clap::Args)]
pub(crate) struct InduceRulesArgs {
    /// Workspace root directory.
    root: std::path::PathBuf,
    /// Scope to read background facts from (`class:local`).
    #[arg(long)]
    scope: String,
    /// Optional workspace revision hex to pin; defaults to the current head.
    #[arg(long)]
    revision: Option<String>,
    /// Positive ground example atom (`pred(arg, ...)` or tagged JSON atom). Repeatable.
    #[arg(long = "positive", value_name = "ATOM")]
    positives: Vec<String>,
    /// Negative ground example atom (`pred(arg, ...)` or tagged JSON atom). Repeatable.
    #[arg(long = "negative", value_name = "ATOM")]
    negatives: Vec<String>,
    /// Extra ground background fact atom (`pred(arg, ...)` or tagged JSON atom). Repeatable.
    #[arg(long = "background", value_name = "ATOM")]
    background: Vec<String>,
    /// Optional JSON file containing `positives`, `negatives`, and optional `background` atom strings.
    #[arg(long)]
    examples_json: Option<std::path::PathBuf>,
    /// Maximum body literals per induced clause (`1..=4`).
    #[arg(long, default_value_t = mneme_prolog::DEFAULT_MAX_BODY_LITERALS)]
    max_body_literals: u32,
    /// Maximum distinct candidate clauses evaluated per iteration (`1..=2_048`).
    #[arg(long, default_value_t = mneme_prolog::DEFAULT_MAX_CANDIDATES_PER_ITERATION)]
    max_candidates_per_iteration: u32,
    /// Maximum induced rules emitted in one report (`1..=64`).
    #[arg(long, default_value_t = mneme_prolog::DEFAULT_MAX_RULES)]
    max_rules: u32,
    /// Maximum iterative refinement rounds (`1..=64`).
    #[arg(long, default_value_t = mneme_prolog::DEFAULT_MAX_ITERATIONS)]
    max_iterations: u32,
    /// Total SLG evaluation step budget (`1..=2_000_000`).
    #[arg(long, default_value_t = mneme_prolog::DEFAULT_MAX_EVAL_STEPS)]
    max_eval_steps: u64,
    /// Per-goal SLG step cap (`1..=max_eval_steps`).
    #[arg(long, default_value_t = mneme_prolog::DEFAULT_PER_GOAL_STEPS)]
    per_goal_steps: u64,
    /// Whether positive recursion on the target predicate is permitted (`allowed` or `disallowed`).
    #[arg(long, default_value = "allowed")]
    recursion: String,
    /// Whether witnessed ground constants may appear in rule bodies (`allowed` or `disallowed`).
    #[arg(long, default_value = "allowed")]
    constants: String,
    /// Emit structured JSON output (default format).
    #[arg(long)]
    json: bool,
}

#[derive(Default, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct ExamplesDocument {
    #[serde(default)]
    positives: Vec<String>,
    #[serde(default)]
    negatives: Vec<String>,
    #[serde(default)]
    background: Vec<String>,
}

struct ParsedExamples {
    positives: Vec<mneme_prolog::Atom>,
    negatives: Vec<mneme_prolog::Atom>,
    extra_background: Vec<mneme_prolog::Atom>,
}

/// Execute `mneme memory induce-rules` strictly read-only and proposed-only.
pub(crate) fn run(args: InduceRulesArgs) -> Result<std::process::ExitCode, crate::CliError> {
    let _is_json = args.json;
    let scope = crate::parse_scope_id(&args.scope)?;
    let budget = build_budget(&args)?;
    let examples = load_examples(&args)?;
    let workspace = mneme_store::Workspace::open_read_only(&args.root, crate::workspace_config())
        .map_err(|error| crate::CliError::Message(error.to_string()))?;
    let view = load_scoped_view(&workspace, &scope, args.revision.as_deref())?;
    let mut background = extract_view_background(&view);
    let view_fact_count = background.len();
    background.extend(examples.extra_background);
    let report = mneme_prolog::induce::induce_horn_rules(
        &background,
        &examples.positives,
        &examples.negatives,
        budget,
    )
    .map_err(|error| crate::CliError::Message(error.to_string()))?;
    debug_assert_eq!(report.total_negative_falsified, 0);
    debug_assert!(
        report
            .proposed_rules
            .iter()
            .all(|rule| rule.status == mneme_datalog::EpistemicStatus::Proposed)
    );
    let output = report_json(&view, &scope, view_fact_count, background.len(), &report);
    crate::print_json(&output)?;
    Ok(std::process::ExitCode::SUCCESS)
}

fn build_budget(args: &InduceRulesArgs) -> Result<mneme_prolog::InductionBudget, crate::CliError> {
    let recursion = match args.recursion.as_str() {
        "allowed" => mneme_prolog::RecursionPolicy::Allowed,
        "disallowed" => mneme_prolog::RecursionPolicy::Disallowed,
        other => {
            return Err(crate::CliError::Message(format!(
                "unsupported --recursion {other:?}; expected allowed or disallowed"
            )));
        }
    };
    let constants = match args.constants.as_str() {
        "allowed" => mneme_prolog::ConstantPolicy::Allowed,
        "disallowed" => mneme_prolog::ConstantPolicy::Disallowed,
        other => {
            return Err(crate::CliError::Message(format!(
                "unsupported --constants {other:?}; expected allowed or disallowed"
            )));
        }
    };
    let budget = mneme_prolog::InductionBudget {
        max_body_literals: args.max_body_literals,
        max_candidates_per_iteration: args.max_candidates_per_iteration,
        max_rules: args.max_rules,
        max_iterations: args.max_iterations,
        max_eval_steps: args.max_eval_steps,
        per_goal_steps: args.per_goal_steps,
        recursion,
        constants,
        ..mneme_prolog::InductionBudget::default()
    };
    budget
        .validate()
        .map_err(|error| crate::CliError::Message(error.to_string()))?;
    Ok(budget)
}

fn load_examples(args: &InduceRulesArgs) -> Result<ParsedExamples, crate::CliError> {
    let doc = match args.examples_json.as_deref() {
        Some(path) => read_examples_file(path)?,
        None => ExamplesDocument::default(),
    };
    let positives = doc
        .positives
        .iter()
        .chain(args.positives.iter())
        .map(|text| crate::prologcmd::parse_atom_text(text))
        .collect::<Result<Vec<_>, _>>()?;
    let negatives = doc
        .negatives
        .iter()
        .chain(args.negatives.iter())
        .map(|text| crate::prologcmd::parse_atom_text(text))
        .collect::<Result<Vec<_>, _>>()?;
    let extra_background = doc
        .background
        .iter()
        .chain(args.background.iter())
        .map(|text| crate::prologcmd::parse_atom_text(text))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(ParsedExamples {
        positives,
        negatives,
        extra_background,
    })
}

fn read_examples_file(path: &std::path::Path) -> Result<ExamplesDocument, crate::CliError> {
    let metadata = std::fs::metadata(path)
        .map_err(|error| crate::CliError::Message(format!("read {}: {error}", path.display())))?;
    if metadata.len() > MAX_EXAMPLES_FILE_BYTES {
        return Err(crate::CliError::Message(format!(
            "--examples-json exceeds {MAX_EXAMPLES_FILE_BYTES} byte limit"
        )));
    }
    let text = std::fs::read_to_string(path)
        .map_err(|error| crate::CliError::Message(format!("read {}: {error}", path.display())))?;
    serde_json::from_str(&text)
        .map_err(|error| crate::CliError::Message(format!("parse --examples-json: {error}")))
}

fn load_scoped_view(
    workspace: &mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
    revision: Option<&str>,
) -> Result<mneme_memory::View, crate::CliError> {
    let access = mneme_memory::Access::Scopes(std::collections::BTreeSet::from([scope.clone()]));
    match revision {
        Some(hex) => {
            let rev = mneme_core::WorkspaceRevisionId::from_hex(hex).map_err(|message| {
                crate::CliError::Message(format!("--revision {hex:?}: {message}"))
            })?;
            mneme_memory::scoped_view_at_for_scope(workspace, rev, scope, None, &access)
                .map_err(|error| crate::CliError::Message(error.to_string()))
        }
        None => mneme_memory::scoped_view_for_scope(workspace, scope, &access)
            .map_err(|error| crate::CliError::Message(error.to_string())),
    }
}

fn extract_view_background(view: &mneme_memory::View) -> Vec<mneme_prolog::Atom> {
    let facts = mneme_datalog::abduction::extract_ontology_facts_from_view(view);
    let mut atoms = Vec::with_capacity(facts.len());
    for fact in facts {
        match fact {
            mneme_datalog::abduction::OntologyFact::InstanceOf { entity, class } => {
                atoms.push(mneme_prolog::Atom {
                    predicate: "instance_of".to_owned(),
                    terms: vec![
                        mneme_prolog::Term::String(entity),
                        mneme_prolog::Term::String(class),
                    ],
                });
            }
            mneme_datalog::abduction::OntologyFact::Relation {
                subject,
                predicate,
                object,
            } => {
                if mneme_kernel::text::is_safe_atom(predicate.as_bytes())
                    && !mneme_prolog::is_forbidden_predicate(&predicate)
                {
                    atoms.push(mneme_prolog::Atom {
                        predicate,
                        terms: vec![
                            mneme_prolog::Term::String(subject),
                            mneme_prolog::Term::String(object),
                        ],
                    });
                }
            }
            mneme_datalog::abduction::OntologyFact::Signature { entity, feature } => {
                atoms.push(mneme_prolog::Atom {
                    predicate: "has_feature".to_owned(),
                    terms: vec![
                        mneme_prolog::Term::String(entity),
                        mneme_prolog::Term::String(feature),
                    ],
                });
            }
        }
    }
    atoms
}

fn report_json(
    view: &mneme_memory::View,
    scope: &mneme_core::ScopeId,
    view_facts: usize,
    total_background_facts: usize,
    report: &mneme_prolog::InductionReport,
) -> serde_json::Value {
    serde_json::json!({
        "schema": SCHEMA,
        "readOnly": true,
        "proposedOnly": true,
        "scope": scope.to_string(),
        "revision": view.revision().to_hex(),
        "eligibilityGeneration": view.snapshot().eligibility_generation,
        "viewBackgroundFacts": view_facts,
        "totalBackgroundFacts": total_background_facts,
        "status": status_name(report.status),
        "targetPredicate": report.target_predicate,
        "targetArity": report.target_arity,
        "proposedRules": report.proposed_rules.iter().map(proposed_rule_json).collect::<Vec<_>>(),
        "coveredPositives": report.covered_positives.iter().map(atom_json).collect::<Vec<_>>(),
        "uncoveredPositives": report.uncovered_positives.iter().map(atom_json).collect::<Vec<_>>(),
        "totalPositiveCoveragePpm": report.total_positive_coverage_ppm,
        "totalNegativeChecked": report.total_negative_checked,
        "totalNegativeFalsified": report.total_negative_falsified,
        "iterationsRun": report.iterations_run,
        "candidatesEvaluated": report.candidates_evaluated,
        "totalSlgSteps": report.total_slg_steps,
    })
}

const fn status_name(status: mneme_prolog::InductionStatus) -> &'static str {
    match status {
        mneme_prolog::InductionStatus::Complete => "complete",
        mneme_prolog::InductionStatus::Partial => "partial",
        mneme_prolog::InductionStatus::NoRuleFound => "no-rule-found",
        mneme_prolog::InductionStatus::NoPositiveExamples => "no-positive-examples",
        mneme_prolog::InductionStatus::BudgetExhausted => "budget-exhausted",
    }
}

fn proposed_rule_json(proposed: &mneme_prolog::ProposedInducedRule) -> serde_json::Value {
    serde_json::json!({
        "id": proposed.rule.id,
        "version": proposed.rule.version,
        "status": proposed.status.name(),
        "iteration": proposed.iteration,
        "head": atom_json(&proposed.rule.head),
        "body": proposed.rule.body.iter().map(literal_json).collect::<Vec<_>>(),
        "receipt": {
            "positiveCovered": proposed.receipt.positive_covered.iter().map(atom_json).collect::<Vec<_>>(),
            "newlyCovered": proposed.receipt.newly_covered.iter().map(atom_json).collect::<Vec<_>>(),
            "positiveTotal": proposed.receipt.positive_total,
            "negativeChecked": proposed.receipt.negative_checked,
            "negativeFalsified": proposed.receipt.negative_falsified,
            "positiveCoveragePpm": proposed.receipt.positive_coverage_ppm,
            "slgStepsUsed": proposed.receipt.slg_steps_used,
        },
    })
}

fn literal_json(literal: &mneme_prolog::Literal) -> serde_json::Value {
    match literal {
        mneme_prolog::Literal::Positive(atom) => serde_json::json!({
            "polarity": "positive",
            "atom": atom_json(atom),
        }),
        mneme_prolog::Literal::Negative(atom) => serde_json::json!({
            "polarity": "negative",
            "atom": atom_json(atom),
        }),
    }
}

fn atom_json(atom: &mneme_prolog::Atom) -> serde_json::Value {
    serde_json::json!({
        "predicate": atom.predicate,
        "terms": atom.terms.iter().map(term_json).collect::<Vec<_>>(),
    })
}

fn term_json(term: &mneme_prolog::Term) -> serde_json::Value {
    match term {
        mneme_prolog::Term::Integer(value) => {
            serde_json::json!({ "kind": "integer", "value": value })
        }
        mneme_prolog::Term::String(value) => {
            serde_json::json!({ "kind": "string", "value": value })
        }
        mneme_prolog::Term::Symbol(value) => {
            serde_json::json!({ "kind": "symbol", "value": value })
        }
        mneme_prolog::Term::Variable(name) => {
            serde_json::json!({ "kind": "variable", "name": name })
        }
        mneme_prolog::Term::Reference {
            record_id,
            revision_id,
        } => serde_json::json!({
            "kind": "reference",
            "recordId": record_id.to_hex(),
            "revisionId": revision_id.map(|rev| rev.to_hex()),
        }),
        mneme_prolog::Term::List(items) => serde_json::json!({
            "kind": "list",
            "items": items.iter().map(term_json).collect::<Vec<_>>(),
        }),
        mneme_prolog::Term::Compound { functor, args } => serde_json::json!({
            "kind": "compound",
            "functor": functor,
            "args": args.iter().map(term_json).collect::<Vec<_>>(),
        }),
    }
}
