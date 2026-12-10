//! Bounded Prolog queries through the engine named by `MNEME_SCRYER_PROLOG`.
//!
//! The CLI renders nothing into engine text: it parses the goal and rule
//! program into the shared `reason.query` API command. The API service owns
//! scope authorization, the pinned immutable image, and result admission; the
//! CLI only supplies the explicitly configured engine/profile and displays the
//! typed response.

#[derive(clap::Args)]
pub(crate) struct ProveCommand {
    root: std::path::PathBuf,
    #[arg(long)]
    scope: String,
    /// Goal atom, as text or as a tagged JSON atom document.
    #[arg(long)]
    goal: String,
    /// Tagged JSON Prolog program document.
    #[arg(long)]
    rules: std::path::PathBuf,
    /// Ground test, first witness, bounded enumeration, or bounded collection.
    #[arg(long, value_enum, default_value_t = crate::ProveModeArg::GroundTest)]
    mode: crate::ProveModeArg,
    /// Keep a named goal variable in the query but omit it from readback.
    /// Repeat the option as needed.
    #[arg(long = "local", value_name = "VARIABLE")]
    local: Vec<String>,
    /// Primary workspace revision to pin; defaults to the current head.
    #[arg(long)]
    at: Option<String>,
    /// Attach a read-only vault as `<ALIAS>=<VAULT_ROOT_OR_IROH_URI>[@<REVISION>]`.
    /// Repeat the option to attach multiple vaults.
    #[arg(long = "attach", value_name = "ALIAS=TARGET[@REV]")]
    attach: Vec<String>,
    #[command(flatten)]
    remote_attach: crate::federationcmd::RemoteAttachOptions,
    #[command(flatten)]
    limits: crate::ProveLimits,
}

pub(crate) fn run(command: ProveCommand) -> Result<std::process::ExitCode, crate::CliError> {
    let prepared = prepare(command)?;
    let session = mneme_api::LocalSession::for_scope(
        "local-operator",
        &prepared.root,
        prepared.request.scope.clone(),
    )
    .map_err(|error| crate::CliError::Message(error.to_string()))?;
    let service = mneme_api::ApiService::new(session)
        .with_prolog(prepared.engine, prepared.metadata)
        .map_err(|error| crate::CliError::Message(error.to_string()))?;
    let response = dispatch(&service, prepared.request);
    print_response(&response.value)
}

struct PreparedProof {
    root: std::path::PathBuf,
    engine: std::path::PathBuf,
    metadata: mneme_prolog::CapabilityMetadata,
    request: mneme_api::FederatedReasonWithSourcesRequest,
}

fn prepare(mut command: ProveCommand) -> Result<PreparedProof, crate::CliError> {
    let bindings = SourceBindings {
        attachments: crate::federationcmd::parse_attachments(&command.attach)?,
        primary_revision: parse_revision(command.at.as_deref())?,
    };
    let engine = configured_engine()?;
    let (metadata, request) = command.prepare_request(&engine, bindings)?;
    Ok(PreparedProof {
        root: command.root,
        engine,
        metadata,
        request,
    })
}

struct SourceBindings {
    attachments: Vec<mneme_api::federation::ParsedAttachment>,
    primary_revision: Option<mneme_core::WorkspaceRevisionId>,
}

fn parse_revision(
    text: Option<&str>,
) -> Result<Option<mneme_core::WorkspaceRevisionId>, crate::CliError> {
    text.map(mneme_core::WorkspaceRevisionId::from_hex)
        .transpose()
        .map_err(|message| crate::CliError::Message(message.to_owned()))
}

impl ProveCommand {
    fn prepare_request(
        &mut self,
        engine: &std::path::Path,
        bindings: SourceBindings,
    ) -> Result<
        (
            mneme_prolog::CapabilityMetadata,
            mneme_api::FederatedReasonWithSourcesRequest,
        ),
        crate::CliError,
    > {
        let (scope, metadata, query) = self.prepare_goal(engine)?;
        let sources = crate::federationcmd::resolve_reason_sources(
            bindings.attachments,
            &self.remote_attach,
            &scope,
            &query.limits,
        )?;
        let request = mneme_api::FederatedReasonWithSourcesRequest {
            request_id: "memory-prove".to_owned(),
            scope,
            primary_revision: bindings.primary_revision,
            sources,
            query,
        };
        Ok((metadata, request))
    }

