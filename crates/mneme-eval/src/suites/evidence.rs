//! Behavioral suites for attributed evidence memory.
//!
//! Each case builds a real workspace, records records through the memory
//! coordinator, and inspects the production policy view. Every case declares the
//! scenario it implements and the expectations it must satisfy; the runner
//! compares those fixture-authored expectations with the policy results. No
//! expected value is hard-coded in this module.

const SOURCE_ID: mneme_core::RecordId = mneme_core::RecordId::from_bytes([0x02; 16]);
const SOURCE_REV: mneme_core::RevisionId = mneme_core::RevisionId::from_bytes([0x52; 16]);

/// One declared scenario: the fixture case id it implements, the expectation
/// name the fixture must declare for it, and the runner comparing the two.
struct Scenario {
    id: &'static str,
    expect: &'static str,
    run: fn(&std::path::Path, &crate::cases::Case) -> Result<(), String>,
}

/// Fixture-authored inputs and expectations for an evidence case.
#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Outcome {
    span_bytes: Option<String>,
    changed_token: Option<String>,
    lifecycle: Option<String>,
    belief_count: Option<usize>,
    revision_count: Option<usize>,
    corrected_value: Option<String>,
    prior_value: Option<String>,
    prior_validity: Option<String>,
    corrected_valid_from: Option<String>,
    corrected_valid_until: Option<String>,
    at: Option<String>,
    future_at: Option<String>,
    correction_at: Option<String>,
    after_at: Option<String>,
    extraction_model: Option<String>,
    extraction_prompt: Option<String>,
    origin: Option<String>,
    hypothesis_scope: Option<String>,
    authorized_belief_count: Option<usize>,
    unauthorized_belief_count: Option<usize>,
    eligible_alternatives: Option<usize>,
    derivation_alternatives: Option<usize>,
    conclusion_eligible: Option<bool>,
    roots: Option<usize>,
    independent_supports: Option<usize>,
    shared_ancestry: Option<bool>,
    conflict_groups: Option<usize>,
    conflict_claims: Option<usize>,
    explanation_availability: Option<String>,
    excerpt_absent: Option<bool>,
    second_source: Option<String>,
    bounded: Option<Vec<BoundedRun>>,
    inaccessible_evidence: Option<usize>,
    readable_evidence: Option<usize>,
    cross_scope_source: Option<String>,
}

/// One bounded-explanation policy and the expectations it must produce.
#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct BoundedRun {
    max_explanation_nodes: usize,
    max_excerpt_bytes: usize,
    truncated: bool,
    max_evidence: usize,
    evidence_incomplete: bool,
    independent_supports: usize,
    shared_ancestry: bool,
    excerpt_bytes_max: Option<usize>,
    excerpt_truncated: Option<bool>,
}

/// Which failure a fixture-declared code names.
///
/// The memory layer reports policy refusals as prose, so the suite pins the
/// message fragment each code stands for: a refusal for another reason, or a
/// changed reason, no longer matches.
const POLICY_CODES: &[(&str, &str)] = &[
    ("span-beyond-source", "beyond the retained"),
    (
        "extraction-lineage-required",
        "must retain extraction lineage",
    ),
    ("input-evidence-required", "requires input evidence"),
    ("span-or-anchor-required", "exact span or a stable anchor"),
    (
        "source-outside-readable-scopes",
        "outside the readable scopes",
    ),
    (
        "source-revision-unavailable",
        "source revision is unavailable",
    ),
    (
        "actor-must-commit-batch",
        "must be made by the actor committing the batch",
    ),
    (
        "decision-not-linked",
        "not linked from its target assertion",
    ),
    (
        "lifecycle-not-admissible",
        "not an admissible lifecycle transition",
    ),
    ("missing-reference", "missing or unavailable"),
];

fn scope() -> Result<mneme_core::ScopeId, String> {
    mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "cedar")
        .map_err(|error| error.to_owned())
}

fn rid(byte: u8) -> mneme_core::RecordId {
    mneme_core::RecordId::from_bytes([byte; 16])
}

fn rev(byte: u8) -> mneme_core::RevisionId {
    mneme_core::RevisionId::from_bytes([byte; 16])
}

fn memory_text(error: mneme_memory::EvidenceError) -> String {
    error.to_string()
}

fn outcome(case: &crate::cases::Case) -> Result<Outcome, String> {
    let value = case
        .value
        .as_ref()
        .ok_or_else(|| format!("fixture case {} is missing its scenario", case.id))?;
    serde_json::from_value(value.clone())
        .map_err(|error| format!("fixture case {} has an invalid scenario: {error}", case.id))
}

fn need<T>(value: Option<T>, name: &str, case: &crate::cases::Case) -> Result<T, String> {
    value.ok_or_else(|| format!("fixture case {} is missing {name}", case.id))
}

fn timestamp(text: &str, case: &crate::cases::Case) -> Result<mneme_core::Timestamp, String> {
    mneme_core::Timestamp::parse(text)
        .map_err(|error| format!("fixture case {} names an invalid time: {error}", case.id))
}

/// The validity state a fixture label names.
fn declared_validity(
    label: &str,
    case: &crate::cases::Case,
) -> Result<mneme_core::ValidTime, String> {
    match label {
        "always" => Ok(mneme_core::ValidTime::always()),
        "unknown" => Ok(mneme_core::ValidTime::Unknown),
        other => Err(format!(
            "fixture case {} names an unsupported validity state {other:?}",
            case.id
        )),
    }
}

/// The code a policy refusal reports, resolved through the declared catalogue.
fn policy_code(message: &str) -> Option<&'static str> {
    POLICY_CODES
        .iter()
        .find(|(_, fragment)| message.contains(fragment))
        .map(|(code, _)| *code)
}

/// Compare a refusal with the case's declared error code.
fn rejects_with(
    case: &crate::cases::Case,
    error: &mneme_memory::EvidenceError,
) -> Result<(), String> {
    let expected = case.error_code.as_deref().ok_or_else(|| {
        format!(
            "fixture case {} declares no errorCode for a refusal",
            case.id
        )
    })?;
    let observed = match error {
        mneme_memory::EvidenceError::Policy(message) => policy_code(message).unwrap_or("policy"),
        mneme_memory::EvidenceError::Store(failure) => store_code(failure),
        mneme_memory::EvidenceError::InvalidRecord { .. } => "invalid-record",
        mneme_memory::EvidenceError::Missing { .. } => "missing",
        mneme_memory::EvidenceError::Validation(_) => "validation",
        mneme_memory::EvidenceError::Invalid(_) => "invalid",
        mneme_memory::EvidenceError::Truncated => "truncated",
    };
    if observed == expected {
        return Ok(());
    }
    Err(format!(
        "fixture expects {expected}, production refused with {error} ({observed})"
    ))
}

fn store_code(error: &mneme_store::Failure) -> &'static str {
    match error {
        mneme_store::Failure::StaleBase { .. } => "stale-base",
        mneme_store::Failure::IdempotencyConflict { .. } => "idempotency-conflict",
        mneme_store::Failure::Validation(_) => "validation",
        mneme_store::Failure::InvalidCommand(_) => "invalid-command",
        mneme_store::Failure::ScopeMismatch { .. } => "scope-mismatch",
        mneme_store::Failure::MissingSource { .. } => "missing-source",
        mneme_store::Failure::Integrity { .. } => "integrity",
        mneme_store::Failure::BarrierAdvanced { .. } => "barrier-advanced",
        mneme_store::Failure::RetentionSuppressed { .. } => "retention-suppressed",
        _ => "store-error",
    }
}

fn beliefs(
    workspace: &mut mneme_store::Workspace,
    access: mneme_memory::Access,
    view_spec: &mneme_memory::BeliefView,
) -> Result<Vec<mneme_memory::AssertionView>, String> {
    mneme_memory::Engine::new(workspace, access)
        .beliefs(view_spec)
        .map_err(memory_text)
}

fn policy(max_explanation_nodes: usize, max_excerpt_bytes: usize) -> mneme_memory::Policy {
    mneme_memory::Policy {
        max_explanation_nodes,
        max_excerpt_bytes,
    }
}

/// A belief selection over one scope at one instant.
fn belief_view(
    scope: &mneme_core::ScopeId,
    at: mneme_core::Timestamp,
    include_hypothetical: bool,
) -> mneme_memory::BeliefView {
    mneme_memory::BeliefView {
        scope: scope.clone(),
        at,
        include_hypothetical,
        include_disputed: false,
    }
}

struct Harness {
    temp: tempfile::TempDir,
    workspace: mneme_store::Workspace,
}

struct ProposalOptions<'a> {
    key: &'a str,
    evidence_byte: u8,
    assertion_byte: u8,
    predicate: &'a str,
    value: &'a str,
    valid_time: mneme_core::ValidTime,
    span: Option<mneme_core::SourceSpan>,
    extraction: Option<(&'a str, &'a str)>,
}

struct DecisionOptions<'a> {
    key: &'a str,
    assertion: mneme_core::RecordId,
    lifecycle: mneme_core::Lifecycle,
    decision_byte: u8,
    kind: mneme_memory::DecisionKind,
    outcome: &'a str,
}

impl Harness {
    fn new(source: &[u8]) -> Result<Self, String> {
        let temp = tempfile::tempdir().map_err(|error| error.to_string())?;
        let workspace = mneme_store::Workspace::create(
            temp.path(),
            mneme_store::WorkspaceConfig {
                clock: Box::new(mneme_store::FixedClock::new(
                    mneme_core::Timestamp::from_nanos(1_000),
                )),
                faults: Box::new(mneme_store::NoFaults),
            },
        )
        .map_err(|error| error.to_string())?;
        let mut harness = Harness { temp, workspace };
        harness
            .commit(
                "entity",
                vec![mneme_store::RecordDraft {
                    schema_version: 1,
                    kind: mneme_core::RecordKind::Entity,
                    record_id: mneme_core::fixtures::entity_id(),
                    revision_id: rev(0x0b),
                    predecessor: None,
                    scope: scope()?,
                    payload: mneme_core::fixtures::entity().payload,
                }],
                Vec::new(),
            )
            .map_err(memory_text)?;
        harness.add_source(
            &scope()?,
            SOURCE_ID,
            SOURCE_REV,
            source,
            Some("project.adoc"),
        )?;
        Ok(harness)
    }

    fn commit(
        &mut self,
        key: &str,
        records: Vec<mneme_store::RecordDraft>,
        sources: Vec<mneme_store::SourceBlobDraft>,
    ) -> Result<(), mneme_memory::EvidenceError> {
        let scope = match records.first() {
            Some(record) => record.scope.clone(),
            None => scope().map_err(mneme_memory::EvidenceError::policy)?,
        };
        self.commit_in_scope(key, &scope, records, sources)
    }

