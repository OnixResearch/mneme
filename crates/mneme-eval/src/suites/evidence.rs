//! Behavioral suites for attributed evidence memory.
//!
//! Each case builds a real workspace, records records through the memory
//! coordinator, and inspects the production policy view. Failures carry the
//! policy or store message; no fixture replaces the real store.
#![allow(unknown_lints, no_unwrap)]
// documented boundary allowance

// Octet structural exception: domain-qualified names and macro-only imports are intentional

// Cases construct constant scopes, timestamps, and spans; a failure here is a
// harness defect that the case's own assertions would expose.
// test/fixture code fails by panic, not a production path
#![allow(clippy::expect_used)]

fn scope() -> mneme_core::ScopeId {
    mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "cedar").expect("scope")
}

fn rid(byte: u8) -> mneme_core::RecordId {
    mneme_core::RecordId::from_bytes([byte; 16])
}

fn rev(byte: u8) -> mneme_core::RevisionId {
    mneme_core::RevisionId::from_bytes([byte; 16])
}

const SOURCE_ID: mneme_core::RecordId = mneme_core::RecordId::from_bytes([0x02; 16]);
const SOURCE_REV: mneme_core::RevisionId = mneme_core::RevisionId::from_bytes([0x52; 16]);

fn store_text(error: mneme_store::Failure) -> String {
    error.to_string()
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
    related: &'a [mneme_core::Reference],
}

impl Harness {
    fn new(source: &[u8]) -> Result<Self, String> {
        let temp = tempfile::tempdir().map_err(|error| error.to_string())?;
        let mut workspace = mneme_store::Workspace::create(
            temp.path(),
            mneme_store::WorkspaceConfig {
                clock: Box::new(mneme_store::FixedClock::new(
                    mneme_core::Timestamp::from_nanos(1_000),
                )),
                faults: Box::new(mneme_store::NoFaults),
            },
        )
        .map_err(store_text)?;
        {
            let mut memory = mneme_memory::Engine::new(&mut workspace);
            let entity = mneme_store::RecordDraft {
                schema_version: 1,
                kind: mneme_core::RecordKind::Entity,
                record_id: mneme_core::fixtures::entity_id(),
                revision_id: rev(0x0b),
                predecessor: None,
                scope: scope(),
                payload: mneme_core::fixtures::entity().payload,
            };
            memory
                .commit(batch("entity", vec![entity], Vec::new()))
                .map_err(|error| error.to_string())?;
            let (source, blob) = mneme_memory::build_source(
                SOURCE_ID,
                SOURCE_REV,
                &scope(),
                mneme_memory::SourceOptions {
                    bytes: source,
                    media_type: "text/asciidoc",
                    entity: Some(mneme_core::fixtures::entity_id()),
                    path_hint: Some("project.adoc"),
                },
            )
            .map_err(|error| error.to_string())?;
            memory
                .commit(batch("source", vec![source], vec![blob]))
                .map_err(|error| error.to_string())?;
        }
        Ok(Harness { temp, workspace })
    }

    fn commit(
        &mut self,
        key: &str,
        records: Vec<mneme_store::RecordDraft>,
        sources: Vec<mneme_store::SourceBlobDraft>,
    ) -> Result<(), String> {
        let scope = records
            .first()
            .map(|record| record.scope.clone())
            .unwrap_or_else(scope);
        let mut memory = mneme_memory::Engine::new(&mut self.workspace);
        memory
            .commit(mneme_memory::Batch {
                actor: "evaluation-runner".to_owned(),
                scope,
                idempotency_key: key.to_owned(),
                records,
                source_blobs: sources,
                publications: Vec::new(),
            })
            .map(|_| ())
            .map_err(|error| error.to_string())
    }

