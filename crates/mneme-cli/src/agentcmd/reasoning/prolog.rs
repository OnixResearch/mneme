//! `mneme_reason_prolog`: one bounded query through the sandboxed Prolog
//! adapter over a single-scope input image.
//!
//! The predicate profile is owned by the host, never derived from the
//! request: a goal or rule body may call only the fixed image relations or a
//! relation the request's own rules define. Caller-defined relations are
//! renamed into a private namespace before they reach the engine, so they can
//! neither shadow nor reach an engine builtin, and a rule head may never name
//! a canonical image relation. Clause-inspection, meta-call and every
//! engine-forbidden predicate are refused wherever they appear.
//!
//! The input image is built from the scope-filtered view of the shared pin, so
//! a fact about a subject outside the scope is absent exactly like a fact
//! about a missing subject, and an assertion whose value names a record
//! outside the scoped view is withheld before the image is built. The
//! deadline starts before the pin and covers image construction; it cancels
//! the worker when it expires.
//!
//! Work accounting is input admission, not search: the pinned scoped records,
//! the image construction over them, every admitted image fact and every rule
//! literal are charged, before the work they pay for, against
//! `max_input_work` (`max_work` is accepted as its alias) and reported as
//! `input_work_used`. The sandboxed scryer-prolog worker meters no inference
//! steps; the search itself is bounded only by `max_depth` (derivation depth,
//! recursion refused), `max_time_ms` (wall clock, the worker is cancelled),
//! `max_solutions` and `max_output_bytes`.

pub(super) const NAME: &str = "mneme_reason_prolog";

const FIELDS: &[&str] = &[
    "contract_version",
    "request_id",
    "scope",
    "mode",
    "goal",
    "rules",
    "limits",
];
const WORK: super::Bounds = super::Bounds {
    default: 10_000,
    max: 100_000,
    ..super::AT_LEAST_ONE
};
const DEPTH: super::Bounds = super::Bounds {
    default: 8,
    max: 16,
    ..super::AT_LEAST_ONE
};
const TIME_MS: super::Bounds = super::Bounds {
    default: 500,
    max: 2_000,
    ..super::AT_LEAST_ONE
};
const SOLUTIONS: super::Bounds = super::Bounds {
    default: 16,
    max: 64,
    ..super::AT_LEAST_ONE
};
/// Worker output and final serialized result ceiling.
pub(super) const OUTPUT_BYTES: super::Bounds = super::Bounds {
    default: 16_384,
    min: 1_024,
    max: 65_536,
};
const MAX_RULES: usize = 64;
const TERM_DEPTH: usize = 8;
const TERM_COLLECTION: usize = 16;
/// Longest caller name a refusal message repeats.
const MAX_ECHOED_NAME_BYTES: usize = 64;
/// The image relations a goal or rule body may read.
const IMAGE_RELATIONS: [&str; 2] = ["assertion", "relation"];
/// Every image, epistemic and federated relation the engine reserves; no
/// caller rule head may populate one.
const RESERVED_RELATIONS: [&str; 11] = [
    "assertion",
    "relation",
    "relation_epistemic",
    "entity",
    "denial",
    "hypothesis",
    "vault_entity",
    "vault_relation",
    "vault_assertion",
    "vault_denial",
    "vault_hypothesis",
];
/// Clause-inspection, meta-call, term-inspection and database predicates the
/// host profile refuses in addition to the engine's own forbidden list.
const META_PREDICATES: &[&str] = &[
    "clause",
    "current_predicate",
    "predicate_property",
    "current_op",
    "current_atom",
    "listing",
    "portray_clause",
    "findall",
    "bagof",
    "setof",
    "aggregate_all",
    "forall",
    "not",
    "once",
    "ignore",
    "apply",
    "maplist",
    "foldl",
    "copy_term",
    "functor",
    "arg",
    "univ",
    "term_variables",
    "numbervars",
    "erase",
    "recorda",
    "recordz",
    "recorded",
    "instance",
    "phrase",
    "call_cleanup",
    "setup_call_cleanup",
    "tab",
];
/// The private namespace caller-defined relations are renamed into.
const CALLER_PREFIX: &str = "caller_";

/// Applied Prolog ceilings.
#[derive(Clone, Copy)]
struct Limits {
    max_input_work: u32,
    max_depth: u32,
    max_time_ms: u32,
    max_solutions: u32,
    max_output_bytes: u32,
}

impl Limits {
    fn parse(envelope: &super::Envelope) -> Result<Self, mneme_api::ApiError> {
        let limits = super::limits(
            envelope,
            &["max_rows"],
            "Prolog accepts max_input_work (alias max_work), max_depth, max_time_ms, max_solutions and max_output_bytes",
        )?;
        let name = match (
            limits.contains_key("max_input_work"),
            limits.contains_key("max_work"),
        ) {
            (true, true) => {
                return Err(mneme_api::ApiError::invalid(
                    "max_input_work and its alias max_work are mutually exclusive",
                ));
            }
            (false, true) => "max_work",
            _ => "max_input_work",
        };
        let bounded = super::super::pinned::bounded;
        let parsed = Limits {
            max_input_work: bounded(&limits, name, WORK)?,
            max_depth: bounded(&limits, "max_depth", DEPTH)?,
            max_time_ms: bounded(&limits, "max_time_ms", TIME_MS)?,
            max_solutions: bounded(&limits, "max_solutions", SOLUTIONS)?,
            max_output_bytes: bounded(&limits, "max_output_bytes", OUTPUT_BYTES)?,
        };
        debug_assert!(parsed.max_input_work <= WORK.max);
        debug_assert!(parsed.max_output_bytes >= OUTPUT_BYTES.min);
        Ok(parsed)
    }