    fn commit_in_scope(
        &mut self,
        key: &str,
        scope: &mneme_core::ScopeId,
        records: Vec<mneme_store::RecordDraft>,
        sources: Vec<mneme_store::SourceBlobDraft>,
    ) -> Result<(), mneme_memory::EvidenceError> {
        mneme_memory::Engine::new(&mut self.workspace, mneme_memory::Access::Operator)
            .commit(mneme_memory::Batch {
                actor: "evaluation-runner".to_owned(),
                scope: scope.clone(),
                idempotency_key: key.to_owned(),
                records,
                source_blobs: sources,
                publications: Vec::new(),
            })
            .map(|_| ())
    }

    fn add_source(
        &mut self,
        scope: &mneme_core::ScopeId,
        record: mneme_core::RecordId,
        revision: mneme_core::RevisionId,
        bytes: &[u8],
        path_hint: Option<&str>,
    ) -> Result<(), String> {
        let (source, blob) = mneme_memory::build_source(
            record,
            revision,
            scope,
            mneme_memory::SourceOptions {
                bytes,
                media_type: "text/asciidoc",
                entity: Some(mneme_core::fixtures::entity_id()),
                path_hint,
            },
        )
        .map_err(memory_text)?;
        self.commit_in_scope(&format!("source-{record}"), scope, vec![source], vec![blob])
            .map_err(memory_text)
    }

    fn propose(
        &mut self,
        options: ProposalOptions<'_>,
    ) -> Result<mneme_core::RecordId, mneme_memory::EvidenceError> {
        let ProposalOptions {
            key,
            evidence_byte,
            assertion_byte,
            predicate,
            value,
            valid_time,
            span,
            extraction,
        } = options;
        let origin = if extraction.is_some() {
            mneme_core::Origin::ModelExtraction
        } else {
            mneme_core::Origin::AuthoredStatement
        };
        let scope = scope().map_err(mneme_memory::EvidenceError::policy)?;
        let evidence = mneme_memory::build_evidence(
            rid(evidence_byte),
            rev(evidence_byte.wrapping_add(1)),
            &scope,
            mneme_memory::EvidenceOptions {
                assertion: rid(assertion_byte),
                source: SOURCE_ID,
                source_revision: SOURCE_REV,
                span,
                anchor: Some("storage-decision"),
                relation: mneme_memory::SupportRelation::Supports,
                origin,
                ancestry: &[],
            },
        );
        let assertion = mneme_memory::build_proposed_assertion(
            rid(assertion_byte),
            rev(assertion_byte.wrapping_add(1)),
            &scope,
            mneme_memory::ProposedAssertionOptions {
                subject: mneme_core::fixtures::entity_id(),
                predicate,
                value: mneme_core::Value::string(value),
                stance: mneme_memory::Stance::Affirm,
                origin,
                asserted_by: "evaluation author",
                valid_time,
                evidence: &[mneme_core::Reference::local(
                    rid(evidence_byte),
                    mneme_core::RecordKind::Evidence,
                )],
                extraction,
                superseded_by: None,
            },
        );
        self.commit(key, vec![evidence, assertion], Vec::new())?;
        Ok(rid(assertion_byte))
    }

    fn decide(&mut self, options: DecisionOptions<'_>) -> Result<(), mneme_memory::EvidenceError> {
        let scope = scope().map_err(mneme_memory::EvidenceError::policy)?;
        self.decide_in_scope(&scope, options)
    }

    fn decide_in_scope(
        &mut self,
        scope: &mneme_core::ScopeId,
        options: DecisionOptions<'_>,
    ) -> Result<(), mneme_memory::EvidenceError> {
        let DecisionOptions {
            key,
            assertion,
            lifecycle,
            decision_byte,
            kind,
            outcome,
        } = options;
        let base = self
            .workspace
            .current_revision()
            .map_err(mneme_memory::EvidenceError::Store)?;
        let current = latest(&self.workspace, assertion)?;
        let decision = mneme_memory::build_decision(
            rid(decision_byte),
            rev(decision_byte.wrapping_add(1)),
            scope,
            mneme_memory::DecisionOptions {
                kind,
                target: assertion,
                // The committing principal owns the decision: a decision made in
                // another actor's name is refused.
                actor: "evaluation-runner",
                policy: "evaluation-policy/v1",
                input_revision: base,
                outcome,
                rationale: "explicit evaluation decision",
                evidence: &[],
                related: &[],
            },
        );
        let revision = mneme_memory::build_assertion_revision(
            &current,
            rev(decision_byte.wrapping_add(2)),
            lifecycle,
            mneme_core::Reference::local(rid(decision_byte), mneme_core::RecordKind::Decision),
            None,
        );
        self.commit_in_scope(key, scope, vec![decision, revision], Vec::new())
    }

    fn propose_bare(
        &mut self,
        key: &str,
        assertion_byte: u8,
        predicate: &str,
        value: &str,
    ) -> Result<mneme_core::RecordId, String> {
        let assertion = mneme_memory::build_proposed_assertion(
            rid(assertion_byte),
            rev(assertion_byte.wrapping_add(1)),
            &scope()?,
            mneme_memory::ProposedAssertionOptions {
                subject: mneme_core::fixtures::entity_id(),
                predicate,
                value: mneme_core::Value::string(value),
                stance: mneme_memory::Stance::Affirm,
                origin: mneme_core::Origin::AuthoredStatement,
                asserted_by: "evaluation author",
                valid_time: mneme_core::ValidTime::always(),
                evidence: &[],
                extraction: None,
                superseded_by: None,
            },
        );
        self.commit(key, vec![assertion], Vec::new())
            .map_err(memory_text)?;
        Ok(rid(assertion_byte))
    }
}

fn latest(
    workspace: &mneme_store::Workspace,
    record: mneme_core::RecordId,
) -> Result<mneme_core::RecordEnvelope, mneme_memory::EvidenceError> {
    workspace
        .record_revisions(record)
        .map_err(mneme_memory::EvidenceError::Store)?
        .last()
        .cloned()
        .ok_or_else(|| mneme_memory::EvidenceError::Missing { record })
}

/// The declared source scenarios.
const SOURCES: &[Scenario] = &[
    Scenario {
        id: "exact-span-returns-exact-bytes",
        expect: "exact-span",
        run: exact_span,
    },
    Scenario {
        id: "out-of-range-span-is-rejected",
        expect: "invalid-span",
        run: invalid_span,
    },
    Scenario {
        id: "source-change-keeps-pinned-citation",
        expect: "source-change",
        run: source_change,
    },
];

/// The declared lifecycle scenarios.
const LIFECYCLE: &[Scenario] = &[
    Scenario {
        id: "proposal-is-not-promoted-by-retrieval",
        expect: "proposal",
        run: proposal,
    },
    Scenario {
        id: "explicit-acceptance-decision",
        expect: "acceptance",
        run: acceptance,
    },
    Scenario {
        id: "temporal-correction-preserves-lineage",
        expect: "temporal-correction-preserves-lineage",
        run: temporal_correction,
    },
    Scenario {
        id: "model-extraction-needs-lineage",
        expect: "extraction-lineage",
        run: extraction_lineage,
    },
    Scenario {
        id: "model-extraction-is-recorded",
        expect: "extraction-recorded",
        run: extraction_recorded,
    },
];

/// The declared time/scope scenarios.
const TIME: &[Scenario] = &[
    Scenario {
        id: "future-effective-claim-absent-today",
        expect: "future",
        run: future,
    },
    Scenario {
        id: "hypothesis-stays-out-of-project-memory",
        expect: "hypothesis",
        run: hypothesis,
    },
];

/// The declared support scenarios.
const SUPPORT: &[Scenario] = &[
    Scenario {
        id: "derivations-are-separate-complete-justifications",
        expect: "derivations",
        run: derivations,
    },
    Scenario {
        id: "pure-derivation-cycles-are-not-support",
        expect: "cycles",
        run: cycles,
    },
    Scenario {
        id: "copied-evidence-shares-one-root",
        expect: "corroboration",
        run: corroboration,
    },
    Scenario {
        id: "independent-evidence-has-two-roots",
        expect: "independent-roots",
        run: independent_roots,
    },
    Scenario {
        id: "incompatible-claims-remain-visible",
        expect: "conflicts",
        run: conflicts,
    },
];

/// The declared explanation scenarios.
const EXPLANATION: &[Scenario] = &[
    Scenario {
        id: "pruned-source-has-no-excerpt",
        expect: "pruned",
        run: pruned,
    },
    Scenario {
        id: "corrupt-source-is-reported-as-corrupt",
        expect: "corrupt",
        run: corrupt,
    },
    Scenario {
        id: "explanation-respects-the-node-budget",
        expect: "bounded",
        run: bounded,
    },
    Scenario {
        id: "cross-scope-evidence-is-inaccessible",
        expect: "cross-scope",
        run: cross_scope,
    },
];

/// The authored source bytes for one case.
fn source_bytes(root: &std::path::Path, case: &crate::cases::Case) -> Result<Vec<u8>, String> {
    let files = case
        .source_files
        .as_ref()
        .ok_or_else(|| format!("fixture case {} is missing sourceFiles", case.id))?;
    let file = files
        .first()
        .ok_or_else(|| format!("fixture case {} names no source file", case.id))?;
    crate::suites::load_fixture_bytes(root, file)
}

/// The byte offset of `needle` in the authored source.
fn offset_of(bytes: &[u8], needle: &str, case: &crate::cases::Case) -> Result<u64, String> {
    bytes
        .windows(needle.len())
        .position(|window| window == needle.as_bytes())
        .map(|index| index as u64)
        .ok_or_else(|| {
            format!(
                "fixture case {} authored a source without the cited text",
                case.id
            )
        })
}

fn span(start: u64, end: u64, case: &crate::cases::Case) -> Result<mneme_core::SourceSpan, String> {
    mneme_core::SourceSpan::new(start, end)
        .map_err(|error| format!("fixture case {} uses an invalid span: {error}", case.id))
}

/// The inclusive span covering one authored needle.
fn cited_span(
    bytes: &[u8],
    needle: &str,
    case: &crate::cases::Case,
) -> Result<mneme_core::SourceSpan, String> {
    if needle.is_empty() {
        return Err(format!("fixture case {} cites an empty span", case.id));
    }
    let start = offset_of(bytes, needle, case)?;
    let length = u64::try_from(needle.len())
        .map_err(|_| "the cited text length does not fit u64".to_owned())?;
    span(start, start + length - 1, case)
}

