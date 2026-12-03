//! Deterministic compiler from parsed `.mneme` / `[mneme]` AST statements into
//! canonical Mneme `RecordDraft` batches, Event-Calculus clipped inertial
//! fluents, and validated `mneme-datalog` rule bundles.

use std::collections::{BTreeMap, BTreeSet};

const DEFAULT_ACTOR: &str = "dsl-author";
const DEFAULT_POLICY: &str = "mneme-dsl-ratify/v1";

/// Explicit ratification gate controlling whether `assert` / `ratify` statements
/// may emit `Accepted` promotion decisions (`#71` non-promotion).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RatificationMode {
    /// Strict non-promotion: `propose` and `assert` emit `Proposed`; only
    /// explicit `ratify <label>` statements emit `Accepted` promotion decisions.
    ExplicitRatifyOnly,
    /// Explicit operator `--accept` gate: promotes `assert` statements and
    /// `ratify` targets with attributed `Acceptance` decisions.
    AcceptAllAsserts,
}

/// Options governing deterministic DSL compilation.
#[derive(Clone, Debug)]
pub struct CompileOptions {
    pub file: String,
    pub source_bytes: Vec<u8>,
    pub actor: String,
    pub default_scope: mneme_core::ScopeId,
    pub base_revision: mneme_core::WorkspaceRevisionId,
    pub base_sequence: u64,
    pub ratification: RatificationMode,
}

/// Compiled `extract` directive requesting cost-based e-graph extraction.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExtractRequest {
    pub target: mneme_datalog::TermExpr,
    pub stratum: mneme_datalog::EpistemicStatus,
    pub weights: BTreeMap<String, u64>,
    pub loc: super::parser::SourceLoc,
}

/// Compiled canonical Mneme operations and metadata for one DSL program.
#[derive(Clone, Debug)]
pub struct CompiledProgram {
    pub scope: mneme_core::ScopeId,
    pub batch: mneme_memory::Batch,
    pub overlay_envelopes: Vec<mneme_core::RecordEnvelope>,
    pub overlay_revision_sequences: BTreeMap<mneme_core::WorkspaceRevisionId, u64>,
    pub label_map: BTreeMap<String, mneme_core::RecordId>,
    pub record_locs: BTreeMap<mneme_core::RecordId, super::parser::SourceLoc>,
    pub rule_bundle: Option<mneme_datalog::RuleBundle>,
    pub extractions: Vec<ExtractRequest>,
    pub inertial_fluents: Vec<mneme_memory::InertialFluent>,
    pub diagnostics: Vec<super::parser::DslDiagnostic>,
}

/// Deterministically derive a `RecordId` from a domain tag and canonical key.
pub fn deterministic_record_id(tag: &str, key: &str) -> mneme_core::RecordId {
    let mut input = Vec::with_capacity(tag.len().saturating_add(key.len()).saturating_add(1));
    input.extend_from_slice(tag.as_bytes());
    input.push(b':');
    input.extend_from_slice(key.as_bytes());
    let digest = mneme_core::ContentDigest::of_source_bytes(&input);
    let mut bytes = [0_u8; 16];
    bytes.copy_from_slice(&digest.as_bytes()[..16]);
    mneme_core::RecordId::from_bytes(bytes)
}

/// Deterministically derive a `RevisionId` from a domain tag and canonical key.
pub fn deterministic_revision_id(tag: &str, key: &str) -> mneme_core::RevisionId {
    let mut input = Vec::with_capacity(tag.len().saturating_add(key.len()).saturating_add(5));
    input.extend_from_slice(b"rev:");
    input.extend_from_slice(tag.as_bytes());
    input.push(b':');
    input.extend_from_slice(key.as_bytes());
    let digest = mneme_core::ContentDigest::of_source_bytes(&input);
    let mut bytes = [0_u8; 16];
    bytes.copy_from_slice(&digest.as_bytes()[..16]);
    mneme_core::RevisionId::from_bytes(bytes)
}