    fn to_value(self) -> mneme_core::Value {
        mneme_core::Value::symbol_dictionary([
            (
                mneme_core::Symbol::from("max-time-ms"),
                mneme_core::Value::integer(i64::from(self.max_time_ms)),
            ),
            (
                mneme_core::Symbol::from("max-solutions"),
                mneme_core::Value::integer(i64::from(self.max_solutions)),
            ),
            (
                mneme_core::Symbol::from("max-output-bytes"),
                mneme_core::Value::integer(i64::from(self.max_output_bytes)),
            ),
        ])
    }

    fn profile(self) -> Result<mneme_prolog::ProfileLimits, mneme_api::ApiError> {
        Ok(mneme_prolog::ProfileLimits {
            max_time_ms: u64::from(self.max_time_ms),
            max_solutions: super::to_usize(self.max_solutions)?,
            max_output_bytes: super::to_usize(self.max_output_bytes)?,
            max_term_depth: TERM_DEPTH,
            max_rule_count: MAX_RULES,
        })
    }

    fn to_json(self) -> serde_json::Value {
        serde_json::json!({
            "max_input_work": self.max_input_work,
            "max_depth": self.max_depth,
            "max_time_ms": self.max_time_ms,
            "max_solutions": self.max_solutions,
            "max_output_bytes": self.max_output_bytes,
        })
    }
}

pub(super) fn run(
    server: &super::super::Server<'_>,
    raw: &str,
    ceiling: &mut super::Ceiling,
) -> Result<serde_json::Value, mneme_api::ApiError> {
    let envelope = super::super::pinned::envelope(server.session, raw, FIELDS)?;
    let limits = Limits::parse(&envelope)?;
    ceiling.max_output_bytes = limits.max_output_bytes;
    let mut query = prolog_query(&envelope, limits)?;
    let allowed = admit(&mut query, limits.max_depth)?;
    let engine = configured_engine(std::env::var_os).ok_or_else(|| {
        mneme_api::ApiError::new(
            mneme_api::ApiErrorCode::Unavailable,
            "Prolog is unavailable: MNEME_SCRYER_PROLOG does not name an engine executable",
        )
    })?;
    let metadata = capability_metadata(&engine, allowed, limits)?;
    let control = mneme_prolog::process::WorkerControl::new();
    let deadline = super::Deadline::guarding(limits.max_time_ms, Some(control.clone()));
    let mut budget = super::Budget::new(limits.max_input_work, deadline.flag());
    let pinned = super::super::pinned::pin(
        &envelope.session,
        server.cache,
        &envelope.scope,
        &mut budget,
    )?;
    let image = input_image(&pinned, &envelope.scope, &query, &mut budget)?;
    let request = mneme_prolog::Request {
        actor: envelope.session.principal.clone(),
        scope: envelope.scope.clone(),
        revision: pinned.view.revision(),
        eligibility_generation: pinned.generation,
        image_digest: image.context.image_digest.clone(),
        mode: query.mode,
        goal: query.goal,
        variables: query.variables,
        rules: query.rules,
        assumptions: query.assumptions,
        features: query.features,
        limits: query.limits,
    };
    // The query runs over exactly the pinned revision of the caller's scope.
    debug_assert_eq!(request.scope, envelope.scope);
    debug_assert_eq!(request.revision, pinned.view.revision());
    let worker = mneme_prolog::process::WorkerLimits {
        max_wall_ms: request.limits.max_time_ms,
        max_output_bytes: request.limits.max_output_bytes,
    };
    let outcome = mneme_prolog::run_query(&engine, &metadata, &image, &request, &control, worker)
        .map_err(capability_error)?;
    let document = outcome_json(&envelope, limits, &outcome, budget.used());
    let text = super::fit(document, &["solutions"], *ceiling)?;
    pinned.release(server, &text)
}