fn exact_span(root: &std::path::Path, case: &crate::cases::Case) -> Result<(), String> {
    let expected = outcome(case)?;
    let bytes = source_bytes(root, case)?;
    let cited = need(expected.span_bytes, "spanBytes", case)?;
    let mut harness = Harness::new(&bytes)?;
    let assertion = harness
        .propose(ProposalOptions {
            key: "proposal",
            evidence_byte: 0x10,
            assertion_byte: 0x20,
            predicate: "storage-engine",
            value: &cited,
            valid_time: mneme_core::ValidTime::always(),
            span: Some(cited_span(&bytes, &cited, case)?),
            extraction: None,
        })
        .map_err(memory_text)?;
    harness
        .decide(DecisionOptions {
            key: "accept",
            assertion,
            lifecycle: mneme_core::Lifecycle::Accepted,
            decision_byte: 0x30,
            kind: mneme_memory::DecisionKind::Acceptance,
            outcome: "accepted",
        })
        .map_err(memory_text)?;
    let explanation =
        mneme_memory::Engine::new(&mut harness.workspace, mneme_memory::Access::Operator)
            .explain(assertion, policy(64, 4096))
            .map_err(memory_text)?;
    let item = explanation
        .evidence
        .first()
        .ok_or_else(|| "the explanation reports no evidence".to_owned())?;
    let excerpt = item
        .excerpt
        .as_ref()
        .ok_or_else(|| "the retained source produced no excerpt".to_owned())?;
    if excerpt.bytes != cited.as_bytes() {
        return Err(format!(
            "fixture expects the excerpt {cited:?}, production reports {:?}",
            String::from_utf8_lossy(&excerpt.bytes)
        ));
    }
    if excerpt.truncated {
        return Err("the exact span was reported as truncated".to_owned());
    }
    Ok(())
}

fn invalid_span(root: &std::path::Path, case: &crate::cases::Case) -> Result<(), String> {
    let bytes = source_bytes(root, case)?;
    let mut harness = Harness::new(&bytes)?;
    let before = harness
        .workspace
        .status()
        .map_err(|error| error.to_string())?;
    let result = harness.propose(ProposalOptions {
        key: "bad-span",
        evidence_byte: 0x10,
        assertion_byte: 0x20,
        predicate: "storage-engine",
        value: "SQLite",
        valid_time: mneme_core::ValidTime::always(),
        span: Some(span(0, 10_000, case)?),
        extraction: None,
    });
    match result {
        Ok(_) => return Err("fixture requires the out-of-range span to be refused".to_owned()),
        Err(error) => rejects_with(case, &error)?,
    }
    let after = harness
        .workspace
        .status()
        .map_err(|error| error.to_string())?;
    if after.sequence != before.sequence {
        return Err("a refused span advanced the revision".to_owned());
    }
    Ok(())
}

fn source_change(root: &std::path::Path, case: &crate::cases::Case) -> Result<(), String> {
    let expected = outcome(case)?;
    let bytes = source_bytes(root, case)?;
    let cited = need(expected.span_bytes, "spanBytes", case)?;
    let replacement = need(expected.changed_token, "changedToken", case)?;
    let mut harness = Harness::new(&bytes)?;
    let assertion = harness
        .propose(ProposalOptions {
            key: "proposal",
            evidence_byte: 0x10,
            assertion_byte: 0x20,
            predicate: "storage-engine",
            value: &cited,
            valid_time: mneme_core::ValidTime::always(),
            span: Some(cited_span(&bytes, &cited, case)?),
            extraction: None,
        })
        .map_err(memory_text)?;
    harness
        .decide(DecisionOptions {
            key: "accept",
            assertion,
            lifecycle: mneme_core::Lifecycle::Accepted,
            decision_byte: 0x30,
            kind: mneme_memory::DecisionKind::Acceptance,
            outcome: "accepted",
        })
        .map_err(memory_text)?;
    let changed = String::from_utf8_lossy(&bytes).replace(&cited, &replacement);
    let (mut source, blob) = mneme_memory::build_source(
        SOURCE_ID,
        rev(0x53),
        &scope()?,
        mneme_memory::SourceOptions {
            bytes: changed.as_bytes(),
            media_type: "text/asciidoc",
            entity: Some(mneme_core::fixtures::entity_id()),
            path_hint: Some("project.adoc"),
        },
    )
    .map_err(memory_text)?;
    // The changed text is a digest this scope has not bound yet, so the new
    // revision must supply its bytes with the draft.
    source.predecessor = Some(SOURCE_REV);
    harness
        .commit("source-v2", vec![source], vec![blob])
        .map_err(memory_text)?;
    let explanation =
        mneme_memory::Engine::new(&mut harness.workspace, mneme_memory::Access::Operator)
            .explain(assertion, policy(64, 4096))
            .map_err(memory_text)?;
    let item = explanation
        .evidence
        .first()
        .ok_or_else(|| "the explanation reports no evidence".to_owned())?;
    let excerpt = item
        .excerpt
        .as_ref()
        .ok_or_else(|| "the pinned source produced no excerpt".to_owned())?;
    if excerpt.bytes != cited.as_bytes() {
        return Err(
            "the explanation quoted the changed source instead of the pinned revision".to_owned(),
        );
    }
    Ok(())
}

fn proposal(root: &std::path::Path, case: &crate::cases::Case) -> Result<(), String> {
    let expected = outcome(case)?;
    let bytes = source_bytes(root, case)?;
    let at = timestamp(&need(expected.at, "at", case)?, case)?;
    let mut harness = Harness::new(&bytes)?;
    let assertion = harness
        .propose(ProposalOptions {
            key: "proposal",
            evidence_byte: 0x10,
            assertion_byte: 0x20,
            predicate: "storage-engine",
            value: "SQLite",
            valid_time: mneme_core::ValidTime::always(),
            span: None,
            extraction: None,
        })
        .map_err(memory_text)?;
    let count = beliefs(
        &mut harness.workspace,
        mneme_memory::Access::Operator,
        &belief_view(&scope()?, at, false),
    )?
    .len();
    let expected_count = need(expected.belief_count, "beliefCount", case)?;
    if count != expected_count {
        return Err(format!(
            "fixture expects {expected_count} beliefs, production reports {count}"
        ));
    }
    let lifecycle = need(expected.lifecycle, "lifecycle", case)?;
    let memory = mneme_memory::Engine::new(&mut harness.workspace, mneme_memory::Access::Operator);
    for _ in 0..3 {
        let explanation = memory
            .explain(assertion, policy(64, 4096))
            .map_err(memory_text)?;
        if explanation.assertion.lifecycle.symbol() != lifecycle {
            return Err(format!(
                "fixture expects lifecycle {lifecycle}, retrieval reports {}",
                explanation.assertion.lifecycle.symbol()
            ));
        }
    }
    Ok(())
}

fn acceptance(root: &std::path::Path, case: &crate::cases::Case) -> Result<(), String> {
    let expected = outcome(case)?;
    let bytes = source_bytes(root, case)?;
    let at = timestamp(&need(expected.at, "at", case)?, case)?;
    let mut harness = Harness::new(&bytes)?;
    let assertion = harness
        .propose(ProposalOptions {
            key: "proposal",
            evidence_byte: 0x10,
            assertion_byte: 0x20,
            predicate: "storage-engine",
            value: "SQLite",
            valid_time: mneme_core::ValidTime::always(),
            span: None,
            extraction: None,
        })
        .map_err(memory_text)?;
    harness
        .decide(DecisionOptions {
            key: "accept",
            assertion,
            lifecycle: mneme_core::Lifecycle::Accepted,
            decision_byte: 0x30,
            kind: mneme_memory::DecisionKind::Acceptance,
            outcome: "accepted",
        })
        .map_err(memory_text)?;
    let accepted = beliefs(
        &mut harness.workspace,
        mneme_memory::Access::Operator,
        &belief_view(&scope()?, at, false),
    )?;
    let count = need(expected.belief_count, "beliefCount", case)?;
    if accepted.len() != count {
        return Err(format!(
            "fixture expects {count} beliefs, production reports {}",
            accepted.len()
        ));
    }
    let lifecycle = need(expected.lifecycle, "lifecycle", case)?;
    for belief in &accepted {
        if belief.lifecycle.symbol() != lifecycle {
            return Err(format!(
                "fixture expects lifecycle {lifecycle}, production reports {}",
                belief.lifecycle.symbol()
            ));
        }
    }
    Ok(())
}

fn temporal_correction(root: &std::path::Path, case: &crate::cases::Case) -> Result<(), String> {
    let value = correction(case)?;
    let bytes = source_bytes(root, case)?;
    let mut harness = Harness::new(&bytes)?;
    let assertion = accepted_assertion(&mut harness, &value)?;
    write_correction(&mut harness, assertion, &value)?;
    assert_revision_history(&mut harness, case, &value, assertion)?;
    assert_corrected_selection(&mut harness, &value, assertion)
}

/// The values and validity windows a temporal-correction case declares.
struct Correction {
    prior: String,
    corrected: String,
    prior_validity: mneme_core::ValidTime,
    corrected_validity: mneme_core::ValidTime,
    correction_at: mneme_core::Timestamp,
    after_at: mneme_core::Timestamp,
}

/// Decode the values and validity windows a correction case declares.
fn correction(case: &crate::cases::Case) -> Result<Correction, String> {
    let expected = outcome(case)?;
    let prior = need(expected.prior_value, "priorValue", case)?;
    let corrected = need(expected.corrected_value, "correctedValue", case)?;
    let prior_validity =
        declared_validity(&need(expected.prior_validity, "priorValidity", case)?, case)?;
    let corrected_from = timestamp(
        &need(expected.corrected_valid_from, "correctedValidFrom", case)?,
        case,
    )?;
    let corrected_until = timestamp(
        &need(expected.corrected_valid_until, "correctedValidUntil", case)?,
        case,
    )?;
    let corrected_validity = mneme_core::ValidTime::between(corrected_from, corrected_until)
        .map_err(|error| error.to_owned())?;
    let correction_at = timestamp(&need(expected.correction_at, "correctionAt", case)?, case)?;
    let after_at = timestamp(&need(expected.after_at, "afterAt", case)?, case)?;
    Ok(Correction {
        prior,
        corrected,
        prior_validity,
        corrected_validity,
        correction_at,
        after_at,
    })
}