fn entity_draft(
    scope: &mneme_core::ScopeId,
    subject_name: &str,
) -> (mneme_core::RecordId, mneme_store::RecordDraft) {
    let key = format!("{scope}:{subject_name}");
    let record_id = deterministic_record_id("dsl-entity", &key);
    let revision_id = deterministic_revision_id("dsl-entity", &key);
    let draft = mneme_store::RecordDraft {
        schema_version: 1,
        kind: mneme_core::RecordKind::Entity,
        record_id,
        revision_id,
        predecessor: None,
        scope: scope.clone(),
        payload: mneme_core::Payload::new([
            (
                mneme_core::Symbol::from("entity-type"),
                mneme_core::Value::symbol("dsl-subject"),
            ),
            (
                mneme_core::Symbol::from("label"),
                mneme_core::Value::string(subject_name.to_owned()),
            ),
            (
                mneme_core::Symbol::from("properties"),
                mneme_core::Value::symbol_dictionary([]),
            ),
        ]),
    };
    (record_id, draft)
}

fn resolve_subject_id(
    scope: &mneme_core::ScopeId,
    subject_name: &str,
    entities: &mut BTreeMap<String, (mneme_core::RecordId, mneme_store::RecordDraft)>,
) -> mneme_core::RecordId {
    if let Ok(existing_id) = mneme_core::RecordId::from_hex(subject_name) {
        return existing_id;
    }
    if let Some((id, _)) = entities.get(subject_name) {
        return *id;
    }
    let (id, draft) = entity_draft(scope, subject_name);
    entities.insert(subject_name.to_owned(), (id, draft));
    id
}

fn resolve_target_id(
    target: &str,
    label_map: &BTreeMap<String, mneme_core::RecordId>,
) -> Option<mneme_core::RecordId> {
    if let Some(id) = label_map.get(target) {
        return Some(*id);
    }
    mneme_core::RecordId::from_hex(target).ok()
}

struct CompileState {
    scope: mneme_core::ScopeId,
    source_id: mneme_core::RecordId,
    source_rev: mneme_core::RevisionId,
    entities: BTreeMap<String, (mneme_core::RecordId, mneme_store::RecordDraft)>,
    records: Vec<mneme_store::RecordDraft>,
    envelopes: BTreeMap<mneme_core::RecordId, mneme_core::RecordEnvelope>,
    label_map: BTreeMap<String, mneme_core::RecordId>,
    record_locs: BTreeMap<mneme_core::RecordId, super::parser::SourceLoc>,
    functional_preds: BTreeSet<String>,
    inertial_preds: BTreeSet<String>,
    fluent_events: Vec<(mneme_memory::FluentEvent, super::parser::SourceLoc)>,
    rules: Vec<(mneme_datalog::Rule, super::parser::SourceLoc)>,
    extractions: Vec<ExtractRequest>,
    diagnostics: Vec<super::parser::DslDiagnostic>,
    recorded_seq: u64,
}

impl CompileState {
    fn push_draft(
        &mut self,
        draft: mneme_store::RecordDraft,
        loc: Option<&super::parser::SourceLoc>,
    ) {
        if let Some(source_loc) = loc {
            self.record_locs.insert(draft.record_id, source_loc.clone());
        }
        let envelope = draft.clone().into_envelope(mneme_core::RecordedTime::new(
            mneme_core::Timestamp::from_nanos(0),
            self.recorded_seq,
        ));
        self.envelopes.insert(draft.record_id, envelope);
        self.records.push(draft);
    }
}

