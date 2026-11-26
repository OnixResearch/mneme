//! Bounded Datalog queries and Why-Not explanations over one workspace revision.
//!
//! The CLI owns no evaluation logic: it parses the rule bundle, pins the
//! revision, and reports the build's and query's own qualified status,
//! coverage, completeness, epistemic provenance, and Why-Not causes.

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
        actor,
        attach,
        remote_attach,
        limit,
    } = options;
    let attachments = crate::federationcmd::parse_attachments(&attach)?;
    let bundle = read_bundle(&rules)?;
    let stratum = bundle_calm_stratum(&bundle);
    let query_boundary = if attachments.is_empty() {
        QueryBoundary::SingleVault
    } else {
        QueryBoundary::Federated
    };
    let scope = crate::parse_scope_id(&scope)?;
    let mut workspace = open_read_only_workspace(&root)?;
    let pinned_revision = parse_optional_revision(at.as_deref())?;
    let read_hlc = mint_attach_read_hlc(&workspace, pinned_revision, &attachments)?;
    let revision = resolve_revision(&workspace, pinned_revision, read_hlc)?;
    let datalog_limits = limits.limits();
    let sources = crate::federationcmd::resolve_datalog_sources(
        attachments,
        &remote_attach,
        &scope,
        &datalog_limits,
        read_hlc,
    )?;
    let mut service = mneme_datalog::Service::new(&mut workspace);
    let build = build_projection_with_sources(
        &mut service,
        BuildProjectionSpec {
            actor,
            scope,
            revision,
            bundle,
            limits: datalog_limits,
            sources,
        },
    )?;
    let mut query = mneme_datalog::Query::all(relation, limit);
    query.allow_stale = pinned_revision.is_some() || read_hlc.is_some();
    let mut result = service
        .query_build(&build, query)
        .map_err(structured_error)?;
    apply_unsealed_federated_calm_gate(&mut result, stratum, query_boundary);
    crate::print_json(&query_json(&result))?;
    Ok(std::process::ExitCode::SUCCESS)
}

/// Execute one `memory explain-missing` command.
pub(crate) fn run_explain_missing(
    root: std::path::PathBuf,
    options: crate::ExplainMissingOptions,
    limits: &crate::DatalogLimits,
) -> Result<std::process::ExitCode, crate::CliError> {
    let crate::ExplainMissingOptions {
        scope,
        rules,
        relation,
        terms,
        atom,
        at,
        actor,
        attach,
        remote_attach,
        explain_max_work,
        explain_max_depth,
        explain_max_reasons,
    } = options;
    let (predicate, terms) = parse_target_atom(relation, &terms, atom)?;
    let attachments = crate::federationcmd::parse_attachments(&attach)?;
    let bundle = read_bundle(&rules)?;
    let scope = crate::parse_scope_id(&scope)?;
    let mut workspace = open_read_only_workspace(&root)?;
    let pinned_revision = parse_optional_revision(at.as_deref())?;
    let read_hlc = mint_attach_read_hlc(&workspace, pinned_revision, &attachments)?;
    let revision = resolve_revision(&workspace, pinned_revision, read_hlc)?;
    let datalog_limits = limits.limits();
    let sources = crate::federationcmd::resolve_datalog_sources(
        attachments,
        &remote_attach,
        &scope,
        &datalog_limits,
        read_hlc,
    )?;
    let mut service = mneme_datalog::Service::new(&mut workspace);
    let build = build_projection_with_sources(
        &mut service,
        BuildProjectionSpec {
            actor,
            scope,
            revision,
            bundle,
            limits: datalog_limits,
            sources,
        },
    )?;
    let request = mneme_datalog::ExplainMissingRequest {
        predicate,
        terms,
        limits: mneme_datalog::ExplainLimits {
            max_work: explain_max_work,
            max_depth: explain_max_depth,
            max_reasons: explain_max_reasons,
        },
        allow_stale: pinned_revision.is_some() || read_hlc.is_some(),
        cancellation: None,
    };
    let explanation = service
        .explain_missing_build(&build, request)
        .map_err(structured_error)?;
    crate::print_json(&explain_missing_json(&explanation))?;
    Ok(std::process::ExitCode::SUCCESS)
}

fn open_read_only_workspace(
    root: &std::path::Path,
) -> Result<mneme_store::Workspace, crate::CliError> {
    mneme_store::Workspace::open_read_only(root, crate::workspace_config())
        .map_err(|error| crate::CliError::Message(error.to_string()))
}