    fn propose(&mut self, options: ProposalOptions<'_>) -> Result<mneme_core::RecordId, String> {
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
        let evidence = mneme_memory::build_evidence(
            rid(evidence_byte),
            rev(evidence_byte + 1),
            &scope(),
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
            rev(assertion_byte + 1),
            &scope(),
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

    fn decide(&mut self, options: DecisionOptions<'_>) -> Result<(), String> {
        let DecisionOptions {
            key,
            assertion,
            lifecycle,
            decision_byte,
            kind,
            outcome,
            related,
        } = options;
        let base = self.workspace.current_revision().map_err(store_text)?;
        let current = latest(&self.workspace, assertion)?;
        let decision = mneme_memory::build_decision(
            rid(decision_byte),
            rev(decision_byte + 1),
            &scope(),
            mneme_memory::DecisionOptions {
                kind,
                target: assertion,
                actor: "policy actor",
                policy: "evaluation-policy/v1",
                input_revision: base,
                outcome,
                rationale: "explicit evaluation decision",
                evidence: &[],
                related,
            },
        );
        let revision = mneme_memory::build_assertion_revision(
            &current,
            rev(decision_byte + 2),
            lifecycle,
            mneme_core::Reference::local(rid(decision_byte), mneme_core::RecordKind::Decision),
            None,
        );
        self.commit(key, vec![decision, revision], Vec::new())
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
            rev(assertion_byte + 1),
            &scope(),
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
        self.commit(key, vec![assertion], Vec::new())?;
        Ok(rid(assertion_byte))
    }
}

fn latest(
    workspace: &mneme_store::Workspace,
    record: mneme_core::RecordId,
) -> Result<mneme_core::RecordEnvelope, String> {
    workspace
        .record_revisions(record)
        .map_err(store_text)?
        .last()
        .cloned()
        .ok_or_else(|| format!("record {record} has no revisions"))
}

fn batch(
    key: &str,
    records: Vec<mneme_store::RecordDraft>,
    sources: Vec<mneme_store::SourceBlobDraft>,
) -> mneme_memory::Batch {
    mneme_memory::Batch {
        actor: "evaluation-runner".to_owned(),
        scope: scope(),
        idempotency_key: key.to_owned(),
        records,
        source_blobs: sources,
        publications: Vec::new(),
    }
}

fn belief_view(at: &str) -> mneme_memory::BeliefView {
    mneme_memory::BeliefView {
        scope: scope(),
        at: mneme_core::Timestamp::parse(at).expect("timestamp"),
        include_hypothetical: false,
        include_disputed: false,
    }
}

fn run_sources(root: &std::path::Path, case: &crate::cases::Case) -> Result<(), String> {
    let source_file = case
        .source_files
        .as_ref()
        .and_then(|files| files.first())
        .ok_or_else(|| "source file is missing".to_owned())?;
    let bytes = crate::suites::load_fixture_bytes(root, source_file)?;
    let mut harness = Harness::new(&bytes)?;
    match case.expect.as_str() {
        "exact-span" => exact_span(&bytes, &mut harness),
        "invalid-span" => invalid_span(&mut harness),
        "source-change" => source_change(bytes, harness),
        other => Err(format!("unknown evidence/sources expectation {other:?}")),
    }
}

fn exact_span(bytes: &[u8], harness: &mut Harness) -> Result<(), String> {
    let sqlite = bytes
        .windows(6)
        .position(|window| window == b"SQLite")
        .ok_or_else(|| "fixture lacks SQLite".to_owned())? as u64;
    let assertion = harness.propose(ProposalOptions {
        key: "proposal",
        evidence_byte: 0x10,
        assertion_byte: 0x20,
        predicate: "storage-engine",
        value: "SQLite",
        valid_time: mneme_core::ValidTime::always(),
        span: Some(mneme_core::SourceSpan::new(sqlite, sqlite + 5).expect("span")),
        extraction: None,
    })?;
    harness.decide(DecisionOptions {
        key: "accept",
        assertion,
        lifecycle: mneme_core::Lifecycle::Accepted,
        decision_byte: 0x30,
        kind: mneme_memory::DecisionKind::Acceptance,
        outcome: "accepted",
        related: &[],
    })?;
    let memory = mneme_memory::Engine::new(&mut harness.workspace);
    let explanation = memory
        .explain(
            assertion,
            mneme_memory::Policy {
                max_explanation_nodes: 64,
                max_excerpt_bytes: 4096,
            },
        )
        .map_err(|error| error.to_string())?;
    let excerpt = explanation.evidence[0]
        .excerpt
        .as_ref()
        .ok_or_else(|| "no excerpt".to_owned())?;
    if excerpt.bytes != b"SQLite" {
        return Err(format!("unexpected excerpt {:?}", excerpt.bytes));
    }
    Ok(())
}

fn invalid_span(harness: &mut Harness) -> Result<(), String> {
    let before = harness.workspace.status().map_err(store_text)?;
    let error = harness
        .propose(ProposalOptions {
            key: "bad-span",
            evidence_byte: 0x10,
            assertion_byte: 0x20,
            predicate: "storage-engine",
            value: "SQLite",
            valid_time: mneme_core::ValidTime::always(),
            span: Some(mneme_core::SourceSpan::new(0, 10_000).expect("span")),
            extraction: None,
        })
        .expect_err("span must fail");
    if !error.contains("beyond") {
        return Err(error);
    }
    let after = harness.workspace.status().map_err(store_text)?;
    if after.sequence != before.sequence {
        return Err("an invalid span advanced the revision".to_owned());
    }
    Ok(())
}

fn source_change(bytes: Vec<u8>, mut harness: Harness) -> Result<(), String> {
    let sqlite = bytes
        .windows(6)
        .position(|window| window == b"SQLite")
        .ok_or_else(|| "fixture lacks SQLite".to_owned())? as u64;
    let assertion = harness.propose(ProposalOptions {
        key: "proposal",
        evidence_byte: 0x10,
        assertion_byte: 0x20,
        predicate: "storage-engine",
        value: "SQLite",
        valid_time: mneme_core::ValidTime::always(),
        span: Some(mneme_core::SourceSpan::new(sqlite, sqlite + 5).expect("span")),
        extraction: None,
    })?;
    harness.decide(DecisionOptions {
        key: "accept",
        assertion,
        lifecycle: mneme_core::Lifecycle::Accepted,
        decision_byte: 0x30,
        kind: mneme_memory::DecisionKind::Acceptance,
        outcome: "accepted",
        related: &[],
    })?;
    let changed = String::from_utf8_lossy(&bytes).replace("SQLite", "LMDB");
    let (mut source, blob) = mneme_memory::build_source(
        SOURCE_ID,
        rev(0x53),
        &scope(),
        mneme_memory::SourceOptions {
            bytes: changed.as_bytes(),
            media_type: "text/asciidoc",
            entity: Some(mneme_core::fixtures::entity_id()),
            path_hint: Some("project.adoc"),
        },
    )
    .map_err(|error| error.to_string())?;
    source.predecessor = Some(SOURCE_REV);
    harness.commit("source-v2", vec![source], vec![blob])?;
    let memory = mneme_memory::Engine::new(&mut harness.workspace);
    let explanation = memory
        .explain(
            assertion,
            mneme_memory::Policy {
                max_explanation_nodes: 64,
                max_excerpt_bytes: 4096,
            },
        )
        .map_err(|error| error.to_string())?;
    let excerpt = explanation.evidence[0]
        .excerpt
        .as_ref()
        .ok_or_else(|| "no pinned excerpt".to_owned())?;
    if excerpt.bytes != b"SQLite" {
        return Err("explanation quoted the changed source".to_owned());
    }
    Ok(())
}

fn run_lifecycle(root: &std::path::Path, case: &crate::cases::Case) -> Result<(), String> {
    let source_file = case
        .source_files
        .as_ref()
        .and_then(|files| files.first())
        .ok_or_else(|| "source file is missing".to_owned())?;
    let bytes = crate::suites::load_fixture_bytes(root, source_file)?;
    let mut harness = Harness::new(&bytes)?;
    match case.expect.as_str() {
        "proposal" => proposal(&mut harness),
        "acceptance" => acceptance(&mut harness),
        "temporal-correction-preserves-lineage" => temporal_correction(&mut harness),
        "extraction-lineage" => extraction_lineage(harness),
        other => Err(format!("unknown evidence/lifecycle expectation {other:?}")),
    }
}

fn proposal(harness: &mut Harness) -> Result<(), String> {
    let assertion = harness.propose(ProposalOptions {
        key: "proposal",
        evidence_byte: 0x10,
        assertion_byte: 0x20,
        predicate: "storage-engine",
        value: "SQLite",
        valid_time: mneme_core::ValidTime::always(),
        span: None,
        extraction: None,
    })?;
    let memory = mneme_memory::Engine::new(&mut harness.workspace);
    let view = belief_view("2026-11-10T00:00:00Z");
    if !memory.beliefs(&view).map_err(|e| e.to_string())?.is_empty() {
        return Err("a proposed claim appeared as accepted belief".to_owned());
    }
    for _ in 0..3 {
        let explanation = memory
            .explain(
                assertion,
                mneme_memory::Policy {
                    max_explanation_nodes: 64,
                    max_excerpt_bytes: 4096,
                },
            )
            .map_err(|e| e.to_string())?;
        if explanation.assertion.lifecycle != mneme_core::Lifecycle::Proposed {
            return Err("retrieval promoted the proposed claim".to_owned());
        }
    }
    Ok(())
}

fn acceptance(harness: &mut Harness) -> Result<(), String> {
    let assertion = harness.propose(ProposalOptions {
        key: "proposal",
        evidence_byte: 0x10,
        assertion_byte: 0x20,
        predicate: "storage-engine",
        value: "SQLite",
        valid_time: mneme_core::ValidTime::always(),
        span: None,
        extraction: None,
    })?;
    harness.decide(DecisionOptions {
        key: "accept",
        assertion,
        lifecycle: mneme_core::Lifecycle::Accepted,
        decision_byte: 0x30,
        kind: mneme_memory::DecisionKind::Acceptance,
        outcome: "accepted",
        related: &[],
    })?;
    let memory = mneme_memory::Engine::new(&mut harness.workspace);
    let beliefs = memory
        .beliefs(&belief_view("2026-11-10T00:00:00Z"))
        .map_err(|e| e.to_string())?;
    if beliefs.len() != 1 || beliefs[0].lifecycle != mneme_core::Lifecycle::Accepted {
        return Err("explicit acceptance did not enter the belief view".to_owned());
    }
    Ok(())
}

fn temporal_correction(harness: &mut Harness) -> Result<(), String> {
    let assertion = harness.propose(ProposalOptions {
        key: "proposal",
        evidence_byte: 0x10,
        assertion_byte: 0x20,
        predicate: "storage-engine",
        value: "SQLite",
        valid_time: mneme_core::ValidTime::always(),
        span: None,
        extraction: None,
    })?;
    harness.decide(DecisionOptions {
        key: "accept",
        assertion,
        lifecycle: mneme_core::Lifecycle::Accepted,
        decision_byte: 0x30,
        kind: mneme_memory::DecisionKind::Acceptance,
        outcome: "accepted",
        related: &[],
    })?;
    let accepted = latest(&harness.workspace, assertion)?;
    let mut corrected = mneme_memory::build_assertion_revision(
        &accepted,
        rev(0x23),
        mneme_core::Lifecycle::Accepted,
        mneme_core::Reference::local(rid(0x32), mneme_core::RecordKind::Decision),
        None,
    );
    corrected.payload.insert(
        mneme_core::Symbol::from("value"),
        mneme_core::Value::string("LMDB"),
    );
    corrected.payload.insert(
        mneme_core::Symbol::from("valid-time"),
        mneme_core::ValidTime::between(
            mneme_core::Timestamp::parse("2020-01-01T00:00:00Z").expect("start"),
            mneme_core::Timestamp::parse("2021-01-01T00:00:00Z").expect("end"),
        )
        .expect("interval")
        .to_value(),
    );
    let base = harness.workspace.current_revision().map_err(store_text)?;
    let decision = mneme_memory::build_decision(
        rid(0x32),
        rev(0x33),
        &scope(),
        mneme_memory::DecisionOptions {
            kind: mneme_memory::DecisionKind::Acceptance,
            target: assertion,
            actor: "policy actor",
            policy: "correction-policy/v1",
            input_revision: base,
            outcome: "accepted",
            rationale: "corrected after review",
            evidence: &[],
            related: &[],
        },
    );
    harness.commit("correction", vec![decision, corrected], Vec::new())?;
    let memory = mneme_memory::Engine::new(&mut harness.workspace);
    let revisions = memory.revisions(assertion).map_err(|e| e.to_string())?;
    assert_correction_history(assertion, memory, revisions)?;
    Ok(())
}

fn assert_correction_history(
    assertion: mneme_core::RecordId,
    memory: mneme_memory::Engine<'_>,
    revisions: Vec<mneme_core::RecordEnvelope>,
) -> Result<(), String> {
    if revisions.len() != 3
        || revisions[0].payload.get("value") != Some(&mneme_core::Value::string("SQLite"))
        || revisions[0].payload.get("valid-time")
            != Some(&mneme_core::ValidTime::always().to_value())
    {
        return Err("correction rewrote prior assertion history".to_owned());
    }
    let corrected_beliefs = memory
        .beliefs(&mneme_memory::BeliefView {
            scope: scope(),
            at: mneme_core::Timestamp::parse("2020-06-01T00:00:00Z").expect("historical"),
            include_hypothetical: false,
            include_disputed: false,
        })
        .map_err(|e| e.to_string())?;
    if corrected_beliefs.len() != 1
        || corrected_beliefs[0].value != mneme_core::Value::string("LMDB")
    {
        return Err("current view did not select the corrected value".to_owned());
    }
    if !memory
        .beliefs(&mneme_memory::BeliefView {
            scope: scope(),
            at: mneme_core::Timestamp::parse("2022-01-01T00:00:00Z").expect("after"),
            include_hypothetical: false,
            include_disputed: false,
        })
        .map_err(|e| e.to_string())?
        .is_empty()
    {
        return Err("correction ignored its bounded validity".to_owned());
    }
    let explanation = memory
        .explain(
            assertion,
            mneme_memory::Policy {
                max_explanation_nodes: 64,
                max_excerpt_bytes: 4096,
            },
        )
        .map_err(|e| e.to_string())?;
    if explanation.decisions.len() < 2
        || explanation.evidence[0].availability != mneme_memory::SourceAvailability::Retained
    {
        return Err("correction lost its decision lineage or evidence".to_owned());
    }
    Ok(())
}

fn extraction_lineage(mut harness: Harness) -> Result<(), String> {
    let evidence = mneme_memory::build_evidence(
        rid(0x10),
        rev(0x11),
        &scope(),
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
        &scope(),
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
    let error = harness
        .commit("extraction", vec![evidence, assertion], Vec::new())
        .expect_err("missing extraction lineage");
    if !error.contains("extraction lineage") {
        return Err(error);
    }
    Ok(())
}

fn run_time(root: &std::path::Path, case: &crate::cases::Case) -> Result<(), String> {
    let source_file = case
        .source_files
        .as_ref()
        .and_then(|files| files.first())
        .ok_or_else(|| "source file is missing".to_owned())?;
    let bytes = crate::suites::load_fixture_bytes(root, source_file)?;
    let mut harness = Harness::new(&bytes)?;
    match case.expect.as_str() {
        "future" => future(&mut harness),
        "hypothesis" => hypothesis(harness),
        other => Err(format!("unknown evidence/time expectation {other:?}")),
    }
}

fn future(harness: &mut Harness) -> Result<(), String> {
    let future = mneme_core::Timestamp::parse("2030-01-01T00:00:00Z").expect("future");
    let assertion = harness.propose(ProposalOptions {
        key: "future",
        evidence_byte: 0x10,
        assertion_byte: 0x20,
        predicate: "future-change",
        value: "scheduled",
        valid_time: mneme_core::ValidTime::since(future),
        span: None,
        extraction: None,
    })?;
    harness.decide(DecisionOptions {
        key: "future-accept",
        assertion,
        lifecycle: mneme_core::Lifecycle::Accepted,
        decision_byte: 0x30,
        kind: mneme_memory::DecisionKind::Acceptance,
        outcome: "accepted",
        related: &[],
    })?;
    let memory = mneme_memory::Engine::new(&mut harness.workspace);
    if !memory
        .beliefs(&belief_view("2026-11-10T00:00:00Z"))
        .map_err(|e| e.to_string())?
        .is_empty()
    {
        return Err("a future-effective claim answered today's view".to_owned());
    }
    let later = mneme_memory::BeliefView {
        scope: scope(),
        at: future,
        include_hypothetical: false,
        include_disputed: false,
    };
    if memory.beliefs(&later).map_err(|e| e.to_string())?.len() != 1 {
        return Err("a future-effective claim was absent from its own validity".to_owned());
    }
    Ok(())
}

fn hypothesis(mut harness: Harness) -> Result<(), String> {
    let hypothesis_scope =
        mneme_core::ScopeId::new(mneme_core::ScopeClass::Hypothesis, "eval-plan").expect("scope");
    let evidence = mneme_memory::build_evidence(
        rid(0x10),
        rev(0x11),
        &hypothesis_scope,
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
        &hypothesis_scope,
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
    let mut memory = mneme_memory::Engine::new(&mut harness.workspace);
    memory
        .commit(mneme_memory::Batch {
            actor: "evaluation-runner".to_owned(),
            scope: hypothesis_scope.clone(),
            idempotency_key: "hypothesis".to_owned(),
            records: vec![evidence, assertion],
            source_blobs: Vec::new(),
            publications: Vec::new(),
        })
        .map_err(|e| e.to_string())?;
    let memory = mneme_memory::Engine::new(&mut harness.workspace);
    if !memory
        .beliefs(&belief_view("2026-11-10T00:00:00Z"))
        .map_err(|e| e.to_string())?
        .is_empty()
    {
        return Err("hypothesis leaked into the project view".to_owned());
    }
    Ok(())
}

fn run_support(root: &std::path::Path, case: &crate::cases::Case) -> Result<(), String> {
    let source_file = case
        .source_files
        .as_ref()
        .and_then(|files| files.first())
        .ok_or_else(|| "source file is missing".to_owned())?;
    let bytes = crate::suites::load_fixture_bytes(root, source_file)?;
    let mut harness = Harness::new(&bytes)?;
    match case.expect.as_str() {
        "derivations" => derivations(&mut harness),
        "cycles" => cycles(&mut harness),
        "corroboration" => corroboration(&mut harness),
        "conflicts" => conflicts(harness),
        other => Err(format!("unknown evidence/support expectation {other:?}")),
    }
}

fn derivations(harness: &mut Harness) -> Result<(), String> {
    let premise_one = harness.propose(ProposalOptions {
        key: "p1",
        evidence_byte: 0x10,
        assertion_byte: 0x20,
        predicate: "premise-one",
        value: "yes",
        valid_time: mneme_core::ValidTime::always(),
        span: None,
        extraction: None,
    })?;
    let premise_two = harness.propose(ProposalOptions {
        key: "p2",
        evidence_byte: 0x12,
        assertion_byte: 0x24,
        predicate: "premise-two",
        value: "yes",
        valid_time: mneme_core::ValidTime::always(),
        span: None,
        extraction: None,
    })?;
    let premise_three = harness.propose(ProposalOptions {
        key: "p3",
        evidence_byte: 0x14,
        assertion_byte: 0x28,
        predicate: "premise-three",
        value: "yes",
        valid_time: mneme_core::ValidTime::always(),
        span: None,
        extraction: None,
    })?;
    harness.decide(DecisionOptions {
        key: "p1a",
        assertion: premise_one,
        lifecycle: mneme_core::Lifecycle::Accepted,
        decision_byte: 0x30,
        kind: mneme_memory::DecisionKind::Acceptance,
        outcome: "accepted",
        related: &[],
    })?;
    harness.decide(DecisionOptions {
        key: "p2a",
        assertion: premise_two,
        lifecycle: mneme_core::Lifecycle::Accepted,
        decision_byte: 0x32,
        kind: mneme_memory::DecisionKind::Acceptance,
        outcome: "accepted",
        related: &[],
    })?;
    harness.decide(DecisionOptions {
        key: "p3a",
        assertion: premise_three,
        lifecycle: mneme_core::Lifecycle::Accepted,
        decision_byte: 0x34,
        kind: mneme_memory::DecisionKind::Acceptance,
        outcome: "accepted",
        related: &[],
    })?;
    let conclusion = accept_conclusion(harness)?;
    retraction_lineage(
        harness,
        [premise_one, premise_two, premise_three],
        conclusion,
    )?;
    Ok(())
}

fn accept_conclusion(harness: &mut Harness) -> Result<mneme_core::RecordId, String> {
    let conclusion = harness.propose_bare("conclusion", 0x2c, "conclusion", "derived")?;
    harness.decide(DecisionOptions {
        key: "conclusion-a",
        assertion: conclusion,
        lifecycle: mneme_core::Lifecycle::Accepted,
        decision_byte: 0x36,
        kind: mneme_memory::DecisionKind::Acceptance,
        outcome: "accepted",
        related: &[],
    })?;
    Ok(conclusion)
}

fn retraction_lineage(
    harness: &mut Harness,
    premises: [mneme_core::RecordId; 3],
    conclusion: mneme_core::RecordId,
) -> Result<(), String> {
    let base = harness.workspace.current_revision().map_err(store_text)?;
    let derivation_one = mneme_memory::build_derivation(
        rid(0x40),
        rev(0x41),
        &scope(),
        mneme_memory::DerivationOptions {
            conclusion,
            premises: &[
                mneme_core::Reference::local(premises[0], mneme_core::RecordKind::Assertion),
                mneme_core::Reference::local(premises[1], mneme_core::RecordKind::Assertion),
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
        &scope(),
        mneme_memory::DerivationOptions {
            conclusion,
            premises: &[mneme_core::Reference::local(
                premises[2],
                mneme_core::RecordKind::Assertion,
            )],
            rule_id: "eval-rule-alt",
            rule_version: 1,
            evaluation_revision: base,
            completeness: "complete",
        },
    );
    harness.commit(
        "derivations",
        vec![derivation_one, derivation_two],
        Vec::new(),
    )?;
    harness.decide(DecisionOptions {
        key: "retract-p1",
        assertion: premises[0],
        lifecycle: mneme_core::Lifecycle::Retracted,
        decision_byte: 0x38,
        kind: mneme_memory::DecisionKind::Retraction,
        outcome: "retracted",
        related: &[],
    })?;
    let memory = mneme_memory::Engine::new(&mut harness.workspace);
    let view = memory.view().map_err(|e| e.to_string())?;
    if !view.assertion_eligible(conclusion) {
        return Err("the surviving independent premise lost support".to_owned());
    }
    let alternatives = view
        .derivation_alternatives(conclusion)
        .map_err(|e| e.to_string())?;
    if alternatives
        .iter()
        .filter(|alternative| alternative.eligible)
        .count()
        != 1
    {
        return Err("withdrawing one premise did not invalidate exactly one derivation".to_owned());
    }
    Ok(())
}

fn cycles(harness: &mut Harness) -> Result<(), String> {
    let first = harness.propose_bare("a", 0x20, "cycle-a", "a")?;
    let second = harness.propose_bare("b", 0x24, "cycle-b", "b")?;
    harness.decide(DecisionOptions {
        key: "a-accept",
        assertion: first,
        lifecycle: mneme_core::Lifecycle::Accepted,
        decision_byte: 0x30,
        kind: mneme_memory::DecisionKind::Acceptance,
        outcome: "accepted",
        related: &[],
    })?;
    harness.decide(DecisionOptions {
        key: "b-accept",
        assertion: second,
        lifecycle: mneme_core::Lifecycle::Accepted,
        decision_byte: 0x32,
        kind: mneme_memory::DecisionKind::Acceptance,
        outcome: "accepted",
        related: &[],
    })?;
    let base = harness.workspace.current_revision().map_err(store_text)?;
    let derivation_a = mneme_memory::build_derivation(
        rid(0x40),
        rev(0x41),
        &scope(),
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
        &scope(),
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
    harness.commit("cycles", vec![derivation_a, derivation_b], Vec::new())?;
    let memory = mneme_memory::Engine::new(&mut harness.workspace);
    let view = memory.view().map_err(|e| e.to_string())?;
    if view.assertion_eligible(first) || view.assertion_eligible(second) {
        return Err("a pure support cycle qualified as support".to_owned());
    }
    Ok(())
}

fn corroboration(harness: &mut Harness) -> Result<(), String> {
    let assertion_id = rid(0x20);
    let assertion = mneme_memory::build_proposed_assertion(
        assertion_id,
        rev(0x21),
        &scope(),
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
    let mut evidence = Vec::with_capacity(4);
    for (index, byte) in [0x10_u8, 0x12, 0x14].into_iter().enumerate() {
        let ancestry = if index == 0 {
            Vec::new()
        } else {
            vec![mneme_core::Reference::local(
                rid(0x10),
                mneme_core::RecordKind::Evidence,
            )]
        };
        evidence.push(mneme_memory::build_evidence(
            rid(byte),
            rev(byte + 1),
            &scope(),
            mneme_memory::EvidenceOptions {
                assertion: assertion_id,
                source: SOURCE_ID,
                source_revision: SOURCE_REV,
                span: Some(
                    mneme_core::SourceSpan::new(index as u64, index as u64 + 1).expect("span"),
                ),
                anchor: None,
                relation: mneme_memory::SupportRelation::Supports,
                origin: mneme_core::Origin::AuthoredStatement,
                ancestry: &ancestry,
            },
        ));
    }
    evidence.push(assertion);
    harness.commit("corroboration", evidence, Vec::new())?;
    harness.decide(DecisionOptions {
        key: "corroboration-accept",
        assertion: assertion_id,
        lifecycle: mneme_core::Lifecycle::Accepted,
        decision_byte: 0x30,
        kind: mneme_memory::DecisionKind::Acceptance,
        outcome: "accepted",
        related: &[],
    })?;
    assert_corroboration(harness, assertion_id)?;
    Ok(())
}

fn assert_corroboration(
    harness: &mut Harness,
    assertion_id: mneme_core::RecordId,
) -> Result<(), String> {
    let memory = mneme_memory::Engine::new(&mut harness.workspace);
    let corroboration = memory
        .view()
        .map_err(|e| e.to_string())?
        .corroboration(assertion_id)
        .map_err(|e| e.to_string())?;
    if corroboration.independent_supports != 1 || !corroboration.shared_ancestry {
        return Err(format!("unexpected corroboration {corroboration:?}"));
    }
    Ok(())
}

fn conflicts(mut harness: Harness) -> Result<(), String> {
    let first = harness.propose(ProposalOptions {
        key: "first",
        evidence_byte: 0x10,
        assertion_byte: 0x20,
        predicate: "storage-engine",
        value: "SQLite",
        valid_time: mneme_core::ValidTime::always(),
        span: None,
        extraction: None,
    })?;
    let second = harness.propose(ProposalOptions {
        key: "second",
        evidence_byte: 0x12,
        assertion_byte: 0x24,
        predicate: "storage-engine",
        value: "LMDB",
        valid_time: mneme_core::ValidTime::always(),
        span: None,
        extraction: None,
    })?;
    harness.decide(DecisionOptions {
        key: "first-a",
        assertion: first,
        lifecycle: mneme_core::Lifecycle::Accepted,
        decision_byte: 0x30,
        kind: mneme_memory::DecisionKind::Acceptance,
        outcome: "accepted",
        related: &[],
    })?;
    harness.decide(DecisionOptions {
        key: "second-a",
        assertion: second,
        lifecycle: mneme_core::Lifecycle::Accepted,
        decision_byte: 0x32,
        kind: mneme_memory::DecisionKind::Acceptance,
        outcome: "accepted",
        related: &[],
    })?;
    let memory = mneme_memory::Engine::new(&mut harness.workspace);
    let conflicts = memory
        .conflicts(&belief_view("2026-11-10T00:00:00Z"))
        .map_err(|e| e.to_string())?;
    if conflicts.len() != 1 || conflicts[0].assertions.len() != 2 {
        return Err("incompatible claims were not reported".to_owned());
    }
    Ok(())
}

fn run_explanation(root: &std::path::Path, case: &crate::cases::Case) -> Result<(), String> {
    let source_file = case
        .source_files
        .as_ref()
        .and_then(|files| files.first())
        .ok_or_else(|| "source file is missing".to_owned())?;
    let bytes = crate::suites::load_fixture_bytes(root, source_file)?;
    let mut harness = Harness::new(&bytes)?;
    match case.expect.as_str() {
        "pruned" => pruned(&bytes, &mut harness),
        "corrupt" => corrupt(bytes, &mut harness),
        "bounded" => bounded(harness),
        other => Err(format!(
            "unknown evidence/explanation expectation {other:?}"
        )),
    }
}

fn pruned(bytes: &[u8], harness: &mut Harness) -> Result<(), String> {
    let assertion = harness.propose(ProposalOptions {
        key: "proposal",
        evidence_byte: 0x10,
        assertion_byte: 0x20,
        predicate: "storage-engine",
        value: "SQLite",
        valid_time: mneme_core::ValidTime::always(),
        span: Some(
            mneme_core::SourceSpan::new(
                bytes
                    .windows(6)
                    .position(|window| window == b"SQLite")
                    .ok_or_else(|| "fixture".to_owned())? as u64,
                bytes
                    .windows(6)
                    .position(|window| window == b"SQLite")
                    .ok_or_else(|| "fixture".to_owned())? as u64
                    + 5,
            )
            .map_err(|error| error.to_string())?,
        ),
        extraction: None,
    })?;
    harness.decide(DecisionOptions {
        key: "accept",
        assertion,
        lifecycle: mneme_core::Lifecycle::Accepted,
        decision_byte: 0x30,
        kind: mneme_memory::DecisionKind::Acceptance,
        outcome: "accepted",
        related: &[],
    })?;
    let mut pruned = mneme_memory::build_unavailable_source(
        SOURCE_ID,
        rev(0x53),
        &scope(),
        mneme_memory::UnavailableSourceOptions {
            reason: "raw bytes pruned under policy",
            availability: "pruned",
            entity: Some(mneme_core::fixtures::entity_id()),
            path_hint: Some("project.adoc"),
        },
    );
    pruned.predecessor = Some(SOURCE_REV);
    harness.commit("prune", vec![pruned], Vec::new())?;
    let memory = mneme_memory::Engine::new(&mut harness.workspace);
    let explanation = memory
        .explain(
            assertion,
            mneme_memory::Policy {
                max_explanation_nodes: 64,
                max_excerpt_bytes: 4096,
            },
        )
        .map_err(|e| e.to_string())?;
    if explanation.evidence[0].excerpt.is_some() {
        return Err("a pruned source produced an excerpt".to_owned());
    }
    if explanation.evidence[0].availability != mneme_memory::SourceAvailability::Pruned {
        return Err("pruned availability was not reported".to_owned());
    }
    Ok(())
}

fn corrupt(bytes: Vec<u8>, harness: &mut Harness) -> Result<(), String> {
    let assertion = harness.propose(ProposalOptions {
        key: "proposal",
        evidence_byte: 0x10,
        assertion_byte: 0x20,
        predicate: "storage-engine",
        value: "SQLite",
        valid_time: mneme_core::ValidTime::always(),
        span: None,
        extraction: None,
    })?;
    harness.decide(DecisionOptions {
        key: "accept",
        assertion,
        lifecycle: mneme_core::Lifecycle::Accepted,
        decision_byte: 0x30,
        kind: mneme_memory::DecisionKind::Acceptance,
        outcome: "accepted",
        related: &[],
    })?;
    let digest = mneme_core::ContentDigest::of_source_bytes(&bytes);
    let path = mneme_store::payload::blob_path(harness.temp.path(), digest);
    std::fs::remove_file(&path).map_err(|error| error.to_string())?;
    let memory = mneme_memory::Engine::new(&mut harness.workspace);
    let error = memory
        .explain(
            assertion,
            mneme_memory::Policy {
                max_explanation_nodes: 64,
                max_excerpt_bytes: 4096,
            },
        )
        .expect_err("corrupt source must fail explicitly");
    let message = error.to_string();
    if !message.contains("integrity") && !message.contains("missing committed blob") {
        return Err(message);
    }
    Ok(())
}

fn bounded(mut harness: Harness) -> Result<(), String> {
    let assertion = harness.propose(ProposalOptions {
        key: "proposal",
        evidence_byte: 0x10,
        assertion_byte: 0x20,
        predicate: "storage-engine",
        value: "SQLite",
        valid_time: mneme_core::ValidTime::always(),
        span: Some(mneme_core::SourceSpan::new(0, 3).expect("span")),
        extraction: None,
    })?;
    harness.decide(DecisionOptions {
        key: "accept",
        assertion,
        lifecycle: mneme_core::Lifecycle::Accepted,
        decision_byte: 0x30,
        kind: mneme_memory::DecisionKind::Acceptance,
        outcome: "accepted",
        related: &[],
    })?;
    let memory = mneme_memory::Engine::new(&mut harness.workspace);
    let explanation = memory
        .explain(
            assertion,
            mneme_memory::Policy {
                max_explanation_nodes: 1,
                max_excerpt_bytes: 2,
            },
        )
        .map_err(|e| e.to_string())?;
    if !explanation.truncated {
        return Err("node budget did not mark the explanation truncated".to_owned());
    }
    Ok(())
}

#[allow(unknown_lints)] // Octet structural exception: cohesive state-machine code; split tracked separately
fn load_and_run(
    root: &std::path::Path,
    fixtures: &[crate::cases::ResolvedFixture],
    suite: &str,
    capability: &str,
    run: fn(&std::path::Path, &crate::cases::Case) -> Result<(), String>,
) -> Result<crate::summary::SuiteOutcome, crate::HarnessError> {
    let mut outcomes = Vec::new();
    for fixture in fixtures {
        let cases = crate::suites::load_cases(&fixture.path, &fixture.entry.suite)?;
        outcomes.reserve(cases.len());
        for case in cases {
            outcomes.push(crate::suites::finish(&case, run(root, &case)));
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
        run_sources,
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
        run_lifecycle,
    )
}

/// Time/scope suite.
pub fn time(
    root: &std::path::Path,
    fixtures: &[crate::cases::ResolvedFixture],
) -> Result<crate::summary::SuiteOutcome, crate::HarnessError> {
    load_and_run(root, fixtures, "evidence/time", "evidence-memory", run_time)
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
        run_support,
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
        run_explanation,
    )
}
