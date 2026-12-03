//! Bounded Datalog queries and Why-Not explanations over one workspace revision.
//!
//! The CLI owns no evaluation logic: it parses the rule bundle, pins the
//! revision, and reports the build's and query's own qualified status,
//! coverage, completeness, epistemic provenance, and Why-Not causes.

mod terms;
pub(crate) mod valuejson;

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
    let mut prepared = prepare_projection(
        &root,
        ProjectionOptions {
            scope,
            rules,
            at,
            actor,
            attach,
            remote_attach,
        },
        limits,
    )?;
    let stratum = bundle_calm_stratum(&prepared.spec.bundle);
    let mut service = mneme_datalog::Service::new(&mut prepared.workspace);
    let build = build_projection_with_sources(&mut service, prepared.spec)?;
    let mut query = mneme_datalog::Query::all(relation, limit);
    query.allow_stale = prepared.allow_stale;
    let mut result = service
        .query_build(&build, query)
        .map_err(structured_error)?;
    apply_unsealed_federated_calm_gate(&mut result, stratum, prepared.boundary);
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
    let mut prepared = prepare_projection(
        &root,
        ProjectionOptions {
            scope,
            rules,
            at,
            actor,
            attach,
            remote_attach,
        },
        limits,
    )?;
    let mut service = mneme_datalog::Service::new(&mut prepared.workspace);
    let build = build_projection_with_sources(&mut service, prepared.spec)?;
    let request = mneme_datalog::ExplainMissingRequest {
        predicate,
        terms,
        limits: mneme_datalog::ExplainLimits {
            max_work: explain_max_work,
            max_depth: explain_max_depth,
            max_reasons: explain_max_reasons,
        },
        allow_stale: prepared.allow_stale,
        cancellation: None,
    };
    let explanation = service
        .explain_missing_build(&build, request)
        .map_err(structured_error)?;
    crate::print_json(&explain_missing_json(&explanation))?;
    Ok(std::process::ExitCode::SUCCESS)
}

/// Execute one `memory eclasses` command inspecting projection-local e-classes.
pub(crate) fn run_eclasses(
    root: std::path::PathBuf,
    options: crate::EclassesOptions,
    limits: &crate::DatalogLimits,
) -> Result<std::process::ExitCode, crate::CliError> {
    let crate::EclassesOptions {
        scope,
        rules,
        at,
        actor,
        attach,
        remote_attach,
    } = options;
    let mut prepared = prepare_projection(
        &root,
        ProjectionOptions {
            scope,
            rules,
            at,
            actor,
            attach,
            remote_attach,
        },
        limits,
    )?;
    let mut service = mneme_datalog::Service::new(&mut prepared.workspace);
    let build = build_projection_with_sources(&mut service, prepared.spec)?;
    let payload = serde_json::json!({
        "status": build.status().name(),
        "requestedRevision": build.context().requested_revision.to_hex(),
        "servedRevision": build.context().served_revision.to_hex(),
        "eclasses": eclasses_json(build.eclasses()),
    });
    crate::print_json(&payload)?;
    Ok(std::process::ExitCode::SUCCESS)
}

/// Execute one `memory extract` command running epistemic-stratified cost-based extraction.
pub(crate) fn run_extract(
    root: std::path::PathBuf,
    options: crate::ExtractOptions,
    limits: &crate::DatalogLimits,
) -> Result<std::process::ExitCode, crate::CliError> {
    let crate::ExtractOptions {
        scope,
        rules,
        target,
        stratum,
        weights,
        at,
        actor,
        attach,
        remote_attach,
    } = options;
    let mut prepared = prepare_projection(
        &root,
        ProjectionOptions {
            scope,
            rules,
            at,
            actor,
            attach,
            remote_attach,
        },
        limits,
    )?;
    let mut service = mneme_datalog::Service::new(&mut prepared.workspace);
    let build = build_projection_with_sources(&mut service, prepared.spec)?;
    let epistemic_stratum = stratum.to_epistemic_status();
    let target_value = resolve_target_value(&target, build.eclasses(), epistemic_stratum)?;
    let parsed_weights = parse_cli_weights(&weights)?;
    let extracted = if parsed_weights.is_empty() {
        build.extract_term(
            &target_value,
            epistemic_stratum,
            &mneme_datalog::AstSizeCost,
        )
    } else {
        let model = mneme_datalog::WeightedCost {
            constructor_weights: parsed_weights,
            default_node_weight: 1,
            leaf_weight: 1,
        };
        build.extract_term(&target_value, epistemic_stratum, &model)
    };
    let payload = serde_json::json!({
        "status": build.status().name(),
        "requestedRevision": build.context().requested_revision.to_hex(),
        "servedRevision": build.context().served_revision.to_hex(),
        "target": target,
        "stratum": epistemic_stratum.name(),
        "extracted": extracted_json(extracted.as_ref()),
    });
    crate::print_json(&payload)?;
    Ok(std::process::ExitCode::SUCCESS)
}

