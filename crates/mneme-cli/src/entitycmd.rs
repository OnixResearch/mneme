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
    }
}