/// Compile parsed DSL statements into canonical Mneme drafts, overlay envelopes,
/// Event-Calculus clipped fluents, and validated Datalog rules.
pub fn compile(
    statements: &[super::parser::Statement],
    options: &CompileOptions,
) -> CompiledProgram {
    let scope = resolve_declared_scope(statements, &options.default_scope);
    let source_key = format!("{}:{}", scope, options.file);
    let source_id = deterministic_record_id("dsl-source", &source_key);
    let source_rev = deterministic_revision_id("dsl-source", &source_key);
    let source_bytes = if options.source_bytes.is_empty() {
        b"# empty mneme dsl\n".to_vec()
    } else {
        options.source_bytes.clone()
    };

    let mut state = CompileState {
        scope: scope.clone(),
        source_id,
        source_rev,
        entities: BTreeMap::new(),
        records: Vec::new(),
        envelopes: BTreeMap::new(),
        label_map: BTreeMap::new(),
        record_locs: BTreeMap::new(),
        functional_preds: BTreeSet::new(),
        inertial_preds: BTreeSet::new(),
        fluent_events: Vec::new(),
        rules: Vec::new(),
        extractions: Vec::new(),
        diagnostics: Vec::new(),
        recorded_seq: options.base_sequence.saturating_add(1),
    };

    let mut source_blobs = Vec::new();
    let path_hint = std::path::Path::new(&options.file)
        .file_name()
        .and_then(std::ffi::OsStr::to_str)
        .filter(|name| !name.is_empty());
    if let Ok((src_draft, blob)) = mneme_memory::build_source(
        source_id,
        source_rev,
        &scope,
        mneme_memory::SourceOptions {
            bytes: &source_bytes,
            media_type: "text/plain",
            entity: None,
            path_hint,
        },
    ) {
        state.push_draft(src_draft, None);
        source_blobs.push(blob);
    }

    let actor = if options.actor.trim().is_empty() {
        DEFAULT_ACTOR
    } else {
        options.actor.as_str()
    };

    // Pass 1: declarations, claims, events, rules.
    for (idx, stmt) in statements.iter().enumerate() {
        match stmt {
            super::parser::Statement::Scope { .. }
            | super::parser::Statement::Ratify { .. }
            | super::parser::Statement::Defeat { .. } => {}
            super::parser::Statement::DeclareTrait {
                predicate,
                kind,
                loc,
            } => {
                compile_declare_trait(&mut state, predicate, *kind, loc, actor, options);
            }
            super::parser::Statement::Claim {
                verb,
                label,
                subject,
                predicate,
                value,
                valid_time,
                source,
                loc,
            } => {
                compile_claim(
                    &mut state,
                    ClaimCompileInputs {
                        idx,
                        verb: *verb,
                        label: label.as_deref(),
                        subject,
                        predicate,
                        value,
                        valid_time: *valid_time,
                        source: source.as_deref(),
                        loc,
                        actor,
                        options,
                    },
                );
            }
            super::parser::Statement::Event {
                id,
                at,
                authority,
                actions,
                loc,
            } => {
                compile_event_collect(&mut state, id, *at, *authority, actions, loc, options);
            }
            super::parser::Statement::Rule { rule, loc, .. } => {
                state.rules.push((rule.clone(), loc.clone()));
            }
            super::parser::Statement::Extract {
                target,
                stratum,
                weights,
                loc,
            } => {
                state.extractions.push(ExtractRequest {
                    target: target.clone(),
                    stratum: *stratum,
                    weights: weights.clone(),
                    loc: loc.clone(),
                });
            }
        }
    }

    // Clip inertial fluents over half-open [start, end) respecting #71 non-promotion.
    let raw_events: Vec<mneme_memory::FluentEvent> = state
        .fluent_events
        .iter()
        .map(|(ev, _)| ev.clone())
        .collect();
    let event_locs: BTreeMap<mneme_core::RecordId, super::parser::SourceLoc> = state
        .fluent_events
        .iter()
        .map(|(ev, loc)| (ev.event_id, loc.clone()))
        .collect();
    let inertial_fluents =
        mneme_memory::clip_inertial_fluents(&raw_events, &state.functional_preds);
    for fluent in &inertial_fluents {
        let loc = event_locs.get(&fluent.initiated_by).cloned();
        compile_clipped_fluent(&mut state, fluent, loc.as_ref(), actor, options);
    }

    // Pass 2: explicit `ratify` and `defeat` edges (targets now exist in label_map).
    for (idx, stmt) in statements.iter().enumerate() {
        match stmt {
            super::parser::Statement::Ratify {
                target,
                actor: ratify_actor,
                rationale,
                loc,
            } => {
                let effective_actor = ratify_actor.as_deref().unwrap_or(actor);
                let effective_rationale = rationale
                    .as_deref()
                    .unwrap_or("explicit DSL ratification statement");
                compile_ratify(
                    &mut state,
                    idx,
                    target,
                    effective_actor,
                    effective_rationale,
                    loc,
                    options,
                );
            }
            super::parser::Statement::Defeat {
                label,
                target,
                reason,
                loc,
            } => {
                compile_defeat(&mut state, idx, label.as_deref(), target, reason, loc);
            }
            super::parser::Statement::Scope { .. }
            | super::parser::Statement::DeclareTrait { .. }
            | super::parser::Statement::Claim { .. }
            | super::parser::Statement::Event { .. }
            | super::parser::Statement::Rule { .. }
            | super::parser::Statement::Extract { .. } => {}
        }
    }

    // Validate Datalog rule stratification & syntax via mneme-datalog.
    let rule_bundle = compile_and_validate_rules(&mut state);

    // Prepend synthesized subject entities before assertions in batch order.
    let mut ordered_records: Vec<mneme_store::RecordDraft> =
        Vec::with_capacity(state.entities.len().saturating_add(state.records.len()));
    for (_, draft) in state.entities.values() {
        let env = draft.clone().into_envelope(mneme_core::RecordedTime::new(
            mneme_core::Timestamp::from_nanos(0),
            state.recorded_seq,
        ));
        state.envelopes.insert(draft.record_id, env);
        ordered_records.push(draft.clone());
    }
    ordered_records.extend(state.records);

    let idempotency_key = format!(
        "dsl-compile-{}",
        mneme_core::ContentDigest::of_source_bytes(&source_bytes).to_hex()
    );
    let batch = mneme_memory::Batch {
        actor: actor.to_owned(),
        scope: scope.clone(),
        idempotency_key,
        records: ordered_records,
        source_blobs,
        publications: Vec::new(),
    };
    let overlay_revision_sequences =
        BTreeMap::from([(options.base_revision, options.base_sequence)]);

    CompiledProgram {
        scope,
        batch,
        overlay_envelopes: state.envelopes.into_values().collect(),
        overlay_revision_sequences,
        label_map: state.label_map,
        record_locs: state.record_locs,
        rule_bundle,
        extractions: state.extractions,
        inertial_fluents,
        diagnostics: state.diagnostics,
    }
}