    fn prepare_goal(
        &mut self,
        engine: &std::path::Path,
    ) -> Result<
        (
            mneme_core::ScopeId,
            mneme_prolog::CapabilityMetadata,
            mneme_api::ReasonQuery,
        ),
        crate::CliError,
    > {
        let program = read_program(&self.rules)?;
        let goal = parse_goal(&self.goal)?;
        let limits = self.limits.limits();
        let scope = crate::parse_scope_id(&self.scope)?;
        let metadata = capability_metadata(engine, &program, &goal, &limits)?;
        let variables = classify_variables(&goal, std::mem::take(&mut self.local))?;
        let query = mneme_api::ReasonQuery {
            mode: self.mode.query_mode(),
            goal,
            variables,
            rules: program.rules,
            assumptions: Vec::new(),
            features: program.features,
            limits,
        };
        Ok((scope, metadata, query))
    }
}

fn classify_variables(
    goal: &mneme_prolog::Atom,
    locals: Vec<String>,
) -> Result<Vec<mneme_prolog::QueryVariable>, crate::CliError> {
    let names = mneme_prolog::goal_variables(goal);
    let locals = validate_local_names(&names, locals)?;
    Ok(names
        .into_iter()
        .map(|name| mneme_prolog::QueryVariable {
            role: if locals.contains(&name) {
                mneme_prolog::VariableRole::Local
            } else {
                mneme_prolog::VariableRole::Output
            },
            name,
        })
        .collect())
}

fn validate_local_names(
    goal_variables: &[String],
    locals: Vec<String>,
) -> Result<std::collections::BTreeSet<String>, crate::CliError> {
    let mut local_names = std::collections::BTreeSet::new();
    for name in locals {
        if !goal_variables.contains(&name) {
            return Err(crate::CliError::Message(format!(
                "local variable {name} does not occur in the goal"
            )));
        }
        if !local_names.insert(name) {
            return Err(crate::CliError::Message(
                "a local variable was declared more than once".to_owned(),
            ));
        }
    }
    Ok(local_names)
}

fn dispatch(
    service: &mneme_api::ApiService,
    request: mneme_api::FederatedReasonWithSourcesRequest,
) -> mneme_api::CallResponse {
    if request.primary_revision.is_some() || !request.sources.is_empty() {
        return service.execute_federated_reason_with_sources(&request);
    }
    service.execute(&mneme_api::ApiCommand::ReasonQuery {
        request_id: request.request_id,
        scope: request.scope,
        query: Box::new(request.query),
    })
}

fn print_response(value: &mneme_core::Value) -> Result<std::process::ExitCode, crate::CliError> {
    crate::print_json(&mneme_core::encode_document(value))?;
    if response_status(value)
        .is_none_or(|status| !matches!(status, "ok" | "partial" | "timeout" | "cancelled"))
    {
        return Ok(std::process::ExitCode::FAILURE);
    }
    Ok(std::process::ExitCode::SUCCESS)
}

fn response_status(value: &mneme_core::Value) -> Option<&str> {
    value
        .as_dictionary()?
        .get(&mneme_core::Value::symbol("status"))?
        .as_symbol()
        .map(|symbol| symbol.as_str())
}

/// The engine executable this process is configured to use.
#[allow(unknown_lints, ambient_env)] // the engine executable path is this command's configuration boundary
fn configured_engine() -> Result<std::path::PathBuf, crate::CliError> {
    match std::env::var("MNEME_SCRYER_PROLOG") {
        Ok(value) if !value.trim().is_empty() => Ok(std::path::PathBuf::from(value)),
        _ => Err(crate::CliError::Message(
            "MNEME_SCRYER_PROLOG must name the Prolog engine executable".to_owned(),
        )),
    }
}