/// The immutable input image of the scope-filtered pin. The scoped records
/// the construction visits and the rule literals are charged before it runs;
/// the admitted image facts are charged before the image is handed on.
///
/// `build_input_image` is a noninterruptible pinned-engine call: it is
/// precharged by the scoped record count, and the deadline, observed when it
/// returns, refuses the image without handing it on. Only the host steps
/// around it stop on the budget.
fn input_image(
    pinned: &super::super::pinned::Snapshot,
    scope: &mneme_core::ScopeId,
    query: &mneme_api::ReasonQuery,
    budget: &mut super::Budget,
) -> Result<mneme_prolog::snapshot::InputImage, mneme_api::ApiError> {
    let literals = query
        .rules
        .iter()
        .map(|rule| rule.body.len().saturating_add(1))
        .sum::<usize>();
    if !(budget.charge_len(pinned.view.snapshot().records.len())
        && budget.charge_len(literals.saturating_add(1)))
    {
        return Err(input_refused(budget));
    }
    let image = mneme_prolog::snapshot::build_input_image(
        &pinned.view,
        scope,
        pinned.view.revision(),
        pinned.generation,
        Vec::new(),
    )
    .map_err(|error| match error {
        mneme_prolog::snapshot::ImageError::StaleBarrier { .. } => super::super::pinned::stale(),
        mneme_prolog::snapshot::ImageError::RevisionMismatch { .. }
        | mneme_prolog::snapshot::ImageError::ContextMismatch(_)
        | mneme_prolog::snapshot::ImageError::HiddenScope(_)
        | mneme_prolog::snapshot::ImageError::MissingPremise(_)
        | mneme_prolog::snapshot::ImageError::MixedRuleContext
        | mneme_prolog::snapshot::ImageError::DigestMismatch
        | mneme_prolog::snapshot::ImageError::RequestMismatch
        | mneme_prolog::snapshot::ImageError::Invalid(_) => mneme_api::ApiError::new(
            mneme_api::ApiErrorCode::Failed,
            "reasoning input image could not be admitted",
        ),
    })?;
    debug_assert!(budget.used() > 0);
    debug_assert!(image.canonical.len() <= pinned.view.snapshot().records.len());
    if !budget.charge_len(image.canonical.len()) {
        return Err(input_refused(budget));
    }
    Ok(image)
}

/// The input-admission refusal: the time limit, or `max_input_work`.
fn input_refused(budget: &super::Budget) -> mneme_api::ApiError {
    if budget.is_time_spent() {
        return budget.exhausted();
    }
    mneme_api::ApiError::new(
        mneme_api::ApiErrorCode::Limit,
        "max_input_work cannot admit the input image and rules",
    )
}

fn capability_error(error: mneme_prolog::CapabilityError) -> mneme_api::ApiError {
    match error {
        mneme_prolog::CapabilityError::Unavailable { .. }
        | mneme_prolog::CapabilityError::UnsupportedFeature(_) => mneme_api::ApiError::new(
            mneme_api::ApiErrorCode::Unavailable,
            "the requested reasoning capability is unavailable",
        ),
        mneme_prolog::CapabilityError::LimitExceeded(_) => mneme_api::ApiError::new(
            mneme_api::ApiErrorCode::Limit,
            "reasoning request exceeds an advertised limit",
        ),
        mneme_prolog::CapabilityError::DisallowedPredicate(_) => mneme_api::ApiError::new(
            mneme_api::ApiErrorCode::Denied,
            "reasoning request names a predicate outside the host profile",
        ),
        mneme_prolog::CapabilityError::InvalidMetadata(_)
        | mneme_prolog::CapabilityError::InvalidRequest(_) => {
            mneme_api::ApiError::invalid("reasoning request was refused by the host profile")
        }
    }
}

/// Lower the tagged goal and rules through the shared API command decoder,
/// then mark every goal variable as an output.
fn prolog_query(
    envelope: &super::Envelope,
    limits: Limits,
) -> Result<mneme_api::ReasonQuery, mneme_api::ApiError> {
    let arguments = &envelope.arguments;
    let goal = arguments
        .get("goal")
        .ok_or_else(|| mneme_api::ApiError::invalid("goal is required"))?;
    let goal = mneme_core::decode_nested_value(goal, &mneme_core::Path::root().named("goal"), 2)
        .map_err(mneme_api::ApiError::from_diagnostic)?;
    let rules = parse_rules(arguments.get("rules"))?;
    let mode = match arguments.get("mode") {
        Some(mode) => mode
            .as_str()
            .ok_or_else(|| mneme_api::ApiError::invalid("mode must be a string"))?,
        None => "find-one",
    };
    let payload = mneme_core::Value::symbol_dictionary([
        (mneme_core::Symbol::from("scope"), envelope.scope.to_value()),
        (
            mneme_core::Symbol::from("mode"),
            mneme_core::Value::symbol(mode),
        ),
        (mneme_core::Symbol::from("goal"), goal),
        (
            mneme_core::Symbol::from("variables"),
            mneme_core::Value::sequence(Vec::new()),
        ),
        (
            mneme_core::Symbol::from("rules"),
            mneme_core::Value::sequence(rules),
        ),
        (
            mneme_core::Symbol::from("assumptions"),
            mneme_core::Value::sequence(Vec::new()),
        ),
        (
            mneme_core::Symbol::from("features"),
            mneme_core::Value::sequence(vec![mneme_core::Value::symbol("positive-query")]),
        ),
        (mneme_core::Symbol::from("limits"), limits.to_value()),
    ]);
    let mneme_api::ApiCommand::ReasonQuery { query, .. } =
        mneme_api::ApiCommand::from_value(&reason_command(envelope, payload)?)?
    else {
        return Err(mneme_api::ApiError::invalid(
            "goal did not lower to a reasoning query",
        ));
    };
    let mut query = *query;
    query.variables = mneme_prolog::goal_variables(&query.goal)
        .into_iter()
        .map(|name| mneme_prolog::QueryVariable {
            name,
            role: mneme_prolog::VariableRole::Output,
        })
        .collect();
    debug_assert!(query.assumptions.is_empty());
    debug_assert!(
        query
            .variables
            .iter()
            .all(|variable| matches!(variable.role, mneme_prolog::VariableRole::Output))
    );
    Ok(query)
}

