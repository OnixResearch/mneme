//! Bounded Prolog queries through the engine named by `MNEME_SCRYER_PROLOG`.
//!
//! The CLI renders nothing into engine text: it parses the goal and the rule
//! program into the prolog crate's typed request, builds the immutable input
//! image from the pinned memory view, and reports the qualified outcome. The
//! capability is optional, so an unconfigured engine is a named failure rather
//! than a silent fallback.

/// Execute one `memory prove` command.
pub(crate) fn run(
    root: std::path::PathBuf,
    scope: String,
    goal: String,
    rules: std::path::PathBuf,
    limits: &crate::ProveLimits,
) -> Result<std::process::ExitCode, crate::CliError> {
    let engine = configured_engine()?;
    let program = read_program(&rules)?;
    let goal = parse_goal(&goal)?;
    let request_limits = limits.limits();
    let scope = crate::parse_scope_id(&scope)?;
    let mut workspace = crate::open_workspace(&root)?;
    let revision = workspace
        .current_revision()
        .map_err(|error| crate::CliError::Message(error.to_string()))?;
    let generation = workspace
        .eligibility_generation()
        .map_err(|error| crate::CliError::Message(error.to_string()))?;
    let view = mneme_memory::Engine::new(&mut workspace, mneme_memory::Access::Operator)
        .view()
        .map_err(|error| crate::CliError::Message(error.to_string()))?;
    // No Datalog relation is selected, so the image carries the canonical
    // accepted facts (reachable as `assertion/3`) and no projected rows.
    let image =
        mneme_prolog::snapshot::build_input_image(&view, &scope, revision, generation, Vec::new())
            .map_err(|error| crate::CliError::Message(error.to_string()))?;
    let metadata = capability_metadata(&engine, &program, &goal, &request_limits)?;
    let request = mneme_prolog::Request {
        actor: "local-operator".to_owned(),
        scope,
        revision,
        eligibility_generation: generation,
        image_digest: image.context.image_digest.clone(),
        goal,
        rules: program.rules,
        assumptions: Vec::new(),
        features: program.features.clone(),
        limits: request_limits,
    };
    let control = mneme_prolog::process::WorkerControl::new();
    let outcome = mneme_prolog::run_query(
        &engine,
        &metadata,
        &image,
        &request,
        &control,
        mneme_prolog::process::WorkerLimits {
            max_wall_ms: request.limits.max_time_ms,
            max_output_bytes: request.limits.max_output_bytes,
        },
    )
    .map_err(|error| crate::CliError::Message(error.to_string()))?;
    crate::print_json(&outcome_json(&outcome))?;
    if matches!(
        outcome.status,
        mneme_prolog::ExecutionStatus::Failed | mneme_prolog::ExecutionStatus::Disabled
    ) {
        return Ok(std::process::ExitCode::FAILURE);
    }
    Ok(std::process::ExitCode::SUCCESS)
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
            name,
            version: "unknown".to_owned(),
            source_revision: "unreported".to_owned(),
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

/// Render one qualified outcome.
fn outcome_json(outcome: &mneme_prolog::Outcome) -> serde_json::Value {
    serde_json::json!({
        "status": status_name(outcome.status),
        "exhaustive": outcome.exhaustive,
        "coverage": {
            "complete": outcome.coverage.complete,
            "reason": outcome.coverage.reason,
        },
        "context": {
            "revision": outcome.context.revision.to_hex(),
            "scope": outcome.context.scope.to_string(),
            "generation": outcome.context.eligibility_generation,
            "imageDigest": outcome.context.image_digest,
            "profile": outcome.context.profile,
            "ruleVersions": outcome.context.rule_versions,
        },
        "solutions": outcome.solutions.iter().map(solution_json).collect::<Vec<_>>(),
        "consumed": {
            "elapsedMs": outcome.consumed.elapsed_ms,
            "solutions": outcome.consumed.solutions,
            "outputBytes": outcome.consumed.output_bytes,
        },
        "reason": outcome.reason,
    })
}

/// Render one solution: bindings, support breadth and certification.
fn solution_json(solution: &mneme_prolog::Solution) -> serde_json::Value {
    serde_json::json!({
        "bindings": solution.bindings.iter().map(|(name, term)| {
            (name.clone(), term_json(term))
        }).collect::<serde_json::Map<String, serde_json::Value>>(),
        "premises": solution.premises.len(),
        "assumptions": solution.assumptions,
        "certification": match &solution.certification {
            mneme_prolog::Certification::Certified => serde_json::json!({"kind": "certified"}),
            mneme_prolog::Certification::Uncertified { reason } => {
                serde_json::json!({"kind": "uncertified", "reason": reason})
            }
        },
    })
}

/// Render one finite term.
fn term_json(term: &mneme_prolog::Term) -> serde_json::Value {
    match term {
        mneme_prolog::Term::Integer(value) => serde_json::json!({
            "kind": "integer",
            "value": value.to_string(),
        }),
        mneme_prolog::Term::String(value) => serde_json::json!({
            "kind": "string",
            "value": value,
        }),
        mneme_prolog::Term::Symbol(value) => serde_json::json!({
            "kind": "symbol",
            "value": value,
        }),
        mneme_prolog::Term::Variable(name) => serde_json::json!({
            "kind": "variable",
            "name": name,
        }),
        mneme_prolog::Term::Reference {
            record_id,
            revision_id,
        } => serde_json::json!({
            "kind": "reference",
            "record": record_id.to_hex(),
            "revision": revision_id.map(mneme_core::RevisionId::to_hex),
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

/// Stable lower-case execution status name.
fn status_name(status: mneme_prolog::ExecutionStatus) -> &'static str {
    match status {
        mneme_prolog::ExecutionStatus::Complete => "complete",
        mneme_prolog::ExecutionStatus::Partial => "partial",
        mneme_prolog::ExecutionStatus::Timeout => "timeout",
        mneme_prolog::ExecutionStatus::Cancelled => "cancelled",
        mneme_prolog::ExecutionStatus::Failed => "failed",
        mneme_prolog::ExecutionStatus::Disabled => "disabled",
    }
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