/// One parsed program file.
struct Program {
    rules: Vec<mneme_prolog::Rule>,
    features: std::collections::BTreeSet<mneme_prolog::Feature>,
    allowed: Option<std::collections::BTreeSet<String>>,
}

/// Read one tagged JSON program document.
fn read_program(path: &std::path::Path) -> Result<Program, crate::CliError> {
    let text = std::fs::read_to_string(path).map_err(|error| {
        crate::CliError::Message(format!("cannot read {}: {error}", path.display()))
    })?;
    let value = mneme_core::decode_document(&text).map_err(crate::diagnostic_error)?;
    let entries = dictionary(&value, "prolog program")?;
    check_members(
        entries,
        &["rules", "features", "allowed-predicates"],
        "prolog program",
    )?;
    let rules = match member(entries, "rules") {
        Some(value) => parse_rules(value)?,
        None => {
            return Err(crate::CliError::Message(
                "prolog program needs a rules sequence".to_owned(),
            ));
        }
    };
    let features = match member(entries, "features") {
        Some(value) => parse_features(value)?,
        None => std::collections::BTreeSet::from([mneme_prolog::Feature::PositiveQuery]),
    };
    let allowed = match member(entries, "allowed-predicates") {
        Some(value) => Some(parse_predicate_names(value)?),
        None => None,
    };
    Ok(Program {
        rules,
        features,
        allowed,
    })
}

/// The capability metadata this request runs under.
///
/// The local operator owns the profile, so the allow-list is derived from the
/// request itself plus the two fixed image relations, and every bound is
/// explicit instead of inherited from a default.
fn capability_metadata(
    engine: &std::path::Path,
    program: &Program,
    goal: &mneme_prolog::Atom,
    limits: &mneme_prolog::RequestLimits,
) -> Result<mneme_prolog::CapabilityMetadata, crate::CliError> {
    let allowed = match &program.allowed {
        Some(allowed) => allowed.clone(),
        None => predicates_of(goal, &program.rules),
    };
    let name = engine
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "configured-engine".to_owned());
    Ok(mneme_prolog::CapabilityMetadata {
        adapter_version: "1".to_owned(),
        profile: "positive-minimal/v1".to_owned(),
        engine: Some(mneme_prolog::EngineIdentity {
            name: if name.contains("scryer") {
                "scryer-prolog".to_owned()
            } else {
                name
            },
            version: "0.10.0".to_owned(),
            source_revision: "nixpkgs-pinned".to_owned(),
        }),
        state: mneme_prolog::CapabilityState::Enabled,
        features: program.features.clone(),
        allowed_predicates: allowed,
        limits: mneme_prolog::ProfileLimits {
            max_time_ms: limits.max_time_ms,
            max_solutions: limits.max_solutions,
            max_output_bytes: limits.max_output_bytes,
            max_term_depth: MAX_TERM_DEPTH,
            max_rule_count: MAX_RULE_COUNT,
        },
        terms: mneme_prolog::TermProfile {
            max_depth: MAX_TERM_DEPTH,
            max_collection: MAX_TERM_COLLECTION,
            references_allowed: false,
        },
    })
}

/// Deepest term nesting the CLI profile accepts.
const MAX_TERM_DEPTH: usize = 8;
/// Largest collection the CLI profile accepts.
const MAX_TERM_COLLECTION: usize = 16;
/// Most request-local rules the CLI profile accepts.
const MAX_RULE_COUNT: usize = 64;

/// Every predicate the goal and rules name, plus the two image relations.
fn predicates_of(
    goal: &mneme_prolog::Atom,
    rules: &[mneme_prolog::Rule],
) -> std::collections::BTreeSet<String> {
    let mut allowed = std::collections::BTreeSet::from([
        mneme_prolog::ASSERTION_RELATION.to_owned(),
        mneme_prolog::RELATION_RELATION.to_owned(),
    ]);
    allowed.insert(goal.predicate.clone());
    for rule in rules {
        allowed.insert(rule.head.predicate.clone());
        for literal in &rule.body {
            let atom = match literal {
                mneme_prolog::Literal::Positive(atom) => atom,
                mneme_prolog::Literal::Negative(atom) => atom,
            };
            allowed.insert(atom.predicate.clone());
        }
    }
    allowed
}