struct ProjectionOptions {
    scope: String,
    rules: std::path::PathBuf,
    at: Option<String>,
    actor: String,
    attach: Vec<String>,
    remote_attach: crate::federationcmd::RemoteAttachOptions,
}

struct PreparedProjection {
    workspace: mneme_store::Workspace,
    spec: BuildProjectionSpec,
    boundary: QueryBoundary,
    allow_stale: bool,
}

fn prepare_projection(
    root: &std::path::Path,
    ProjectionOptions {
        scope,
        rules,
        at,
        actor,
        attach,
        remote_attach,
    }: ProjectionOptions,
    limits: &crate::DatalogLimits,
) -> Result<PreparedProjection, crate::CliError> {
    let attachments = crate::federationcmd::parse_attachments(&attach)?;
    let bundle = read_bundle(&rules)?;
    let scope = crate::parse_scope_id(&scope)?;
    let workspace = open_read_only_workspace(root)?;
    let pinned_revision = parse_optional_revision(at.as_deref())?;
    let read_hlc = mint_attach_read_hlc(&workspace, pinned_revision, &attachments)?;
    let revision = resolve_revision(&workspace, pinned_revision, read_hlc)?;
    let datalog_limits = limits.limits();
    let boundary = if attachments.is_empty() {
        QueryBoundary::SingleVault
    } else {
        QueryBoundary::Federated
    };
    let sources = crate::federationcmd::resolve_datalog_sources(
        attachments,
        &remote_attach,
        &scope,
        &datalog_limits,
        read_hlc,
    )?;
    Ok(PreparedProjection {
        workspace,
        spec: BuildProjectionSpec {
            actor,
            scope,
            revision,
            bundle,
            limits: datalog_limits,
            sources,
        },
        boundary,
        allow_stale: pinned_revision.is_some() || read_hlc.is_some(),
    })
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
    let is_gated = mneme_kernel::calm::federated_absence_established(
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
    if result.absence_established && !is_gated {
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
        return parse_atom_json(trimmed);
    }
    let Some((predicate, rest)) = trimmed.split_once('(') else {
        return Ok((trimmed.to_owned(), Vec::new()));
    };
    let Some(inner) = rest.strip_suffix(')') else {
        return Err(crate::CliError::Message(
            "target atom is missing closing ')'".to_owned(),
        ));
    };
    let predicate = predicate.trim();
    if predicate.is_empty() {
        return Err(crate::CliError::Message(
            "target atom predicate must not be empty".to_owned(),
        ));
    }
    let terms = parse_atom_text_terms(inner)?;
    Ok((predicate.to_owned(), terms))
}

fn parse_atom_json(text: &str) -> Result<(String, Vec<mneme_core::Value>), crate::CliError> {
    let value: serde_json::Value = serde_json::from_str(text)
        .map_err(|error| crate::CliError::Message(format!("invalid target atom JSON: {error}")))?;
    let predicate = value
        .get("predicate")
        .and_then(serde_json::Value::as_str)
        .ok_or_else(|| {
            crate::CliError::Message("target atom JSON must contain string 'predicate'".to_owned())
        })?;
    let terms_json = value
        .get("terms")
        .and_then(serde_json::Value::as_array)
        .ok_or_else(|| {
            crate::CliError::Message("target atom JSON must contain array 'terms'".to_owned())
        })?;
    let mut terms = Vec::with_capacity(terms_json.len());
    for item in terms_json {
        terms.push(parse_atom_json_term(item)?);
    }
    Ok((predicate.to_owned(), terms))
}

fn parse_atom_json_term(item: &serde_json::Value) -> Result<mneme_core::Value, crate::CliError> {
    match item {
        serde_json::Value::String(text) => parse_cli_value(text),
        serde_json::Value::Number(num) => {
            num.as_i64().map(mneme_core::Value::integer).ok_or_else(|| {
                crate::CliError::Message("non-integer JSON number in atom terms".to_owned())
            })
        }
        serde_json::Value::Bool(flag) => Ok(mneme_core::Value::Boolean(*flag)),
        other => mneme_core::decode_document(&other.to_string()).map_err(crate::diagnostic_error),
    }
}

fn parse_atom_text_terms(inner: &str) -> Result<Vec<mneme_core::Value>, crate::CliError> {
    let trimmed = inner.trim();
    if trimmed.is_empty() {
        return Ok(Vec::new());
    }
    // Keep the first value error without returning before delimiter validation.
    let mut terms = Ok(Vec::with_capacity(
        trimmed.matches(',').count().saturating_add(1),
    ));
    let mut start = 0;
    let mut is_in_quotes = false;
    let mut brace_depth = 0_usize;
    for (offset, ch) in trimmed.char_indices() {
        match ch {
            '"' if brace_depth == 0 => is_in_quotes = !is_in_quotes,
            '{' if !is_in_quotes => brace_depth = brace_depth.saturating_add(1),
            '}' if !is_in_quotes => {
                if brace_depth == 0 {
                    return Err(crate::CliError::Message(
                        "unmatched '}' in target atom".to_owned(),
                    ));
                }
                brace_depth = brace_depth.saturating_sub(1);
            }
            ',' if !is_in_quotes && brace_depth == 0 => {
                push_atom_text_term(&mut terms, &trimmed[start..offset]);
                start = offset.saturating_add(ch.len_utf8());
            }
            _ => {}
        }
    }
    if is_in_quotes || brace_depth != 0 {
        return Err(crate::CliError::Message(
            "unterminated string or JSON term in target atom".to_owned(),
        ));
    }
    push_atom_text_term(&mut terms, &trimmed[start..]);
    terms
}

fn push_atom_text_term(terms: &mut Result<Vec<mneme_core::Value>, crate::CliError>, raw: &str) {
    let Ok(parsed) = terms else { return };
    match parse_atom_text_term(raw) {
        Ok(term) => parsed.push(term),
        Err(error) => *terms = Err(error),
    }
}

fn has_tagged_value_prefix(text: &str) -> bool {
    const TAGGED_PREFIXES: [&str; 7] = [
        "record:",
        "revision:",
        "symbol:",
        "string:",
        "int:",
        "bool:",
        ":",
    ];
    text.starts_with('{')
        || TAGGED_PREFIXES
            .iter()
            .any(|prefix| text.starts_with(*prefix))
}

fn parse_atom_text_term(raw: &str) -> Result<mneme_core::Value, crate::CliError> {
    let trimmed = raw.trim();
    let is_quoted = trimmed.starts_with('"') && trimmed.ends_with('"') && trimmed.len() >= 2;
    if has_tagged_value_prefix(trimmed) || is_quoted {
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

/// Parse one tagged JSON (or ergonomic plain JSON) rule bundle document from memory,
/// supporting optional Egglog `actions` and `lattice_merge` rule extensions.
pub(crate) fn parse_bundle_text(text: &str) -> Result<mneme_datalog::RuleBundle, crate::CliError> {
    let Ok(mut json) = serde_json::from_str::<serde_json::Value>(text) else {
        return parse_tagged_bundle(text);
    };
    let is_tagged = is_tagged_json(&json);
    let extras = strip_bundle_egraph_extras(&mut json, is_tagged)
        .map_err(|err| crate::CliError::Message(crate::api_error_text(&err)))?;
    if is_tagged && extras.is_none() {
        return parse_tagged_bundle(text);
    }
    let decoded = decode_bundle_json(&json, is_tagged)?;
    let mut bundle = parse_decoded_bundle(&decoded)?;
    if let Some(extras) = extras {
        for (rule, extra) in bundle.rules.iter_mut().zip(extras) {
            attach_rule_extras(rule, extra);
        }
    }
    Ok(bundle)
}

fn parse_tagged_bundle(text: &str) -> Result<mneme_datalog::RuleBundle, crate::CliError> {
    let value = mneme_core::decode_document(text).map_err(crate::diagnostic_error)?;
    parse_decoded_bundle(&value)
}

fn parse_decoded_bundle(
    value: &mneme_core::Value,
) -> Result<mneme_datalog::RuleBundle, crate::CliError> {
    mneme_api::parse_bundle(value, &mneme_core::Path::root())
        .map_err(|error| crate::CliError::Message(crate::api_error_text(&error)))
}

fn decode_bundle_json(
    json: &serde_json::Value,
    is_tagged: bool,
) -> Result<mneme_core::Value, crate::CliError> {
    if !is_tagged {
        return json_value_to_preserves(json)
            .map_err(|err| crate::CliError::Message(crate::api_error_text(&err)));
    }
    let stripped = serde_json::to_string(json).map_err(|err| {
        crate::CliError::Message(format!("cannot re-encode stripped rule bundle: {err}"))
    })?;
    mneme_core::decode_document(&stripped).map_err(crate::diagnostic_error)
}

fn is_tagged_json(value: &serde_json::Value) -> bool {
    value.get("format").and_then(serde_json::Value::as_str) == Some("mneme.preserves-tagged-json")
}

type RuleEgraphExtras = (
    Vec<mneme_datalog::Action>,
    Option<mneme_datalog::LatticeMerge>,
);

fn strip_bundle_egraph_extras(
    root: &mut serde_json::Value,
    is_tagged: bool,
) -> Result<Option<Vec<RuleEgraphExtras>>, mneme_api::ApiError> {
    let Some(rules_arr) = rule_object_mut(root, is_tagged)
        .and_then(|obj| obj.get_mut("rules"))
        .and_then(serde_json::Value::as_array_mut)
    else {
        return Ok(None);
    };
    let has_any_extra = rules_arr.iter().any(|item| {
        item.as_object().is_some_and(|obj| {
            obj.contains_key("actions")
                || obj.contains_key("lattice_merge")
                || obj.contains_key("lattice-merge")
        })
    });
    if !has_any_extra {
        return Ok(None);
    }
    let mut extras = Vec::with_capacity(rules_arr.len());
    for item in rules_arr.iter_mut() {
        let Some(obj) = item.as_object_mut() else {
            extras.push((Vec::new(), None));
            continue;
        };
        let extra = extract_and_strip_rule_extras(obj)?;
        extras.push(extra);
    }
    Ok(Some(extras))
}

/// Parse one JSON Datalog rule object (supporting optional Egglog `actions` and
/// `lattice_merge` fields, including pure `union` rules with omitted `head`).
pub(crate) fn parse_rule_json_with_egraph(
    rule_value: &serde_json::Value,
) -> Result<mneme_datalog::Rule, mneme_api::ApiError> {
    let is_tagged = is_tagged_json(rule_value);
    let mut cloned = rule_value.clone();
    let extras = rule_object_mut(&mut cloned, is_tagged)
        .map(extract_and_strip_rule_extras)
        .transpose()?;
    let decoded = decode_rule_json(&cloned, is_tagged)?;
    let mut rule = mneme_api::parse_rule(&decoded, &mneme_core::Path::root().field("rule"))?;
    if let Some(extras) = extras {
        attach_rule_extras(&mut rule, extras);
    }
    Ok(rule)
}

fn rule_object_mut(
    value: &mut serde_json::Value,
    is_tagged: bool,
) -> Option<&mut serde_json::Map<String, serde_json::Value>> {
    let object = value.as_object_mut()?;
    if is_tagged {
        object.get_mut("value")?.as_object_mut()
    } else {
        Some(object)
    }
}

fn decode_rule_json(
    json: &serde_json::Value,
    is_tagged: bool,
) -> Result<mneme_core::Value, mneme_api::ApiError> {
    if !is_tagged {
        return json_value_to_preserves(json);
    }
    let encoded_text = serde_json::to_string(json)
        .map_err(|_| mneme_api::ApiError::invalid("cannot encode rule JSON"))?;
    mneme_core::decode_document(&encoded_text).map_err(|diag| {
        mneme_api::ApiError::invalid(format!("invalid tagged JSON rule: {}", diag.message))
    })
}

fn attach_rule_extras(rule: &mut mneme_datalog::Rule, (actions, lattice_merge): RuleEgraphExtras) {
    if !actions.is_empty() {
        rule.actions = actions;
    }
    if lattice_merge.is_some() {
        rule.lattice_merge = lattice_merge;
    }
}

fn extract_and_strip_rule_extras(
    obj: &mut serde_json::Map<String, serde_json::Value>,
) -> Result<RuleEgraphExtras, mneme_api::ApiError> {
    let actions = match obj.remove("actions") {
        None => Vec::new(),
        Some(val) => parse_json_actions(&val)?,
    };
    let lattice_val = obj
        .remove("lattice_merge")
        .or_else(|| obj.remove("lattice-merge"));
    let lattice_merge = match lattice_val {
        None => None,
        Some(val) => Some(parse_json_lattice_merge(&val)?),
    };
    if !obj.contains_key("head") && !actions.is_empty() {
        obj.insert(
            "head".to_owned(),
            serde_json::json!({
                "predicate": mneme_datalog::UNION_HEAD_PREDICATE,
                "terms": [
                    { "kind": { "$symbol": "constant" }, "value": { "$symbol": "left" } },
                    { "kind": { "$symbol": "constant" }, "value": { "$symbol": "right" } }
                ]
            }),
        );
    }
    Ok((actions, lattice_merge))
}

fn parse_json_actions(
    value: &serde_json::Value,
) -> Result<Vec<mneme_datalog::Action>, mneme_api::ApiError> {
    let arr = value
        .as_array()
        .ok_or_else(|| mneme_api::ApiError::invalid("rule actions must be an array"))?;
    let mut actions = Vec::with_capacity(arr.len());
    for item in arr {
        actions.push(parse_json_action(item)?);
    }
    Ok(actions)
}

type ActionFields = serde_json::Map<String, serde_json::Value>;

fn parse_json_action(
    item: &serde_json::Value,
) -> Result<mneme_datalog::Action, mneme_api::ApiError> {
    let map = item
        .as_object()
        .ok_or_else(|| mneme_api::ApiError::invalid("each action must be a JSON object"))?;
    let kind = map
        .get("kind")
        .and_then(serde_json::Value::as_str)
        .ok_or_else(|| mneme_api::ApiError::invalid("action must have string field `kind`"))?;
    match kind {
        "union" => parse_union_action(map),
        "union_expr" | "union-expr" => parse_union_expr_action(map),
        "make" => parse_make_action(map),
        other => Err(mneme_api::ApiError::invalid(format!(
            "unsupported e-graph action kind `{other}`"
        ))),
    }
}

fn parse_union_action(map: &ActionFields) -> Result<mneme_datalog::Action, mneme_api::ApiError> {
    let left = parse_json_term(
        map.get("left")
            .ok_or_else(|| mneme_api::ApiError::invalid("union action requires `left`"))?,
    )?;
    let right = parse_json_term(
        map.get("right")
            .ok_or_else(|| mneme_api::ApiError::invalid("union action requires `right`"))?,
    )?;
    Ok(mneme_datalog::Action::Union { left, right })
}

fn parse_union_expr_action(
    map: &ActionFields,
) -> Result<mneme_datalog::Action, mneme_api::ApiError> {
    let left_value = map
        .get("left")
        .ok_or_else(|| mneme_api::ApiError::invalid("union_expr action requires `left`"))?;
    let left = parse_json_term_expr(left_value, 0)?;
    let right_value = map
        .get("right")
        .ok_or_else(|| mneme_api::ApiError::invalid("union_expr action requires `right`"))?;
    let right = parse_json_term_expr(right_value, 0)?;
    Ok(mneme_datalog::Action::UnionExpr { left, right })
}

fn parse_make_action(map: &ActionFields) -> Result<mneme_datalog::Action, mneme_api::ApiError> {
    let constructor = map
        .get("constructor")
        .and_then(serde_json::Value::as_str)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            mneme_api::ApiError::invalid("make action requires non-empty `constructor`")
        })?;
    let args = parse_make_args(map)?;
    let bind = parse_make_bind(map.get("bind"))?;
    Ok(mneme_datalog::Action::Make {
        constructor: constructor.to_owned(),
        args,
        bind,
    })
}

fn parse_make_args(
    map: &ActionFields,
) -> Result<Vec<mneme_datalog::TermExpr>, mneme_api::ApiError> {
    let values = map
        .get("args")
        .and_then(serde_json::Value::as_array)
        .ok_or_else(|| mneme_api::ApiError::invalid("make action requires array `args`"))?;
    let mut args = Vec::with_capacity(values.len());
    for value in values {
        args.push(parse_json_term_expr(value, 1)?);
    }
    Ok(args)
}

fn parse_make_bind(
    value: Option<&serde_json::Value>,
) -> Result<Option<String>, mneme_api::ApiError> {
    match value {
        None | Some(serde_json::Value::Null) => Ok(None),
        Some(serde_json::Value::String(name)) if !name.is_empty() => Ok(Some(name.clone())),
        Some(_) => Err(mneme_api::ApiError::invalid(
            "make action `bind` must be a non-empty variable string",
        )),
    }
}

fn parse_json_term(value: &serde_json::Value) -> Result<mneme_datalog::Term, mneme_api::ApiError> {
    if let Some(obj) = value.as_object() {
        if let Some(term) = tagged_json_term(obj)? {
            return Ok(term);
        }
        if let Some(var) = obj
            .get("var")
            .or_else(|| obj.get("variable"))
            .and_then(serde_json::Value::as_str)
        {
            return Ok(mneme_datalog::Term::var(var));
        }
        if let Some(const_val) = obj.get("const").or_else(|| obj.get("constant")) {
            return Ok(mneme_datalog::Term::constant(json_value_to_preserves(
                const_val,
            )?));
        }
    }
    Ok(mneme_datalog::Term::constant(json_value_to_preserves(
        value,
    )?))
}

fn tagged_json_term(
    obj: &ActionFields,
) -> Result<Option<mneme_datalog::Term>, mneme_api::ApiError> {
    let kind = obj.get("kind").and_then(|kind| {
        kind.as_str()
            .or_else(|| kind.get("$symbol").and_then(serde_json::Value::as_str))
    });
    match kind {
        Some("variable") => Ok(obj
            .get("name")
            .and_then(serde_json::Value::as_str)
            .map(mneme_datalog::Term::var)),
        Some("constant") => obj
            .get("value")
            .map(json_value_to_preserves)
            .transpose()
            .map(|value| value.map(mneme_datalog::Term::constant)),
        Some(_) | None => Ok(None),
    }
}

fn parse_json_term_expr(
    value: &serde_json::Value,
    depth: u32,
) -> Result<mneme_datalog::TermExpr, mneme_api::ApiError> {
    let remaining = mneme_datalog::MAX_TERM_EXPR_DEPTH
        .checked_sub(depth)
        .ok_or_else(term_depth_error)?;
    let max_ancestors = usize::try_from(remaining).map_err(|_| term_depth_error())?;
    terms::fold(
        value,
        |value, ancestors| {
            if ancestors > max_ancestors {
                return Err(term_depth_error());
            }
            match json_application(value)? {
                Some(application) => Ok(std::ops::ControlFlow::Continue(application)),
                None => parse_json_term(value)
                    .map(mneme_datalog::TermExpr::Leaf)
                    .map(std::ops::ControlFlow::Break),
            }
        },
        |constructor, args| mneme_datalog::TermExpr::apply(constructor, args),
    )
}

fn term_depth_error() -> mneme_api::ApiError {
    mneme_api::ApiError::invalid("nested constructor expression exceeds maximum depth")
}

fn json_application(
    value: &serde_json::Value,
) -> Result<Option<terms::Application<'_, serde_json::Value>>, mneme_api::ApiError> {
    let Some(constructor) = value
        .get("apply")
        .or_else(|| value.get("constructor"))
        .and_then(serde_json::Value::as_str)
    else {
        return Ok(None);
    };
    let args = value
        .get("args")
        .and_then(serde_json::Value::as_array)
        .ok_or_else(|| {
            mneme_api::ApiError::invalid("constructor term expression requires array `args`")
        })?;
    Ok(Some(terms::Application { constructor, args }))
}

