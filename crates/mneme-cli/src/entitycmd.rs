//! Indexed entity query commands backed by `mneme-store`'s metadata projection.

/// Entity subcommands.
#[derive(clap::Subcommand)]
// Every parsed entity subcommand requires its own handler.
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub(crate) enum Command {
    /// Find indexed entities by scope, `external-id`, or `entity-type`.
    Find {
        root: std::path::PathBuf,
        /// Filter entities by scope (`class:local`).
        #[arg(long)]
        scope: Option<String>,
        /// Filter entities by exact `external-id` property.
        #[arg(long)]
        external_id: Option<String>,
        /// Filter entities by `entity-type` symbol.
        #[arg(long = "type")]
        entity_type: Option<String>,
        /// Keyset cursor (`recordId` hex) to resume after.
        #[arg(long)]
        after: Option<String>,
        /// Maximum number of entities to return (1..=1000).
        #[arg(long)]
        limit: Option<u32>,
    },
    /// Inspect non-destructive e-graph entity equivalence classes and optional neighborhood (#70).
    Resolve {
        /// Workspace root directory.
        root: std::path::PathBuf,
        /// Target 32-hex entity record identity.
        entity_id: String,
        /// Scope to project (`class:local`).
        #[arg(long)]
        scope: String,
        /// Epistemic stratum (`accepted` or `proposed`).
        #[arg(long, value_enum, default_value_t = crate::ExtractStratumArg::Proposed)]
        stratum: crate::ExtractStratumArg,
        /// Admit only explicit `same_entity` assertions/relations (exclude alias proposals).
        #[arg(long)]
        explicit_only: bool,
        /// Include equivalence-aware relations, assertions, documents, and derived neighborhood facts.
        #[arg(long)]
        neighborhood: bool,
        /// Emit structured JSON output (default).
        #[arg(long)]
        json: bool,
    },
}