/// Parse the `--goal` argument, as text or as a tagged JSON atom.
pub(crate) fn parse_atom_text(text: &str) -> Result<mneme_prolog::Atom, crate::CliError> {
    parse_goal(text)
}

fn parse_goal(text: &str) -> Result<mneme_prolog::Atom, crate::CliError> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Err(crate::CliError::Message(
            "goal must not be empty".to_owned(),
        ));
    }
    if trimmed.starts_with('{') {
        let value = mneme_core::decode_document(trimmed).map_err(crate::diagnostic_error)?;
        return parse_atom(&value, "goal");
    }
    text_parser::parse_atom(trimmed)
}

/// Parse one sequence of rules.
fn parse_rules(value: &mneme_core::Value) -> Result<Vec<mneme_prolog::Rule>, crate::CliError> {
    let items = value.as_sequence().ok_or_else(|| {
        crate::CliError::Message("rules must be a sequence of rule objects".to_owned())
    })?;
    if items.len() > MAX_RULE_COUNT {
        return Err(crate::CliError::Message(format!(
            "prolog profile accepts at most {MAX_RULE_COUNT} rules"
        )));
    }
    items.iter().map(parse_rule).collect()
}

/// Parse one rule object.
fn parse_rule(value: &mneme_core::Value) -> Result<mneme_prolog::Rule, crate::CliError> {
    let entries = dictionary(value, "rule")?;
    check_members(entries, &["id", "version", "head", "body"], "rule")?;
    let head = parse_atom(require(entries, "head", "rule")?, "rule head")?;
    let body = match member(entries, "body") {
        Some(body) => parse_body(body)?,
        None => Vec::new(),
    };
    Ok(mneme_prolog::Rule {
        id: text_member(entries, "id", "rule")?.to_owned(),
        version: text_member(entries, "version", "rule")?.to_owned(),
        head,
        body,
    })
}

/// Parse one rule body.
fn parse_body(value: &mneme_core::Value) -> Result<Vec<mneme_prolog::Literal>, crate::CliError> {
    let items = value
        .as_sequence()
        .ok_or_else(|| crate::CliError::Message("rule body must be a sequence".to_owned()))?;
    items.iter().map(parse_literal).collect()
}

/// Parse one literal object.
fn parse_literal(value: &mneme_core::Value) -> Result<mneme_prolog::Literal, crate::CliError> {
    let entries = dictionary(value, "literal")?;
    check_members(entries, &["kind", "atom"], "literal")?;
    let atom = parse_atom(require(entries, "atom", "literal")?, "literal atom")?;
    match symbol_member(entries, "kind")? {
        "positive" => Ok(mneme_prolog::Literal::Positive(atom)),
        "negative" => Ok(mneme_prolog::Literal::Negative(atom)),
        other => Err(crate::CliError::Message(format!(
            "unknown literal kind {other:?}"
        ))),
    }
}

/// Parse one atom object.
fn parse_atom(
    value: &mneme_core::Value,
    what: &str,
) -> Result<mneme_prolog::Atom, crate::CliError> {
    let entries = dictionary(value, what)?;
    check_members(entries, &["predicate", "terms"], what)?;
    let predicate = atom_name(require(entries, "predicate", what)?, what)?;
    let terms = match member(entries, "terms") {
        Some(terms) => parse_terms(terms)?,
        None => Vec::new(),
    };
    Ok(mneme_prolog::Atom { predicate, terms })
}

/// Parse one term sequence.
fn parse_terms(value: &mneme_core::Value) -> Result<Vec<mneme_prolog::Term>, crate::CliError> {
    let items = value
        .as_sequence()
        .ok_or_else(|| crate::CliError::Message("atom terms must be a sequence".to_owned()))?;
    items.iter().map(parse_term).collect()
}