fn parse_json_lattice_merge(
    value: &serde_json::Value,
) -> Result<mneme_datalog::LatticeMerge, mneme_api::ApiError> {
    let obj = value
        .as_object()
        .ok_or_else(|| mneme_api::ApiError::invalid("lattice_merge must be a JSON object"))?;
    let col_u64 = obj
        .get("column")
        .and_then(serde_json::Value::as_u64)
        .ok_or_else(|| {
            mneme_api::ApiError::invalid("lattice_merge requires non-negative integer `column`")
        })?;
    let column = u32::try_from(col_u64)
        .map_err(|_| mneme_api::ApiError::invalid("lattice_merge `column` exceeds u32"))?;
    let op_str = obj
        .get("op")
        .and_then(serde_json::Value::as_str)
        .ok_or_else(|| mneme_api::ApiError::invalid("lattice_merge requires string `op`"))?;
    let op = match op_str {
        "max" => mneme_datalog::LatticeOp::Max,
        "min" => mneme_datalog::LatticeOp::Min,
        "set-union" | "set_union" => mneme_datalog::LatticeOp::SetUnion,
        other => {
            return Err(mneme_api::ApiError::invalid(format!(
                "unsupported lattice_merge op `{other}` (expected max, min, or set-union)"
            )));
        }
    };
    Ok(mneme_datalog::LatticeMerge { column, op })
}