fn mint_attach_read_hlc(
    workspace: &mneme_store::Workspace,
    pinned_revision: Option<mneme_core::WorkspaceRevisionId>,
    attachments: &[mneme_api::federation::ParsedAttachment],
) -> Result<Option<mneme_kernel::hlc::HybridTimestamp>, crate::CliError> {
    if attachments.is_empty() {
        return Ok(None);
    }
    let has_unpinned =
        pinned_revision.is_none() || attachments.iter().any(|item| item.revision.is_none());
    if !has_unpinned {
        return Ok(None);
    }
    workspace
        .tick_hlc()
        .map(Some)
        .map_err(|error| crate::CliError::Message(error.to_string()))
}

fn bundle_calm_stratum(bundle: &mneme_datalog::RuleBundle) -> mneme_kernel::calm::CalmStratum {
    let has_non_monotonic = bundle.rules.iter().any(|rule| {
        rule.body.iter().any(|literal| {
            matches!(
                literal,
                mneme_datalog::Literal::Negative(_) | mneme_datalog::Literal::Aggregate { .. }
            )
        })
    });
    let op = if has_non_monotonic {
        mneme_kernel::calm::DistributedOp::NegatedFederatedDatalog
    } else {
        mneme_kernel::calm::DistributedOp::PositiveFederatedDatalog
    };
    mneme_kernel::calm::classify_op(op)
}

enum QueryBoundary {
    SingleVault,
    Federated,
}

fn apply_unsealed_federated_calm_gate(
    result: &mut mneme_datalog::QueryResult,
    stratum: mneme_kernel::calm::CalmStratum,
    boundary: QueryBoundary,
) {
    let gated = mneme_kernel::calm::federated_absence_established(
        &mneme_kernel::calm::FederatedNegationFacts {
            local_absence_established: result.absence_established,
            stratum,
            is_federated: matches!(boundary, QueryBoundary::Federated),
            barrier_seal: mneme_kernel::calm::CalmSealFacts {
                sealed: false,
                quorum_satisfied: false,
                epoch_matches: false,
            },
        },
    );
    if result.absence_established && !gated {
        result.absence_established = false;
        if result.reason.is_none() {
            result.reason = Some(
                "CALM barrier required: unsealed federated Stratum B negation cannot establish closed-world absence"
                    .to_owned(),
            );
        }
    }
}

fn parse_optional_revision(
    at: Option<&str>,
) -> Result<Option<mneme_core::WorkspaceRevisionId>, crate::CliError> {
    match at {
        Some(text) => mneme_core::WorkspaceRevisionId::from_hex(text)
            .map(Some)
            .map_err(|message| crate::CliError::Message(message.to_owned())),
        None => Ok(None),
    }
}

fn resolve_revision(
    workspace: &mneme_store::Workspace,
    pinned: Option<mneme_core::WorkspaceRevisionId>,
    read_hlc: Option<mneme_kernel::hlc::HybridTimestamp>,
) -> Result<mneme_core::WorkspaceRevisionId, crate::CliError> {
    if let Some(revision) = pinned {
        return Ok(revision);
    }
    if let Some(hlc_cut) = read_hlc {
        return workspace
            .resolve_revision_at_hlc(hlc_cut)
            .map_err(|error| crate::CliError::Message(error.to_string()));
    }
    workspace
        .current_revision()
        .map_err(|error| crate::CliError::Message(error.to_string()))
}

struct BuildProjectionSpec {
    actor: String,
    scope: mneme_core::ScopeId,
    revision: mneme_core::WorkspaceRevisionId,
    bundle: mneme_datalog::RuleBundle,
    limits: mneme_datalog::Limits,
    sources: Vec<mneme_datalog::FederatedVaultSource>,
}

fn build_projection_with_sources(
    service: &mut mneme_datalog::Service<'_>,
    spec: BuildProjectionSpec,
) -> Result<mneme_datalog::Build, crate::CliError> {
    let request = mneme_datalog::BuildRequest {
        actor: spec.actor,
        scope: spec.scope,
        revision: spec.revision,
        bundle: spec.bundle,
        limits: spec.limits,
        // A one-shot query/explanation registers no projection:
        // publication is a separate, explicit decision.
        publish: false,
        incomplete_extents: std::collections::BTreeSet::new(),
        cancellation: None,
        access: mneme_memory::Access::Operator,
        at: None,
    };
    if spec.sources.is_empty() {
        service.build(request).map_err(structured_error)
    } else {
        service
            .build_federated_sources(request, spec.sources)
            .map_err(structured_error)
    }
}

