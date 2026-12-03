//! Bounded Datalog queries and Why-Not explanations over one workspace revision.
//!
//! The CLI owns no evaluation logic: it parses the rule bundle, pins the
//! revision, and reports the build's and query's own qualified status,
//! coverage, completeness, epistemic provenance, and Why-Not causes.

mod terms;
pub(crate) mod valuejson;

/// The projection inputs every Datalog command surface shares.
trait ProjectionCommand {
    /// Move the shared inputs out, leaving command-specific fields in place.
    fn take_projection_options(&mut self) -> ProjectionOptions;
}

macro_rules! impl_projection_command {
    ($command:ty) => {
        impl ProjectionCommand for $command {
            fn take_projection_options(&mut self) -> ProjectionOptions {
                ProjectionOptions {
                    scope: std::mem::take(&mut self.scope),
                    rules: std::mem::take(&mut self.rules),
                    at: self.at.take(),
                    actor: std::mem::take(&mut self.actor),
                    attach: std::mem::take(&mut self.attach),
                    remote_attach: std::mem::take(&mut self.remote_attach),
                }
            }
        }
    };
}

impl_projection_command!(crate::QueryOptions);
impl_projection_command!(crate::ExplainMissingOptions);
impl_projection_command!(crate::EclassesOptions);
impl_projection_command!(crate::ExtractOptions);

/// Execute one `memory query` command.
pub(crate) fn run(
    root: std::path::PathBuf,
    mut options: crate::QueryOptions,
    limits: &crate::DatalogLimits,
) -> Result<std::process::ExitCode, crate::CliError> {
    let projection = options.take_projection_options();
    let prepared = prepare_projection(&root, projection, limits)?;
    let result = query_projection(prepared, options.relation, options.limit)?;
    crate::print_json(&query_json(&result))?;
    Ok(std::process::ExitCode::SUCCESS)
}

/// Run the query against a prepared projection, applying the CALM absence gate.
fn query_projection(
    prepared: PreparedProjection,
    relation: String,
    limit: usize,
) -> Result<mneme_datalog::QueryResult, crate::CliError> {
    let PreparedProjection {
        mut workspace,
        spec,
        boundary,
        allow_stale,
    } = prepared;
    let stratum = bundle_calm_stratum(&spec.bundle);
    let mut service = mneme_datalog::Service::new(&mut workspace);
    let build = build_projection_with_sources(&mut service, spec)?;
    let mut query = mneme_datalog::Query::all(relation, limit);
    query.allow_stale = allow_stale;
    let mut result = service
        .query_build(&build, query)
        .map_err(structured_error)?;
    apply_unsealed_federated_calm_gate(&mut result, stratum, boundary);
    Ok(result)
}

/// Execute one `memory explain-missing` command.
pub(crate) fn run_explain_missing(
    root: std::path::PathBuf,
    mut options: crate::ExplainMissingOptions,
    limits: &crate::DatalogLimits,
) -> Result<std::process::ExitCode, crate::CliError> {
    let projection = options.take_projection_options();
    let (predicate, terms) = parse_target_atom(options.relation, &options.terms, options.atom)?;
    let prepared = prepare_projection(&root, projection, limits)?;
    let explain_limits = mneme_datalog::ExplainLimits {
        max_work: options.explain_max_work,
        max_depth: options.explain_max_depth,
        max_reasons: options.explain_max_reasons,
    };
    let explanation = explain_missing_projection(prepared, predicate, terms, explain_limits)?;
    crate::print_json(&explain_missing_json(&explanation))?;
    Ok(std::process::ExitCode::SUCCESS)
}

fn explain_missing_projection(
    projection: PreparedProjection,
    predicate: String,
    terms: Vec<mneme_core::Value>,
    limits: mneme_datalog::ExplainLimits,
) -> Result<mneme_datalog::MissingExplanation, crate::CliError> {
    let PreparedProjection {
        mut workspace,
        spec,
        allow_stale,
        ..
    } = projection;
    let mut service = mneme_datalog::Service::new(&mut workspace);
    let build = build_projection_with_sources(&mut service, spec)?;
    let request = explain_missing_request(predicate, terms, limits, allow_stale);
    service
        .explain_missing_build(&build, request)
        .map_err(structured_error)
}