fn json_value_to_preserves(
    value: &serde_json::Value,
) -> Result<mneme_core::Value, mneme_api::ApiError> {
    valuejson::lower(value, valuejson::RULE_INPUT)
}

/// Encode an `EClassTable` into deterministic operator/MCP JSON.
pub(crate) fn eclasses_json(table: &mneme_datalog::EClassTable) -> serde_json::Value {
    let nodes = table.enodes();
    json_fields([
        ("acceptedUnions", table.accepted_unions().into()),
        ("proposedUnions", table.proposed_unions().into()),
        ("rebuildRounds", table.rebuild_rounds().into()),
        ("enodeCount", nodes.len().into()),
        ("acceptedClasses", classes_json(table.accepted_classes())),
        ("proposedClasses", classes_json(table.proposed_classes())),
        (
            "enodes",
            serde_json::Value::Array(nodes.into_iter().map(node_json).collect()),
        ),
    ])
}

fn classes_json(
    classes: std::collections::BTreeMap<
        mneme_core::Value,
        std::collections::BTreeSet<mneme_core::Value>,
    >,
) -> serde_json::Value {
    serde_json::Value::Array(
        classes
            .into_iter()
            .map(|(rep, members)| {
                json_fields([
                    ("representative", mneme_core::encode_value(&rep)),
                    ("members", encoded_values(&members)),
                ])
            })
            .collect(),
    )
}