fn parse_target_atom(
    relation: Option<String>,
    term_args: &[String],
    atom_arg: Option<String>,
) -> Result<(String, Vec<mneme_core::Value>), crate::CliError> {
    if let Some(predicate) = relation {
        let mut values = Vec::with_capacity(term_args.len());
        for raw in term_args {
            values.push(parse_cli_value(raw)?);
        }
        return Ok((predicate, values));
    }
    let raw_atom = atom_arg.ok_or_else(|| {
        crate::CliError::Message("either --relation or --atom is required".to_owned())
    })?;
    parse_atom_spec(&raw_atom)
}

fn parse_atom_spec(text: &str) -> Result<(String, Vec<mneme_core::Value>), crate::CliError> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Err(crate::CliError::Message(
            "target atom must not be empty".to_owned(),
        ));
    }
    if trimmed.starts_with('{') {
        let value: serde_json::Value = serde_json::from_str(trimmed).map_err(|error| {
            crate::CliError::Message(format!("invalid target atom JSON: {error}"))
        })?;
        let predicate = value
            .get("predicate")
            .and_then(serde_json::Value::as_str)
            .ok_or_else(|| {
                crate::CliError::Message(
                    "target atom JSON must contain string 'predicate'".to_owned(),
                )
            })?
            .to_owned();
        let terms_json = value
            .get("terms")
            .and_then(serde_json::Value::as_array)
            .ok_or_else(|| {
                crate::CliError::Message("target atom JSON must contain array 'terms'".to_owned())
            })?;
        let mut terms = Vec::with_capacity(terms_json.len());
        for item in terms_json {
            let decoded = match item {
                serde_json::Value::String(text) => parse_cli_value(text)?,
                serde_json::Value::Number(num) => {
                    let int = num.as_i64().ok_or_else(|| {
                        crate::CliError::Message("non-integer JSON number in atom terms".to_owned())
                    })?;
                    mneme_core::Value::integer(int)
                }
                serde_json::Value::Bool(flag) => mneme_core::Value::Boolean(*flag),
                other => mneme_core::decode_document(&other.to_string())
                    .map_err(crate::diagnostic_error)?,
            };
            terms.push(decoded);
        }
        return Ok((predicate, terms));
    }
    let Some((predicate, rest)) = trimmed.split_once('(') else {
        return Ok((trimmed.to_owned(), Vec::new()));
    };
    let Some(inner) = rest.strip_suffix(')') else {
        return Err(crate::CliError::Message(
            "target atom is missing closing ')'".to_owned(),
        ));
    };
    let predicate = predicate.trim().to_owned();
    if predicate.is_empty() {
        return Err(crate::CliError::Message(
            "target atom predicate must not be empty".to_owned(),
        ));
    }
    let raw_args = split_atom_args(inner)?;
    let mut terms = Vec::with_capacity(raw_args.len());
    for raw in raw_args {
        terms.push(parse_atom_text_term(&raw)?);
    }
    Ok((predicate, terms))
}

fn split_atom_args(inner: &str) -> Result<Vec<String>, crate::CliError> {
    let trimmed = inner.trim();
    if trimmed.is_empty() {
        return Ok(Vec::new());
    }
    let mut args = Vec::new();
    let mut current = String::new();
    let mut in_quotes = false;
    let mut brace_depth = 0_usize;
    for ch in trimmed.chars() {
        match ch {
            '"' if brace_depth == 0 => {
                in_quotes = !in_quotes;
                current.push(ch);
            }
            '{' if !in_quotes => {
                brace_depth = brace_depth.saturating_add(1);
                current.push(ch);
            }
            '}' if !in_quotes => {
                if brace_depth == 0 {
                    return Err(crate::CliError::Message(
                        "unmatched '}' in target atom".to_owned(),
                    ));
                }
                brace_depth -= 1;
                current.push(ch);
            }
            ',' if !in_quotes && brace_depth == 0 => {
                args.push(current.trim().to_owned());
                current.clear();
            }
            _ => current.push(ch),
        }
    }
    if in_quotes || brace_depth != 0 {
        return Err(crate::CliError::Message(
            "unterminated string or JSON term in target atom".to_owned(),
        ));
    }
    args.push(current.trim().to_owned());
    Ok(args)
}

