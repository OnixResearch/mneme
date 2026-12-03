//! Deterministic compiler from parsed `.mneme` / `[mneme]` AST statements into
//! canonical Mneme `RecordDraft` batches, Event-Calculus clipped inertial
//! fluents, and validated `mneme-datalog` rule bundles.

const DEFAULT_ACTOR: &str = "dsl-author";
const DEFAULT_POLICY: &str = "mneme-dsl-ratify/v1";

/// Explicit ratification gate controlling whether `assert` / `ratify` statements
/// may emit `Accepted` promotion decisions (`#71` non-promotion).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
// Every ratification mode specifies how eligible source evidence is treated.
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub enum RatificationMode {
    /// Strict non-promotion: `propose` and `assert` emit `Proposed`; only
    /// explicit `ratify <label>` statements emit `Accepted` promotion decisions.
    ExplicitRatifyOnly,
    /// Explicit operator `--accept` gate: promotes `assert` statements and
    /// `ratify` targets with attributed `Acceptance` decisions.
    AcceptAllAsserts,
}

impl RatificationMode {
    /// Kernel authority for an explicitly `accepted` event declaration.
    ///
    /// Both gates accept explicitly `accepted` events; they differ only in
    /// whether `assert` statements auto-promote. The exhaustive match is the
    /// deliberate review point for a new ratification policy.
    const fn accepted_event_authority(self) -> mneme_kernel::argumentation::Authority {
        match self {
            Self::ExplicitRatifyOnly | Self::AcceptAllAsserts => {
                mneme_kernel::argumentation::Authority::Accepted
            }
        }
    }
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
    pub weights: std::collections::BTreeMap<String, u64>,
    pub loc: super::parser::SourceLoc,
}

/// Compiled canonical Mneme operations and metadata for one DSL program.
#[derive(Clone, Debug)]
pub struct CompiledProgram {
    pub scope: mneme_core::ScopeId,
    pub batch: mneme_memory::Batch,
    pub overlay_envelopes: Vec<mneme_core::RecordEnvelope>,
    pub overlay_revision_sequences:
        std::collections::BTreeMap<mneme_core::WorkspaceRevisionId, u64>,
    pub label_map: std::collections::BTreeMap<String, mneme_core::RecordId>,
    pub record_locs: std::collections::BTreeMap<mneme_core::RecordId, super::parser::SourceLoc>,
    pub rule_bundle: Option<mneme_datalog::RuleBundle>,
    pub extractions: Vec<ExtractRequest>,
    pub inertial_fluents: Vec<mneme_memory::InertialFluent>,
    pub diagnostics: Vec<super::parser::Diagnostic>,
}

/// Canonical key within a deterministic identity domain.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DomainKey<'a>(pub &'a str);

/// Deterministically derive a `RecordId` from a domain tag and canonical key.
pub fn deterministic_record_id(tag: &str, key: DomainKey<'_>) -> mneme_core::RecordId {
    let key = key.0;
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
pub fn deterministic_revision_id(tag: &str, key: DomainKey<'_>) -> mneme_core::RevisionId {
    let key = key.0;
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

fn entity_payload(subject_name: &str) -> mneme_core::Payload {
    mneme_core::Payload::new([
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
    ])
}

fn entity_draft(
    scope: &mneme_core::ScopeId,
    subject_name: &str,
) -> (mneme_core::RecordId, mneme_store::RecordDraft) {
    let key = format!("{scope}:{subject_name}");
    let record_id = deterministic_record_id("dsl-entity", DomainKey(&key));
    let revision_id = deterministic_revision_id("dsl-entity", DomainKey(&key));
    let draft = mneme_store::RecordDraft {
        schema_version: 1,
        kind: mneme_core::RecordKind::Entity,
        record_id,
        revision_id,
        predecessor: None,
        scope: scope.clone(),
        payload: entity_payload(subject_name),
    };
    (record_id, draft)
}

fn resolve_subject_id(
    scope: &mneme_core::ScopeId,
    subject_name: &str,
    entities: &mut std::collections::BTreeMap<
        String,
        (mneme_core::RecordId, mneme_store::RecordDraft),
    >,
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
    label_map: &std::collections::BTreeMap<String, mneme_core::RecordId>,
) -> Option<mneme_core::RecordId> {
    if let Some(id) = label_map.get(target) {
        return Some(*id);
    }
    mneme_core::RecordId::from_hex(target).ok()
}

/// Borrowing compile context shared by every phase.
#[derive(Clone, Copy)]
struct CompileContext<'a> {
    actor: &'a str,
    options: &'a CompileOptions,
}

/// Parsed `extract` directive borrowed until the final program is assembled.
struct ExtractInput<'a> {
    target: &'a mneme_datalog::TermExpr,
    stratum: mneme_datalog::EpistemicStatus,
    weights: &'a std::collections::BTreeMap<String, u64>,
    loc: &'a super::parser::SourceLoc,
}

/// Mutable compile accumulator borrowing locations out of the parsed statements.
struct CompileState<'a> {
    scope: mneme_core::ScopeId,
    source_id: mneme_core::RecordId,
    source_rev: mneme_core::RevisionId,
    entities: std::collections::BTreeMap<String, (mneme_core::RecordId, mneme_store::RecordDraft)>,
    records: Vec<mneme_store::RecordDraft>,
    envelopes: std::collections::BTreeMap<mneme_core::RecordId, mneme_core::RecordEnvelope>,
    label_map: std::collections::BTreeMap<String, mneme_core::RecordId>,
    record_locs: std::collections::BTreeMap<mneme_core::RecordId, super::parser::SourceLoc>,
    functional_preds: std::collections::BTreeSet<String>,
    inertial_preds: std::collections::BTreeSet<String>,
    fluent_events: Vec<mneme_memory::FluentEvent>,
    fluent_event_locs: Vec<&'a super::parser::SourceLoc>,
    rules: Vec<(&'a mneme_datalog::Rule, &'a super::parser::SourceLoc)>,
    extractions: Vec<ExtractInput<'a>>,
    diagnostics: Vec<super::parser::Diagnostic>,
    recorded_seq: u64,
}