/// Parse one term object.
fn parse_term(value: &mneme_core::Value) -> Result<mneme_prolog::Term, crate::CliError> {
    let entries = dictionary(value, "term")?;
    check_members(
        entries,
        &["kind", "name", "value", "items", "functor", "args"],
        "term",
    )?;
    match symbol_member(entries, "kind")? {
        "variable" => Ok(mneme_prolog::Term::Variable(
            text_member(entries, "name", "term")?.to_owned(),
        )),
        "string" => Ok(mneme_prolog::Term::String(
            text_member(entries, "value", "term")?.to_owned(),
        )),
        "symbol" => Ok(mneme_prolog::Term::Symbol(atom_name(
            require(entries, "value", "term")?,
            "term symbol",
        )?)),
        "integer" => Ok(mneme_prolog::Term::Integer(integer_member(
            entries, "value", "term",
        )?)),
        "list" => Ok(mneme_prolog::Term::List(match member(entries, "items") {
            Some(items) => parse_terms(items)?,
            None => Vec::new(),
        })),
        "compound" => Ok(mneme_prolog::Term::Compound {
            functor: atom_name(require(entries, "functor", "term")?, "compound functor")?,
            args: match member(entries, "args") {
                Some(args) => parse_terms(args)?,
                None => Vec::new(),
            },
        }),
        other => Err(crate::CliError::Message(format!(
            "unknown term kind {other:?}"
        ))),
    }
}

/// Parse one feature sequence.
fn parse_features(
    value: &mneme_core::Value,
) -> Result<std::collections::BTreeSet<mneme_prolog::Feature>, crate::CliError> {
    let mut features = std::collections::BTreeSet::new();
    for item in sequence(value, "features")? {
        let name = item
            .as_symbol()
            .map(mneme_core::Symbol::as_str)
            .ok_or_else(|| crate::CliError::Message("feature names must be symbols".to_owned()))?;
        let feature = [
            mneme_prolog::Feature::PositiveQuery,
            mneme_prolog::Feature::HypotheticalAssumptions,
            mneme_prolog::Feature::Plans,
            mneme_prolog::Feature::GuardedNegation,
            mneme_prolog::Feature::Aggregation,
            mneme_prolog::Feature::CertifiedProofs,
        ]
        .into_iter()
        .find(|feature| feature.name() == name)
        .ok_or_else(|| crate::CliError::Message(format!("unknown Prolog feature {name:?}")))?;
        features.insert(feature);
    }
    Ok(features)
}

/// Parse one allow-list of predicate names.
fn parse_predicate_names(
    value: &mneme_core::Value,
) -> Result<std::collections::BTreeSet<String>, crate::CliError> {
    sequence(value, "allowed-predicates")?
        .iter()
        .map(|item| atom_name(item, "allowed predicate"))
        .collect()
}

/// The members of one object.
fn dictionary<'a>(
    value: &'a mneme_core::Value,
    what: &str,
) -> Result<&'a std::collections::BTreeMap<mneme_core::Value, mneme_core::Value>, crate::CliError> {
    value
        .as_dictionary()
        .ok_or_else(|| crate::CliError::Message(format!("{what} must be a dictionary")))
}

/// Refuse every member outside `allowed`.
fn check_members(
    entries: &std::collections::BTreeMap<mneme_core::Value, mneme_core::Value>,
    allowed: &[&str],
    what: &str,
) -> Result<(), crate::CliError> {
    for key in entries.keys() {
        let name = key.as_symbol().map(mneme_core::Symbol::as_str);
        match name {
            Some(name) if allowed.contains(&name) => {}
            Some(name) => {
                return Err(crate::CliError::Message(format!(
                    "{what} has unknown member {name:?}"
                )));
            }
            None => {
                return Err(crate::CliError::Message(format!(
                    "{what} member names must be symbols"
                )));
            }
        }
    }
    Ok(())
}

/// One member by name.
fn member<'a>(
    entries: &'a std::collections::BTreeMap<mneme_core::Value, mneme_core::Value>,
    name: &str,
) -> Option<&'a mneme_core::Value> {
    entries.get(&mneme_core::Value::symbol(name))
}