fn node_json(stored: mneme_datalog::StoredENode) -> serde_json::Value {
    json_fields([
        ("constructor", stored.node.constructor.into()),
        ("args", encoded_values(&stored.node.args)),
        ("eclass", mneme_core::encode_value(&stored.eclass)),
        ("status", stored.status.name().into()),
    ])
}

fn encoded_values<'a>(
    values: impl IntoIterator<Item = &'a mneme_core::Value>,
) -> serde_json::Value {
    serde_json::Value::Array(values.into_iter().map(mneme_core::encode_value).collect())
}

fn json_fields<const N: usize>(fields: [(&str, serde_json::Value); N]) -> serde_json::Value {
    serde_json::Value::Object(
        fields
            .into_iter()
            .map(|(key, value)| (key.to_owned(), value))
            .collect(),
    )
}

/// Encode an optional `ExtractedTerm` into JSON.
pub(crate) fn extracted_json(
    extracted: Option<&mneme_datalog::ExtractedTerm>,
) -> serde_json::Value {
    match extracted {
        None => serde_json::Value::Null,
        Some(term) => serde_json::json!({
            "sexp": term.display_sexp(),
            "call": term.display_call(),
            "cost": term.cost,
            "status": term.status.name(),
        }),
    }
}

pub(crate) fn resolve_target_value(
    raw: &str,
    table: &mneme_datalog::EClassTable,
    stratum: mneme_datalog::EpistemicStatus,
) -> Result<mneme_core::Value, crate::CliError> {
    let trimmed = raw.trim();
    if has_tagged_value_prefix(trimmed) || trimmed.starts_with('"') {
        return parse_cli_value(trimmed);
    }
    if trimmed.contains('(') {
        let loc = mneme_cli::dsl::SourceLoc {
            file: "<cli-target>".to_owned(),
            line: 1,
            col: 1,
        };
        let expr = mneme_cli::dsl::parser::parse_term_expr(trimmed, 0, &loc)
            .map_err(|diag| crate::CliError::Message(diag.message))?;
        return resolve_term_expr_against_table(&expr, table, stratum);
    }
    parse_atom_text_term(trimmed)
}