impl<'a> CompileState<'a> {
    fn new(
        scope: &mneme_core::ScopeId,
        source_id: mneme_core::RecordId,
        source_rev: mneme_core::RevisionId,
        base_sequence: u64,
    ) -> Self {
        Self {
            scope: scope.clone(),
            source_id,
            source_rev,
            entities: std::collections::BTreeMap::new(),
            records: Vec::new(),
            envelopes: std::collections::BTreeMap::new(),
            label_map: std::collections::BTreeMap::new(),
            record_locs: std::collections::BTreeMap::new(),
            functional_preds: std::collections::BTreeSet::new(),
            inertial_preds: std::collections::BTreeSet::new(),
            fluent_events: Vec::new(),
            fluent_event_locs: Vec::new(),
            rules: Vec::new(),
            extractions: Vec::new(),
            diagnostics: Vec::new(),
            recorded_seq: base_sequence.saturating_add(1),
        }
    }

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
    let (scope, mut state, source_blobs) = start_compilation(statements, options);
    debug_assert_eq!(state.scope, scope);
    let ctx = CompileContext {
        actor: effective_actor(options),
        options,
    };
    compile_declarations(&mut state, statements, ctx);
    let inertial_fluents = compile_inertial_fluents(&mut state, ctx);
    compile_decisions(&mut state, statements, ctx);
    let rule_bundle = compile_and_validate_rules(&mut state);
    debug_assert_eq!(state.fluent_events.len(), state.fluent_event_locs.len());

    finalize_program(
        state,
        &scope,
        options,
        compile_final_inputs(
            ctx.actor,
            options,
            source_blobs,
            inertial_fluents,
            rule_bundle,
        ),
    )
}

fn compile_final_inputs<'a>(
    actor: &'a str,
    options: &'a CompileOptions,
    source_blobs: Vec<mneme_store::SourceBlobDraft>,
    inertial_fluents: Vec<mneme_memory::InertialFluent>,
    rule_bundle: Option<mneme_datalog::RuleBundle>,
) -> FinalizeInputs<'a> {
    FinalizeInputs {
        actor,
        source_bytes: effective_source_bytes(options),
        source_blobs,
        inertial_fluents,
        rule_bundle,
    }
}

fn start_compilation<'a>(
    statements: &'a [super::parser::Statement],
    options: &CompileOptions,
) -> (
    mneme_core::ScopeId,
    CompileState<'a>,
    Vec<mneme_store::SourceBlobDraft>,
) {
    let scope = resolve_declared_scope(statements, &options.default_scope);
    let source_key = format!("{}:{}", scope, options.file);
    let source_id = deterministic_record_id("dsl-source", DomainKey(&source_key));
    let source_rev = deterministic_revision_id("dsl-source", DomainKey(&source_key));
    let mut state = CompileState::new(&scope, source_id, source_rev, options.base_sequence);
    let source_blobs = compile_source(&mut state, options, effective_source_bytes(options));
    (scope, state, source_blobs)
}

fn effective_source_bytes(options: &CompileOptions) -> &[u8] {
    if options.source_bytes.is_empty() {
        &b"# empty mneme dsl\n"[..]
    } else {
        &options.source_bytes
    }
}

fn effective_actor(options: &CompileOptions) -> &str {
    if options.actor.trim().is_empty() {
        DEFAULT_ACTOR
    } else {
        options.actor.as_str()
    }
}

fn compile_source(
    state: &mut CompileState<'_>,
    options: &CompileOptions,
    source_bytes: &[u8],
) -> Vec<mneme_store::SourceBlobDraft> {
    let path_hint = source_path_hint(&options.file);
    let Ok((src_draft, blob)) = mneme_memory::build_source(
        state.source_id,
        state.source_rev,
        &state.scope,
        mneme_memory::SourceOptions {
            bytes: source_bytes,
            media_type: "text/plain",
            entity: None,
            path_hint,
        },
    ) else {
        return Vec::new();
    };
    state.push_draft(src_draft, None);
    vec![blob]
}

fn source_path_hint(file: &str) -> Option<&str> {
    std::path::Path::new(file)
        .file_name()
        .and_then(std::ffi::OsStr::to_str)
        .filter(|name| !name.is_empty())
}

/// Pass 1: declarations, claims, events, rules, and extract directives.
fn compile_declarations<'a>(
    state: &mut CompileState<'a>,
    statements: &'a [super::parser::Statement],
    ctx: CompileContext<'_>,
) {
    for (idx, stmt) in statements.iter().enumerate() {
        // A new statement variant must choose its pass explicitly; silently
        // ignoring it here would drop the statement from every pass.
        match stmt {
            super::parser::Statement::Scope { .. }
            | super::parser::Statement::Ratify { .. }
            | super::parser::Statement::Defeat { .. } => {}
            super::parser::Statement::DeclareTrait {
                predicate,
                kind,
                loc,
            } => compile_declare_trait(state, predicate, *kind, loc, ctx),
            super::parser::Statement::Claim { .. } => {
                compile_claim_statement(state, idx, stmt, ctx);
            }
            super::parser::Statement::Event { .. } => {
                compile_event_statement(state, stmt, ctx);
            }
            super::parser::Statement::Rule { rule, loc, .. } => {
                state.rules.push((rule, loc));
            }
            super::parser::Statement::Extract {
                target,
                stratum,
                weights,
                loc,
            } => state.extractions.push(ExtractInput {
                target,
                stratum: *stratum,
                weights,
                loc,
            }),
        }
    }
}