/// One required member by name.
fn require<'a>(
    entries: &'a std::collections::BTreeMap<mneme_core::Value, mneme_core::Value>,
    name: &str,
    what: &str,
) -> Result<&'a mneme_core::Value, crate::CliError> {
    member(entries, name)
        .ok_or_else(|| crate::CliError::Message(format!("{what} is missing member {name:?}")))
}

/// One required text member.
fn text_member<'a>(
    entries: &'a std::collections::BTreeMap<mneme_core::Value, mneme_core::Value>,
    name: &str,
    what: &str,
) -> Result<&'a str, crate::CliError> {
    require(entries, name, what)?
        .as_string()
        .ok_or_else(|| crate::CliError::Message(format!("{what} member {name:?} must be text")))
}

/// One required symbol member.
fn symbol_member<'a>(
    entries: &'a std::collections::BTreeMap<mneme_core::Value, mneme_core::Value>,
    name: &str,
) -> Result<&'a str, crate::CliError> {
    let value = require(entries, name, "object")?;
    value
        .as_symbol()
        .map(mneme_core::Symbol::as_str)
        .ok_or_else(|| crate::CliError::Message(format!("member {name:?} must be a symbol")))
}

/// One required integer member.
fn integer_member(
    entries: &std::collections::BTreeMap<mneme_core::Value, mneme_core::Value>,
    name: &str,
    what: &str,
) -> Result<i64, crate::CliError> {
    require(entries, name, what)?
        .as_integer()
        .and_then(mneme_core::SignedInteger::to_i64)
        .ok_or_else(|| {
            crate::CliError::Message(format!("{what} member {name:?} must be an integer"))
        })
}

/// One required sequence member.
fn sequence<'a>(
    value: &'a mneme_core::Value,
    what: &str,
) -> Result<&'a [mneme_core::Value], crate::CliError> {
    value
        .as_sequence()
        .ok_or_else(|| crate::CliError::Message(format!("{what} must be a sequence")))
}

/// One predicate name or symbol-valued atom name.
fn atom_name(value: &mneme_core::Value, what: &str) -> Result<String, crate::CliError> {
    let name = match value.as_symbol() {
        Some(symbol) => symbol.as_str().to_owned(),
        None => match value.as_string() {
            Some(text) => text.to_owned(),
            None => {
                return Err(crate::CliError::Message(format!(
                    "{what} must be a symbol or text"
                )));
            }
        },
    };
    if !mneme_kernel::text::is_safe_atom(name.as_bytes()) {
        return Err(crate::CliError::Message(format!(
            "{what} {name:?} is not a safe atom"
        )));
    }
    Ok(name)
}