/// Propose and accept the assertion the case later corrects.
fn accepted_assertion(
    harness: &mut Harness,
    value: &Correction,
) -> Result<mneme_core::RecordId, String> {
    let assertion = harness
        .propose(ProposalOptions {
            key: "proposal",
            evidence_byte: 0x10,
            assertion_byte: 0x20,
            predicate: "storage-engine",
            value: &value.prior,
            valid_time: value.prior_validity,
            span: None,
            extraction: None,
        })
        .map_err(memory_text)?;
    harness
        .decide(DecisionOptions {
            key: "accept",
            assertion,
            lifecycle: mneme_core::Lifecycle::Accepted,
            decision_byte: 0x30,
            kind: mneme_memory::DecisionKind::Acceptance,
            outcome: "accepted",
        })
        .map_err(memory_text)?;
    Ok(assertion)
}

/// Record the corrected revision of the accepted assertion with its decision.
fn write_correction(
    harness: &mut Harness,
    assertion: mneme_core::RecordId,
    value: &Correction,
) -> Result<(), String> {
    let accepted = latest(&harness.workspace, assertion).map_err(memory_text)?;
    let mut revised = mneme_memory::build_assertion_revision(
        &accepted,
        rev(0x23),
        mneme_core::Lifecycle::Accepted,
        mneme_core::Reference::local(rid(0x32), mneme_core::RecordKind::Decision),
        None,
    );
    revised.payload.insert(
        mneme_core::Symbol::from("value"),
        mneme_core::Value::string(&value.corrected),
    );
    revised.payload.insert(
        mneme_core::Symbol::from("valid-time"),
        value.corrected_validity.to_value(),
    );
    let base = harness
        .workspace
        .current_revision()
        .map_err(|error| error.to_string())?;
    let decision = mneme_memory::build_decision(
        rid(0x32),
        rev(0x33),
        &scope()?,
        mneme_memory::DecisionOptions {
            kind: mneme_memory::DecisionKind::Acceptance,
            target: assertion,
            actor: "evaluation-runner",
            policy: "correction-policy/v1",
            input_revision: base,
            outcome: "accepted",
            rationale: "corrected after review",
            evidence: &[],
            related: &[],
        },
    );
    harness
        .commit("correction", vec![decision, revised], Vec::new())
        .map_err(memory_text)
}

/// Require the correction to have appended a revision without rewriting history.
fn assert_revision_history(
    harness: &mut Harness,
    case: &crate::cases::Case,
    value: &Correction,
    assertion: mneme_core::RecordId,
) -> Result<(), String> {
    let expected = outcome(case)?;
    let revisions =
        mneme_memory::Engine::new(&mut harness.workspace, mneme_memory::Access::Operator)
            .revisions(assertion)
            .map_err(memory_text)?;
    let count = need(expected.revision_count, "revisionCount", case)?;
    if revisions.len() != count {
        return Err(format!(
            "fixture expects {count} retained revisions, production reports {}",
            revisions.len()
        ));
    }
    let first = revisions
        .first()
        .ok_or_else(|| "the corrected assertion has no retained revision".to_owned())?;
    if first.payload.get("value") != Some(&mneme_core::Value::string(&value.prior)) {
        return Err("the correction rewrote prior assertion history".to_owned());
    }
    if first.payload.get("valid-time") != Some(&value.prior_validity.to_value()) {
        return Err("the correction rewrote the prior revision's validity".to_owned());
    }
    let current = mneme_memory::Engine::new(&mut harness.workspace, mneme_memory::Access::Operator)
        .view()
        .map_err(memory_text)?
        .assertion(assertion)
        .map_err(memory_text)?;
    if current.valid_time != value.corrected_validity {
        return Err(format!(
            "fixture expects the corrected revision to carry {:?}, production reports {:?}",
            value.corrected_validity, current.valid_time
        ));
    }
    Ok(())
}

/// Require the current view to select the corrected value only inside its window.
fn assert_corrected_selection(
    harness: &mut Harness,
    value: &Correction,
    assertion: mneme_core::RecordId,
) -> Result<(), String> {
    let corrected_beliefs = beliefs(
        &mut harness.workspace,
        mneme_memory::Access::Operator,
        &belief_view(&scope()?, value.correction_at, false),
    )?;
    if corrected_beliefs.len() != 1
        || corrected_beliefs
            .first()
            .is_none_or(|belief| belief.value != mneme_core::Value::string(&value.corrected))
    {
        return Err("the current view did not select the corrected value".to_owned());
    }
    if !beliefs(
        &mut harness.workspace,
        mneme_memory::Access::Operator,
        &belief_view(&scope()?, value.after_at, false),
    )?
    .is_empty()
    {
        return Err("the correction ignored its bounded validity".to_owned());
    }
    let explanation =
        mneme_memory::Engine::new(&mut harness.workspace, mneme_memory::Access::Operator)
            .explain(assertion, policy(64, 4096))
            .map_err(memory_text)?;
    if explanation.decisions.len() < 2 {
        return Err("the correction lost its decision lineage".to_owned());
    }
    let item = explanation
        .evidence
        .first()
        .ok_or_else(|| "the corrected assertion lost its evidence".to_owned())?;
    if item.availability != mneme_memory::SourceAvailability::Retained {
        return Err("the corrected assertion lost its retained evidence".to_owned());
    }
    Ok(())
}

fn extraction_lineage(root: &std::path::Path, case: &crate::cases::Case) -> Result<(), String> {
    let bytes = source_bytes(root, case)?;
    let mut harness = Harness::new(&bytes)?;
    let evidence = mneme_memory::build_evidence(
        rid(0x10),
        rev(0x11),
        &scope()?,
        mneme_memory::EvidenceOptions {
            assertion: rid(0x20),
            source: SOURCE_ID,
            source_revision: SOURCE_REV,
            span: None,
            anchor: Some("storage-decision"),
            relation: mneme_memory::SupportRelation::Supports,
            origin: mneme_core::Origin::ModelExtraction,
            ancestry: &[],
        },
    );
    let assertion = mneme_memory::build_proposed_assertion(
        rid(0x20),
        rev(0x21),
        &scope()?,
        mneme_memory::ProposedAssertionOptions {
            subject: mneme_core::fixtures::entity_id(),
            predicate: "storage-engine",
            value: mneme_core::Value::string("SQLite"),
            stance: mneme_memory::Stance::Affirm,
            origin: mneme_core::Origin::ModelExtraction,
            asserted_by: "extractor",
            valid_time: mneme_core::ValidTime::always(),
            evidence: &[mneme_core::Reference::local(
                rid(0x10),
                mneme_core::RecordKind::Evidence,
            )],
            extraction: None,
            superseded_by: None,
        },
    );
    match harness.commit("extraction", vec![evidence, assertion], Vec::new()) {
        Ok(()) => Err("fixture requires the missing extraction lineage to be refused".to_owned()),
        Err(error) => rejects_with(case, &error),
    }
}

fn extraction_recorded(root: &std::path::Path, case: &crate::cases::Case) -> Result<(), String> {
    let expected = outcome(case)?;
    let bytes = source_bytes(root, case)?;
    let at = timestamp(&need(expected.at, "at", case)?, case)?;
    let model = need(expected.extraction_model, "extractionModel", case)?;
    let prompt = need(expected.extraction_prompt, "extractionPrompt", case)?;
    let origin = need(expected.origin, "origin", case)?;
    let mut harness = Harness::new(&bytes)?;
    let assertion = harness
        .propose(ProposalOptions {
            key: "extraction",
            evidence_byte: 0x10,
            assertion_byte: 0x20,
            predicate: "storage-engine",
            value: "SQLite",
            valid_time: mneme_core::ValidTime::always(),
            span: None,
            extraction: Some((&model, &prompt)),
        })
        .map_err(memory_text)?;
    let memory = mneme_memory::Engine::new(&mut harness.workspace, mneme_memory::Access::Operator);
    let view = memory.view().map_err(memory_text)?;
    let stored = view.assertion(assertion).map_err(memory_text)?;
    assert_extraction_lineage(case, &stored, &origin, &model, &prompt)?;
    let count = beliefs(
        &mut harness.workspace,
        mneme_memory::Access::Operator,
        &belief_view(&scope()?, at, false),
    )?
    .len();
    let expected_count = need(expected.belief_count, "beliefCount", case)?;
    if count != expected_count {
        return Err(format!(
            "fixture expects {expected_count} beliefs, production reports {count}"
        ));
    }
    let explanation =
        mneme_memory::Engine::new(&mut harness.workspace, mneme_memory::Access::Operator)
            .explain(assertion, policy(64, 4096))
            .map_err(memory_text)?;
    let item = explanation
        .evidence
        .first()
        .ok_or_else(|| "the extracted assertion lost its input evidence".to_owned())?;
    if item.availability != mneme_memory::SourceAvailability::Retained
        || item.source_revision != SOURCE_REV
    {
        return Err("the extracted assertion lost its exact source citation".to_owned());
    }
    Ok(())
}

/// Require the stored assertion to carry the declared origin and lineage.
fn assert_extraction_lineage(
    case: &crate::cases::Case,
    stored: &mneme_memory::AssertionView,
    origin: &str,
    model: &str,
    prompt: &str,
) -> Result<(), String> {
    let expected = outcome(case)?;
    let expected_origin = mneme_core::Origin::parse(origin)
        .ok_or_else(|| format!("fixture case {} names an unknown origin", case.id))?;
    if stored.origin != expected_origin {
        return Err(format!(
            "fixture expects origin {origin}, production reports {}",
            stored.origin.symbol()
        ));
    }
    let lifecycle = need(expected.lifecycle, "lifecycle", case)?;
    if stored.lifecycle.symbol() != lifecycle {
        return Err(format!(
            "fixture expects lifecycle {lifecycle}, production reports {}",
            stored.lifecycle.symbol()
        ));
    }
    match &stored.extraction {
        Some(extraction) if extraction.model == model && extraction.prompt == prompt => {}
        Some(extraction) => {
            return Err(format!(
                "fixture expects extraction ({model:?}, {prompt:?}), production stores ({:?}, {:?})",
                extraction.model, extraction.prompt
            ));
        }
        None => return Err("the model extraction lineage was not retained".to_owned()),
    }
    Ok(())
}