fn compile_claim_statement(
    state: &mut CompileState<'_>,
    idx: usize,
    statement: &super::parser::Statement,
    ctx: CompileContext<'_>,
) {
    if let super::parser::Statement::Claim {
        verb,
        label,
        subject,
        predicate,
        value,
        valid_time,
        source,
        loc,
    } = statement
    {
        compile_claim(
            state,
            ClaimCompileInputs {
                idx,
                verb: *verb,
                label: label.as_deref(),
                subject: subject.as_str(),
                predicate: predicate.as_str(),
                value,
                valid_time: *valid_time,
                source: source.as_deref(),
                loc,
                ctx,
            },
        );
    }
}

fn compile_event_statement<'a>(
    state: &mut CompileState<'a>,
    statement: &'a super::parser::Statement,
    ctx: CompileContext<'_>,
) {
    if let super::parser::Statement::Event {
        id,
        at,
        authority,
        actions,
        loc,
    } = statement
    {
        compile_event_collect(
            state,
            EventCompileInputs {
                id: id.as_str(),
                at: *at,
                authority: *authority,
                actions: actions.as_slice(),
                loc,
                ratification: ctx.options.ratification,
            },
        );
    }
}

/// Clip inertial fluents over half-open `[start, end)` respecting #71 non-promotion.
fn compile_inertial_fluents(
    state: &mut CompileState<'_>,
    ctx: CompileContext<'_>,
) -> Vec<mneme_memory::InertialFluent> {
    let event_locs: std::collections::BTreeMap<mneme_core::RecordId, &super::parser::SourceLoc> =
        state
            .fluent_events
            .iter()
            .zip(state.fluent_event_locs.iter())
            .map(|(event, loc)| (event.event_id, *loc))
            .collect();
    let inertial_fluents =
        mneme_memory::clip_inertial_fluents(&state.fluent_events, &state.functional_preds);
    for fluent in &inertial_fluents {
        let loc = event_locs.get(&fluent.initiated_by).copied();
        compile_clipped_fluent(state, fluent, loc, ctx);
    }
    inertial_fluents
}

/// Pass 2: explicit `ratify` and `defeat` edges (targets now exist in label_map).
fn compile_decisions(
    state: &mut CompileState<'_>,
    statements: &[super::parser::Statement],
    ctx: CompileContext<'_>,
) {
    for (idx, stmt) in statements.iter().enumerate() {
        // A new statement variant must choose its pass explicitly; silently
        // ignoring it here would drop the statement from every pass.
        match stmt {
            super::parser::Statement::Ratify {
                target,
                actor: ratify_actor,
                rationale,
                loc,
            } => compile_ratify(
                state,
                RatifyCompileInputs {
                    idx,
                    target: target.as_str(),
                    actor: ratify_actor.as_deref().unwrap_or(ctx.actor),
                    rationale: rationale
                        .as_deref()
                        .unwrap_or("explicit DSL ratification statement"),
                    loc,
                    options: ctx.options,
                },
            ),
            super::parser::Statement::Defeat {
                label,
                target,
                reason,
                loc,
            } => compile_defeat(
                state,
                DefeatCompileInputs {
                    idx,
                    label: label.as_deref(),
                    target: target.as_str(),
                    reason: reason.as_str(),
                    loc,
                },
            ),
            super::parser::Statement::Scope { .. }
            | super::parser::Statement::DeclareTrait { .. }
            | super::parser::Statement::Claim { .. }
            | super::parser::Statement::Event { .. }
            | super::parser::Statement::Rule { .. }
            | super::parser::Statement::Extract { .. } => {}
        }
    }
}

struct FinalizeInputs<'a> {
    actor: &'a str,
    source_bytes: &'a [u8],
    source_blobs: Vec<mneme_store::SourceBlobDraft>,
    inertial_fluents: Vec<mneme_memory::InertialFluent>,
    rule_bundle: Option<mneme_datalog::RuleBundle>,
}

fn finalize_program(
    state: CompileState<'_>,
    scope: &mneme_core::ScopeId,
    options: &CompileOptions,
    inputs: FinalizeInputs<'_>,
) -> CompiledProgram {
    let CompileState {
        entities,
        records,
        mut envelopes,
        label_map,
        record_locs,
        extractions,
        diagnostics,
        recorded_seq,
        ..
    } = state;

    debug_assert!(envelopes.len() <= records.len());
    debug_assert!(
        record_locs
            .keys()
            .all(|record_id| envelopes.contains_key(record_id))
    );
    let ordered_records = assemble_ordered_records(entities, &mut envelopes, records, recorded_seq);
    let batch = assemble_batch(
        scope,
        inputs.actor,
        inputs.source_bytes,
        ordered_records,
        inputs.source_blobs,
    );

    CompiledProgram {
        scope: scope.clone(),
        batch,
        overlay_envelopes: envelopes.into_values().collect(),
        overlay_revision_sequences: std::collections::BTreeMap::from([(
            options.base_revision,
            options.base_sequence,
        )]),
        label_map,
        record_locs,
        rule_bundle: inputs.rule_bundle,
        extractions: finalized_extractions(extractions),
        inertial_fluents: inputs.inertial_fluents,
        diagnostics,
    }
}

fn assemble_ordered_records(
    entities: std::collections::BTreeMap<String, (mneme_core::RecordId, mneme_store::RecordDraft)>,
    envelopes: &mut std::collections::BTreeMap<mneme_core::RecordId, mneme_core::RecordEnvelope>,
    records: Vec<mneme_store::RecordDraft>,
    recorded_seq: u64,
) -> Vec<mneme_store::RecordDraft> {
    let mut ordered_records = Vec::with_capacity(entities.len().saturating_add(records.len()));
    prepend_entity_records(entities, envelopes, &mut ordered_records, recorded_seq);
    ordered_records.extend(records);
    ordered_records
}