/// The versioned `reason.query` command document around one payload.
fn reason_command(
    envelope: &super::Envelope,
    payload: mneme_core::Value,
) -> Result<mneme_core::Value, mneme_api::ApiError> {
    let version = i64::try_from(mneme_api::COMMAND_VERSION)
        .map_err(|_| mneme_api::ApiError::invalid("command version is out of range"))?;
    debug_assert!(version >= 0);
    debug_assert!(!envelope.request_id.is_empty());
    Ok(mneme_core::Value::symbol_dictionary([
        (
            mneme_core::Symbol::from("format"),
            mneme_core::Value::string(mneme_api::COMMAND_FORMAT),
        ),
        (
            mneme_core::Symbol::from("version"),
            mneme_core::Value::integer(version),
        ),
        (
            mneme_core::Symbol::from("request-id"),
            mneme_core::Value::string(envelope.request_id.clone()),
        ),
        (
            mneme_core::Symbol::from("operation"),
            mneme_core::Value::symbol("reason.query"),
        ),
        (mneme_core::Symbol::from("payload"), payload),
    ]))
}

fn parse_rules(
    rules: Option<&serde_json::Value>,
) -> Result<Vec<mneme_core::Value>, mneme_api::ApiError> {
    let Some(rules) = rules else {
        return Ok(Vec::new());
    };
    let rules = rules.as_array().ok_or_else(|| {
        mneme_api::ApiError::invalid("rules must be an array of tagged rule values")
    })?;
    if rules.len() > MAX_RULES {
        return Err(mneme_api::ApiError::new(
            mneme_api::ApiErrorCode::Limit,
            "rules exceed the hard MCP ceiling of 64",
        ));
    }
    debug_assert!(rules.len() <= MAX_RULES);
    let decoded = rules
        .iter()
        .enumerate()
        .map(|(index, rule)| {
            let path = mneme_core::Path::root().named("rules").index(index);
            mneme_core::decode_nested_value(rule, &path, 3)
                .map_err(mneme_api::ApiError::from_diagnostic)
        })
        .collect::<Result<Vec<_>, _>>();
    debug_assert!(
        decoded
            .as_ref()
            .ok()
            .is_none_or(|values| values.len() == rules.len())
    );
    decoded
}

/// Admit the query against the host-owned profile, bound its derivation
/// depth, rename caller-defined relations into the private namespace and
/// return the profile's allowed names.
fn admit(
    query: &mut mneme_api::ReasonQuery,
    max_depth: u32,
) -> Result<std::collections::BTreeSet<String>, mneme_api::ApiError> {
    if !query.assumptions.is_empty() {
        return Err(mneme_api::ApiError::invalid(
            "assumptions are not part of the bounded MCP profile",
        ));
    }
    let defined = query
        .rules
        .iter()
        .map(|rule| rule.head.predicate.clone())
        .collect::<std::collections::BTreeSet<_>>();
    for head in &defined {
        if RESERVED_RELATIONS.contains(&head.as_str()) {
            return Err(denied(format!(
                "rule head {} names a reserved image relation; caller rules cannot populate it",
                echoed(head)
            )));
        }
        refuse_forbidden(head)?;
    }
    let mut functors = std::collections::BTreeSet::new();
    for atom in called_atoms(query) {
        refuse_forbidden(&atom.predicate)?;
        if !IMAGE_RELATIONS.contains(&atom.predicate.as_str()) && !defined.contains(&atom.predicate)
        {
            return Err(denied(format!(
                "predicate {} is outside the host profile: only the image relations and relations the request defines may be called",
                echoed(&atom.predicate)
            )));
        }
        collect_functors(atom, &mut functors);
    }
    for functor in &functors {
        refuse_forbidden(functor)?;
    }
    let depth = derivation_depth(query, &defined)?;
    if depth > max_depth {
        return Err(mneme_api::ApiError::new(
            mneme_api::ApiErrorCode::Limit,
            format!("rule derivation depth {depth} exceeds max_depth {max_depth}"),
        ));
    }
    rename_defined(query, &defined);
    debug_assert!(depth <= max_depth);
    let mut allowed = functors;
    allowed.extend(IMAGE_RELATIONS.iter().map(|name| (*name).to_owned()));
    allowed.extend(defined.iter().map(|name| caller_name(name)));
    debug_assert!(allowed.len() >= IMAGE_RELATIONS.len());
    Ok(allowed)
}

fn denied(message: String) -> mneme_api::ApiError {
    mneme_api::ApiError::new(mneme_api::ApiErrorCode::Denied, message)
}