fn resolve_term_expr_against_table(
    expr: &mneme_datalog::TermExpr,
    table: &mneme_datalog::EClassTable,
    stratum: mneme_datalog::EpistemicStatus,
) -> Result<mneme_core::Value, crate::CliError> {
    let mut nodes = None;
    terms::fold(
        expr,
        |expr, _ancestors| split_target_term(expr),
        |constructor, args| {
            let nodes = nodes.get_or_insert_with(|| table.enodes());
            resolve_application(constructor, args, nodes, table, stratum)
        },
    )
}

type TargetTerm<'a> =
    std::ops::ControlFlow<mneme_core::Value, terms::Application<'a, mneme_datalog::TermExpr>>;

fn split_target_term(expr: &mneme_datalog::TermExpr) -> Result<TargetTerm<'_>, crate::CliError> {
    match expr {
        mneme_datalog::TermExpr::Leaf(mneme_datalog::Term::Variable(name)) => {
            Err(crate::CliError::Message(format!(
                "extract target must be ground; found variable `{name}`"
            )))
        }
        mneme_datalog::TermExpr::Leaf(mneme_datalog::Term::Constant(value)) => {
            Ok(std::ops::ControlFlow::Break(value.clone()))
        }
        mneme_datalog::TermExpr::Apply { constructor, args } => {
            Ok(std::ops::ControlFlow::Continue(terms::Application {
                constructor,
                args,
            }))
        }
    }
}