fn resolve_declared_scope(
    statements: &[super::parser::Statement],
    default_scope: &mneme_core::ScopeId,
) -> mneme_core::ScopeId {
    for stmt in statements {
        if let super::parser::Statement::Scope { scope, .. } = stmt
            && let Ok(parsed) = super::parser::parse_scope_str(scope)
        {
            return parsed;
        }
    }
    default_scope.clone()
}

fn compile_declare_trait(
    state: &mut CompileState,
    predicate: &str,
    kind: mneme_memory::PredicateTrait,
    loc: &super::parser::SourceLoc,
    actor: &str,
    options: &CompileOptions,
) {
    match kind {
        mneme_memory::PredicateTrait::Functional => {
            state.functional_preds.insert(predicate.to_owned());
        }
        mneme_memory::PredicateTrait::Inertial => {
            state.inertial_preds.insert(predicate.to_owned());
        }
    }
    let schema_subject = resolve_subject_id(&state.scope, "mneme:schema", &mut state.entities);
    let key = format!("{}:{}:{}", state.scope, predicate, kind.name());
    let assertion_id = deterministic_record_id("dsl-trait", &key);
    let assertion_rev = deterministic_revision_id("dsl-trait", &key);
    let ev_id = deterministic_record_id("dsl-trait-ev", &key);
    let ev_rev = deterministic_revision_id("dsl-trait-ev", &key);

    let ev_draft = mneme_memory::build_evidence(
        ev_id,
        ev_rev,
        &state.scope,
        mneme_memory::EvidenceOptions {
            assertion: assertion_id,
            source: state.source_id,
            source_revision: state.source_rev,
            span: None,
            anchor: Some(&format!("declare-{}-{}", kind.name(), predicate)),
            relation: mneme_memory::SupportRelation::Supports,
            origin: mneme_core::Origin::AuthoredStatement,
            ancestry: &[],
        },
    );
    let trait_draft = mneme_memory::build_predicate_trait(
        assertion_id,
        assertion_rev,
        &state.scope,
        mneme_memory::PredicateTraitOptions {
            subject: schema_subject,
            predicate,
            kind,
            asserted_by: actor,
            valid_time: mneme_core::ValidTime::always(),
            evidence: &[mneme_core::Reference::local(
                ev_id,
                mneme_core::RecordKind::Evidence,
            )],
        },
    );
    state.push_draft(ev_draft, Some(loc));
    state.push_draft(trait_draft, Some(loc));

    // Schema declarations in a `.mneme` file are backed by a schema acceptance
    // decision so `--layer certain` enforces declared functional/inertial rules.
    promote_in_state(
        state,
        assertion_id,
        &format!("schema-{}", key),
        actor,
        "declarative schema trait declaration",
        loc,
        options,
    );
}

struct ClaimCompileInputs<'a> {
    idx: usize,
    verb: super::parser::ClaimVerb,
    label: Option<&'a str>,
    subject: &'a str,
    predicate: &'a str,
    value: &'a mneme_core::Value,
    valid_time: mneme_core::ValidTime,
    source: Option<&'a str>,
    loc: &'a super::parser::SourceLoc,
    actor: &'a str,
    options: &'a CompileOptions,
}

