//! Bounded Datalog queries over one workspace revision.
//!
//! The CLI owns no evaluation logic: it parses the rule bundle, pins the
//! revision, and reports the build's and query's own qualified status,
//! coverage, completeness and absence flag.

/// Execute one `memory query` command.
pub(crate) fn run(
    root: std::path::PathBuf,
    options: crate::QueryOptions,
    limits: &crate::DatalogLimits,
) -> Result<std::process::ExitCode, crate::CliError> {
    let crate::QueryOptions {
        scope,
        rules,
        relation,
        at,
        attach,
        limit,
    } = options;
    let attachments = parse_attachments(&attach)?;
    let bundle = read_bundle(&rules)?;
    let scope = crate::parse_scope_id(&scope)?;
    let mut workspace = crate::open_workspace(&root)?;
    let pinned_revision = match at.as_deref() {
        Some(text) => Some(
            mneme_core::WorkspaceRevisionId::from_hex(text)
                .map_err(|message| crate::CliError::Message(message.to_owned()))?,
        ),
        None => None,
    };
    let revision = match pinned_revision {
        Some(revision) => revision,
        None => workspace
            .current_revision()
            .map_err(|error| crate::CliError::Message(error.to_string()))?,
    };
    let mut service = mneme_datalog::Service::new(&mut workspace);
    let request = mneme_datalog::BuildRequest {
        actor: "local-operator".to_owned(),
        scope,
        revision,
        bundle,
        limits: limits.limits(),
        // A one-shot query registers no projection: publication is a
        // separate, explicit decision.
        publish: false,
        incomplete_extents: std::collections::BTreeSet::new(),
        cancellation: None,
        access: mneme_memory::Access::Operator,
        at: None,
    };
    let build = if attachments.is_empty() {
        service.build(request).map_err(structured_error)?
    } else {
        service
            .build_federated(mneme_datalog::FederatedBuildRequest {
                request,
                attachments,
            })
            .map_err(structured_error)?
    };
    let mut query = mneme_datalog::Query::all(relation, limit);
    query.allow_stale = pinned_revision.is_some();
    let result = service
        .query_build(&build, query)
        .map_err(structured_error)?;
    crate::print_json(&query_json(&result))?;
    Ok(std::process::ExitCode::SUCCESS)
}

/// Parse repeatable `--attach <ALIAS>=<VAULT_ROOT>[@<REVISION>]` specifications.
pub(crate) fn parse_attachments(
    specs: &[String],
) -> Result<Vec<mneme_datalog::VaultAttachment>, crate::CliError> {
    let mut attachments = Vec::with_capacity(specs.len());
    let mut seen_aliases = std::collections::BTreeSet::new();
    for spec in specs {
        let attachment = parse_attachment(spec)?;
        if !seen_aliases.insert(attachment.alias.clone()) {
            return Err(crate::CliError::Message(format!(
                "duplicate --attach alias {:?}",
                attachment.alias
            )));
        }
        attachments.push(attachment);
    }
    Ok(attachments)
}

fn parse_attachment(spec: &str) -> Result<mneme_datalog::VaultAttachment, crate::CliError> {
    let (alias, rest) = spec.split_once('=').ok_or_else(|| {
        crate::CliError::Message(format!(
            "invalid --attach {spec:?}: expected <ALIAS>=<VAULT_ROOT>[@<REVISION>]"
        ))
    })?;
    mneme_datalog::validate_vault_alias(alias)
        .map_err(|error| crate::CliError::Message(error.to_string()))?;
    let last_sep = rest.rfind(['/', std::path::MAIN_SEPARATOR]);
    let (root_text, revision) = match rest.rfind('@') {
        Some(at_pos) if last_sep.is_none_or(|sep| at_pos > sep) => {
            let root_part = &rest[..at_pos];
            let rev_part = &rest[at_pos + 1..];
            if root_part.is_empty() || rev_part.is_empty() {
                return Err(crate::CliError::Message(format!(
                    "invalid --attach {spec:?}: expected <ALIAS>=<VAULT_ROOT>[@<REVISION>]"
                )));
            }
            let rev = mneme_core::WorkspaceRevisionId::from_hex(rev_part)
                .map_err(|message| crate::CliError::Message(message.to_owned()))?;
            (root_part, Some(rev))
        }
        _ => (rest, None),
    };
    if root_text.trim().is_empty() {
        return Err(crate::CliError::Message(format!(
            "invalid --attach {spec:?}: vault root must not be empty"
        )));
    }
    Ok(mneme_datalog::VaultAttachment {
        alias: alias.to_owned(),
        root: std::path::PathBuf::from(root_text),
        revision,
    })
}