/// At most `MAX_ECHOED_NAME_BYTES` of a caller name, cut at a character
/// boundary, so a refusal never repeats unbounded caller text.
fn echoed(name: &str) -> &str {
    let mut end = name.len().min(MAX_ECHOED_NAME_BYTES);
    while !name.is_char_boundary(end) {
        end = end.saturating_sub(1);
    }
    &name[..end]
}

/// Refuse a clause-inspection, meta-call, effectful or reserved name.
fn refuse_forbidden(name: &str) -> Result<(), mneme_api::ApiError> {
    if mneme_prolog::is_forbidden_predicate(name) || META_PREDICATES.contains(&name) {
        return Err(denied(format!(
            "predicate {} is forbidden: no clause-inspection, meta-call, clause-store, filesystem, network or side-effect predicates",
            echoed(name)
        )));
    }
    Ok(())
}

/// The goal, every rule head and every rule body atom.
fn called_atoms(query: &mneme_api::ReasonQuery) -> Vec<&mneme_prolog::Atom> {
    let mut atoms = vec![&query.goal];
    for rule in &query.rules {
        atoms.push(&rule.head);
        for literal in &rule.body {
            match literal {
                mneme_prolog::Literal::Positive(atom) | mneme_prolog::Literal::Negative(atom) => {
                    atoms.push(atom);
                }
            }
        }
    }
    atoms
}

/// Every compound functor under the atom's terms.
fn collect_functors(atom: &mneme_prolog::Atom, functors: &mut std::collections::BTreeSet<String>) {
    let mut pending = atom.terms.iter().collect::<Vec<_>>();
    while let Some(term) = pending.pop() {
        match term {
            mneme_prolog::Term::Compound { functor, args } => {
                functors.insert(functor.clone());
                pending.extend(args.iter());
            }
            mneme_prolog::Term::List(items) => pending.extend(items.iter()),
            mneme_prolog::Term::Integer(_)
            | mneme_prolog::Term::String(_)
            | mneme_prolog::Term::Symbol(_)
            | mneme_prolog::Term::Variable(_)
            | mneme_prolog::Term::Reference { .. } => {}
        }
    }
}

/// The longest chain of caller-defined relations the goal can expand
/// through. A recursive rule set has no bounded search depth and is refused.
///
/// The walk is an explicit depth-first worklist, not recursion: a relation is
/// entered once (pushed with its callees), and its depth is settled when it
/// is popped again after every callee has settled. Reaching a relation that is
/// entered but not yet settled is a cycle.
fn derivation_depth(
    query: &mneme_api::ReasonQuery,
    defined: &std::collections::BTreeSet<String>,
) -> Result<u32, mneme_api::ApiError> {
    let goal = query.goal.predicate.as_str();
    if !defined.contains(goal) {
        return Ok(0);
    }
    let mut depths = std::collections::BTreeMap::<&str, u32>::new();
    let mut entered = std::collections::BTreeSet::<&str>::new();
    let mut pending = vec![(goal, false)];
    while let Some((relation, is_settling)) = pending.pop() {
        if is_settling {
            let deepest = callees(query, defined, relation)
                .map(|callee| depths.get(callee).copied().unwrap_or(0))
                .max()
                .unwrap_or(0);
            // Each defined relation settles once.
            if depths.len() >= defined.len() {
                return Err(recursive_rules());
            }
            depths.insert(relation, deepest.saturating_add(1));
            continue;
        }
        if depths.contains_key(relation) {
            continue;
        }
        if !entered.insert(relation) {
            return Err(recursive_rules());
        }
        pending.push((relation, true));
        for callee in callees(query, defined, relation) {
            if !depths.contains_key(callee) {
                if entered.contains(callee) {
                    return Err(recursive_rules());
                }
                pending.push((callee, false));
            }
        }
    }
    debug_assert!(pending.is_empty());
    debug_assert!(depths.len() <= defined.len());
    Ok(depths.get(goal).copied().unwrap_or(0))
}

/// The caller-defined relations the rules for `relation` call.
fn callees<'q>(
    query: &'q mneme_api::ReasonQuery,
    defined: &'q std::collections::BTreeSet<String>,
    relation: &'q str,
) -> impl Iterator<Item = &'q str> {
    query
        .rules
        .iter()
        .filter(move |rule| rule.head.predicate == relation)
        .flat_map(|rule| rule.body.iter())
        .map(|literal| {
            let (mneme_prolog::Literal::Positive(atom) | mneme_prolog::Literal::Negative(atom)) =
                literal;
            atom.predicate.as_str()
        })
        .filter(move |callee| defined.contains(*callee))
}

fn recursive_rules() -> mneme_api::ApiError {
    mneme_api::ApiError::new(
        mneme_api::ApiErrorCode::Limit,
        "recursive rules have no bounded search depth",
    )
}

fn caller_name(name: &str) -> String {
    format!("{CALLER_PREFIX}{name}")
}

