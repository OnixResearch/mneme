//! Read-only, proposed-only ontology bridge-axiom abduction (`#80` NeurOWL).
//!
//! Extracts erasure-aware facts from a scope-limited snapshot view and wraps
//! [`mneme_datalog::abduction::try_abduce_bridge_axioms`] to propose minimal
//! connecting axioms (`SubClassOf`, `SubPropertyOf`, `Domain`, `Range`)
//! strictly tagged `proposed` without mutating the workspace.

pub(crate) const SCHEMA: &str = "mneme.memory-abduce-axioms.v1";
const MAX_AXIOMS_FILE_BYTES: u64 = 1024 * 1024;

/// CLI options for `mneme memory abduce-axioms`.
#[derive(clap::Args)]
pub(crate) struct AbduceAxiomsArgs {
    /// Workspace root directory.
    root: std::path::PathBuf,
    /// Scope to inspect (`class:local`).
    #[arg(long)]
    scope: String,
    /// Optional workspace revision hex to pin; defaults to the current head.
    #[arg(long)]
    revision: Option<String>,
    /// Optional JSON file listing existing `OntologyAxiom` entries.
    #[arg(long)]
    axioms_json: Option<std::path::PathBuf>,
    /// Maximum proposed bridge axioms returned (`1..=512`).
    #[arg(long, default_value_t = mneme_datalog::abduction::DEFAULT_MAX_PROPOSALS)]
    max_proposals: u32,
    /// Maximum metered work steps (`1..=1_000_000`).
    #[arg(long, default_value_t = mneme_datalog::abduction::DEFAULT_MAX_WORK_STEPS)]
    max_work_steps: u64,
    /// Minimum independent witnesses required per proposal (`>= 1`).
    #[arg(long, default_value_t = mneme_datalog::abduction::DEFAULT_MIN_WITNESS_COUNT)]
    min_witness_count: u32,
    /// Minimum fixed-point support ratio in parts-per-million (`1..=1_000_000`).
    #[arg(long, default_value_t = mneme_datalog::abduction::DEFAULT_MIN_SUPPORT_PPM)]
    min_support_ppm: u128,
    /// Maximum transitive closure iterations (`1..=64`).
    #[arg(long, default_value_t = mneme_datalog::abduction::DEFAULT_MAX_CLOSURE_DEPTH)]
    max_closure_depth: u32,
    /// Emit structured JSON output (default format).
    #[arg(long)]
    json: bool,
}

#[derive(serde::Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case", deny_unknown_fields)]
enum AxiomInput {
    SubClassOf {
        #[serde(alias = "subClass")]
        sub_class: String,
        #[serde(alias = "superClass")]
        super_class: String,
    },
    SubPropertyOf {
        #[serde(alias = "subProperty")]
        sub_property: String,
        #[serde(alias = "superProperty")]
        super_property: String,
    },
    Domain {
        property: String,
        class: String,
    },
    Range {
        property: String,
        class: String,
    },
    DisjointClasses {
        left: String,
        right: String,
    },
    DisjointProperties {
        left: String,
        right: String,
    },
}

impl AxiomInput {
    fn into_axiom(self) -> mneme_datalog::abduction::OntologyAxiom {
        match self {
            Self::SubClassOf {
                sub_class,
                super_class,
            } => mneme_datalog::abduction::OntologyAxiom::SubClassOf {
                sub_class,
                super_class,
            },
            Self::SubPropertyOf {
                sub_property,
                super_property,
            } => mneme_datalog::abduction::OntologyAxiom::SubPropertyOf {
                sub_property,
                super_property,
            },
            Self::Domain { property, class } => {
                mneme_datalog::abduction::OntologyAxiom::Domain { property, class }
            }
            Self::Range { property, class } => {
                mneme_datalog::abduction::OntologyAxiom::Range { property, class }
            }
            Self::DisjointClasses { left, right } => {
                mneme_datalog::abduction::OntologyAxiom::DisjointClasses { left, right }
            }
            Self::DisjointProperties { left, right } => {
                mneme_datalog::abduction::OntologyAxiom::DisjointProperties { left, right }
            }
        }
    }
}