/// Read one tagged JSON rule bundle document.
fn read_bundle(path: &std::path::Path) -> Result<mneme_datalog::RuleBundle, crate::CliError> {
    let text = std::fs::read_to_string(path).map_err(|error| {
        crate::CliError::Message(format!("cannot read {}: {error}", path.display()))
    })?;
    let value = mneme_core::decode_document(&text).map_err(crate::diagnostic_error)?;
    mneme_api::parse_bundle(&value, &mneme_core::Path::root())
        .map_err(|error| crate::CliError::Message(crate::api_error_text(&error)))
}

/// The reported result: rows, coverage, completeness and the absence flag.
fn query_json(result: &mneme_datalog::QueryResult) -> serde_json::Value {
    serde_json::json!({
        "relation": result.relation,
        "status": result.status.name(),
        "requestedRevision": result.requested_revision.to_hex(),
        "servedRevision": result.served_revision.to_hex(),
        "vaults": result.vaults.iter().map(|vault| serde_json::json!({
            "alias": vault.alias,
            "root": vault.root.display().to_string(),
            "requestedRevision": vault.requested_revision.to_hex(),
            "servedRevision": vault.served_revision.to_hex(),
        })).collect::<Vec<_>>(),
        "stale": result.stale,
        "generation": result.context.eligibility_generation,
        "ruleBundle": {
            "id": result.context.rule_bundle_id,
            "version": result.context.rule_bundle_version,
        },
        "coverage": result.coverage.iter().map(|coverage| serde_json::json!({
            "predicate": coverage.predicate,
            "status": coverage.status.name(),
            "reason": coverage.reason,
        })).collect::<Vec<_>>(),
        "rows": result.rows.iter().map(|row| serde_json::json!({
            "values": row.values.iter().map(mneme_core::encode_value).collect::<Vec<_>>(),
            "supports": row.supports.iter().map(|support| serde_json::json!({
                "ruleId": support.rule_id,
                "ruleVersion": support.rule_version,
                "premises": support.premises.len(),
                "vaults": support.vaults.iter().collect::<Vec<_>>(),
                "premiseVaults": support.premises.iter().map(|premise| serde_json::json!({
                    "predicate": premise.predicate,
                    "vault": premise.vault,
                    "vaults": premise.vaults.iter().collect::<Vec<_>>(),
                    "absent": premise.absent,
                })).collect::<Vec<_>>(),
                "truncated": support.truncated,
            })).collect::<Vec<_>>(),
            "supportTruncated": row.support_truncated,
        })).collect::<Vec<_>>(),
        "exhaustive": result.exhaustive,
        "truncated": result.truncated,
        "absenceEstablished": result.absence_established,
        "reason": result.reason,
        "work": result.work,
    })
}

/// Render one Datalog failure without dropping bundle diagnostics.
fn structured_error(error: mneme_datalog::Error) -> crate::CliError {
    match error {
        mneme_datalog::Error::InvalidBundle(diagnostics) => crate::CliError::Message(
            diagnostics
                .iter()
                .map(|diagnostic| {
                    format!(
                        "{}{}: {}",
                        diagnostic
                            .rule
                            .as_ref()
                            .map(|rule| format!("rule {rule}: "))
                            .unwrap_or_default(),
                        diagnostic.code,
                        diagnostic.message
                    )
                })
                .collect::<Vec<_>>()
                .join("\n"),
        ),
        other => crate::CliError::Message(other.to_string()),
    }
}