fn future(root: &std::path::Path, case: &crate::cases::Case) -> Result<(), String> {
    let expected = outcome(case)?;
    let bytes = source_bytes(root, case)?;
    let today = timestamp(&need(expected.at, "at", case)?, case)?;
    let future_at = timestamp(&need(expected.future_at, "futureAt", case)?, case)?;
    let mut harness = Harness::new(&bytes)?;
    let assertion = harness
        .propose(ProposalOptions {
            key: "future",
            evidence_byte: 0x10,
            assertion_byte: 0x20,
            predicate: "future-change",
            value: "scheduled",
            valid_time: mneme_core::ValidTime::since(future_at),
            span: None,
            extraction: None,
        })
        .map_err(memory_text)?;
    harness
        .decide(DecisionOptions {
            key: "future-accept",
            assertion,
            lifecycle: mneme_core::Lifecycle::Accepted,
            decision_byte: 0x30,
            kind: mneme_memory::DecisionKind::Acceptance,
            outcome: "accepted",
        })
        .map_err(memory_text)?;
    let today_count = beliefs(
        &mut harness.workspace,
        mneme_memory::Access::Operator,
        &belief_view(&scope()?, today, false),
    )?
    .len();
    let expected_today = need(expected.belief_count, "beliefCount", case)?;
    if today_count != expected_today {
        return Err(format!(
            "fixture expects {expected_today} beliefs today, production reports {today_count}"
        ));
    }
    let later_count = beliefs(
        &mut harness.workspace,
        mneme_memory::Access::Operator,
        &belief_view(&scope()?, future_at, false),
    )?
    .len();
    let expected_later = need(
        expected.authorized_belief_count,
        "authorizedBeliefCount",
        case,
    )?;
    if later_count != expected_later {
        return Err(format!(
            "fixture expects {expected_later} beliefs in the claim's validity, production reports {later_count}"
        ));
    }
    Ok(())
}

fn hypothesis(root: &std::path::Path, case: &crate::cases::Case) -> Result<(), String> {
    let expected = outcome(case)?;
    let bytes = source_bytes(root, case)?;
    let at = timestamp(&need(expected.at, "at", case)?, case)?;
    let local = need(expected.hypothesis_scope, "hypothesisScope", case)?;
    let hypothesis_scope = mneme_core::ScopeId::new(mneme_core::ScopeClass::Hypothesis, &local)
        .map_err(|error| error.to_owned())?;
    let mut harness = Harness::new(&bytes)?;
    record_hypothesis(&mut harness, &hypothesis_scope)?;
    assert_hypothesis_counts(&mut harness, case, &scope()?, at)
}

/// Record an accepted hypothesis claim inside its own scope.
fn record_hypothesis(
    harness: &mut Harness,
    hypothesis_scope: &mneme_core::ScopeId,
) -> Result<(), String> {
    let evidence = mneme_memory::build_evidence(
        rid(0x10),
        rev(0x11),
        hypothesis_scope,
        mneme_memory::EvidenceOptions {
            assertion: rid(0x20),
            source: SOURCE_ID,
            source_revision: SOURCE_REV,
            span: None,
            anchor: Some("storage-decision"),
            relation: mneme_memory::SupportRelation::Supports,
            origin: mneme_core::Origin::AuthoredStatement,
            ancestry: &[],
        },
    );
    let assertion = mneme_memory::build_proposed_assertion(
        rid(0x20),
        rev(0x21),
        hypothesis_scope,
        mneme_memory::ProposedAssertionOptions {
            subject: mneme_core::fixtures::entity_id(),
            predicate: "device-state",
            value: mneme_core::Value::string("maybe-offline"),
            stance: mneme_memory::Stance::Hypothesis,
            origin: mneme_core::Origin::AuthoredStatement,
            asserted_by: "planner",
            valid_time: mneme_core::ValidTime::always(),
            evidence: &[mneme_core::Reference::local(
                rid(0x10),
                mneme_core::RecordKind::Evidence,
            )],
            extraction: None,
            superseded_by: None,
        },
    );
    harness
        .commit_in_scope(
            "hypothesis",
            hypothesis_scope,
            vec![evidence, assertion],
            Vec::new(),
        )
        .map_err(memory_text)?;
    // The hypothesis is accepted inside its own scope: only an accepted claim
    // could appear in a belief view, so this is what makes isolation testable.
    harness
        .decide_in_scope(
            hypothesis_scope,
            DecisionOptions {
                key: "hypothesis-accept",
                assertion: rid(0x20),
                lifecycle: mneme_core::Lifecycle::Accepted,
                decision_byte: 0x30,
                kind: mneme_memory::DecisionKind::Acceptance,
                outcome: "accepted",
            },
        )
        .map_err(memory_text)
}

/// Require the hypothesis to appear only under hypothesis authority.
fn assert_hypothesis_counts(
    harness: &mut Harness,
    case: &crate::cases::Case,
    project: &mneme_core::ScopeId,
    at: mneme_core::Timestamp,
) -> Result<(), String> {
    let expected = outcome(case)?;
    let excluded = beliefs(
        &mut harness.workspace,
        mneme_memory::Access::Operator,
        &belief_view(project, at, false),
    )?
    .len();
    let expected_excluded = need(expected.belief_count, "beliefCount", case)?;
    if excluded != expected_excluded {
        return Err(format!(
            "fixture expects {expected_excluded} project beliefs, production reports {excluded}"
        ));
    }
    let authorized = beliefs(
        &mut harness.workspace,
        mneme_memory::Access::Operator,
        &belief_view(project, at, true),
    )?
    .len();
    let expected_authorized = need(
        expected.authorized_belief_count,
        "authorizedBeliefCount",
        case,
    )?;
    if authorized != expected_authorized {
        return Err(format!(
            "fixture expects {expected_authorized} authorized hypothesis beliefs, production reports {authorized}"
        ));
    }
    let denied = beliefs(
        &mut harness.workspace,
        mneme_memory::Access::scopes([project.clone()]),
        &belief_view(project, at, true),
    )?
    .len();
    let expected_denied = need(
        expected.unauthorized_belief_count,
        "unauthorizedBeliefCount",
        case,
    )?;
    if denied != expected_denied {
        return Err(format!(
            "fixture expects {expected_denied} beliefs without hypothesis authority, production reports {denied}"
        ));
    }
    Ok(())
}

fn derivations(root: &std::path::Path, case: &crate::cases::Case) -> Result<(), String> {
    let bytes = source_bytes(root, case)?;
    let mut harness = Harness::new(&bytes)?;
    let premises = premise_claims(&mut harness)?;
    let conclusion = record_derivations(&mut harness, premises)?;
    assert_derivation_alternatives(&mut harness, case, conclusion)
}

/// Propose and accept the three premises a derivation case builds on.
fn premise_claims(harness: &mut Harness) -> Result<[mneme_core::RecordId; 3], String> {
    let premise_one = harness
        .propose(ProposalOptions {
            key: "p1",
            evidence_byte: 0x10,
            assertion_byte: 0x20,
            predicate: "premise-one",
            value: "yes",
            valid_time: mneme_core::ValidTime::always(),
            span: None,
            extraction: None,
        })
        .map_err(memory_text)?;
    let premise_two = harness
        .propose(ProposalOptions {
            key: "p2",
            evidence_byte: 0x12,
            assertion_byte: 0x24,
            predicate: "premise-two",
            value: "yes",
            valid_time: mneme_core::ValidTime::always(),
            span: None,
            extraction: None,
        })
        .map_err(memory_text)?;
    let premise_three = harness
        .propose(ProposalOptions {
            key: "p3",
            evidence_byte: 0x14,
            assertion_byte: 0x28,
            predicate: "premise-three",
            value: "yes",
            valid_time: mneme_core::ValidTime::always(),
            span: None,
            extraction: None,
        })
        .map_err(memory_text)?;
    let premises = [
        ("premise-0", 0x30_u8, premise_one),
        ("premise-1", 0x32, premise_two),
        ("premise-2", 0x34, premise_three),
    ];
    for (key, byte, premise) in premises {
        harness
            .decide(DecisionOptions {
                key,
                assertion: premise,
                lifecycle: mneme_core::Lifecycle::Accepted,
                decision_byte: byte,
                kind: mneme_memory::DecisionKind::Acceptance,
                outcome: "accepted",
            })
            .map_err(memory_text)?;
    }
    Ok([premise_one, premise_two, premise_three])
}

/// Accept the derived conclusion, record two derivations and retract a premise.
fn record_derivations(
    harness: &mut Harness,
    premises: [mneme_core::RecordId; 3],
) -> Result<mneme_core::RecordId, String> {
    let [premise_one, _, _] = premises;
    let conclusion = harness.propose_bare("conclusion", 0x2c, "conclusion", "derived")?;
    harness
        .decide(DecisionOptions {
            key: "conclusion-accept",
            assertion: conclusion,
            lifecycle: mneme_core::Lifecycle::Accepted,
            decision_byte: 0x36,
            kind: mneme_memory::DecisionKind::Acceptance,
            outcome: "accepted",
        })
        .map_err(memory_text)?;
    commit_derivations(harness, conclusion, premises)?;
    harness
        .decide(DecisionOptions {
            key: "retract-premise",
            assertion: premise_one,
            lifecycle: mneme_core::Lifecycle::Retracted,
            decision_byte: 0x38,
            kind: mneme_memory::DecisionKind::Retraction,
            outcome: "retracted",
        })
        .map_err(memory_text)?;
    Ok(conclusion)
}

/// Commit both derivation alternatives that conclude the accepted claim.
fn commit_derivations(
    harness: &mut Harness,
    conclusion: mneme_core::RecordId,
    premises: [mneme_core::RecordId; 3],
) -> Result<(), String> {
    let [premise_one, premise_two, premise_three] = premises;
    let base = harness
        .workspace
        .current_revision()
        .map_err(|error| error.to_string())?;
    let derivation_one = mneme_memory::build_derivation(
        rid(0x40),
        rev(0x41),
        &scope()?,
        mneme_memory::DerivationOptions {
            conclusion,
            premises: &[
                mneme_core::Reference::local(premise_one, mneme_core::RecordKind::Assertion),
                mneme_core::Reference::local(premise_two, mneme_core::RecordKind::Assertion),
            ],
            rule_id: "eval-rule",
            rule_version: 1,
            evaluation_revision: base,
            completeness: "complete",
        },
    );
    let derivation_two = mneme_memory::build_derivation(
        rid(0x42),
        rev(0x43),
        &scope()?,
        mneme_memory::DerivationOptions {
            conclusion,
            premises: &[mneme_core::Reference::local(
                premise_three,
                mneme_core::RecordKind::Assertion,
            )],
            rule_id: "eval-rule-alt",
            rule_version: 1,
            evaluation_revision: base,
            completeness: "complete",
        },
    );
    harness
        .commit(
            "derivations",
            vec![derivation_one, derivation_two],
            Vec::new(),
        )
        .map_err(memory_text)
}