fn compile_claim(state: &mut CompileState, inputs: ClaimCompileInputs<'_>) {
    let subject_id = resolve_subject_id(&state.scope, inputs.subject, &mut state.entities);
    let key = match inputs.label {
        Some(lbl) => format!("{}:label:{}", state.scope, lbl),
        None => format!(
            "{}:claim:{}:{}:{}",
            state.scope, inputs.idx, inputs.subject, inputs.predicate
        ),
    };
    let assertion_id = deterministic_record_id("dsl-claim", &key);
    let assertion_rev = deterministic_revision_id("dsl-claim", &key);
    let ev_id = deterministic_record_id("dsl-claim-ev", &key);
    let ev_rev = deterministic_revision_id("dsl-claim-ev", &key);
    let anchor = inputs
        .source
        .map(ToOwned::to_owned)
        .unwrap_or_else(|| format!("{}:{}", inputs.loc.file, inputs.loc.line));

    let ev_draft = mneme_memory::build_evidence(
        ev_id,
        ev_rev,
        &state.scope,
        mneme_memory::EvidenceOptions {
            assertion: assertion_id,
            source: state.source_id,
            source_revision: state.source_rev,
            span: None,
            anchor: Some(&anchor),
            relation: mneme_memory::SupportRelation::Supports,
            origin: mneme_core::Origin::AuthoredStatement,
            ancestry: &[],
        },
    );
    let assertion_draft = mneme_memory::build_proposed_assertion(
        assertion_id,
        assertion_rev,
        &state.scope,
        mneme_memory::ProposedAssertionOptions {
            subject: subject_id,
            predicate: inputs.predicate,
            value: inputs.value.clone(),
            stance: mneme_memory::Stance::Affirm,
            origin: mneme_core::Origin::AuthoredStatement,
            asserted_by: inputs.actor,
            valid_time: inputs.valid_time,
            evidence: &[mneme_core::Reference::local(
                ev_id,
                mneme_core::RecordKind::Evidence,
            )],
            extraction: None,
            superseded_by: None,
        },
    );
    state.push_draft(ev_draft, Some(inputs.loc));
    state.push_draft(assertion_draft, Some(inputs.loc));
    if let Some(lbl) = inputs.label {
        state.label_map.insert(lbl.to_owned(), assertion_id);
    }

    // Strict #71 non-promotion: `assert` compiles to `Proposed` by default;
    // only an explicit `--accept` gate or `ratify` statement promotes it.
    let should_auto_accept = matches!(inputs.verb, super::parser::ClaimVerb::Assert)
        && matches!(
            inputs.options.ratification,
            RatificationMode::AcceptAllAsserts
        );
    if should_auto_accept {
        promote_in_state(
            state,
            assertion_id,
            &format!("accept-{}", key),
            inputs.actor,
            "explicit --accept ratification gate",
            inputs.loc,
            inputs.options,
        );
    }
}

fn compile_event_collect(
    state: &mut CompileState,
    id: &str,
    at: mneme_core::Timestamp,
    authority: super::parser::EventAuthority,
    actions: &[super::parser::EventAction],
    loc: &super::parser::SourceLoc,
    options: &CompileOptions,
) {
    let resolved_authority = match authority {
        super::parser::EventAuthority::Proposed => mneme_kernel::argumentation::Authority::Proposed,
        super::parser::EventAuthority::Accepted => match options.ratification {
            RatificationMode::AcceptAllAsserts | RatificationMode::ExplicitRatifyOnly => {
                mneme_kernel::argumentation::Authority::Accepted
            }
        },
    };
    for (action_idx, action) in actions.iter().enumerate() {
        let subject_id = resolve_subject_id(&state.scope, &action.subject, &mut state.entities);
        let key = format!("{}:event:{}:{}", state.scope, id, action_idx);
        let event_id = deterministic_record_id("dsl-event", &key);
        state
            .label_map
            .insert(format!("{id}#{action_idx}"), event_id);
        if action_idx == 0 {
            state.label_map.insert(id.to_owned(), event_id);
        }
        state.fluent_events.push((
            mneme_memory::FluentEvent {
                event_id,
                subject: subject_id,
                predicate: action.predicate.clone(),
                value: action.value.clone(),
                kind: action.kind,
                at,
                authority: resolved_authority,
            },
            loc.clone(),
        ));
    }
}