/// Execute `mneme memory abduce-axioms` strictly read-only and proposed-only.
pub(crate) fn run(args: AbduceAxiomsArgs) -> Result<std::process::ExitCode, crate::CliError> {
    let _is_json = args.json;
    let scope = crate::parse_scope_id(&args.scope)?;
    let budget = build_budget(&args)?;
    let existing = match args.axioms_json.as_deref() {
        Some(path) => load_existing_axioms(path)?,
        None => Vec::new(),
    };
    let workspace = mneme_store::Workspace::open_read_only(&args.root, crate::workspace_config())
        .map_err(|error| crate::CliError::Message(error.to_string()))?;
    let view = load_scoped_view(&workspace, &scope, args.revision.as_deref())?;
    let facts = mneme_datalog::abduction::extract_ontology_facts_from_view(&view);
    let proposals = mneme_datalog::abduction::try_abduce_bridge_axioms(&facts, &existing, budget)
        .map_err(|error| crate::CliError::Message(error.to_string()))?;
    debug_assert!(
        proposals
            .iter()
            .all(|proposal| proposal.status == mneme_datalog::EpistemicStatus::Proposed)
    );
    let output = serde_json::json!({
        "schema": SCHEMA,
        "readOnly": true,
        "proposedOnly": true,
        "scope": scope.to_string(),
        "revision": view.revision().to_hex(),
        "eligibilityGeneration": view.snapshot().eligibility_generation,
        "factsExtracted": facts.len(),
        "existingAxioms": existing.len(),
        "proposals": proposals.iter().map(proposal_json).collect::<Vec<_>>(),
    });
    crate::print_json(&output)?;
    Ok(std::process::ExitCode::SUCCESS)
}

fn build_budget(
    args: &AbduceAxiomsArgs,
) -> Result<mneme_datalog::abduction::AbductionBudget, crate::CliError> {
    let budget = mneme_datalog::abduction::AbductionBudget {
        max_proposals: args.max_proposals,
        max_work_steps: args.max_work_steps,
        min_witness_count: args.min_witness_count,
        min_support_ppm: args.min_support_ppm,
        max_closure_depth: args.max_closure_depth,
    };
    budget
        .validate()
        .map_err(|error| crate::CliError::Message(error.to_string()))?;
    Ok(budget)
}

fn load_existing_axioms(
    path: &std::path::Path,
) -> Result<Vec<mneme_datalog::abduction::OntologyAxiom>, crate::CliError> {
    let metadata = std::fs::metadata(path)
        .map_err(|error| crate::CliError::Message(format!("read {}: {error}", path.display())))?;
    if metadata.len() > MAX_AXIOMS_FILE_BYTES {
        return Err(crate::CliError::Message(format!(
            "--axioms-json exceeds {MAX_AXIOMS_FILE_BYTES} byte limit"
        )));
    }
    let text = std::fs::read_to_string(path)
        .map_err(|error| crate::CliError::Message(format!("read {}: {error}", path.display())))?;
    let inputs: Vec<AxiomInput> = serde_json::from_str(&text)
        .map_err(|error| crate::CliError::Message(format!("parse --axioms-json: {error}")))?;
    Ok(inputs.into_iter().map(AxiomInput::into_axiom).collect())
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

fn proposal_json(proposal: &mneme_datalog::abduction::ProposedBridgeAxiom) -> serde_json::Value {
    let preview = mneme_datalog::abduction::bridge_axiom_to_datalog_rule(proposal);
    serde_json::json!({
        "id": proposal.id,
        "canonicalKey": proposal.axiom.canonical_key(),
        "axiom": axiom_kind_json(&proposal.axiom),
        "status": proposal.status.name(),
        "supportPpm": proposal.support_ppm,
        "witnessCount": proposal.witness_count,
        "witnesses": proposal.witnesses.iter().map(|witness| serde_json::json!({
            "witnessId": witness.witness_id,
            "detail": witness.detail,
        })).collect::<Vec<_>>(),
        "rationale": proposal.rationale,
        "counterexampleChecked": proposal.counterexample_checked,
        "previewRuleId": preview.id,
    })
}

fn axiom_kind_json(axiom: &mneme_datalog::abduction::BridgeAxiomKind) -> serde_json::Value {
    match axiom {
        mneme_datalog::abduction::BridgeAxiomKind::SubClassOf {
            sub_class,
            super_class,
        } => serde_json::json!({
            "kind": "sub-class-of",
            "subClass": sub_class,
            "superClass": super_class,
        }),
        mneme_datalog::abduction::BridgeAxiomKind::SubPropertyOf {
            sub_property,
            super_property,
        } => serde_json::json!({
            "kind": "sub-property-of",
            "subProperty": sub_property,
            "superProperty": super_property,
        }),
        mneme_datalog::abduction::BridgeAxiomKind::Domain { property, class } => {
            serde_json::json!({
                "kind": "domain",
                "property": property,
                "class": class,
            })
        }
        mneme_datalog::abduction::BridgeAxiomKind::Range { property, class } => {
            serde_json::json!({
                "kind": "range",
                "property": property,
                "class": class,
            })
        }
    }
}