fn assemble_batch(
    scope: &mneme_core::ScopeId,
    actor: &str,
    source_bytes: &[u8],
    records: Vec<mneme_store::RecordDraft>,
    source_blobs: Vec<mneme_store::SourceBlobDraft>,
) -> mneme_memory::Batch {
    let idempotency_key = format!(
        "dsl-compile-{}",
        mneme_core::ContentDigest::of_source_bytes(source_bytes).to_hex()
    );
    mneme_memory::Batch {
        actor: actor.to_owned(),
        scope: scope.clone(),
        idempotency_key,
        records,
        source_blobs,
        publications: Vec::new(),
    }
}

fn finalized_extractions(inputs: Vec<ExtractInput<'_>>) -> Vec<ExtractRequest> {
    inputs
        .into_iter()
        .map(|input| ExtractRequest {
            target: input.target.clone(),
            stratum: input.stratum,
            weights: input.weights.clone(),
            loc: input.loc.clone(),
        })
        .collect()
}

/// Prepend synthesized subject entities before assertions in batch order.
fn prepend_entity_records(
    entities: std::collections::BTreeMap<String, (mneme_core::RecordId, mneme_store::RecordDraft)>,
    envelopes: &mut std::collections::BTreeMap<mneme_core::RecordId, mneme_core::RecordEnvelope>,
    ordered_records: &mut Vec<mneme_store::RecordDraft>,
    recorded_seq: u64,
) {
    for (_, (_, draft)) in entities {
        let envelope = draft.clone().into_envelope(mneme_core::RecordedTime::new(
            mneme_core::Timestamp::from_nanos(0),
            recorded_seq,
        ));
        envelopes.insert(draft.record_id, envelope);
        ordered_records.push(draft);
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

struct TraitRecordIds {
    assertion_id: mneme_core::RecordId,
    assertion_rev: mneme_core::RevisionId,
    evidence_id: mneme_core::RecordId,
    evidence_rev: mneme_core::RevisionId,
    promotion_key: String,
}

struct TraitDeclaration<'a> {
    predicate: &'a str,
    kind: mneme_memory::PredicateTrait,
    subject: mneme_core::RecordId,
    actor: &'a str,
    ids: TraitRecordIds,
}

fn declare_trait_predicate(
    state: &mut CompileState<'_>,
    predicate: &str,
    kind: mneme_memory::PredicateTrait,
) {
    match kind {
        mneme_memory::PredicateTrait::Functional => {
            state.functional_preds.insert(predicate.to_owned());
        }
        mneme_memory::PredicateTrait::Inertial => {
            state.inertial_preds.insert(predicate.to_owned());
        }
    }
}

fn trait_record_ids(
    state: &CompileState<'_>,
    predicate: &str,
    kind: mneme_memory::PredicateTrait,
) -> TraitRecordIds {
    let key = format!("{}:{}:{}", state.scope, predicate, kind.name());
    TraitRecordIds {
        assertion_id: deterministic_record_id("dsl-trait", DomainKey(&key)),
        assertion_rev: deterministic_revision_id("dsl-trait", DomainKey(&key)),
        evidence_id: deterministic_record_id("dsl-trait-ev", DomainKey(&key)),
        evidence_rev: deterministic_revision_id("dsl-trait-ev", DomainKey(&key)),
        promotion_key: format!("schema-{key}"),
    }
}

fn trait_evidence_draft(
    state: &CompileState<'_>,
    declaration: &TraitDeclaration<'_>,
) -> mneme_store::RecordDraft {
    mneme_memory::build_evidence(
        declaration.ids.evidence_id,
        declaration.ids.evidence_rev,
        &state.scope,
        mneme_memory::EvidenceOptions {
            assertion: declaration.ids.assertion_id,
            source: state.source_id,
            source_revision: state.source_rev,
            span: None,
            anchor: Some(&format!(
                "declare-{}-{}",
                declaration.kind.name(),
                declaration.predicate
            )),
            relation: mneme_memory::SupportRelation::Supports,
            origin: mneme_core::Origin::AuthoredStatement,
            ancestry: &[],
        },
    )
}

fn trait_assertion_draft(
    state: &CompileState<'_>,
    declaration: &TraitDeclaration<'_>,
) -> mneme_store::RecordDraft {
    mneme_memory::build_predicate_trait(
        declaration.ids.assertion_id,
        declaration.ids.assertion_rev,
        &state.scope,
        mneme_memory::PredicateTraitOptions {
            subject: declaration.subject,
            predicate: declaration.predicate,
            kind: declaration.kind,
            asserted_by: declaration.actor,
            valid_time: mneme_core::ValidTime::always(),
            evidence: &[mneme_core::Reference::local(
                declaration.ids.evidence_id,
                mneme_core::RecordKind::Evidence,
            )],
        },
    )
}

fn promote_trait_declaration(
    state: &mut CompileState<'_>,
    declaration: &TraitDeclaration<'_>,
    loc: &super::parser::SourceLoc,
    ctx: CompileContext<'_>,
) {
    // Schema declarations in a `.mneme` file are backed by a schema acceptance
    // decision so `--layer certain` enforces declared functional/inertial rules.
    promote_in_state(
        state,
        PromotionInputs {
            assertion_id: declaration.ids.assertion_id,
            key: &declaration.ids.promotion_key,
            actor: ctx.actor,
            rationale: "declarative schema trait declaration",
            loc,
            options: ctx.options,
        },
    );
}

fn compile_declare_trait(
    state: &mut CompileState<'_>,
    predicate: &str,
    kind: mneme_memory::PredicateTrait,
    loc: &super::parser::SourceLoc,
    ctx: CompileContext<'_>,
) {
    declare_trait_predicate(state, predicate, kind);
    let declaration = TraitDeclaration {
        predicate,
        kind,
        subject: resolve_subject_id(&state.scope, "mneme:schema", &mut state.entities),
        actor: ctx.actor,
        ids: trait_record_ids(state, predicate, kind),
    };
    let evidence = trait_evidence_draft(state, &declaration);
    let assertion = trait_assertion_draft(state, &declaration);
    state.push_draft(evidence, Some(loc));
    state.push_draft(assertion, Some(loc));
    promote_trait_declaration(state, &declaration, loc, ctx);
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
    ctx: CompileContext<'a>,
}

fn claim_key(scope: &mneme_core::ScopeId, inputs: &ClaimCompileInputs<'_>) -> String {
    match inputs.label {
        Some(label) => format!("{scope}:label:{label}"),
        None => format!(
            "{scope}:claim:{}:{}:{}",
            inputs.idx, inputs.subject, inputs.predicate
        ),
    }
}

fn claim_anchor<'a, 'b: 'a>(inputs: &'a ClaimCompileInputs<'b>) -> std::borrow::Cow<'a, str> {
    match inputs.source {
        Some(source) => std::borrow::Cow::Borrowed(source),
        None => std::borrow::Cow::Owned(format!("{}:{}", inputs.loc.file, inputs.loc.line)),
    }
}

struct ClaimRecordIds {
    assertion_id: mneme_core::RecordId,
    assertion_rev: mneme_core::RevisionId,
    evidence_id: mneme_core::RecordId,
    evidence_rev: mneme_core::RevisionId,
}

fn claim_record_ids(key: &str) -> ClaimRecordIds {
    ClaimRecordIds {
        assertion_id: deterministic_record_id("dsl-claim", DomainKey(key)),
        assertion_rev: deterministic_revision_id("dsl-claim", DomainKey(key)),
        evidence_id: deterministic_record_id("dsl-claim-ev", DomainKey(key)),
        evidence_rev: deterministic_revision_id("dsl-claim-ev", DomainKey(key)),
    }
}

fn claim_evidence_draft(
    state: &CompileState<'_>,
    ids: &ClaimRecordIds,
    anchor: &str,
) -> mneme_store::RecordDraft {
    mneme_memory::build_evidence(
        ids.evidence_id,
        ids.evidence_rev,
        &state.scope,
        mneme_memory::EvidenceOptions {
            assertion: ids.assertion_id,
            source: state.source_id,
            source_revision: state.source_rev,
            span: None,
            anchor: Some(anchor),
            relation: mneme_memory::SupportRelation::Supports,
            origin: mneme_core::Origin::AuthoredStatement,
            ancestry: &[],
        },
    )
}

fn claim_assertion_draft(
    state: &CompileState<'_>,
    inputs: &ClaimCompileInputs<'_>,
    subject: mneme_core::RecordId,
    ids: &ClaimRecordIds,
) -> mneme_store::RecordDraft {
    mneme_memory::build_proposed_assertion(
        ids.assertion_id,
        ids.assertion_rev,
        &state.scope,
        mneme_memory::ProposedAssertionOptions {
            subject,
            predicate: inputs.predicate,
            value: inputs.value.clone(),
            stance: mneme_memory::Stance::Affirm,
            origin: mneme_core::Origin::AuthoredStatement,
            asserted_by: inputs.ctx.actor,
            valid_time: inputs.valid_time,
            evidence: &[mneme_core::Reference::local(
                ids.evidence_id,
                mneme_core::RecordKind::Evidence,
            )],
            extraction: None,
            superseded_by: None,
        },
    )
}

fn compile_claim(state: &mut CompileState<'_>, inputs: ClaimCompileInputs<'_>) {
    let subject = resolve_subject_id(&state.scope, inputs.subject, &mut state.entities);
    let key = claim_key(&state.scope, &inputs);
    let ids = claim_record_ids(&key);
    let anchor = claim_anchor(&inputs);
    let evidence = claim_evidence_draft(state, &ids, anchor.as_ref());
    let assertion = claim_assertion_draft(state, &inputs, subject, &ids);
    state.push_draft(evidence, Some(inputs.loc));
    state.push_draft(assertion, Some(inputs.loc));
    if let Some(label) = inputs.label {
        state.label_map.insert(label.to_owned(), ids.assertion_id);
    }
    maybe_accept_claim(state, &inputs, ids.assertion_id, &key);
}

fn claim_auto_accepts(inputs: &ClaimCompileInputs<'_>) -> bool {
    matches!(inputs.verb, super::parser::ClaimVerb::Assert)
        && matches!(
            inputs.ctx.options.ratification,
            RatificationMode::AcceptAllAsserts
        )
}

fn maybe_accept_claim(
    state: &mut CompileState<'_>,
    inputs: &ClaimCompileInputs<'_>,
    assertion_id: mneme_core::RecordId,
    key: &str,
) {
    // Strict #71 non-promotion: `assert` compiles to `Proposed` by default;
    // only an explicit `--accept` gate or `ratify` statement promotes it.
    if !claim_auto_accepts(inputs) {
        return;
    }
    let promotion_key = format!("accept-{key}");
    promote_in_state(
        state,
        PromotionInputs {
            assertion_id,
            key: &promotion_key,
            actor: inputs.ctx.actor,
            rationale: "explicit --accept ratification gate",
            loc: inputs.loc,
            options: inputs.ctx.options,
        },
    );
}

struct EventCompileInputs<'a> {
    id: &'a str,
    at: mneme_core::Timestamp,
    authority: super::parser::EventAuthority,
    actions: &'a [super::parser::EventAction],
    loc: &'a super::parser::SourceLoc,
    ratification: RatificationMode,
}