fn resolve_application(
    constructor: &str,
    mut args: Vec<mneme_core::Value>,
    nodes: &[mneme_datalog::StoredENode],
    table: &mneme_datalog::EClassTable,
    stratum: mneme_datalog::EpistemicStatus,
) -> mneme_core::Value {
    for arg in &mut args {
        let canonical = canonical_target(table, arg, stratum);
        if canonical != arg {
            *arg = canonical.clone();
        }
    }
    let found = nodes.iter().find(|stored| {
        let is_visible = stratum != mneme_datalog::EpistemicStatus::Accepted
            || stored.status == mneme_datalog::EpistemicStatus::Accepted;
        is_visible
            && stored.node.constructor == constructor
            && same_target_args(&stored.node.args, &args, table, stratum)
    });
    match found {
        Some(stored) => stored.eclass.clone(),
        None => mneme_datalog::skolem_eclass_id(constructor, &args),
    }
}

fn same_target_args(
    stored: &[mneme_core::Value],
    target: &[mneme_core::Value],
    table: &mneme_datalog::EClassTable,
    stratum: mneme_datalog::EpistemicStatus,
) -> bool {
    stored.len() == target.len()
        && stored
            .iter()
            .zip(target)
            .all(|(arg, value)| canonical_target(table, arg, stratum) == value)
}