/// Execute one entity command.
pub(crate) fn run(command: Command) -> Result<std::process::ExitCode, crate::CliError> {
    match command {
        Command::Find {
            root,
            scope,
            external_id,
            entity_type,
            after,
            limit,
        } => {
            let workspace =
                mneme_store::Workspace::open_read_only(&root, crate::workspace_config())
                    .map_err(|error| crate::CliError::Message(error.to_string()))?;
            let query = mneme_store::EntityQuery {
                scope: scope.as_deref().map(crate::parse_scope_id).transpose()?,
                entity_type,
                external_id,
                after: after.as_deref().map(crate::parse_record_id).transpose()?,
                limit,
            };
            let page = workspace
                .query_entities(&query)
                .map_err(|error| crate::CliError::Message(error.to_string()))?;
            let entities = page
                .items
                .iter()
                .map(|entity| {
                    serde_json::json!({
                        "recordId": entity.record_id.to_hex(),
                        "revisionId": entity.revision_id.to_hex(),
                        "scope": entity.scope.to_string(),
                        "entityType": entity.entity_type,
                        "label": entity.label,
                        "externalId": entity.external_id,
                    })
                })
                .collect::<Vec<_>>();
            crate::print_json(&serde_json::json!({
                "entities": entities,
                "hasMore": page.has_more,
                "nextAfter": page.next_after.map(|id| id.to_hex()),
            }))?;
            Ok(std::process::ExitCode::SUCCESS)
        }
        Command::Resolve {
            root,
            entity_id,
            scope,
            stratum,
            explicit_only,
            neighborhood,
            json: _json,
        } => run_resolve(ResolveInput {
            root,
            entity_id,
            scope,
            stratum,
            policy: if explicit_only {
                mneme_datalog::AliasEquivalencePolicy::ExplicitOnly
            } else {
                mneme_datalog::AliasEquivalencePolicy::IncludeAliasProposals
            },
            mode: if neighborhood {
                ResolveMode::WithNeighborhood
            } else {
                ResolveMode::ResolutionOnly
            },
        }),
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
enum ResolveMode {
    ResolutionOnly,
    WithNeighborhood,
}

struct ResolveInput {
    root: std::path::PathBuf,
    entity_id: String,
    scope: String,
    stratum: crate::ExtractStratumArg,
    policy: mneme_datalog::AliasEquivalencePolicy,
    mode: ResolveMode,
}

fn run_resolve(input: ResolveInput) -> Result<std::process::ExitCode, crate::CliError> {
    let entity = crate::parse_record_id(&input.entity_id)?;
    let scope = crate::parse_scope_id(&input.scope)?;
    let mut workspace =
        mneme_store::Workspace::open_read_only(&input.root, crate::workspace_config())
            .map_err(|error| crate::CliError::Message(error.to_string()))?;
    let revision = workspace
        .current_revision()
        .map_err(|error| crate::CliError::Message(error.to_string()))?;
    let bundle =
        mneme_datalog::entity_resolution_bundle("entity-resolution", input.policy, Vec::new());
    let mut service = mneme_datalog::Service::new(&mut workspace);
    let build = service
        .build(mneme_datalog::BuildRequest {
            actor: "local-operator".to_owned(),
            scope: scope.clone(),
            revision,
            bundle,
            limits: mneme_datalog::Limits::default(),
            publish: false,
            incomplete_extents: std::collections::BTreeSet::new(),
            cancellation: None,
            access: mneme_memory::Access::scopes([scope]),
            at: None,
        })
        .map_err(|error| crate::CliError::Message(error.to_string()))?;
    let stratum = input.stratum.to_epistemic_status();
    let payload = match input.mode {
        ResolveMode::ResolutionOnly => {
            let resolved = build.resolve_entity(entity, stratum);
            resolution_json(&resolved)
        }
        ResolveMode::WithNeighborhood => {
            let hood = build.entity_neighborhood(entity, stratum);
            serde_json::json!({
                "resolution": resolution_json(&hood.resolution),
                "relations": hood.relations.iter().map(neighborhood_fact_json).collect::<Vec<_>>(),
                "assertions": hood.assertions.iter().map(neighborhood_fact_json).collect::<Vec<_>>(),
                "documents": hood.documents.iter().map(neighborhood_fact_json).collect::<Vec<_>>(),
                "derived": hood.derived.iter().map(neighborhood_fact_json).collect::<Vec<_>>(),
            })
        }
    };
    crate::print_json(&payload)?;
    Ok(std::process::ExitCode::SUCCESS)
}

fn resolution_json(res: &mneme_datalog::EntityResolution) -> serde_json::Value {
    let members: Vec<String> = res
        .members
        .iter()
        .copied()
        .map(mneme_core::RecordId::to_hex)
        .collect();
    let details: Vec<serde_json::Value> = res
        .member_details
        .iter()
        .map(|member| {
            serde_json::json!({
                "entityId": member.entity_id.to_hex(),
                "entityType": member.entity_type,
                "label": member.label,
                "epistemic": epistemic_name(member.epistemic),
                "bridgedVia": member.bridged_via.as_ref().map(merge_proof_json),
            })
        })
        .collect();
    serde_json::json!({
        "queryEntity": res.query_entity.to_hex(),
        "canonicalId": res.canonical_id.to_hex(),
        "scope": res.scope.to_string(),
        "epistemic": epistemic_name(res.epistemic),
        "members": members,
        "memberDetails": details,
        "mergeAssertionCount": res.merge_assertions.len(),
    })
}

fn merge_proof_json(proof: &mneme_datalog::MergeProof) -> serde_json::Value {
    serde_json::json!({
        "epistemic": epistemic_name(proof.epistemic),
        "edgeCount": proof.edges.len(),
        "canonicalRoots": proof
            .canonical_roots
            .iter()
            .copied()
            .map(mneme_core::RecordId::to_hex)
            .collect::<Vec<_>>(),
    })
}

fn neighborhood_fact_json(fact: &mneme_datalog::NeighborhoodFact) -> serde_json::Value {
    serde_json::json!({
        "predicate": fact.predicate,
        "ownerEntity": fact.owner_entity.to_hex(),
        "epistemic": epistemic_name(fact.epistemic),
        "bridgedVia": fact.bridged_via.as_ref().map(merge_proof_json),
        "canonicalRoots": fact
            .canonical_roots
            .iter()
            .copied()
            .map(mneme_core::RecordId::to_hex)
            .collect::<Vec<_>>(),
    })
}

const fn epistemic_name(status: mneme_datalog::EpistemicStatus) -> &'static str {
    match status {
        mneme_datalog::EpistemicStatus::Accepted => "accepted",
        mneme_datalog::EpistemicStatus::Proposed => "proposed",
        mneme_datalog::EpistemicStatus::Rejected => "rejected",
    }
}