fn resolve_event_authority(
    authority: super::parser::EventAuthority,
    ratification: RatificationMode,
) -> mneme_kernel::argumentation::Authority {
    // Map every declared authority explicitly; a new authority must not
    // silently inherit acceptance.
    match authority {
        super::parser::EventAuthority::Proposed => mneme_kernel::argumentation::Authority::Proposed,
        super::parser::EventAuthority::Accepted => ratification.accepted_event_authority(),
    }
}

fn compile_event_collect<'a>(state: &mut CompileState<'a>, inputs: EventCompileInputs<'a>) {
    let authority = resolve_event_authority(inputs.authority, inputs.ratification);
    let first_fluent = state.fluent_events.len();
    for (action_idx, action) in inputs.actions.iter().enumerate() {
        collect_event_action(state, &inputs, action_idx, action, authority);
    }
    if let Some(event_id) = state
        .fluent_events
        .get(first_fluent)
        .map(|event| event.event_id)
    {
        state.label_map.insert(inputs.id.to_owned(), event_id);
    }
}

fn collect_event_action<'a>(
    state: &mut CompileState<'a>,
    inputs: &EventCompileInputs<'a>,
    action_idx: usize,
    action: &'a super::parser::EventAction,
    authority: mneme_kernel::argumentation::Authority,
) -> mneme_core::RecordId {
    let subject_id = resolve_subject_id(&state.scope, &action.subject, &mut state.entities);
    let key = format!("{}:event:{}:{}", state.scope, inputs.id, action_idx);
    let event_id = deterministic_record_id("dsl-event", DomainKey(&key));
    state
        .label_map
        .insert(format!("{}#{action_idx}", inputs.id), event_id);
    state.fluent_events.push(mneme_memory::FluentEvent {
        event_id,
        subject: subject_id,
        predicate: action.predicate.clone(),
        value: action.value.clone(),
        kind: action.kind,
        at: inputs.at,
        authority,
    });
    state.fluent_event_locs.push(inputs.loc);
    event_id
}