/// Rename every caller-defined relation into the private namespace.
fn rename_defined(
    query: &mut mneme_api::ReasonQuery,
    defined: &std::collections::BTreeSet<String>,
) {
    let rename = |atom: &mut mneme_prolog::Atom| {
        if defined.contains(&atom.predicate) {
            atom.predicate = caller_name(&atom.predicate);
        }
    };
    rename(&mut query.goal);
    for rule in &mut query.rules {
        rename(&mut rule.head);
        for literal in &mut rule.body {
            match literal {
                mneme_prolog::Literal::Positive(atom) | mneme_prolog::Literal::Negative(atom) => {
                    rename(atom);
                }
            }
        }
    }
}

/// The host-configured engine: the same `MNEME_SCRYER_PROLOG` boundary the
/// `mneme memory prove` command uses. A request never names an executable.
/// The process environment is read through `read_env`, which the server
/// passes in.
fn configured_engine(
    read_env: impl FnOnce(&'static str) -> Option<std::ffi::OsString>,
) -> Option<std::path::PathBuf> {
    let path = read_env("MNEME_SCRYER_PROLOG")?;
    let path = std::path::PathBuf::from(path);
    path.is_file().then_some(path)
}

/// The host-owned positive-only profile.
fn capability_metadata(
    engine: &std::path::Path,
    allowed: std::collections::BTreeSet<String>,
    limits: Limits,
) -> Result<mneme_prolog::CapabilityMetadata, mneme_api::ApiError> {
    let name = engine
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    // The image relations are always callable; the caller's own add to them.
    debug_assert!(allowed.len() >= IMAGE_RELATIONS.len());
    debug_assert!(!allowed.is_empty());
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
        features: std::collections::BTreeSet::from([mneme_prolog::Feature::PositiveQuery]),
        allowed_predicates: allowed,
        limits: limits.profile()?,
        terms: mneme_prolog::TermProfile {
            max_depth: TERM_DEPTH,
            max_collection: TERM_COLLECTION,
            references_allowed: false,
        },
    })
}

fn outcome_json(
    envelope: &super::Envelope,
    limits: Limits,
    outcome: &mneme_prolog::Outcome,
    input_work: u64,
) -> serde_json::Value {
    let (truth, solutions) = result_json(&outcome.result);
    let is_complete = matches!(outcome.status, mneme_prolog::ExecutionStatus::Complete)
        && outcome.coverage.complete
        && !outcome.solution_limit_exceeded
        && !outcome.output_limit_exceeded;
    debug_assert!(solutions.iter().all(serde_json::Value::is_object));
    debug_assert_eq!(
        truth.is_null(),
        !matches!(outcome.result, mneme_prolog::QueryResult::GroundTest { .. })
    );
    serde_json::json!({
        "format": "mneme.prolog-query",
        "version": 1,
        "request_id": envelope.request_id,
        "scope": envelope.scope.to_string(),
        "revision": outcome.context.revision.to_hex(),
        "eligibility_generation": outcome.context.eligibility_generation,
        "image_digest": outcome.context.image_digest,
        "status": status_name(outcome.status),
        "mode": outcome.mode.name(),
        "stop": stop_name(outcome.stop),
        "operation_completed": outcome.operation_completed,
        "exhaustive": outcome.exhaustive,
        "coverage": { "complete": outcome.coverage.complete, "reason": outcome.coverage.reason },
        "truth": truth,
        "solutions": solutions,
        "solution_limit_exceeded": outcome.solution_limit_exceeded,
        "output_limit_exceeded": outcome.output_limit_exceeded,
        "readback_valid": outcome.readback_valid,
        "reason": outcome.reason,
        "consumed": {
            "elapsed_ms": outcome.consumed.elapsed_ms,
            "solutions": outcome.consumed.solutions,
            "output_bytes": outcome.consumed.output_bytes,
        },
        "input_work_used": input_work,
        "limits": limits.to_json(),
        "complete": is_complete,
    })
}

fn result_json(result: &mneme_prolog::QueryResult) -> (serde_json::Value, Vec<serde_json::Value>) {
    match result {
        mneme_prolog::QueryResult::GroundTest { truth } => (
            serde_json::json!(match truth {
                mneme_prolog::QueryTruth::True => "true",
                mneme_prolog::QueryTruth::False => "false",
                mneme_prolog::QueryTruth::Unknown => "unknown",
            }),
            Vec::new(),
        ),
        mneme_prolog::QueryResult::FindOne { solution } => (
            serde_json::Value::Null,
            solution.iter().map(solution_json).collect(),
        ),
        mneme_prolog::QueryResult::Enumerate { solutions }
        | mneme_prolog::QueryResult::Collect { solutions } => (
            serde_json::Value::Null,
            solutions.iter().map(solution_json).collect(),
        ),
    }
}