/// Require the surviving derivation alternative to keep the conclusion eligible.
fn assert_derivation_alternatives(
    harness: &mut Harness,
    case: &crate::cases::Case,
    conclusion: mneme_core::RecordId,
) -> Result<(), String> {
    let expected = outcome(case)?;
    let memory = mneme_memory::Engine::new(&mut harness.workspace, mneme_memory::Access::Operator);
    let view = memory.view().map_err(memory_text)?;
    let is_eligible = need(expected.conclusion_eligible, "conclusionEligible", case)?;
    if view.assertion_eligible(conclusion) != is_eligible {
        return Err(format!(
            "fixture expects conclusionEligible {is_eligible}, production reports {}",
            view.assertion_eligible(conclusion)
        ));
    }
    let alternatives = view
        .derivation_alternatives(conclusion)
        .map_err(memory_text)?;
    let total = need(
        expected.derivation_alternatives,
        "derivationAlternatives",
        case,
    )?;
    if alternatives.len() != total {
        return Err(format!(
            "fixture expects {total} derivation alternatives, production reports {}",
            alternatives.len()
        ));
    }
    let eligible_count = alternatives
        .iter()
        .filter(|alternative| alternative.eligible)
        .count();
    let expected_eligible = need(expected.eligible_alternatives, "eligibleAlternatives", case)?;
    if eligible_count != expected_eligible {
        return Err(format!(
            "fixture expects {expected_eligible} eligible alternatives, production reports {eligible_count}"
        ));
    }
    Ok(())
}

fn cycles(root: &std::path::Path, case: &crate::cases::Case) -> Result<(), String> {
    let expected = outcome(case)?;
    let bytes = source_bytes(root, case)?;
    let mut harness = Harness::new(&bytes)?;
    let (first, second) = cycle_claims(&mut harness)?;
    record_cycle_derivations(&mut harness, first, second)?;
    let memory = mneme_memory::Engine::new(&mut harness.workspace, mneme_memory::Access::Operator);
    let view = memory.view().map_err(memory_text)?;
    let is_eligible = need(expected.conclusion_eligible, "conclusionEligible", case)?;
    for member in [first, second] {
        if view.assertion_eligible(member) != is_eligible {
            return Err(format!(
                "fixture expects conclusionEligible {is_eligible} for both cycle members"
            ));
        }
    }
    Ok(())
}

/// Propose and accept the two claims that form the derivation cycle.
fn cycle_claims(
    harness: &mut Harness,
) -> Result<(mneme_core::RecordId, mneme_core::RecordId), String> {
    let first = harness.propose_bare("a", 0x20, "cycle-a", "a")?;
    let second = harness.propose_bare("b", 0x24, "cycle-b", "b")?;
    harness
        .decide(DecisionOptions {
            key: "a-accept",
            assertion: first,
            lifecycle: mneme_core::Lifecycle::Accepted,
            decision_byte: 0x30,
            kind: mneme_memory::DecisionKind::Acceptance,
            outcome: "accepted",
        })
        .map_err(memory_text)?;
    harness
        .decide(DecisionOptions {
            key: "b-accept",
            assertion: second,
            lifecycle: mneme_core::Lifecycle::Accepted,
            decision_byte: 0x32,
            kind: mneme_memory::DecisionKind::Acceptance,
            outcome: "accepted",
        })
        .map_err(memory_text)?;
    Ok((first, second))
}

/// Derive each cycle claim from the other and commit both derivations.
fn record_cycle_derivations(
    harness: &mut Harness,
    first: mneme_core::RecordId,
    second: mneme_core::RecordId,
) -> Result<(), String> {
    let base = harness
        .workspace
        .current_revision()
        .map_err(|error| error.to_string())?;
    let derivation_a = mneme_memory::build_derivation(
        rid(0x40),
        rev(0x41),
        &scope()?,
        mneme_memory::DerivationOptions {
            conclusion: first,
            premises: &[mneme_core::Reference::local(
                second,
                mneme_core::RecordKind::Assertion,
            )],
            rule_id: "cycle-rule",
            rule_version: 1,
            evaluation_revision: base,
            completeness: "complete",
        },
    );
    let derivation_b = mneme_memory::build_derivation(
        rid(0x42),
        rev(0x43),
        &scope()?,
        mneme_memory::DerivationOptions {
            conclusion: second,
            premises: &[mneme_core::Reference::local(
                first,
                mneme_core::RecordKind::Assertion,
            )],
            rule_id: "cycle-rule",
            rule_version: 1,
            evaluation_revision: base,
            completeness: "complete",
        },
    );
    harness
        .commit("cycles", vec![derivation_a, derivation_b], Vec::new())
        .map_err(memory_text)
}

fn corroboration(root: &std::path::Path, case: &crate::cases::Case) -> Result<(), String> {
    let expected = outcome(case)?;
    let bytes = source_bytes(root, case)?;
    let mut harness = Harness::new(&bytes)?;
    // A distinct summary source: the copies cite it, so only their declared
    // ancestry can reveal that all three observations share one root.
    harness.add_source(
        &scope()?,
        rid(0x26),
        rev(0x27),
        b"= Summary\n\nThe prototype uses SQLite.\n",
        Some("summary.adoc"),
    )?;
    let assertion_id = rid(0x20);
    let assertion = mneme_memory::build_proposed_assertion(
        assertion_id,
        rev(0x21),
        &scope()?,
        mneme_memory::ProposedAssertionOptions {
            subject: mneme_core::fixtures::entity_id(),
            predicate: "corroborated",
            value: mneme_core::Value::string("yes"),
            stance: mneme_memory::Stance::Affirm,
            origin: mneme_core::Origin::AuthoredStatement,
            asserted_by: "author",
            valid_time: mneme_core::ValidTime::always(),
            evidence: &[
                mneme_core::Reference::local(rid(0x10), mneme_core::RecordKind::Evidence),
                mneme_core::Reference::local(rid(0x12), mneme_core::RecordKind::Evidence),
                mneme_core::Reference::local(rid(0x14), mneme_core::RecordKind::Evidence),
            ],
            extraction: None,
            superseded_by: None,
        },
    );
    let mut evidence = summary_observations(case, assertion_id)?;
    evidence.push(assertion);
    harness
        .commit("corroboration", evidence, Vec::new())
        .map_err(memory_text)?;
    harness
        .decide(DecisionOptions {
            key: "corroboration-accept",
            assertion: assertion_id,
            lifecycle: mneme_core::Lifecycle::Accepted,
            decision_byte: 0x30,
            kind: mneme_memory::DecisionKind::Acceptance,
            outcome: "accepted",
        })
        .map_err(memory_text)?;
    assert_corroboration(&mut harness, assertion_id, &expected, case)
}

/// Build the three observations, two of which cite the shared summary source.
fn summary_observations(
    case: &crate::cases::Case,
    assertion_id: mneme_core::RecordId,
) -> Result<Vec<mneme_store::RecordDraft>, String> {
    let mut evidence = Vec::with_capacity(3);
    for byte in [0x10_u8, 0x12, 0x14] {
        let is_copy = byte != 0x10;
        let (source, source_revision) = if is_copy {
            (rid(0x26), rev(0x27))
        } else {
            (SOURCE_ID, SOURCE_REV)
        };
        let ancestry = if is_copy {
            vec![mneme_core::Reference::local(
                rid(0x10),
                mneme_core::RecordKind::Evidence,
            )]
        } else {
            Vec::new()
        };
        evidence.push(mneme_memory::build_evidence(
            rid(byte),
            rev(byte.wrapping_add(1)),
            &scope()?,
            mneme_memory::EvidenceOptions {
                assertion: assertion_id,
                source,
                source_revision,
                span: Some(span(0, 0, case)?),
                anchor: None,
                relation: mneme_memory::SupportRelation::Supports,
                origin: mneme_core::Origin::AuthoredStatement,
                ancestry: &ancestry,
            },
        ));
    }
    Ok(evidence)
}

fn independent_roots(root: &std::path::Path, case: &crate::cases::Case) -> Result<(), String> {
    let expected = outcome(case)?;
    let bytes = source_bytes(root, case)?;
    let mut harness = Harness::new(&bytes)?;
    let second = need(expected.second_source.clone(), "secondSource", case)?;
    harness.add_source(
        &scope()?,
        rid(0x28),
        rev(0x29),
        second.as_bytes(),
        Some("second.adoc"),
    )?;
    let assertion_id = rid(0x20);
    let assertion = mneme_memory::build_proposed_assertion(
        assertion_id,
        rev(0x21),
        &scope()?,
        mneme_memory::ProposedAssertionOptions {
            subject: mneme_core::fixtures::entity_id(),
            predicate: "corroborated",
            value: mneme_core::Value::string("yes"),
            stance: mneme_memory::Stance::Affirm,
            origin: mneme_core::Origin::AuthoredStatement,
            asserted_by: "author",
            valid_time: mneme_core::ValidTime::always(),
            evidence: &[
                mneme_core::Reference::local(rid(0x10), mneme_core::RecordKind::Evidence),
                mneme_core::Reference::local(rid(0x12), mneme_core::RecordKind::Evidence),
            ],
            extraction: None,
            superseded_by: None,
        },
    );
    let mut evidence = Vec::with_capacity(3);
    for (byte, source, source_revision) in [
        (0x10_u8, SOURCE_ID, SOURCE_REV),
        (0x12, rid(0x28), rev(0x29)),
    ] {
        evidence.push(mneme_memory::build_evidence(
            rid(byte),
            rev(byte.wrapping_add(1)),
            &scope()?,
            mneme_memory::EvidenceOptions {
                assertion: assertion_id,
                source,
                source_revision,
                span: Some(span(0, 0, case)?),
                anchor: None,
                relation: mneme_memory::SupportRelation::Supports,
                origin: mneme_core::Origin::AuthoredStatement,
                ancestry: &[],
            },
        ));
    }
    evidence.push(assertion);
    harness
        .commit("independent", evidence, Vec::new())
        .map_err(memory_text)?;
    harness
        .decide(DecisionOptions {
            key: "independent-accept",
            assertion: assertion_id,
            lifecycle: mneme_core::Lifecycle::Accepted,
            decision_byte: 0x30,
            kind: mneme_memory::DecisionKind::Acceptance,
            outcome: "accepted",
        })
        .map_err(memory_text)?;
    assert_corroboration(&mut harness, assertion_id, &expected, case)
}

fn assert_corroboration(
    harness: &mut Harness,
    assertion_id: mneme_core::RecordId,
    expected: &Outcome,
    case: &crate::cases::Case,
) -> Result<(), String> {
    let memory = mneme_memory::Engine::new(&mut harness.workspace, mneme_memory::Access::Operator);
    let corroboration = memory
        .view()
        .map_err(memory_text)?
        .corroboration(assertion_id)
        .map_err(memory_text)?;
    let roots = need(expected.roots, "roots", case)?;
    if corroboration.roots.len() != roots {
        return Err(format!(
            "fixture expects {roots} ancestry roots, production reports {}",
            corroboration.roots.len()
        ));
    }
    let supports = need(expected.independent_supports, "independentSupports", case)?;
    if corroboration.independent_supports != supports {
        return Err(format!(
            "fixture expects {supports} independent supports, production reports {}",
            corroboration.independent_supports
        ));
    }
    let is_shared = need(expected.shared_ancestry, "sharedAncestry", case)?;
    if corroboration.shared_ancestry != is_shared {
        return Err(format!(
            "fixture expects sharedAncestry {is_shared}, production reports {}",
            corroboration.shared_ancestry
        ));
    }
    Ok(())
}