fn explain_missing_request(
    predicate: String,
    terms: Vec<mneme_core::Value>,
    limits: mneme_datalog::ExplainLimits,
    allow_stale: bool,
) -> mneme_datalog::ExplainMissingRequest {
    mneme_datalog::ExplainMissingRequest {
        predicate,
        terms,
        limits,
        allow_stale,
        cancellation: None,
    }
}

/// Execute one `memory eclasses` command inspecting projection-local e-classes.
pub(crate) fn run_eclasses(
    root: std::path::PathBuf,
    mut options: crate::EclassesOptions,
    limits: &crate::DatalogLimits,
) -> Result<std::process::ExitCode, crate::CliError> {
    let projection = options.take_projection_options();
    let prepared = prepare_projection(&root, projection, limits)?;
    let build = build_from_prepared(prepared)?;
    crate::print_json(&eclasses_payload(&build))?;
    Ok(std::process::ExitCode::SUCCESS)
}

fn eclasses_payload(build: &mneme_datalog::Build) -> serde_json::Value {
    serde_json::json!({
        "status": build.status().name(),
        "requestedRevision": build.context().requested_revision.to_hex(),
        "servedRevision": build.context().served_revision.to_hex(),
        "eclasses": eclasses_json(build.eclasses()),
    })
}

/// Build one projection from prepared inputs, dropping the service with the build.
fn build_from_prepared(
    prepared: PreparedProjection,
) -> Result<mneme_datalog::Build, crate::CliError> {
    let PreparedProjection {
        mut workspace,
        spec,
        ..
    } = prepared;
    let mut service = mneme_datalog::Service::new(&mut workspace);
    build_projection_with_sources(&mut service, spec)
}

/// Execute one `memory extract` command running epistemic-stratified cost-based extraction.
pub(crate) fn run_extract(
    root: std::path::PathBuf,
    mut options: crate::ExtractOptions,
    limits: &crate::DatalogLimits,
) -> Result<std::process::ExitCode, crate::CliError> {
    let projection = options.take_projection_options();
    let prepared = prepare_projection(&root, projection, limits)?;
    let build = build_from_prepared(prepared)?;
    let extracted = extract_target(&build, &options.target, options.stratum, &options.weights)?;
    let payload = extract_payload(&build, &options.target, options.stratum, extracted.as_ref());
    crate::print_json(&payload)?;
    Ok(std::process::ExitCode::SUCCESS)
}

fn extract_target(
    build: &mneme_datalog::Build,
    target: &str,
    stratum: crate::ExtractStratumArg,
    weights: &[String],
) -> Result<Option<mneme_datalog::ExtractedTerm>, crate::CliError> {
    let epistemic_stratum = stratum.to_epistemic_status();
    let target_value = resolve_target_value(target, build.eclasses(), epistemic_stratum)?;
    let parsed_weights = parse_cli_weights(weights)?;
    if parsed_weights.is_empty() {
        return Ok(build.extract_term(
            &target_value,
            epistemic_stratum,
            &mneme_datalog::AstSizeCost,
        ));
    }
    let model = mneme_datalog::WeightedCost {
        constructor_weights: parsed_weights,
        default_node_weight: 1,
        leaf_weight: 1,
    };
    Ok(build.extract_term(&target_value, epistemic_stratum, &model))
}