fn compile_clipped_fluent(
    state: &mut CompileState,
    fluent: &mneme_memory::InertialFluent,
    loc: Option<&super::parser::SourceLoc>,
    actor: &str,
    options: &CompileOptions,
) {
    let start_ts = i64::try_from(fluent.period.start)
        .ok()
        .map(mneme_core::Timestamp::from_nanos);
    let end_ts = if fluent.period.stop == mneme_kernel::temporal::POS_INF {
        None
    } else {
        i64::try_from(fluent.period.stop)
            .ok()
            .map(mneme_core::Timestamp::from_nanos)
    };
    let valid_time = mneme_core::ValidTime::Bounded {
        start: start_ts,
        end: end_ts,
    };
    let key = format!("{}:fluent:{}", state.scope, fluent.initiated_by.to_hex());
    let assertion_id = fluent.initiated_by;
    let assertion_rev = deterministic_revision_id("dsl-fluent", &key);
    let ev_id = deterministic_record_id("dsl-fluent-ev", &key);
    let ev_rev = deterministic_revision_id("dsl-fluent-ev", &key);

    let ev_draft = mneme_memory::build_evidence(
        ev_id,
        ev_rev,
        &state.scope,
        mneme_memory::EvidenceOptions {
            assertion: assertion_id,
            source: state.source_id,
            source_revision: state.source_rev,
            span: None,
            anchor: Some(&format!("event-fluent-{}", fluent.predicate)),
            relation: mneme_memory::SupportRelation::Supports,
            origin: mneme_core::Origin::AuthoredStatement,
            ancestry: &[],
        },
    );
    let assertion_draft = mneme_memory::build_proposed_assertion(
        assertion_id,
        assertion_rev,
        &state.scope,
        mneme_memory::ProposedAssertionOptions {
            subject: fluent.subject,
            predicate: &fluent.predicate,
            value: fluent.value.clone(),
            stance: mneme_memory::Stance::Affirm,
            origin: mneme_core::Origin::AuthoredStatement,
            asserted_by: actor,
            valid_time,
            evidence: &[mneme_core::Reference::local(
                ev_id,
                mneme_core::RecordKind::Evidence,
            )],
            extraction: None,
            superseded_by: None,
        },
    );
    state.push_draft(ev_draft, loc);
    state.push_draft(assertion_draft, loc);

    if matches!(
        fluent.authority,
        mneme_kernel::argumentation::Authority::Accepted
            | mneme_kernel::argumentation::Authority::ConflictResolution
    ) && let Some(source_loc) = loc
    {
        promote_in_state(
            state,
            assertion_id,
            &format!("event-accept-{}", key),
            actor,
            "explicit accepted inertial event",
            source_loc,
            options,
        );
    }
}

fn promote_in_state(
    state: &mut CompileState,
    assertion_id: mneme_core::RecordId,
    key: &str,
    actor: &str,
    rationale: &str,
    loc: &super::parser::SourceLoc,
    options: &CompileOptions,
) {
    let Some(current) = state.envelopes.get(&assertion_id).cloned() else {
        return;
    };
    let decision_id = deterministic_record_id("dsl-decision", key);
    let decision_rev = deterministic_revision_id("dsl-decision", key);
    let accepted_rev = deterministic_revision_id("dsl-accepted", key);
    let decision = mneme_memory::build_decision(
        decision_id,
        decision_rev,
        &state.scope,
        mneme_memory::DecisionOptions {
            kind: mneme_memory::DecisionKind::Acceptance,
            target: assertion_id,
            actor,
            policy: DEFAULT_POLICY,
            input_revision: options.base_revision,
            outcome: "accepted",
            rationale,
            evidence: &[],
            related: &[],
        },
    );
    let revision = mneme_memory::build_assertion_revision(
        &current,
        accepted_rev,
        mneme_core::Lifecycle::Accepted,
        mneme_core::Reference::local(decision_id, mneme_core::RecordKind::Decision),
        None,
    );
    state.push_draft(decision, Some(loc));
    state.push_draft(revision, Some(loc));
}

fn compile_ratify(
    state: &mut CompileState,
    idx: usize,
    target: &str,
    actor: &str,
    rationale: &str,
    loc: &super::parser::SourceLoc,
    options: &CompileOptions,
) {
    let Some(target_id) = resolve_target_id(target, &state.label_map) else {
        state.diagnostics.push(super::parser::DslDiagnostic::syntax(
            loc,
            "unresolved-ratify-target",
            format!("`ratify` target `{target}` does not name a known claim label or record ID"),
        ));
        return;
    };
    let key = format!("{}:ratify:{}:{}", state.scope, idx, target);
    promote_in_state(state, target_id, &key, actor, rationale, loc, options);
}