fn conflicts(root: &std::path::Path, case: &crate::cases::Case) -> Result<(), String> {
    let expected = outcome(case)?;
    let bytes = source_bytes(root, case)?;
    let at = timestamp(&need(expected.at, "at", case)?, case)?;
    let mut harness = Harness::new(&bytes)?;
    let first = harness
        .propose(ProposalOptions {
            key: "first",
            evidence_byte: 0x10,
            assertion_byte: 0x20,
            predicate: "storage-engine",
            value: "SQLite",
            valid_time: mneme_core::ValidTime::always(),
            span: None,
            extraction: None,
        })
        .map_err(memory_text)?;
    let second = harness
        .propose(ProposalOptions {
            key: "second",
            evidence_byte: 0x12,
            assertion_byte: 0x24,
            predicate: "storage-engine",
            value: "LMDB",
            valid_time: mneme_core::ValidTime::always(),
            span: None,
            extraction: None,
        })
        .map_err(memory_text)?;
    harness
        .decide(DecisionOptions {
            key: "first-accept",
            assertion: first,
            lifecycle: mneme_core::Lifecycle::Accepted,
            decision_byte: 0x30,
            kind: mneme_memory::DecisionKind::Acceptance,
            outcome: "accepted",
        })
        .map_err(memory_text)?;
    harness
        .decide(DecisionOptions {
            key: "second-accept",
            assertion: second,
            lifecycle: mneme_core::Lifecycle::Accepted,
            decision_byte: 0x32,
            kind: mneme_memory::DecisionKind::Acceptance,
            outcome: "accepted",
        })
        .map_err(memory_text)?;
    let groups = mneme_memory::Engine::new(&mut harness.workspace, mneme_memory::Access::Operator)
        .conflicts(&belief_view(&scope()?, at, false))
        .map_err(memory_text)?;
    let expected_groups = need(expected.conflict_groups, "conflictGroups", case)?;
    if groups.len() != expected_groups {
        return Err(format!(
            "fixture expects {expected_groups} conflict groups, production reports {}",
            groups.len()
        ));
    }
    let claims = groups
        .iter()
        .map(|group| group.assertions.len())
        .sum::<usize>();
    let expected_claims = need(expected.conflict_claims, "conflictClaims", case)?;
    if claims != expected_claims {
        return Err(format!(
            "fixture expects {expected_claims} conflicting claims, production reports {claims}"
        ));
    }
    Ok(())
}

fn pruned(root: &std::path::Path, case: &crate::cases::Case) -> Result<(), String> {
    let expected = outcome(case)?;
    let bytes = source_bytes(root, case)?;
    let cited = need(expected.span_bytes, "spanBytes", case)?;
    let mut harness = Harness::new(&bytes)?;
    let assertion = harness
        .propose(ProposalOptions {
            key: "proposal",
            evidence_byte: 0x10,
            assertion_byte: 0x20,
            predicate: "storage-engine",
            value: &cited,
            valid_time: mneme_core::ValidTime::always(),
            span: Some(cited_span(&bytes, &cited, case)?),
            extraction: None,
        })
        .map_err(memory_text)?;
    harness
        .decide(DecisionOptions {
            key: "accept",
            assertion,
            lifecycle: mneme_core::Lifecycle::Accepted,
            decision_byte: 0x30,
            kind: mneme_memory::DecisionKind::Acceptance,
            outcome: "accepted",
        })
        .map_err(memory_text)?;
    let mut pruned_source = mneme_memory::build_unavailable_source(
        SOURCE_ID,
        rev(0x53),
        &scope()?,
        mneme_memory::UnavailableSourceOptions {
            reason: "raw bytes pruned under policy",
            availability: "pruned",
            entity: Some(mneme_core::fixtures::entity_id()),
            path_hint: Some("project.adoc"),
        },
    );
    pruned_source.predecessor = Some(SOURCE_REV);
    harness
        .commit("prune", vec![pruned_source], Vec::new())
        .map_err(memory_text)?;
    let explanation =
        mneme_memory::Engine::new(&mut harness.workspace, mneme_memory::Access::Operator)
            .explain(assertion, policy(64, 4096))
            .map_err(memory_text)?;
    let item = explanation
        .evidence
        .first()
        .ok_or_else(|| "the explanation reports no evidence".to_owned())?;
    let availability = need(
        expected.explanation_availability,
        "explanationAvailability",
        case,
    )?;
    if item.availability.name() != availability {
        return Err(format!(
            "fixture expects availability {availability}, production reports {}",
            item.availability.name()
        ));
    }
    if need(expected.excerpt_absent, "excerptAbsent", case)? && item.excerpt.is_some() {
        return Err("a pruned source produced an excerpt".to_owned());
    }
    Ok(())
}

fn corrupt(root: &std::path::Path, case: &crate::cases::Case) -> Result<(), String> {
    let expected = outcome(case)?;
    let bytes = source_bytes(root, case)?;
    let mut harness = Harness::new(&bytes)?;
    let assertion = harness
        .propose(ProposalOptions {
            key: "proposal",
            evidence_byte: 0x10,
            assertion_byte: 0x20,
            predicate: "storage-engine",
            value: "SQLite",
            valid_time: mneme_core::ValidTime::always(),
            span: None,
            extraction: None,
        })
        .map_err(memory_text)?;
    harness
        .decide(DecisionOptions {
            key: "accept",
            assertion,
            lifecycle: mneme_core::Lifecycle::Accepted,
            decision_byte: 0x30,
            kind: mneme_memory::DecisionKind::Acceptance,
            outcome: "accepted",
        })
        .map_err(memory_text)?;
    // The view is authorised before the bytes change, so the explanation meets
    // a retained record whose payload no longer hashes: that is the corruption
    // classification, not a snapshot integrity refusal.
    let memory = mneme_memory::Engine::new(&mut harness.workspace, mneme_memory::Access::Operator);
    let view = memory.view().map_err(memory_text)?;
    let digest = mneme_core::ContentDigest::of_source_bytes(&bytes);
    let path = mneme_store::payload::blob_path(harness.temp.path(), digest);
    std::fs::write(&path, b"= Cedar Notes\n\nrewritten outside the workspace\n")
        .map_err(|error| error.to_string())?;
    let explanation = view
        .explain(assertion, policy(64, 4096))
        .map_err(memory_text)?;
    let item = explanation
        .evidence
        .first()
        .ok_or_else(|| "the explanation reports no evidence".to_owned())?;
    let availability = need(
        expected.explanation_availability,
        "explanationAvailability",
        case,
    )?;
    if item.availability.name() != availability {
        return Err(format!(
            "fixture expects availability {availability}, production reports {}",
            item.availability.name()
        ));
    }
    if need(expected.excerpt_absent, "excerptAbsent", case)? && item.excerpt.is_some() {
        return Err("a corrupt source produced an excerpt".to_owned());
    }
    Ok(())
}

fn bounded(root: &std::path::Path, case: &crate::cases::Case) -> Result<(), String> {
    let expected = outcome(case)?;
    let bytes = source_bytes(root, case)?;
    let second = need(expected.second_source, "secondSource", case)?;
    let runs = need(expected.bounded, "bounded", case)?;
    let mut harness = Harness::new(&bytes)?;
    harness.add_source(
        &scope()?,
        rid(0x28),
        rev(0x29),
        second.as_bytes(),
        Some("second.adoc"),
    )?;
    let assertion_id = rid(0x20);
    let assertion = sqlite_assertion(assertion_id)?;
    let mut evidence = bounded_observations(case, assertion_id)?;
    evidence.push(assertion);
    harness
        .commit("bounded", evidence, Vec::new())
        .map_err(memory_text)?;
    harness
        .decide(DecisionOptions {
            key: "bounded-accept",
            assertion: assertion_id,
            lifecycle: mneme_core::Lifecycle::Accepted,
            decision_byte: 0x30,
            kind: mneme_memory::DecisionKind::Acceptance,
            outcome: "accepted",
        })
        .map_err(memory_text)?;
    let memory = mneme_memory::Engine::new(&mut harness.workspace, mneme_memory::Access::Operator);
    for run in runs {
        assert_bounded_run(&memory, assertion_id, &run)?;
    }
    Ok(())
}

/// The SQLite assertion both the bounded and the cross-scope case propose.
fn sqlite_assertion(
    assertion_id: mneme_core::RecordId,
) -> Result<mneme_store::RecordDraft, String> {
    Ok(mneme_memory::build_proposed_assertion(
        assertion_id,
        rev(0x21),
        &scope()?,
        mneme_memory::ProposedAssertionOptions {
            subject: mneme_core::fixtures::entity_id(),
            predicate: "storage-engine",
            value: mneme_core::Value::string("SQLite"),
            stance: mneme_memory::Stance::Affirm,
            origin: mneme_core::Origin::AuthoredStatement,
            asserted_by: "author",
            valid_time: mneme_core::ValidTime::always(),
            evidence: &[
                mneme_core::Reference::local(rid(0x10), mneme_core::RecordKind::Evidence),
                mneme_core::Reference::local(rid(0x12), mneme_core::RecordKind::Evidence),
            ],
            extraction: None,
            superseded_by: None,
        },
    ))
}

/// Build the two evidence records the bounded case commits.
fn bounded_observations(
    case: &crate::cases::Case,
    assertion_id: mneme_core::RecordId,
) -> Result<Vec<mneme_store::RecordDraft>, String> {
    let mut evidence = Vec::with_capacity(2);
    for (byte, source, source_revision) in [
        (0x10_u8, SOURCE_ID, SOURCE_REV),
        (0x12, rid(0x28), rev(0x29)),
    ] {
        evidence.push(mneme_memory::build_evidence(
            rid(byte),
            rev(byte.wrapping_add(1)),
            &scope()?,
            mneme_memory::EvidenceOptions {
                assertion: assertion_id,
                source,
                source_revision,
                span: Some(span(0, 5, case)?),
                anchor: None,
                relation: mneme_memory::SupportRelation::Supports,
                origin: mneme_core::Origin::AuthoredStatement,
                ancestry: &[],
            },
        ));
    }
    Ok(evidence)
}