fn solution_json(solution: &mneme_prolog::Solution) -> serde_json::Value {
    let bindings = solution
        .bindings
        .iter()
        .map(|(name, term)| (name.clone(), term_json(term)))
        .collect::<serde_json::Map<_, _>>();
    let premises = solution
        .premises
        .iter()
        .map(|premise| {
            serde_json::json!({
                "record_id": premise.record_id.to_hex(),
                "revision_id": premise.revision_id.to_hex(),
            })
        })
        .collect::<Vec<_>>();
    debug_assert!(bindings.len() <= solution.bindings.len());
    debug_assert_eq!(premises.len(), solution.premises.len());
    let certification = match &solution.certification {
        mneme_prolog::Certification::Certified => serde_json::json!("certified"),
        mneme_prolog::Certification::Uncertified { reason } => {
            serde_json::json!({ "uncertified": reason })
        }
    };
    serde_json::json!({
        "bindings": bindings,
        "premises": premises,
        "certification": certification,
        "epistemic": solution.epistemic.name(),
    })
}

/// One step of the iterative term encoder: visit a term, or assemble a list
/// or compound from the encoded arguments on top of the output stack.
// Each step decides how the encoder's two stacks change, so every match on
// it is meant to be exhaustive.
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
enum TermStep<'t> {
    Visit(&'t mneme_prolog::Term),
    List(usize),
    Compound(&'t str, usize),
}

/// One bound term, encoded with an explicit work stack and an output stack
/// rather than recursion: each list or compound first schedules its
/// assembly, then its arguments, so the arguments are encoded in order
/// before they are assembled. Assembly moves the finished argument values
/// into the parent's array and object, so no completed subtree is walked or
/// copied again.
fn term_json(term: &mneme_prolog::Term) -> serde_json::Value {
    let mut pending = vec![TermStep::Visit(term)];
    let mut encoded: Vec<serde_json::Value> = Vec::with_capacity(1);
    while let Some(step) = pending.pop() {
        match step {
            TermStep::Visit(term) => visit_term(term, &mut pending, &mut encoded),
            TermStep::List(count) => {
                let items = encoded.split_off(encoded.len().saturating_sub(count));
                encoded.push(list_json(items));
            }
            TermStep::Compound(functor, count) => {
                let args = encoded.split_off(encoded.len().saturating_sub(count));
                encoded.push(compound_json(functor, args));
            }
        }
    }
    debug_assert!(pending.is_empty());
    debug_assert_eq!(encoded.len(), 1);
    encoded.pop().unwrap_or(serde_json::Value::Null)
}

/// `{"list": items}`, moving the finished items in.
fn list_json(items: Vec<serde_json::Value>) -> serde_json::Value {
    let mut object = serde_json::Map::new();
    object.insert("list".to_owned(), serde_json::Value::Array(items));
    serde_json::Value::Object(object)
}

/// `{"functor": functor, "args": args}`, moving the finished arguments in.
fn compound_json(functor: &str, args: Vec<serde_json::Value>) -> serde_json::Value {
    let mut object = serde_json::Map::new();
    object.insert(
        "functor".to_owned(),
        serde_json::Value::String(functor.to_owned()),
    );
    object.insert("args".to_owned(), serde_json::Value::Array(args));
    serde_json::Value::Object(object)
}

/// Encode a leaf term onto `encoded`, or schedule a list or compound.
fn visit_term<'t>(
    term: &'t mneme_prolog::Term,
    pending: &mut Vec<TermStep<'t>>,
    encoded: &mut Vec<serde_json::Value>,
) {
    let before = encoded.len();
    let leaf = match term {
        mneme_prolog::Term::Integer(value) => serde_json::json!({ "integer": value }),
        mneme_prolog::Term::String(value) => serde_json::json!({ "string": value }),
        mneme_prolog::Term::Symbol(value) => serde_json::json!({ "symbol": value }),
        mneme_prolog::Term::Variable(name) => serde_json::json!({ "variable": name }),
        mneme_prolog::Term::Reference {
            record_id,
            revision_id,
        } => serde_json::json!({
            "reference": record_id.to_hex(),
            "revision": revision_id.map(|revision| revision.to_hex()),
        }),
        mneme_prolog::Term::List(items) => {
            pending.push(TermStep::List(items.len()));
            pending.extend(items.iter().rev().map(TermStep::Visit));
            debug_assert!(pending.len() > items.len());
            return;
        }
        mneme_prolog::Term::Compound { functor, args } => {
            pending.push(TermStep::Compound(functor, args.len()));
            pending.extend(args.iter().rev().map(TermStep::Visit));
            debug_assert!(pending.len() > args.len());
            return;
        }
    };
    encoded.push(leaf);
    debug_assert_eq!(encoded.len(), before.saturating_add(1));
}

fn status_name(status: mneme_prolog::ExecutionStatus) -> &'static str {
    match status {
        mneme_prolog::ExecutionStatus::Complete => "ok",
        mneme_prolog::ExecutionStatus::Partial => "partial",
        mneme_prolog::ExecutionStatus::Timeout => "timeout",
        mneme_prolog::ExecutionStatus::Cancelled => "cancelled",
        mneme_prolog::ExecutionStatus::Failed => "failed",
        mneme_prolog::ExecutionStatus::Disabled => "disabled",
    }
}