fn extract_payload(
    build: &mneme_datalog::Build,
    target: &str,
    stratum: crate::ExtractStratumArg,
    extracted: Option<&mneme_datalog::ExtractedTerm>,
) -> serde_json::Value {
    serde_json::json!({
        "status": build.status().name(),
        "requestedRevision": build.context().requested_revision.to_hex(),
        "servedRevision": build.context().served_revision.to_hex(),
        "target": target,
        "stratum": stratum.to_epistemic_status().name(),
        "extracted": extracted_json(extracted),
    })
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
    // A federated read timestamp is minted only when attachments exist.
    debug_assert!(read_hlc.is_none() || !attachments.is_empty());
    let revision = resolve_revision(&workspace, pinned_revision, read_hlc)?;
    // An explicit pin is returned as-is rather than re-resolved against the head.
    debug_assert!(pinned_revision.is_none() || pinned_revision == Some(revision));
    let datalog_limits = limits.limits();
    let boundary = QueryBoundary::of(&attachments);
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

impl QueryBoundary {
    fn of(attachments: &[mneme_api::federation::ParsedAttachment]) -> Self {
        if attachments.is_empty() {
            Self::SingleVault
        } else {
            Self::Federated
        }
    }
}

fn apply_unsealed_federated_calm_gate(
    result: &mut mneme_datalog::QueryResult,
    stratum: mneme_kernel::calm::CalmStratum,
    boundary: QueryBoundary,
) {
    if !result.absence_established {
        return;
    }
    let facts = mneme_kernel::calm::FederatedNegationFacts {
        local_absence_established: result.absence_established,
        stratum,
        is_federated: matches!(boundary, QueryBoundary::Federated),
        barrier_seal: unsealed_calm_barrier(),
    };
    if mneme_kernel::calm::federated_absence_established(&facts) {
        return;
    }
    result.absence_established = false;
    result
        .reason
        .get_or_insert_with(|| UNSEALED_FEDERATED_ABSENCE_REASON.to_owned());
}

/// A CALM barrier that has never been sealed, quorum-acknowledged, or epoch-checked.
fn unsealed_calm_barrier() -> mneme_kernel::calm::CalmSealFacts {
    mneme_kernel::calm::CalmSealFacts {
        sealed: false,
        quorum_satisfied: false,
        epoch_matches: false,
    }
}

const UNSEALED_FEDERATED_ABSENCE_REASON: &str = "CALM barrier required: unsealed federated Stratum B negation cannot establish closed-world absence";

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
    let BuildProjectionSpec {
        actor,
        scope,
        revision,
        bundle,
        limits,
        sources,
    } = spec;
    let request = build_request(actor, scope, revision, bundle, limits);
    if sources.is_empty() {
        service.build(request).map_err(structured_error)
    } else {
        service
            .build_federated_sources(request, sources)
            .map_err(structured_error)
    }
}