fn fluent_valid_time(fluent: &mneme_memory::InertialFluent) -> mneme_core::ValidTime {
    let start = i64::try_from(fluent.period.start)
        .ok()
        .map(mneme_core::Timestamp::from_nanos);
    let end = if fluent.period.stop == mneme_kernel::temporal::POS_INF {
        None
    } else {
        i64::try_from(fluent.period.stop)
            .ok()
            .map(mneme_core::Timestamp::from_nanos)
    };
    mneme_core::ValidTime::Bounded { start, end }
}

struct FluentRecordIds {
    assertion_rev: mneme_core::RevisionId,
    evidence_id: mneme_core::RecordId,
    evidence_rev: mneme_core::RevisionId,
}

struct FluentAssertion<'a> {
    assertion_id: mneme_core::RecordId,
    fluent: &'a mneme_memory::InertialFluent,
    valid_time: mneme_core::ValidTime,
    actor: &'a str,
}

fn fluent_record_ids(key: &str) -> FluentRecordIds {
    FluentRecordIds {
        assertion_rev: deterministic_revision_id("dsl-fluent", DomainKey(key)),
        evidence_id: deterministic_record_id("dsl-fluent-ev", DomainKey(key)),
        evidence_rev: deterministic_revision_id("dsl-fluent-ev", DomainKey(key)),
    }
}

fn fluent_evidence_draft(
    state: &CompileState<'_>,
    ids: &FluentRecordIds,
    assertion_id: mneme_core::RecordId,
    fluent: &mneme_memory::InertialFluent,
) -> mneme_store::RecordDraft {
    mneme_memory::build_evidence(
        ids.evidence_id,
        ids.evidence_rev,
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
    )
}

fn fluent_assertion_draft(
    state: &CompileState<'_>,
    ids: &FluentRecordIds,
    assertion: &FluentAssertion<'_>,
) -> mneme_store::RecordDraft {
    mneme_memory::build_proposed_assertion(
        assertion.assertion_id,
        ids.assertion_rev,
        &state.scope,
        mneme_memory::ProposedAssertionOptions {
            subject: assertion.fluent.subject,
            predicate: &assertion.fluent.predicate,
            value: assertion.fluent.value.clone(),
            stance: mneme_memory::Stance::Affirm,
            origin: mneme_core::Origin::AuthoredStatement,
            asserted_by: assertion.actor,
            valid_time: assertion.valid_time,
            evidence: &[mneme_core::Reference::local(
                ids.evidence_id,
                mneme_core::RecordKind::Evidence,
            )],
            extraction: None,
            superseded_by: None,
        },
    )
}

fn compile_clipped_fluent(
    state: &mut CompileState<'_>,
    fluent: &mneme_memory::InertialFluent,
    loc: Option<&super::parser::SourceLoc>,
    ctx: CompileContext<'_>,
) {
    let key = format!("{}:fluent:{}", state.scope, fluent.initiated_by.to_hex());
    let ids = fluent_record_ids(&key);
    let assertion = fluent_assertion(fluent, ctx.actor);
    let evidence = fluent_evidence_draft(state, &ids, assertion.assertion_id, fluent);
    let assertion_draft = fluent_assertion_draft(state, &ids, &assertion);
    state.push_draft(evidence, loc);
    state.push_draft(assertion_draft, loc);
    let promotion = FluentPromotion {
        assertion_id: assertion.assertion_id,
        key: &key,
        loc,
        ctx,
    };
    promote_accepted_fluent(state, fluent, promotion);
}

fn fluent_assertion<'a>(
    fluent: &'a mneme_memory::InertialFluent,
    actor: &'a str,
) -> FluentAssertion<'a> {
    FluentAssertion {
        assertion_id: fluent.initiated_by,
        fluent,
        valid_time: fluent_valid_time(fluent),
        actor,
    }
}

struct FluentPromotion<'a> {
    assertion_id: mneme_core::RecordId,
    key: &'a str,
    loc: Option<&'a super::parser::SourceLoc>,
    ctx: CompileContext<'a>,
}

fn promote_accepted_fluent(
    state: &mut CompileState<'_>,
    fluent: &mneme_memory::InertialFluent,
    promotion: FluentPromotion<'_>,
) {
    if matches!(
        fluent.authority,
        mneme_kernel::argumentation::Authority::Accepted
            | mneme_kernel::argumentation::Authority::ConflictResolution
    ) && let Some(source_loc) = promotion.loc
    {
        let promotion_key = format!("event-accept-{}", promotion.key);
        promote_in_state(
            state,
            PromotionInputs {
                assertion_id: promotion.assertion_id,
                key: &promotion_key,
                actor: promotion.ctx.actor,
                rationale: "explicit accepted inertial event",
                loc: source_loc,
                options: promotion.ctx.options,
            },
        );
    }
}