/// The small `predicate(term, ...)` grammar accepted by `--goal` as text.
///
/// It is deliberately smaller than Prolog: atoms, quoted strings without
/// escapes, integers, variables, finite lists and compounds. Anything outside
/// it is refused instead of being guessed.
mod text_parser {
    /// A cursor over the goal text.
    struct Cursor<'a> {
        bytes: &'a [u8],
        position: usize,
    }

    /// Parse one goal atom and require that the whole text was consumed.
    pub(super) fn parse_atom(text: &str) -> Result<mneme_prolog::Atom, crate::CliError> {
        let mut cursor = Cursor {
            bytes: text.as_bytes(),
            position: 0,
        };
        let atom = cursor.parse_atom()?;
        cursor.skip_whitespace();
        if cursor.position != cursor.bytes.len() {
            return Err(cursor.error("trailing text after the goal"));
        }
        Ok(atom)
    }

    impl Cursor<'_> {
        fn error(&self, message: &str) -> crate::CliError {
            crate::CliError::Message(format!("goal at byte {}: {message}", self.position))
        }

        fn peek(&self) -> Option<u8> {
            self.bytes.get(self.position).copied()
        }

        fn skip_whitespace(&mut self) {
            while self.peek().is_some_and(|byte| byte.is_ascii_whitespace()) {
                self.position += 1;
            }
        }

        fn expect(&mut self, byte: u8, what: &str) -> Result<(), crate::CliError> {
            if self.peek() == Some(byte) {
                self.position += 1;
                Ok(())
            } else {
                Err(self.error(what))
            }
        }

        fn parse_atom(&mut self) -> Result<mneme_prolog::Atom, crate::CliError> {
            self.skip_whitespace();
            let predicate = self.parse_name("predicate")?;
            let terms = if self.peek() == Some(b'(') {
                self.position += 1;
                self.parse_terms(b')')?
            } else {
                Vec::new()
            };
            Ok(mneme_prolog::Atom { predicate, terms })
        }

        fn parse_terms(&mut self, close: u8) -> Result<Vec<mneme_prolog::Term>, crate::CliError> {
            // A collection the profile accepts holds at most
            // `MAX_TERM_COLLECTION` items, so reserve that bound rather than
            // growing the vector one element at a time.
            let mut terms = Vec::with_capacity(super::MAX_TERM_COLLECTION);
            self.skip_whitespace();
            if self.peek() == Some(close) {
                self.position += 1;
                return Ok(terms);
            }
            loop {
                terms.push(self.parse_term()?);
                self.skip_whitespace();
                match self.peek() {
                    Some(b',') => self.position += 1,
                    Some(byte) if byte == close => {
                        self.position += 1;
                        return Ok(terms);
                    }
                    _ => return Err(self.error("expected ',' or the closing bracket")),
                }
            }
        }

        fn parse_term(&mut self) -> Result<mneme_prolog::Term, crate::CliError> {
            self.skip_whitespace();
            match self.peek() {
                Some(b'"') => self.parse_string(),
                Some(b'[') => self.parse_list(),
                Some(byte) if byte.is_ascii_digit() || byte == b'-' => self.parse_integer(),
                Some(byte) if byte.is_ascii_uppercase() || byte == b'_' => {
                    Ok(mneme_prolog::Term::Variable(self.parse_name("variable")?))
                }
                Some(byte) if byte.is_ascii_lowercase() => self.parse_symbol_or_compound(),
                _ => Err(self.error("expected a term")),
            }
        }

        fn parse_name(&mut self, what: &str) -> Result<String, crate::CliError> {
            let start = self.position;
            while self
                .peek()
                .is_some_and(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
            {
                self.position += 1;
            }
            if self.position == start {
                return Err(self.error(&format!("expected a {what} name")));
            }
            let name = std::str::from_utf8(&self.bytes[start..self.position])
                .map_err(|_| self.error(&format!("{what} name is not UTF-8")))?
                .to_owned();
            Ok(name)
        }

        fn parse_symbol_or_compound(&mut self) -> Result<mneme_prolog::Term, crate::CliError> {
            let name = self.parse_name("symbol")?;
            if self.peek() == Some(b'(') {
                self.position += 1;
                let args = self.parse_terms(b')')?;
                return Ok(mneme_prolog::Term::Compound {
                    functor: name,
                    args,
                });
            }
            Ok(mneme_prolog::Term::Symbol(name))
        }

        fn parse_string(&mut self) -> Result<mneme_prolog::Term, crate::CliError> {
            self.position += 1;
            let start = self.position;
            while self.peek().is_some_and(|byte| byte != b'"') {
                self.position += 1;
            }
            let text = std::str::from_utf8(&self.bytes[start..self.position])
                .map_err(|_| self.error("string is not UTF-8"))?
                .to_owned();
            self.expect(b'"', "unterminated string")?;
            Ok(mneme_prolog::Term::String(text))
        }

        fn parse_integer(&mut self) -> Result<mneme_prolog::Term, crate::CliError> {
            let start = self.position;
            if self.peek() == Some(b'-') {
                self.position += 1;
            }
            while self.peek().is_some_and(|byte| byte.is_ascii_digit()) {
                self.position += 1;
            }
            let text = std::str::from_utf8(&self.bytes[start..self.position])
                .map_err(|_| self.error("integer is not UTF-8"))?;
            text.parse::<i64>()
                .map(mneme_prolog::Term::Integer)
                .map_err(|_| self.error("integer is out of range"))
        }

        fn parse_list(&mut self) -> Result<mneme_prolog::Term, crate::CliError> {
            self.position += 1;
            Ok(mneme_prolog::Term::List(self.parse_terms(b']')?))
        }
    }
}