fn canonical_target<'a>(
    table: &'a mneme_datalog::EClassTable,
    value: &'a mneme_core::Value,
    stratum: mneme_datalog::EpistemicStatus,
) -> &'a mneme_core::Value {
    match stratum {
        mneme_datalog::EpistemicStatus::Accepted => table.find_accepted(value),
        mneme_datalog::EpistemicStatus::Proposed | mneme_datalog::EpistemicStatus::Rejected => {
            table.find_proposed(value)
        }
    }
}

fn parse_cli_weights(
    raw_weights: &[String],
) -> Result<std::collections::BTreeMap<String, u64>, crate::CliError> {
    raw_weights
        .iter()
        .try_fold(std::collections::BTreeMap::new(), |mut weights, item| {
            let (constructor, cost) = parse_weight(item)?;
            if let Some(previous) = weights.get_mut(constructor) {
                *previous = cost;
            } else {
                weights.insert(constructor.to_owned(), cost);
            }
            Ok(weights)
        })
}

fn parse_weight(item: &str) -> Result<(&str, u64), crate::CliError> {
    let Some((ctor, cost_str)) = item.split_once('=') else {
        return Err(crate::CliError::Message(format!(
            "invalid --weight `{item}` (expected `<constructor>=<u64>`)"
        )));
    };
    let ctor = ctor.trim();
    if ctor.is_empty() {
        return Err(crate::CliError::Message(
            "--weight constructor name must not be empty".to_owned(),
        ));
    }
    let cost = cost_str.trim().parse::<u64>().map_err(|_| {
        crate::CliError::Message(format!("invalid --weight cost `{cost_str}` for `{ctor}`"))
    })?;
    Ok((ctor, cost))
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

#[cfg(test)]
mod tests {
    #[test]
    fn text_atom_preserves_unicode_and_quoted_commas() -> Result<(), crate::CliError> {
        let (name, terms) = super::parse_atom_spec(r#"linked(α, "x,y", int:7, true)"#)?;
        assert_eq!(name, "linked");
        assert_eq!(
            terms,
            [
                mneme_core::Value::symbol("α"),
                mneme_core::Value::string("x,y"),
                mneme_core::Value::integer(7),
                mneme_core::Value::Boolean(true),
            ]
        );
        Ok(())
    }

    #[test]
    fn text_atom_reports_bad_delimiters_before_bad_values() {
        assert!(matches!(
            super::parse_atom_spec("linked(int:invalid, })"),
            Err(crate::CliError::Message(message)) if message == "unmatched '}' in target atom"
        ));
    }

    #[test]
    fn constructor_depth_is_inclusive_and_relative_to_action() -> Result<(), mneme_api::ApiError> {
        let depth = mneme_datalog::MAX_TERM_EXPR_DEPTH;
        let mut input = serde_json::json!({"var": "x"});
        let mut expected = mneme_datalog::TermExpr::var("x");
        for _ in 0..depth {
            input = serde_json::Value::Object(serde_json::Map::from_iter([
                (
                    "apply".to_owned(),
                    serde_json::Value::String("wrap".to_owned()),
                ),
                ("args".to_owned(), serde_json::Value::Array(vec![input])),
            ]));
            expected = mneme_datalog::TermExpr::apply("wrap", vec![expected]);
        }
        assert_eq!(super::parse_json_term_expr(&input, 0)?, expected);
        assert!(matches!(
            super::parse_json_term_expr(&input, 1),
            Err(error) if error.message == "nested constructor expression exceeds maximum depth"
        ));
        Ok(())
    }
}