struct PromotionInputs<'a> {
    assertion_id: mneme_core::RecordId,
    key: &'a str,
    actor: &'a str,
    rationale: &'a str,
    loc: &'a super::parser::SourceLoc,
    options: &'a CompileOptions,
}

fn build_acceptance_decision(
    state: &CompileState<'_>,
    inputs: &PromotionInputs<'_>,
    decision_id: mneme_core::RecordId,
    decision_rev: mneme_core::RevisionId,
) -> mneme_store::RecordDraft {
    mneme_memory::build_decision(
        decision_id,
        decision_rev,
        &state.scope,
        mneme_memory::DecisionOptions {
            kind: mneme_memory::DecisionKind::Acceptance,
            target: inputs.assertion_id,
            actor: inputs.actor,
            policy: DEFAULT_POLICY,
            input_revision: inputs.options.base_revision,
            outcome: "accepted",
            rationale: inputs.rationale,
            evidence: &[],
            related: &[],
        },
    )
}

fn promote_in_state(state: &mut CompileState<'_>, inputs: PromotionInputs<'_>) {
    let Some(current) = state.envelopes.get(&inputs.assertion_id) else {
        return;
    };
    let decision_id = deterministic_record_id("dsl-decision", DomainKey(inputs.key));
    let decision_rev = deterministic_revision_id("dsl-decision", DomainKey(inputs.key));
    let accepted_rev = deterministic_revision_id("dsl-accepted", DomainKey(inputs.key));
    let decision = build_acceptance_decision(state, &inputs, decision_id, decision_rev);
    let revision = mneme_memory::build_assertion_revision(
        current,
        accepted_rev,
        mneme_core::Lifecycle::Accepted,
        mneme_core::Reference::local(decision_id, mneme_core::RecordKind::Decision),
        None,
    );
    state.push_draft(decision, Some(inputs.loc));
    state.push_draft(revision, Some(inputs.loc));
}

struct RatifyCompileInputs<'a> {
    idx: usize,
    target: &'a str,
    actor: &'a str,
    rationale: &'a str,
    loc: &'a super::parser::SourceLoc,
    options: &'a CompileOptions,
}

fn unresolved_ratify_target(inputs: &RatifyCompileInputs<'_>) -> super::parser::Diagnostic {
    super::parser::Diagnostic::syntax(
        inputs.loc,
        "unresolved-ratify-target",
        format!(
            "`ratify` target `{}` does not name a known claim label or record ID",
            inputs.target
        ),
    )
}

fn compile_ratify(state: &mut CompileState<'_>, inputs: RatifyCompileInputs<'_>) {
    let Some(target_id) = resolve_target_id(inputs.target, &state.label_map) else {
        state.diagnostics.push(unresolved_ratify_target(&inputs));
        return;
    };
    let key = format!("{}:ratify:{}:{}", state.scope, inputs.idx, inputs.target);
    promote_in_state(
        state,
        PromotionInputs {
            assertion_id: target_id,
            key: &key,
            actor: inputs.actor,
            rationale: inputs.rationale,
            loc: inputs.loc,
            options: inputs.options,
        },
    );
}

struct DefeatCompileInputs<'a> {
    idx: usize,
    label: Option<&'a str>,
    target: &'a str,
    reason: &'a str,
    loc: &'a super::parser::SourceLoc,
}

fn unresolved_defeat_target(inputs: &DefeatCompileInputs<'_>) -> super::parser::Diagnostic {
    super::parser::Diagnostic::syntax(
        inputs.loc,
        "unresolved-defeat-target",
        format!(
            "`defeat` target `{}` does not name a known claim label or record ID",
            inputs.target
        ),
    )
}

fn defeat_ancestry(state: &CompileState<'_>, reason: &str) -> Vec<mneme_core::Reference> {
    let mut ancestry = Vec::new();
    if let Some(reason_id) = resolve_target_id(reason, &state.label_map) {
        ancestry.push(mneme_core::Reference::local(
            reason_id,
            mneme_core::RecordKind::Assertion,
        ));
    }
    ancestry
}

fn defeat_key(state: &CompileState<'_>, inputs: &DefeatCompileInputs<'_>) -> String {
    match inputs.label {
        Some(label) => format!("{}:defeat-label:{}", state.scope, label),
        None => format!(
            "{}:defeat:{}:{}:{}",
            state.scope, inputs.idx, inputs.target, inputs.reason
        ),
    }
}

struct DefeatRecordIds {
    defeat_id: mneme_core::RecordId,
    defeat_rev: mneme_core::RevisionId,
}

fn defeat_record_ids(key: &str) -> DefeatRecordIds {
    DefeatRecordIds {
        defeat_id: deterministic_record_id("dsl-defeat", DomainKey(key)),
        defeat_rev: deterministic_revision_id("dsl-defeat", DomainKey(key)),
    }
}

fn defeat_draft(
    state: &CompileState<'_>,
    target_id: mneme_core::RecordId,
    ids: &DefeatRecordIds,
    anchor: &str,
    ancestry: &[mneme_core::Reference],
) -> mneme_store::RecordDraft {
    mneme_memory::build_explicit_defeat(
        ids.defeat_id,
        ids.defeat_rev,
        &state.scope,
        mneme_memory::EvidenceOptions {
            assertion: target_id,
            source: state.source_id,
            source_revision: state.source_rev,
            span: None,
            anchor: Some(anchor),
            relation: mneme_memory::SupportRelation::Challenges,
            origin: mneme_core::Origin::AuthoredStatement,
            ancestry,
        },
    )
}