fn stop_name(stop: mneme_prolog::SearchStop) -> &'static str {
    match stop {
        mneme_prolog::SearchStop::Exhausted => "exhausted",
        mneme_prolog::SearchStop::GroundSuccess => "ground-success",
        mneme_prolog::SearchStop::GroundFailure => "ground-failure",
        mneme_prolog::SearchStop::FoundOne => "found-one",
        mneme_prolog::SearchStop::ResultLimit => "result-limit",
        mneme_prolog::SearchStop::OutputLimit => "output-limit",
        mneme_prolog::SearchStop::Timeout => "timeout",
        mneme_prolog::SearchStop::Cancelled => "cancelled",
        mneme_prolog::SearchStop::EngineFailure => "engine-failure",
        mneme_prolog::SearchStop::InvalidReadback => "invalid-readback",
    }
}

/// The `tools/list` contract for `mneme_reason_prolog`.
pub(super) fn tool() -> serde_json::Value {
    serde_json::json!({
        "name": NAME,
        "description": "Contract version 1: one bounded read-only Prolog query through the sandboxed positive-only adapter over an input image of exactly the authorized scope; an assertion whose value names a record outside the scoped view is withheld from the image. The predicate profile is host-owned: goals and rule bodies may call only the image relations (assertion, relation) and relations the request's own rules define, which run in a private namespace; rule heads may never name an image relation, and clause-inspection, meta-call, clause-store, filesystem, network and side-effect predicates are refused. max_input_work (alias max_work) is an input-admission bound, not a search bound: it is charged for the pinned scoped records, image construction, admitted image facts and rule literals, and reported as input_work_used; the engine meters no inference steps. The search is bounded by max_depth (rule derivation depth; recursive rules are refused), max_time_ms (covering pinning, image construction and the search), max_solutions and max_output_bytes, and the complete JSON-RPC response line, success or error, never exceeds max_output_bytes. When the host has no engine configured the result is a typed unavailable error.",
        "inputSchema": {
            "type": "object",
            "additionalProperties": false,
            "required": ["contract_version", "request_id", "scope", "goal"],
            "properties": super::envelope_properties(serde_json::json!({
                "mode": { "type": "string", "enum": ["ground-test", "find-one", "enumerate", "collect"], "default": "find-one" },
                "goal": { "type": "object", "description": "Tagged reasoning atom value { predicate, terms }." },
                "rules": { "type": "array", "maxItems": MAX_RULES, "items": { "type": "object" } },
                "limits": {
                    "type": "object",
                    "additionalProperties": false,
                    "properties": {
                        "max_input_work": super::limit_schema(WORK),
                        "max_work": super::limit_schema(WORK),
                        "max_depth": super::limit_schema(DEPTH),
                        "max_time_ms": super::limit_schema(TIME_MS),
                        "max_solutions": super::limit_schema(SOLUTIONS),
                        "max_output_bytes": super::limit_schema(OUTPUT_BYTES)
                    }
                }
            }))
        }
    })
}

#[cfg(test)]
mod tests {
    /// m1: the iterative encoder keeps argument order through nested lists
    /// and compounds, exactly as a recursive encoder would.
    #[test]
    fn term_json_keeps_nested_argument_order() {
        let symbol = |name: &str| mneme_prolog::Term::Symbol(name.to_owned());
        let term = mneme_prolog::Term::Compound {
            functor: "pair".to_owned(),
            args: vec![
                mneme_prolog::Term::List(vec![symbol("a"), mneme_prolog::Term::Integer(2)]),
                mneme_prolog::Term::Compound {
                    functor: "leaf".to_owned(),
                    args: vec![symbol("b")],
                },
            ],
        };
        let expected = serde_json::json!({
            "functor": "pair",
            "args": [
                { "list": [{ "symbol": "a" }, { "integer": 2 }] },
                { "functor": "leaf", "args": [{ "symbol": "b" }] },
            ],
        });
        assert_eq!(super::term_json(&term), expected);
    }

    /// m1: a deeply nested term is encoded without recursion, and every
    /// level is assembled once, in order, around its finished child.
    #[test]
    fn term_json_encodes_deep_nesting_without_recursion() {
        const DEPTH: u32 = 2_000;
        let mut term = mneme_prolog::Term::Integer(7);
        for _ in 0..DEPTH {
            term = mneme_prolog::Term::Compound {
                functor: "wrap".to_owned(),
                args: vec![term],
            };
        }
        let encoded = super::term_json(&term);
        // Walk the encoding iteratively: recursion here would defeat the test.
        let mut levels = 0_u32;
        let mut current = &encoded;
        while let Some(args) = current.get("args").and_then(serde_json::Value::as_array) {
            assert_eq!(current["functor"], "wrap");
            assert_eq!(args.len(), 1);
            levels = levels.saturating_add(1);
            current = &args[0];
        }
        assert_eq!(levels, DEPTH);
        assert_eq!(*current, serde_json::json!({ "integer": 7 }));
        // Unwind both nestings level by level, so neither drop recurses.
        let mut stack = vec![encoded];
        while let Some(mut value) = stack.pop() {
            if let Some(serde_json::Value::Array(args)) = value.get_mut("args") {
                stack.append(args);
            }
        }
        let mut terms = vec![term];
        while let Some(term) = terms.pop() {
            if let mneme_prolog::Term::Compound { args, .. } = term {
                terms.extend(args);
            }
        }
    }
}