fn parse_atom_text_term(raw: &str) -> Result<mneme_core::Value, crate::CliError> {
    let trimmed = raw.trim();
    if trimmed.starts_with('{')
        || trimmed.starts_with("record:")
        || trimmed.starts_with("revision:")
        || trimmed.starts_with("symbol:")
        || trimmed.starts_with("string:")
        || trimmed.starts_with("int:")
        || trimmed.starts_with("bool:")
        || trimmed.starts_with(':')
        || (trimmed.starts_with('"') && trimmed.ends_with('"') && trimmed.len() >= 2)
    {
        return parse_cli_value(trimmed);
    }
    if trimmed == "true" {
        return Ok(mneme_core::Value::Boolean(true));
    }
    if trimmed == "false" {
        return Ok(mneme_core::Value::Boolean(false));
    }
    if let Ok(number) = trimmed.parse::<i64>() {
        return Ok(mneme_core::Value::integer(number));
    }
    Ok(mneme_core::Value::symbol(trimmed))
}

fn parse_cli_value(raw: &str) -> Result<mneme_core::Value, crate::CliError> {
    let trimmed = raw.trim();
    if trimmed.starts_with('{') {
        return mneme_core::decode_document(trimmed).map_err(crate::diagnostic_error);
    }
    if let Some(hex) = trimmed.strip_prefix("record:") {
        let id = mneme_core::RecordId::from_hex(hex.trim())
            .map_err(|_| crate::CliError::Message(format!("invalid record id {hex:?}")))?;
        return Ok(id.to_value());
    }
    if let Some(hex) = trimmed.strip_prefix("revision:") {
        let id = mneme_core::RevisionId::from_hex(hex.trim())
            .map_err(|_| crate::CliError::Message(format!("invalid revision id {hex:?}")))?;
        return Ok(id.to_value());
    }
    if let Some(sym) = trimmed
        .strip_prefix("symbol:")
        .or_else(|| trimmed.strip_prefix(':'))
    {
        return Ok(mneme_core::Value::symbol(sym.trim()));
    }
    if let Some(text) = trimmed.strip_prefix("string:") {
        return Ok(mneme_core::Value::string(text));
    }
    if let Some(int_text) = trimmed.strip_prefix("int:") {
        let value = int_text
            .trim()
            .parse::<i64>()
            .map_err(|_| crate::CliError::Message(format!("invalid integer term {int_text:?}")))?;
        return Ok(mneme_core::Value::integer(value));
    }
    if let Some(bool_text) = trimmed.strip_prefix("bool:") {
        return match bool_text.trim() {
            "true" => Ok(mneme_core::Value::Boolean(true)),
            "false" => Ok(mneme_core::Value::Boolean(false)),
            other => Err(crate::CliError::Message(format!(
                "invalid boolean term {other:?}"
            ))),
        };
    }
    if let Some(inner) = trimmed
        .strip_prefix('"')
        .and_then(|rest| rest.strip_suffix('"'))
    {
        return Ok(mneme_core::Value::string(inner));
    }
    if trimmed == "true" {
        return Ok(mneme_core::Value::Boolean(true));
    }
    if trimmed == "false" {
        return Ok(mneme_core::Value::Boolean(false));
    }
    if let Ok(number) = trimmed.parse::<i64>() {
        return Ok(mneme_core::Value::integer(number));
    }
    Ok(mneme_core::Value::string(trimmed))
}

/// Read one tagged JSON rule bundle document.
pub(crate) fn read_bundle(
    path: &std::path::Path,
) -> Result<mneme_datalog::RuleBundle, crate::CliError> {
    let text = std::fs::read_to_string(path).map_err(|error| {
        crate::CliError::Message(format!("cannot read {}: {error}", path.display()))
    })?;
    parse_bundle_text(&text)
}

/// Parse one tagged JSON rule bundle document from memory.
pub(crate) fn parse_bundle_text(text: &str) -> Result<mneme_datalog::RuleBundle, crate::CliError> {
    let value = mneme_core::decode_document(text).map_err(crate::diagnostic_error)?;
    mneme_api::parse_bundle(&value, &mneme_core::Path::root())
        .map_err(|error| crate::CliError::Message(crate::api_error_text(&error)))
}

fn vaults_json(vaults: &[mneme_datalog::VaultRevision]) -> Vec<serde_json::Value> {
    vaults
        .iter()
        .map(|vault| {
            let mut obj = serde_json::json!({
                "alias": vault.alias,
                "root": vault.root.display().to_string(),
                "requestedRevision": vault.requested_revision.to_hex(),
                "servedRevision": vault.served_revision.to_hex(),
            });
            if let Some(peer) = vault.peer()
                && let Some(map) = obj.as_object_mut()
            {
                map.insert(
                    "peer".to_owned(),
                    serde_json::Value::String(peer.to_owned()),
                );
            }
            obj
        })
        .collect()
}