/// Explain under one declared budget and check every bound it reports.
fn assert_bounded_run(
    memory: &mneme_memory::Engine<'_>,
    assertion_id: mneme_core::RecordId,
    run: &BoundedRun,
) -> Result<(), String> {
    let explanation = memory
        .explain(
            assertion_id,
            policy(run.max_explanation_nodes, run.max_excerpt_bytes),
        )
        .map_err(memory_text)?;
    assert_bounded_limits(&explanation, run)?;
    assert_excerpt_bounds(&explanation, run)
}

/// Check the truncation, evidence count and corroboration bounds of one run.
fn assert_bounded_limits(
    explanation: &mneme_memory::Explanation,
    run: &BoundedRun,
) -> Result<(), String> {
    if explanation.truncated != run.truncated {
        return Err(format!(
            "fixture expects truncated {} at {} nodes, production reports {}",
            run.truncated, run.max_explanation_nodes, explanation.truncated
        ));
    }
    if explanation.evidence.len() > run.max_evidence {
        return Err(format!(
            "fixture expects at most {} evidence items, production reports {}",
            run.max_evidence,
            explanation.evidence.len()
        ));
    }
    let is_incomplete = explanation.evidence.len() < 2;
    if is_incomplete != run.evidence_incomplete {
        return Err(format!(
            "fixture expects evidenceIncomplete {}, production reports {is_incomplete}",
            run.evidence_incomplete
        ));
    }
    if explanation.corroboration.independent_supports != run.independent_supports {
        return Err(format!(
            "fixture expects {} independent supports under a {}-node budget, production reports {}",
            run.independent_supports,
            run.max_explanation_nodes,
            explanation.corroboration.independent_supports
        ));
    }
    if explanation.corroboration.shared_ancestry != run.shared_ancestry {
        return Err(format!(
            "fixture expects sharedAncestry {} under a {}-node budget, production reports {}",
            run.shared_ancestry,
            run.max_explanation_nodes,
            explanation.corroboration.shared_ancestry
        ));
    }
    Ok(())
}

/// Check the excerpt size and truncation bounds of one run.
fn assert_excerpt_bounds(
    explanation: &mneme_memory::Explanation,
    run: &BoundedRun,
) -> Result<(), String> {
    for item in &explanation.evidence {
        let Some(excerpt) = &item.excerpt else {
            continue;
        };
        if let Some(limit) = run.excerpt_bytes_max
            && excerpt.bytes.len() > limit
        {
            return Err(format!(
                "fixture expects excerpts of at most {limit} bytes, production reports {}",
                excerpt.bytes.len()
            ));
        }
        if let Some(truncated) = run.excerpt_truncated
            && excerpt.truncated != truncated
        {
            return Err(format!(
                "fixture expects excerpt truncated {truncated}, production reports {}",
                excerpt.truncated
            ));
        }
    }
    Ok(())
}

fn cross_scope(root: &std::path::Path, case: &crate::cases::Case) -> Result<(), String> {
    let expected = outcome(case)?;
    let bytes = source_bytes(root, case)?;
    let foreign_bytes = need(
        expected.cross_scope_source.clone(),
        "crossScopeSource",
        case,
    )?;
    let mut harness = Harness::new(&bytes)?;
    let other = mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "birch")
        .map_err(|error| error.to_owned())?;
    harness.add_source(
        &other,
        rid(0x2a),
        rev(0x2b),
        foreign_bytes.as_bytes(),
        Some("birch.adoc"),
    )?;
    let assertion_id = rid(0x20);
    let mut evidence = cross_scope_observations(case, assertion_id)?;
    evidence.push(sqlite_assertion(assertion_id)?);
    // The write is authorized for both scopes; the read is not.
    harness
        .commit("cross-scope", evidence, Vec::new())
        .map_err(memory_text)?;
    harness
        .decide(DecisionOptions {
            key: "cross-scope-accept",
            assertion: assertion_id,
            lifecycle: mneme_core::Lifecycle::Accepted,
            decision_byte: 0x30,
            kind: mneme_memory::DecisionKind::Acceptance,
            outcome: "accepted",
        })
        .map_err(memory_text)?;
    let project = scope()?;
    let explanation = mneme_memory::Engine::new(
        &mut harness.workspace,
        mneme_memory::Access::scopes([project.clone()]),
    )
    .explain(assertion_id, policy(64, 4096))
    .map_err(memory_text)?;
    assert_isolated_explanation(&explanation, &expected, case)
}

/// Build the two evidence records that cite one source in each scope.
fn cross_scope_observations(
    case: &crate::cases::Case,
    assertion_id: mneme_core::RecordId,
) -> Result<Vec<mneme_store::RecordDraft>, String> {
    Ok(vec![
        mneme_memory::build_evidence(
            rid(0x10),
            rev(0x11),
            &scope()?,
            mneme_memory::EvidenceOptions {
                assertion: assertion_id,
                source: SOURCE_ID,
                source_revision: SOURCE_REV,
                span: Some(span(0, 5, case)?),
                anchor: None,
                relation: mneme_memory::SupportRelation::Supports,
                origin: mneme_core::Origin::AuthoredStatement,
                ancestry: &[],
            },
        ),
        mneme_memory::build_evidence(
            rid(0x12),
            rev(0x13),
            &scope()?,
            mneme_memory::EvidenceOptions {
                assertion: assertion_id,
                source: rid(0x2a),
                source_revision: rev(0x2b),
                span: Some(span(0, 5, case)?),
                anchor: None,
                relation: mneme_memory::SupportRelation::Supports,
                origin: mneme_core::Origin::AuthoredStatement,
                ancestry: &[],
            },
        ),
    ])
}

/// Require a cross-scope explanation to hide the inaccessible evidence.
fn assert_isolated_explanation(
    explanation: &mneme_memory::Explanation,
    expected: &Outcome,
    case: &crate::cases::Case,
) -> Result<(), String> {
    let inaccessible = explanation
        .evidence
        .iter()
        .filter(|item| item.inaccessible)
        .count();
    let expected_inaccessible = need(expected.inaccessible_evidence, "inaccessibleEvidence", case)?;
    if inaccessible != expected_inaccessible {
        return Err(format!(
            "fixture expects {expected_inaccessible} inaccessible evidence items, production reports {inaccessible}"
        ));
    }
    let readable = explanation
        .evidence
        .iter()
        .filter(|item| !item.inaccessible)
        .count();
    let expected_readable = need(expected.readable_evidence, "readableEvidence", case)?;
    if readable != expected_readable {
        return Err(format!(
            "fixture expects {expected_readable} readable evidence items, production reports {readable}"
        ));
    }
    for item in explanation.evidence.iter().filter(|item| item.inaccessible) {
        if item.excerpt.is_some() || item.span_start.is_some() || item.span_end.is_some() {
            return Err("inaccessible evidence disclosed its extent".to_owned());
        }
        if item.evidence != rid(0) || item.source != rid(0) || item.source_revision != rev(0) {
            return Err("inaccessible evidence disclosed a foreign identifier".to_owned());
        }
    }
    Ok(())
}

fn load_and_run(
    root: &std::path::Path,
    fixtures: &[crate::cases::ResolvedFixture],
    suite: &str,
    capability: &str,
    scenarios: &[Scenario],
) -> Result<crate::summary::SuiteOutcome, crate::HarnessError> {
    let mut outcomes = Vec::new();
    let mut seen = std::collections::BTreeSet::new();
    for fixture in fixtures {
        crate::suites::typedrecords::reject_unknown_case_keys(&fixture.path).map_err(
            |message| crate::HarnessError::Fixture {
                path: fixture.path.clone(),
                message,
            },
        )?;
        let cases = crate::suites::load_cases(&fixture.path, &fixture.entry.suite)?;
        outcomes.reserve(cases.len() + scenarios.len());
        for case in cases {
            let Some(scenario) = scenarios.iter().find(|scenario| scenario.id == case.id) else {
                outcomes.push(crate::summary::CaseOutcome::failed(
                    &case.id,
                    format!("no scenario is declared for case id {:?}", case.id),
                ));
                continue;
            };
            if case.expect != scenario.expect {
                outcomes.push(crate::summary::CaseOutcome::failed(
                    &case.id,
                    format!(
                        "fixture declares expectation {:?} but this case implements {:?}",
                        case.expect, scenario.expect
                    ),
                ));
                continue;
            }
            seen.insert(scenario.id);
            outcomes.push(crate::suites::finish(&case, (scenario.run)(root, &case)));
        }
    }
    // One failure row per declared scenario at most: reserve before the loop so
    // the collection cannot grow past the declared scenario count.
    outcomes.reserve(scenarios.len());
    for scenario in scenarios {
        if !seen.contains(scenario.id) {
            outcomes.push(crate::summary::CaseOutcome::failed(
                scenario.id,
                "no fixture case implements this declared scenario".to_owned(),
            ));
        }
    }
    Ok(crate::summary::SuiteOutcome::from_cases(
        suite, capability, outcomes,
    ))
}

/// Source/span suite.
pub fn sources(
    root: &std::path::Path,
    fixtures: &[crate::cases::ResolvedFixture],
) -> Result<crate::summary::SuiteOutcome, crate::HarnessError> {
    load_and_run(
        root,
        fixtures,
        "evidence/sources",
        "evidence-memory",
        SOURCES,
    )
}

/// Lifecycle/decision suite.
pub fn lifecycle(
    root: &std::path::Path,
    fixtures: &[crate::cases::ResolvedFixture],
) -> Result<crate::summary::SuiteOutcome, crate::HarnessError> {
    load_and_run(
        root,
        fixtures,
        "evidence/lifecycle",
        "evidence-memory",
        LIFECYCLE,
    )
}

/// Time/scope suite.
pub fn time(
    root: &std::path::Path,
    fixtures: &[crate::cases::ResolvedFixture],
) -> Result<crate::summary::SuiteOutcome, crate::HarnessError> {
    load_and_run(root, fixtures, "evidence/time", "evidence-memory", TIME)
}

/// Support/ancestry suite.
pub fn support(
    root: &std::path::Path,
    fixtures: &[crate::cases::ResolvedFixture],
) -> Result<crate::summary::SuiteOutcome, crate::HarnessError> {
    load_and_run(
        root,
        fixtures,
        "evidence/support",
        "evidence-memory",
        SUPPORT,
    )
}

/// Explanation suite.
pub fn explanation(
    root: &std::path::Path,
    fixtures: &[crate::cases::ResolvedFixture],
) -> Result<crate::summary::SuiteOutcome, crate::HarnessError> {
    load_and_run(
        root,
        fixtures,
        "evidence/explanation",
        "evidence-memory",
        EXPLANATION,
    )
}