fn compile_defeat(
    state: &mut CompileState,
    idx: usize,
    label: Option<&str>,
    target: &str,
    reason: &str,
    loc: &super::parser::SourceLoc,
) {
    let Some(target_id) = resolve_target_id(target, &state.label_map) else {
        state.diagnostics.push(super::parser::DslDiagnostic::syntax(
            loc,
            "unresolved-defeat-target",
            format!("`defeat` target `{target}` does not name a known claim label or record ID"),
        ));
        return;
    };
    let mut ancestry = Vec::new();
    if let Some(reason_id) = resolve_target_id(reason, &state.label_map) {
        ancestry.push(mneme_core::Reference::local(
            reason_id,
            mneme_core::RecordKind::Assertion,
        ));
    }
    let key = match label {
        Some(lbl) => format!("{}:defeat-label:{}", state.scope, lbl),
        None => format!("{}:defeat:{}:{}:{}", state.scope, idx, target, reason),
    };
    let defeat_id = deterministic_record_id("dsl-defeat", &key);
    let defeat_rev = deterministic_revision_id("dsl-defeat", &key);
    let anchor = format!("defeat:{target}:because:{reason}");
    let draft = mneme_memory::build_explicit_defeat(
        defeat_id,
        defeat_rev,
        &state.scope,
        mneme_memory::EvidenceOptions {
            assertion: target_id,
            source: state.source_id,
            source_revision: state.source_rev,
            span: None,
            anchor: Some(&anchor),
            relation: mneme_memory::SupportRelation::Challenges,
            origin: mneme_core::Origin::AuthoredStatement,
            ancestry: &ancestry,
        },
    );
    state.push_draft(draft, Some(loc));
    if let Some(lbl) = label {
        state.label_map.insert(lbl.to_owned(), defeat_id);
    }
}

fn compile_and_validate_rules(state: &mut CompileState) -> Option<mneme_datalog::RuleBundle> {
    if state.rules.is_empty() {
        return None;
    }
    let mut head_preds: BTreeSet<String> = BTreeSet::new();
    let mut all_atoms: BTreeMap<String, usize> = BTreeMap::new();
    for (rule, _) in &state.rules {
        head_preds.insert(rule.head.predicate.clone());
        all_atoms
            .entry(rule.head.predicate.clone())
            .or_insert(rule.head.terms.len());
        for literal in &rule.body {
            if let mneme_datalog::Literal::Positive(atom) | mneme_datalog::Literal::Negative(atom) =
                literal
            {
                all_atoms
                    .entry(atom.predicate.clone())
                    .or_insert(atom.terms.len());
            }
        }
    }

    let mut base_predicates = BTreeMap::new();
    let mut complete_predicates = BTreeSet::new();
    for (pred, arity) in &all_atoms {
        complete_predicates.insert(pred.clone());
        if !head_preds.contains(pred) {
            base_predicates.insert(pred.clone(), *arity);
        }
    }
    let rules_vec: Vec<mneme_datalog::Rule> =
        state.rules.iter().map(|(rule, _)| rule.clone()).collect();
    let bundle = mneme_datalog::RuleBundle::new(mneme_datalog::RuleBundleOptions {
        id: "mneme-dsl-inline".to_owned(),
        version: "1".to_owned(),
        schema_version: 3,
        base_predicates,
        complete_predicates,
        rules: rules_vec,
    });
    if let Err(diags) = bundle.validate() {
        let fallback_loc =
            state
                .rules
                .first()
                .map(|(_, loc)| loc.clone())
                .unwrap_or(super::parser::SourceLoc {
                    file: String::new(),
                    line: 1,
                    col: 1,
                });
        for diag in diags {
            let loc = diag
                .rule
                .as_deref()
                .and_then(|rule_id| {
                    state
                        .rules
                        .iter()
                        .find(|(r, _)| r.id == rule_id)
                        .map(|(_, l)| l.clone())
                })
                .unwrap_or_else(|| fallback_loc.clone());
            state.diagnostics.push(super::parser::DslDiagnostic::syntax(
                &loc,
                diag.code,
                diag.message,
            ));
        }
    }
    Some(bundle)
}