/// The reported result: rows, coverage, completeness, epistemic provenance, and the absence flag.
fn query_json(result: &mneme_datalog::QueryResult) -> serde_json::Value {
    serde_json::json!({
        "relation": result.relation,
        "status": result.status.name(),
        "requestedRevision": result.requested_revision.to_hex(),
        "servedRevision": result.served_revision.to_hex(),
        "vaults": vaults_json(&result.vaults),
        "stale": result.stale,
        "generation": result.context.eligibility_generation,
        "ruleBundle": {
            "id": result.context.rule_bundle_id,
            "version": result.context.rule_bundle_version,
        },
        "coverage": coverage_json(&result.coverage),
        "rows": result.rows.iter().map(|row| serde_json::json!({
            "values": row.values.iter().map(mneme_core::encode_value).collect::<Vec<_>>(),
            "epistemic": row.epistemic.name(),
            "supports": row.supports.iter().map(support_summary_json).collect::<Vec<_>>(),
            "supportTruncated": row.support_truncated,
        })).collect::<Vec<_>>(),
        "exhaustive": result.exhaustive,
        "truncated": result.truncated,
        "absenceEstablished": result.absence_established,
        "reason": result.reason,
        "work": result.work,
    })
}

pub(crate) fn explain_missing_json(
    explanation: &mneme_datalog::MissingExplanation,
) -> serde_json::Value {
    serde_json::json!({
        "predicate": explanation.predicate,
        "terms": explanation.terms.iter().map(mneme_core::encode_value).collect::<Vec<_>>(),
        "status": explanation.status.name(),
        "buildStatus": explanation.build_status.name(),
        "requestedRevision": explanation.requested_revision.to_hex(),
        "servedRevision": explanation.served_revision.to_hex(),
        "vaults": vaults_json(&explanation.context.vaults),
        "stale": explanation.stale,
        "generation": explanation.context.eligibility_generation,
        "ruleBundle": {
            "id": explanation.context.rule_bundle_id,
            "version": explanation.context.rule_bundle_version,
        },
        "coverage": coverage_json(&explanation.coverage),
        "presentEpistemic": explanation.present_epistemic.map(mneme_datalog::EpistemicStatus::name),
        "presentSupports": explanation.present_supports.iter().map(support_summary_json).collect::<Vec<_>>(),
        "reasons": explanation.reasons.iter().map(missing_reason_json).collect::<Vec<_>>(),
        "exhaustive": explanation.exhaustive,
        "truncated": explanation.truncated,
        "work": explanation.work,
    })
}

pub(crate) fn coverage_json(coverage: &[mneme_datalog::Coverage]) -> Vec<serde_json::Value> {
    coverage
        .iter()
        .map(|entry| {
            serde_json::json!({
                "predicate": entry.predicate,
                "status": entry.status.name(),
                "reason": entry.reason,
            })
        })
        .collect()
}

pub(crate) fn support_summary_json(support: &mneme_datalog::Derivation) -> serde_json::Value {
    serde_json::json!({
        "ruleId": support.rule_id,
        "ruleVersion": support.rule_version,
        "premises": support.premises.len(),
        "epistemic": support.epistemic.name(),
        "vaults": support.vaults.iter().collect::<Vec<_>>(),
        "premiseVaults": support.premises.iter().map(|premise| serde_json::json!({
            "predicate": premise.predicate,
            "vault": premise.vault,
            "vaults": premise.vaults.iter().collect::<Vec<_>>(),
            "absent": premise.absent,
        })).collect::<Vec<_>>(),
        "truncated": support.truncated,
    })
}

fn missing_reason_json(reason: &mneme_datalog::MissingReason) -> serde_json::Value {
    serde_json::json!({
        "kind": reason.kind.name(),
        "ruleId": reason.rule_id,
        "predicate": reason.predicate,
        "terms": reason.terms.iter().map(term_json).collect::<Vec<_>>(),
        "detail": reason.detail,
        "blockerEpistemic": reason.blocker_epistemic.map(mneme_datalog::EpistemicStatus::name),
        "blockerSupports": reason.blocker_supports.iter().map(support_summary_json).collect::<Vec<_>>(),
        "causes": reason.causes.iter().map(missing_reason_json).collect::<Vec<_>>(),
    })
}

fn term_json(term: &mneme_datalog::Term) -> serde_json::Value {
    match term {
        mneme_datalog::Term::Variable(name) => serde_json::json!({
            "kind": "variable",
            "name": name,
        }),
        mneme_datalog::Term::Constant(value) => mneme_core::encode_value(value),
    }
}

/// Render one Datalog failure without dropping bundle diagnostics.
pub(crate) fn structured_error(error: mneme_datalog::Error) -> crate::CliError {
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