/// A one-shot build request: publication is a separate, explicit decision.
fn build_request(
    actor: String,
    scope: mneme_core::ScopeId,
    revision: mneme_core::WorkspaceRevisionId,
    bundle: mneme_datalog::RuleBundle,
    limits: mneme_datalog::Limits,
) -> mneme_datalog::BuildRequest {
    mneme_datalog::BuildRequest {
        actor,
        scope,
        revision,
        bundle,
        limits,
        publish: false,
        incomplete_extents: std::collections::BTreeSet::new(),
        cancellation: None,
        access: mneme_memory::Access::Operator,
        at: None,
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
    let Some((predicate, inner)) = split_atom_text(trimmed)? else {
        return Ok((trimmed.to_owned(), Vec::new()));
    };
    let terms = parse_atom_text_terms(inner)?;
    Ok((predicate.to_owned(), terms))
}

/// Split `predicate(term, ...)` into its trimmed predicate and raw inner text.
fn split_atom_text(trimmed: &str) -> Result<Option<(&str, &str)>, crate::CliError> {
    let Some((predicate, rest)) = trimmed.split_once('(') else {
        return Ok(None);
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
    Ok(Some((predicate, inner)))
}

fn parse_atom_json(text: &str) -> Result<(String, Vec<mneme_core::Value>), crate::CliError> {
    let value: serde_json::Value = serde_json::from_str(text)
        .map_err(|error| crate::CliError::Message(format!("invalid target atom JSON: {error}")))?;
    let predicate = atom_json_predicate(&value)?;
    let terms_json = atom_json_terms(&value)?;
    let mut terms = Vec::with_capacity(terms_json.len());
    for item in terms_json {
        terms.push(parse_atom_json_term(item)?);
    }
    Ok((predicate.to_owned(), terms))
}

fn atom_json_predicate(value: &serde_json::Value) -> Result<&str, crate::CliError> {
    value
        .get("predicate")
        .and_then(serde_json::Value::as_str)
        .ok_or_else(|| {
            crate::CliError::Message("target atom JSON must contain string 'predicate'".to_owned())
        })
}

fn atom_json_terms(value: &serde_json::Value) -> Result<&[serde_json::Value], crate::CliError> {
    value
        .get("terms")
        .and_then(serde_json::Value::as_array)
        .map(Vec::as_slice)
        .ok_or_else(|| {
            crate::CliError::Message("target atom JSON must contain array 'terms'".to_owned())
        })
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
    let segments = split_atom_text_terms(inner)?;
    let mut terms = Vec::with_capacity(segments.len());
    for raw in segments {
        terms.push(parse_atom_text_term(raw)?);
    }
    Ok(terms)
}

/// Split comma-separated atom terms, validating quotes and JSON braces first.
fn split_atom_text_terms(inner: &str) -> Result<Vec<&str>, crate::CliError> {
    let trimmed = inner.trim();
    if trimmed.is_empty() {
        return Ok(Vec::new());
    }
    let mut segments = Vec::with_capacity(trimmed.matches(',').count().saturating_add(1));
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
                debug_assert!(start <= offset);
                debug_assert!(trimmed.is_char_boundary(start) && trimmed.is_char_boundary(offset));
                segments.push(&trimmed[start..offset]);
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
    debug_assert!(trimmed.is_char_boundary(start));
    segments.push(&trimmed[start..]);
    Ok(segments)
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
    if let Some(value) = parse_tagged_value(trimmed)? {
        return Ok(value);
    }
    if let Some(inner) = trimmed
        .strip_prefix('"')
        .and_then(|rest| rest.strip_suffix('"'))
    {
        return Ok(mneme_core::Value::string(inner));
    }
    Ok(parse_bare_cli_value(trimmed))
}

fn parse_tagged_value(raw: &str) -> Result<Option<mneme_core::Value>, crate::CliError> {
    if let Some(value) = parse_id_value(raw)? {
        return Ok(Some(value));
    }
    if let Some(sym) = raw
        .strip_prefix("symbol:")
        .or_else(|| raw.strip_prefix(':'))
    {
        return Ok(Some(mneme_core::Value::symbol(sym.trim())));
    }
    if let Some(text) = raw.strip_prefix("string:") {
        return Ok(Some(mneme_core::Value::string(text)));
    }
    parse_scalar_value(raw)
}

fn parse_scalar_value(raw: &str) -> Result<Option<mneme_core::Value>, crate::CliError> {
    if let Some(int_text) = raw.strip_prefix("int:") {
        return parse_integer_value(int_text).map(Some);
    }
    if let Some(bool_text) = raw.strip_prefix("bool:") {
        return parse_boolean_value(bool_text).map(Some);
    }
    Ok(None)
}

fn parse_id_value(raw: &str) -> Result<Option<mneme_core::Value>, crate::CliError> {
    if let Some(hex) = raw.strip_prefix("record:") {
        let id = mneme_core::RecordId::from_hex(hex.trim())
            .map_err(|_| crate::CliError::Message(format!("invalid record id {hex:?}")))?;
        return Ok(Some(id.to_value()));
    }
    if let Some(hex) = raw.strip_prefix("revision:") {
        let id = mneme_core::RevisionId::from_hex(hex.trim())
            .map_err(|_| crate::CliError::Message(format!("invalid revision id {hex:?}")))?;
        return Ok(Some(id.to_value()));
    }
    Ok(None)
}

fn parse_integer_value(text: &str) -> Result<mneme_core::Value, crate::CliError> {
    let value = text
        .trim()
        .parse::<i64>()
        .map_err(|_| crate::CliError::Message(format!("invalid integer term {text:?}")))?;
    Ok(mneme_core::Value::integer(value))
}

fn parse_boolean_value(text: &str) -> Result<mneme_core::Value, crate::CliError> {
    match text.trim() {
        "true" => Ok(mneme_core::Value::Boolean(true)),
        "false" => Ok(mneme_core::Value::Boolean(false)),
        other => Err(crate::CliError::Message(format!(
            "invalid boolean term {other:?}"
        ))),
    }
}

fn parse_bare_cli_value(raw: &str) -> mneme_core::Value {
    if raw == "true" {
        return mneme_core::Value::Boolean(true);
    }
    if raw == "false" {
        return mneme_core::Value::Boolean(false);
    }
    match raw.parse::<i64>() {
        Ok(number) => mneme_core::Value::integer(number),
        Err(_) => mneme_core::Value::string(raw),
    }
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
    if !rules_arr.iter().any(has_rule_egraph_extra) {
        return Ok(None);
    }
    Ok(Some(strip_rule_extras(rules_arr)?))
}

fn has_rule_egraph_extra(item: &serde_json::Value) -> bool {
    item.as_object().is_some_and(|obj| {
        obj.contains_key("actions")
            || obj.contains_key("lattice_merge")
            || obj.contains_key("lattice-merge")
    })
}

fn strip_rule_extras(
    rules: &mut [serde_json::Value],
) -> Result<Vec<RuleEgraphExtras>, mneme_api::ApiError> {
    let mut extras = Vec::with_capacity(rules.len());
    for item in rules.iter_mut() {
        let Some(obj) = item.as_object_mut() else {
            extras.push((Vec::new(), None));
            continue;
        };
        extras.push(extract_and_strip_rule_extras(obj)?);
    }
    debug_assert_eq!(extras.len(), rules.len());
    Ok(extras)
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
    insert_union_head_if_missing(obj, &actions);
    Ok((actions, lattice_merge))
}

/// Give a pure `union` rule the omitted head that its actions imply.
fn insert_union_head_if_missing(
    obj: &mut serde_json::Map<String, serde_json::Value>,
    actions: &[mneme_datalog::Action],
) {
    if obj.contains_key("head") || actions.is_empty() {
        return;
    }
    obj.insert("head".to_owned(), union_head_json());
}

fn union_head_json() -> serde_json::Value {
    serde_json::json!({
        "predicate": mneme_datalog::UNION_HEAD_PREDICATE,
        "terms": [
            { "kind": { "$symbol": "constant" }, "value": { "$symbol": "left" } },
            { "kind": { "$symbol": "constant" }, "value": { "$symbol": "right" } }
        ]
    })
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
    let Some(obj) = value.as_object() else {
        return json_term_constant(value);
    };
    if let Some(term) = tagged_json_term(obj)? {
        return Ok(term);
    }
    if let Some(var) = json_term_variable(obj) {
        return Ok(mneme_datalog::Term::var(var));
    }
    let constant = obj
        .get("const")
        .or_else(|| obj.get("constant"))
        .unwrap_or(value);
    json_term_constant(constant)
}

fn json_term_variable(obj: &ActionFields) -> Option<&str> {
    obj.get("var")
        .or_else(|| obj.get("variable"))
        .and_then(serde_json::Value::as_str)
}

fn json_term_constant(
    value: &serde_json::Value,
) -> Result<mneme_datalog::Term, mneme_api::ApiError> {
    json_value_to_preserves(value).map(mneme_datalog::Term::constant)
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
    let max_ancestors = term_expr_ancestor_budget(depth)?;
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

fn term_expr_ancestor_budget(depth: u32) -> Result<usize, mneme_api::ApiError> {
    let remaining = mneme_datalog::MAX_TERM_EXPR_DEPTH
        .checked_sub(depth)
        .ok_or_else(term_depth_error)?;
    usize::try_from(remaining).map_err(|_| term_depth_error())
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
    let column = lattice_column(obj)?;
    let op = lattice_op(obj)?;
    Ok(mneme_datalog::LatticeMerge { column, op })
}

fn lattice_column(obj: &ActionFields) -> Result<u32, mneme_api::ApiError> {
    let col_u64 = obj
        .get("column")
        .and_then(serde_json::Value::as_u64)
        .ok_or_else(|| {
            mneme_api::ApiError::invalid("lattice_merge requires non-negative integer `column`")
        })?;
    u32::try_from(col_u64)
        .map_err(|_| mneme_api::ApiError::invalid("lattice_merge `column` exceeds u32"))
}

fn lattice_op(obj: &ActionFields) -> Result<mneme_datalog::LatticeOp, mneme_api::ApiError> {
    let op_str = obj
        .get("op")
        .and_then(serde_json::Value::as_str)
        .ok_or_else(|| mneme_api::ApiError::invalid("lattice_merge requires string `op`"))?;
    match op_str {
        "max" => Ok(mneme_datalog::LatticeOp::Max),
        "min" => Ok(mneme_datalog::LatticeOp::Min),
        "set-union" | "set_union" => Ok(mneme_datalog::LatticeOp::SetUnion),
        other => Err(mneme_api::ApiError::invalid(format!(
            "unsupported lattice_merge op `{other}` (expected max, min, or set-union)"
        ))),
    }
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