fn compile_defeat(state: &mut CompileState<'_>, inputs: DefeatCompileInputs<'_>) {
    let Some(target_id) = resolve_target_id(inputs.target, &state.label_map) else {
        state.diagnostics.push(unresolved_defeat_target(&inputs));
        return;
    };
    let ancestry = defeat_ancestry(state, inputs.reason);
    let key = defeat_key(state, &inputs);
    let ids = defeat_record_ids(&key);
    let anchor = format!("defeat:{}:because:{}", inputs.target, inputs.reason);
    let draft = defeat_draft(state, target_id, &ids, &anchor, &ancestry);
    state.push_draft(draft, Some(inputs.loc));
    if let Some(label) = inputs.label {
        state.label_map.insert(label.to_owned(), ids.defeat_id);
    }
}

fn collect_rule_predicates<'a>(
    rules: &[(&'a mneme_datalog::Rule, &'a super::parser::SourceLoc)],
) -> (
    std::collections::BTreeSet<&'a str>,
    std::collections::BTreeMap<&'a str, usize>,
) {
    let mut head_preds = std::collections::BTreeSet::new();
    let mut all_atoms = std::collections::BTreeMap::new();
    for &(rule, _) in rules {
        head_preds.insert(rule.head.predicate.as_str());
        collect_atom_arities(rule, &mut all_atoms);
    }
    (head_preds, all_atoms)
}

fn collect_atom_arities<'a>(
    rule: &'a mneme_datalog::Rule,
    all_atoms: &mut std::collections::BTreeMap<&'a str, usize>,
) {
    all_atoms
        .entry(rule.head.predicate.as_str())
        .or_insert(rule.head.terms.len());
    for literal in &rule.body {
        if let mneme_datalog::Literal::Positive(atom) | mneme_datalog::Literal::Negative(atom) =
            literal
        {
            all_atoms
                .entry(atom.predicate.as_str())
                .or_insert(atom.terms.len());
        }
    }
}

fn plan_rule_predicates<'a>(
    rules: &[(&'a mneme_datalog::Rule, &'a super::parser::SourceLoc)],
) -> (
    std::collections::BTreeMap<String, usize>,
    std::collections::BTreeSet<String>,
) {
    let (head_preds, all_atoms) = collect_rule_predicates(rules);
    let complete_predicates = all_atoms
        .keys()
        .map(|predicate| (*predicate).to_owned())
        .collect();
    let base_predicates = all_atoms
        .iter()
        .filter(|(predicate, _)| !head_preds.contains(*predicate))
        .map(|(predicate, arity)| ((*predicate).to_owned(), *arity))
        .collect();
    (base_predicates, complete_predicates)
}

fn fallback_rule_loc(rule_locs: &[&super::parser::SourceLoc]) -> super::parser::SourceLoc {
    rule_locs
        .first()
        .map(|loc| (*loc).clone())
        .unwrap_or(super::parser::SourceLoc {
            file: String::new(),
            line: 1,
            col: 1,
        })
}

fn rule_diagnostic_loc(
    bundle: &mneme_datalog::RuleBundle,
    rule_locs: &[&super::parser::SourceLoc],
    fallback_loc: &super::parser::SourceLoc,
    rule_id: Option<&str>,
) -> super::parser::SourceLoc {
    rule_id
        .and_then(|rule_id| {
            bundle
                .rules
                .iter()
                .position(|rule| rule.id == rule_id)
                .map(|index| (*rule_locs[index]).clone())
        })
        .unwrap_or_else(|| fallback_loc.clone())
}

fn report_rule_diagnostics(
    bundle: &mneme_datalog::RuleBundle,
    rule_locs: &[&super::parser::SourceLoc],
    diagnostics: &mut Vec<super::parser::Diagnostic>,
    rule_diagnostics: Vec<mneme_datalog::RuleDiagnostic>,
) {
    let fallback_loc = fallback_rule_loc(rule_locs);
    diagnostics.reserve(rule_diagnostics.len());
    for diag in rule_diagnostics {
        let loc = rule_diagnostic_loc(bundle, rule_locs, &fallback_loc, diag.rule.as_deref());
        diagnostics.push(super::parser::Diagnostic::syntax(
            &loc,
            diag.code,
            diag.message,
        ));
    }
}

fn build_rule_bundle<'a>(
    rules: Vec<(&'a mneme_datalog::Rule, &'a super::parser::SourceLoc)>,
    base_predicates: std::collections::BTreeMap<String, usize>,
    complete_predicates: std::collections::BTreeSet<String>,
) -> (mneme_datalog::RuleBundle, Vec<&'a super::parser::SourceLoc>) {
    let mut rule_locs = Vec::with_capacity(rules.len());
    let mut bundle_rules = Vec::with_capacity(rules.len());
    for (rule, loc) in rules {
        rule_locs.push(loc);
        bundle_rules.push((*rule).clone());
    }
    let bundle = mneme_datalog::RuleBundle::new(mneme_datalog::RuleBundleOptions {
        id: "mneme-dsl-inline".to_owned(),
        version: "1".to_owned(),
        schema_version: 3,
        base_predicates,
        complete_predicates,
        rules: bundle_rules,
    });
    (bundle, rule_locs)
}

fn compile_and_validate_rules(state: &mut CompileState<'_>) -> Option<mneme_datalog::RuleBundle> {
    if state.rules.is_empty() {
        return None;
    }
    let (base_predicates, complete_predicates) = plan_rule_predicates(&state.rules);
    let (bundle, rule_locs) = build_rule_bundle(
        std::mem::take(&mut state.rules),
        base_predicates,
        complete_predicates,
    );
    validate_rule_bundle(&bundle, &rule_locs, &mut state.diagnostics);
    Some(bundle)
}

fn validate_rule_bundle(
    bundle: &mneme_datalog::RuleBundle,
    rule_locs: &[&super::parser::SourceLoc],
    diagnostics: &mut Vec<super::parser::Diagnostic>,
) {
    if let Err(rule_diagnostics) = bundle.validate() {
        report_rule_diagnostics(bundle, rule_locs, diagnostics, rule_diagnostics);
    }
}
