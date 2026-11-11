//! Behavioral suites for attributed evidence memory.
//!
//! Each case builds a real workspace, records records through the memory
//! coordinator, and inspects the production policy view. Failures carry the
//! policy or store message; no fixture replaces the real store.
#![allow(unbounded_collection_growth)]
// Octet structural exception: domain-qualified names and macro-only imports are intentional

// Cases construct constant scopes, timestamps, and spans; a failure here is a
// harness defect that the case's own assertions would expose.
#![allow(no_unwrap)] // test/fixture code fails by panic, not a production path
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

fn store_text(error: mneme_store::StoreError) -> String {
    error.to_string()
}

struct Harness {
    temp: tempfile::TempDir,
    workspace: mneme_store::Workspace,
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
            let mut memory = mneme_memory::Memory::new(&mut workspace);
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
                source,
                "text/asciidoc",
                Some(mneme_core::fixtures::entity_id()),
                Some("project.adoc"),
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
        let mut memory = mneme_memory::Memory::new(&mut self.workspace);
        memory
            .commit(mneme_memory::MemoryBatch {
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

    #[allow(unknown_lints, clippy::too_many_arguments, too_many_parameters)]
    fn propose(
        &mut self,
        key: &str,
        evidence_byte: u8,
        assertion_byte: u8,
        predicate: &str,
        value: &str,
        valid_time: mneme_core::ValidTime,
        span: Option<mneme_core::SourceSpan>,
        extraction: Option<(&str, &str)>,
    ) -> Result<mneme_core::RecordId, String> {
        let origin = if extraction.is_some() {
            mneme_core::Origin::ModelExtraction
        } else {
            mneme_core::Origin::AuthoredStatement
        };
        let evidence = mneme_memory::build_evidence(
            rid(evidence_byte),
            rev(evidence_byte + 1),
            &scope(),
            rid(assertion_byte),
            SOURCE_ID,
            SOURCE_REV,
            span,
            Some("storage-decision"),
            mneme_memory::SupportRelation::Supports,
            origin,
            &[],
        );
        let assertion = mneme_memory::build_proposed_assertion(
            rid(assertion_byte),
            rev(assertion_byte + 1),
            &scope(),
            mneme_core::fixtures::entity_id(),
            predicate,
            mneme_core::Value::string(value),
            mneme_memory::Stance::Affirm,
            origin,
            "evaluation author",
            valid_time,
            &[mneme_core::Reference::local(
                rid(evidence_byte),
                mneme_core::RecordKind::Evidence,
            )],
            extraction,
            None,
        );
        self.commit(key, vec![evidence, assertion], Vec::new())?;
        Ok(rid(assertion_byte))
    }

    #[allow(unknown_lints, clippy::too_many_arguments, too_many_parameters)]
    fn decide(
        &mut self,
        key: &str,
        assertion: mneme_core::RecordId,
        lifecycle: mneme_core::Lifecycle,
        decision_byte: u8,
        kind: mneme_memory::DecisionKind,
        outcome: &str,
        related: &[mneme_core::Reference],
    ) -> Result<(), String> {
        let base = self.workspace.current_revision().map_err(store_text)?;
        let current = latest(&self.workspace, assertion)?;
        let decision = mneme_memory::build_decision(
            rid(decision_byte),
            rev(decision_byte + 1),
            &scope(),
            kind,
            assertion,
            "policy actor",
            "evaluation-policy/v1",
            base,
            outcome,
            "explicit evaluation decision",
            &[],
            related,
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
            mneme_core::fixtures::entity_id(),
            predicate,
            mneme_core::Value::string(value),
            mneme_memory::Stance::Affirm,
            mneme_core::Origin::AuthoredStatement,
            "evaluation author",
            mneme_core::ValidTime::always(),
            &[],
            None,
            None,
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
) -> mneme_memory::MemoryBatch {
    mneme_memory::MemoryBatch {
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

#[allow(unknown_lints, function_length)] // Octet structural exception: cohesive state-machine code; split tracked separately
fn run_sources(root: &std::path::Path, case: &crate::fixture::Case) -> Result<(), String> {
    let source_file = case
        .source_files
        .as_ref()
        .and_then(|files| files.first())
        .ok_or_else(|| "source file is missing".to_owned())?;
    let bytes = crate::suites::load_fixture_bytes(root, source_file)?;
    let mut harness = Harness::new(&bytes)?;
    match case.expect.as_str() {
        "exact-span" => {
            let sqlite = bytes
                .windows(6)
                .position(|window| window == b"SQLite")
                .ok_or_else(|| "fixture lacks SQLite".to_owned())? as u64;
            let assertion = harness.propose(
                "proposal",
                0x10,
                0x20,
                "storage-engine",
                "SQLite",
                mneme_core::ValidTime::always(),
                Some(mneme_core::SourceSpan::new(sqlite, sqlite + 5).expect("span")),
                None,
            )?;
            harness.decide(
                "accept",
                assertion,
                mneme_core::Lifecycle::Accepted,
                0x30,
                mneme_memory::DecisionKind::Acceptance,
                "accepted",
                &[],
            )?;
            let memory = mneme_memory::Memory::new(&mut harness.workspace);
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
        "invalid-span" => {
            let before = harness.workspace.status().map_err(store_text)?;
            let error = harness
                .propose(
                    "bad-span",
                    0x10,
                    0x20,
                    "storage-engine",
                    "SQLite",
                    mneme_core::ValidTime::always(),
                    Some(mneme_core::SourceSpan::new(0, 10_000).expect("span")),
                    None,
                )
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
        "source-change" => {
            let sqlite = bytes
                .windows(6)
                .position(|window| window == b"SQLite")
                .ok_or_else(|| "fixture lacks SQLite".to_owned())? as u64;
            let assertion = harness.propose(
                "proposal",
                0x10,
                0x20,
                "storage-engine",
                "SQLite",
                mneme_core::ValidTime::always(),
                Some(mneme_core::SourceSpan::new(sqlite, sqlite + 5).expect("span")),
                None,
            )?;
            harness.decide(
                "accept",
                assertion,
                mneme_core::Lifecycle::Accepted,
                0x30,
                mneme_memory::DecisionKind::Acceptance,
                "accepted",
                &[],
            )?;
            let changed = String::from_utf8_lossy(&bytes).replace("SQLite", "LMDB");
            let (mut source, blob) = mneme_memory::build_source(
                SOURCE_ID,
                rev(0x53),
                &scope(),
                changed.as_bytes(),
                "text/asciidoc",
                Some(mneme_core::fixtures::entity_id()),
                Some("project.adoc"),
            )
            .map_err(|error| error.to_string())?;
            source.predecessor = Some(SOURCE_REV);
            harness.commit("source-v2", vec![source], vec![blob])?;
            let memory = mneme_memory::Memory::new(&mut harness.workspace);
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
        other => Err(format!("unknown evidence/sources expectation {other:?}")),
    }
}

#[allow(unknown_lints, function_length)] // Octet structural exception: cohesive state-machine code; split tracked separately
fn run_lifecycle(root: &std::path::Path, case: &crate::fixture::Case) -> Result<(), String> {
    let source_file = case
        .source_files
        .as_ref()
        .and_then(|files| files.first())
        .ok_or_else(|| "source file is missing".to_owned())?;
    let bytes = crate::suites::load_fixture_bytes(root, source_file)?;
    let mut harness = Harness::new(&bytes)?;
    match case.expect.as_str() {
        "proposal" => {
            let assertion = harness.propose(
                "proposal",
                0x10,
                0x20,
                "storage-engine",
                "SQLite",
                mneme_core::ValidTime::always(),
                None,
                None,
            )?;
            let memory = mneme_memory::Memory::new(&mut harness.workspace);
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
        "acceptance" => {
            let assertion = harness.propose(
                "proposal",
                0x10,
                0x20,
                "storage-engine",
                "SQLite",
                mneme_core::ValidTime::always(),
                None,
                None,
            )?;
            harness.decide(
                "accept",
                assertion,
                mneme_core::Lifecycle::Accepted,
                0x30,
                mneme_memory::DecisionKind::Acceptance,
                "accepted",
                &[],
            )?;
            let memory = mneme_memory::Memory::new(&mut harness.workspace);
            let beliefs = memory
                .beliefs(&belief_view("2026-11-10T00:00:00Z"))
                .map_err(|e| e.to_string())?;
            if beliefs.len() != 1 || beliefs[0].lifecycle != mneme_core::Lifecycle::Accepted {
                return Err("explicit acceptance did not enter the belief view".to_owned());
            }
            Ok(())
        }
        "temporal-correction-preserves-lineage" => {
            let assertion = harness.propose(
                "proposal",
                0x10,
                0x20,
                "storage-engine",
                "SQLite",
                mneme_core::ValidTime::always(),
                None,
                None,
            )?;
            harness.decide(
                "accept",
                assertion,
                mneme_core::Lifecycle::Accepted,
                0x30,
                mneme_memory::DecisionKind::Acceptance,
                "accepted",
                &[],
            )?;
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
                mneme_memory::DecisionKind::Acceptance,
                assertion,
                "policy actor",
                "correction-policy/v1",
                base,
                "accepted",
                "corrected after review",
                &[],
                &[],
            );
            harness.commit("correction", vec![decision, corrected], Vec::new())?;
            let memory = mneme_memory::Memory::new(&mut harness.workspace);
            let revisions = memory.revisions(assertion).map_err(|e| e.to_string())?;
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
                || explanation.evidence[0].availability
                    != mneme_memory::SourceAvailability::Retained
            {
                return Err("correction lost its decision lineage or evidence".to_owned());
            }
            Ok(())
        }
        "extraction-lineage" => {
            let evidence = mneme_memory::build_evidence(
                rid(0x10),
                rev(0x11),
                &scope(),
                rid(0x20),
                SOURCE_ID,
                SOURCE_REV,
                None,
                Some("storage-decision"),
                mneme_memory::SupportRelation::Supports,
                mneme_core::Origin::ModelExtraction,
                &[],
            );
            let assertion = mneme_memory::build_proposed_assertion(
                rid(0x20),
                rev(0x21),
                &scope(),
                mneme_core::fixtures::entity_id(),
                "storage-engine",
                mneme_core::Value::string("SQLite"),
                mneme_memory::Stance::Affirm,
                mneme_core::Origin::ModelExtraction,
                "extractor",
                mneme_core::ValidTime::always(),
                &[mneme_core::Reference::local(
                    rid(0x10),
                    mneme_core::RecordKind::Evidence,
                )],
                None,
                None,
            );
            let error = harness
                .commit("extraction", vec![evidence, assertion], Vec::new())
                .expect_err("missing extraction lineage");
            if !error.contains("extraction lineage") {
                return Err(error);
            }
            Ok(())
        }
        other => Err(format!("unknown evidence/lifecycle expectation {other:?}")),
    }
}

#[allow(unknown_lints, function_length)] // Octet structural exception: cohesive state-machine code; split tracked separately
fn run_time(root: &std::path::Path, case: &crate::fixture::Case) -> Result<(), String> {
    let source_file = case
        .source_files
        .as_ref()
        .and_then(|files| files.first())
        .ok_or_else(|| "source file is missing".to_owned())?;
    let bytes = crate::suites::load_fixture_bytes(root, source_file)?;
    let mut harness = Harness::new(&bytes)?;
    match case.expect.as_str() {
        "future" => {
            let future = mneme_core::Timestamp::parse("2030-01-01T00:00:00Z").expect("future");
            let assertion = harness.propose(
                "future",
                0x10,
                0x20,
                "future-change",
                "scheduled",
                mneme_core::ValidTime::since(future),
                None,
                None,
            )?;
            harness.decide(
                "future-accept",
                assertion,
                mneme_core::Lifecycle::Accepted,
                0x30,
                mneme_memory::DecisionKind::Acceptance,
                "accepted",
                &[],
            )?;
            let memory = mneme_memory::Memory::new(&mut harness.workspace);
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
        "hypothesis" => {
            let hypothesis_scope =
                mneme_core::ScopeId::new(mneme_core::ScopeClass::Hypothesis, "eval-plan")
                    .expect("scope");
            let evidence = mneme_memory::build_evidence(
                rid(0x10),
                rev(0x11),
                &hypothesis_scope,
                rid(0x20),
                SOURCE_ID,
                SOURCE_REV,
                None,
                Some("storage-decision"),
                mneme_memory::SupportRelation::Supports,
                mneme_core::Origin::AuthoredStatement,
                &[],
            );
            let assertion = mneme_memory::build_proposed_assertion(
                rid(0x20),
                rev(0x21),
                &hypothesis_scope,
                mneme_core::fixtures::entity_id(),
                "device-state",
                mneme_core::Value::string("maybe-offline"),
                mneme_memory::Stance::Hypothesis,
                mneme_core::Origin::AuthoredStatement,
                "planner",
                mneme_core::ValidTime::always(),
                &[mneme_core::Reference::local(
                    rid(0x10),
                    mneme_core::RecordKind::Evidence,
                )],
                None,
                None,
            );
            let mut memory = mneme_memory::Memory::new(&mut harness.workspace);
            memory
                .commit(mneme_memory::MemoryBatch {
                    actor: "evaluation-runner".to_owned(),
                    scope: hypothesis_scope.clone(),
                    idempotency_key: "hypothesis".to_owned(),
                    records: vec![evidence, assertion],
                    source_blobs: Vec::new(),
                    publications: Vec::new(),
                })
                .map_err(|e| e.to_string())?;
            let memory = mneme_memory::Memory::new(&mut harness.workspace);
            if !memory
                .beliefs(&belief_view("2026-11-10T00:00:00Z"))
                .map_err(|e| e.to_string())?
                .is_empty()
            {
                return Err("hypothesis leaked into the project view".to_owned());
            }
            Ok(())
        }
        other => Err(format!("unknown evidence/time expectation {other:?}")),
    }
}

#[allow(unknown_lints, function_length)] // Octet structural exception: cohesive state-machine code; split tracked separately
fn run_support(root: &std::path::Path, case: &crate::fixture::Case) -> Result<(), String> {
    let source_file = case
        .source_files
        .as_ref()
        .and_then(|files| files.first())
        .ok_or_else(|| "source file is missing".to_owned())?;
    let bytes = crate::suites::load_fixture_bytes(root, source_file)?;
    let mut harness = Harness::new(&bytes)?;
    match case.expect.as_str() {
        "derivations" => {
            let premise_one = harness.propose(
                "p1",
                0x10,
                0x20,
                "premise-one",
                "yes",
                mneme_core::ValidTime::always(),
                None,
                None,
            )?;
            let premise_two = harness.propose(
                "p2",
                0x12,
                0x24,
                "premise-two",
                "yes",
                mneme_core::ValidTime::always(),
                None,
                None,
            )?;
            let premise_three = harness.propose(
                "p3",
                0x14,
                0x28,
                "premise-three",
                "yes",
                mneme_core::ValidTime::always(),
                None,
                None,
            )?;
            harness.decide(
                "p1a",
                premise_one,
                mneme_core::Lifecycle::Accepted,
                0x30,
                mneme_memory::DecisionKind::Acceptance,
                "accepted",
                &[],
            )?;
            harness.decide(
                "p2a",
                premise_two,
                mneme_core::Lifecycle::Accepted,
                0x32,
                mneme_memory::DecisionKind::Acceptance,
                "accepted",
                &[],
            )?;
            harness.decide(
                "p3a",
                premise_three,
                mneme_core::Lifecycle::Accepted,
                0x34,
                mneme_memory::DecisionKind::Acceptance,
                "accepted",
                &[],
            )?;
            let conclusion = harness.propose_bare("conclusion", 0x2c, "conclusion", "derived")?;
            harness.decide(
                "conclusion-a",
                conclusion,
                mneme_core::Lifecycle::Accepted,
                0x36,
                mneme_memory::DecisionKind::Acceptance,
                "accepted",
                &[],
            )?;
            let base = harness.workspace.current_revision().map_err(store_text)?;
            let derivation_one = mneme_memory::build_derivation(
                rid(0x40),
                rev(0x41),
                &scope(),
                conclusion,
                &[
                    mneme_core::Reference::local(premise_one, mneme_core::RecordKind::Assertion),
                    mneme_core::Reference::local(premise_two, mneme_core::RecordKind::Assertion),
                ],
                "eval-rule",
                1,
                base,
                "complete",
            );
            let derivation_two = mneme_memory::build_derivation(
                rid(0x42),
                rev(0x43),
                &scope(),
                conclusion,
                &[mneme_core::Reference::local(
                    premise_three,
                    mneme_core::RecordKind::Assertion,
                )],
                "eval-rule-alt",
                1,
                base,
                "complete",
            );
            harness.commit(
                "derivations",
                vec![derivation_one, derivation_two],
                Vec::new(),
            )?;
            harness.decide(
                "retract-p1",
                premise_one,
                mneme_core::Lifecycle::Retracted,
                0x38,
                mneme_memory::DecisionKind::Retraction,
                "retracted",
                &[],
            )?;
            let memory = mneme_memory::Memory::new(&mut harness.workspace);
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
                return Err(
                    "withdrawing one premise did not invalidate exactly one derivation".to_owned(),
                );
            }
            Ok(())
        }
        "cycles" => {
            let first = harness.propose_bare("a", 0x20, "cycle-a", "a")?;
            let second = harness.propose_bare("b", 0x24, "cycle-b", "b")?;
            harness.decide(
                "a-accept",
                first,
                mneme_core::Lifecycle::Accepted,
                0x30,
                mneme_memory::DecisionKind::Acceptance,
                "accepted",
                &[],
            )?;
            harness.decide(
                "b-accept",
                second,
                mneme_core::Lifecycle::Accepted,
                0x32,
                mneme_memory::DecisionKind::Acceptance,
                "accepted",
                &[],
            )?;
            let base = harness.workspace.current_revision().map_err(store_text)?;
            let derivation_a = mneme_memory::build_derivation(
                rid(0x40),
                rev(0x41),
                &scope(),
                first,
                &[mneme_core::Reference::local(
                    second,
                    mneme_core::RecordKind::Assertion,
                )],
                "cycle-rule",
                1,
                base,
                "complete",
            );
            let derivation_b = mneme_memory::build_derivation(
                rid(0x42),
                rev(0x43),
                &scope(),
                second,
                &[mneme_core::Reference::local(
                    first,
                    mneme_core::RecordKind::Assertion,
                )],
                "cycle-rule",
                1,
                base,
                "complete",
            );
            harness.commit("cycles", vec![derivation_a, derivation_b], Vec::new())?;
            let memory = mneme_memory::Memory::new(&mut harness.workspace);
            let view = memory.view().map_err(|e| e.to_string())?;
            if view.assertion_eligible(first) || view.assertion_eligible(second) {
                return Err("a pure support cycle qualified as support".to_owned());
            }
            Ok(())
        }
        "corroboration" => {
            let assertion_id = rid(0x20);
            let assertion = mneme_memory::build_proposed_assertion(
                assertion_id,
                rev(0x21),
                &scope(),
                mneme_core::fixtures::entity_id(),
                "corroborated",
                mneme_core::Value::string("yes"),
                mneme_memory::Stance::Affirm,
                mneme_core::Origin::AuthoredStatement,
                "author",
                mneme_core::ValidTime::always(),
                &[
                    mneme_core::Reference::local(rid(0x10), mneme_core::RecordKind::Evidence),
                    mneme_core::Reference::local(rid(0x12), mneme_core::RecordKind::Evidence),
                    mneme_core::Reference::local(rid(0x14), mneme_core::RecordKind::Evidence),
                ],
                None,
                None,
            );
            let mut evidence = Vec::new();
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
                    assertion_id,
                    SOURCE_ID,
                    SOURCE_REV,
                    Some(
                        mneme_core::SourceSpan::new(index as u64, index as u64 + 1).expect("span"),
                    ),
                    None,
                    mneme_memory::SupportRelation::Supports,
                    mneme_core::Origin::AuthoredStatement,
                    &ancestry,
                ));
            }
            evidence.push(assertion);
            harness.commit("corroboration", evidence, Vec::new())?;
            harness.decide(
                "corroboration-accept",
                assertion_id,
                mneme_core::Lifecycle::Accepted,
                0x30,
                mneme_memory::DecisionKind::Acceptance,
                "accepted",
                &[],
            )?;
            let memory = mneme_memory::Memory::new(&mut harness.workspace);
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
        "conflicts" => {
            let first = harness.propose(
                "first",
                0x10,
                0x20,
                "storage-engine",
                "SQLite",
                mneme_core::ValidTime::always(),
                None,
                None,
            )?;
            let second = harness.propose(
                "second",
                0x12,
                0x24,
                "storage-engine",
                "LMDB",
                mneme_core::ValidTime::always(),
                None,
                None,
            )?;
            harness.decide(
                "first-a",
                first,
                mneme_core::Lifecycle::Accepted,
                0x30,
                mneme_memory::DecisionKind::Acceptance,
                "accepted",
                &[],
            )?;
            harness.decide(
                "second-a",
                second,
                mneme_core::Lifecycle::Accepted,
                0x32,
                mneme_memory::DecisionKind::Acceptance,
                "accepted",
                &[],
            )?;
            let memory = mneme_memory::Memory::new(&mut harness.workspace);
            let conflicts = memory
                .conflicts(&belief_view("2026-11-10T00:00:00Z"))
                .map_err(|e| e.to_string())?;
            if conflicts.len() != 1 || conflicts[0].assertions.len() != 2 {
                return Err("incompatible claims were not reported".to_owned());
            }
            Ok(())
        }
        other => Err(format!("unknown evidence/support expectation {other:?}")),
    }
}

#[allow(unknown_lints, function_length)] // Octet structural exception: cohesive state-machine code; split tracked separately
fn run_explanation(root: &std::path::Path, case: &crate::fixture::Case) -> Result<(), String> {
    let source_file = case
        .source_files
        .as_ref()
        .and_then(|files| files.first())
        .ok_or_else(|| "source file is missing".to_owned())?;
    let bytes = crate::suites::load_fixture_bytes(root, source_file)?;
    let mut harness = Harness::new(&bytes)?;
    match case.expect.as_str() {
        "pruned" => {
            let assertion = harness.propose(
                "proposal",
                0x10,
                0x20,
                "storage-engine",
                "SQLite",
                mneme_core::ValidTime::always(),
                Some(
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
                None,
            )?;
            harness.decide(
                "accept",
                assertion,
                mneme_core::Lifecycle::Accepted,
                0x30,
                mneme_memory::DecisionKind::Acceptance,
                "accepted",
                &[],
            )?;
            let mut pruned = mneme_memory::build_unavailable_source(
                SOURCE_ID,
                rev(0x53),
                &scope(),
                "raw bytes pruned under policy",
                "pruned",
                Some(mneme_core::fixtures::entity_id()),
                Some("project.adoc"),
            );
            pruned.predecessor = Some(SOURCE_REV);
            harness.commit("prune", vec![pruned], Vec::new())?;
            let memory = mneme_memory::Memory::new(&mut harness.workspace);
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
        "corrupt" => {
            let assertion = harness.propose(
                "proposal",
                0x10,
                0x20,
                "storage-engine",
                "SQLite",
                mneme_core::ValidTime::always(),
                None,
                None,
            )?;
            harness.decide(
                "accept",
                assertion,
                mneme_core::Lifecycle::Accepted,
                0x30,
                mneme_memory::DecisionKind::Acceptance,
                "accepted",
                &[],
            )?;
            let digest = mneme_core::ContentDigest::of_source_bytes(&bytes);
            let path = mneme_store::blob::blob_path(harness.temp.path(), digest);
            std::fs::remove_file(&path).map_err(|error| error.to_string())?;
            let memory = mneme_memory::Memory::new(&mut harness.workspace);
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
        "bounded" => {
            let assertion = harness.propose(
                "proposal",
                0x10,
                0x20,
                "storage-engine",
                "SQLite",
                mneme_core::ValidTime::always(),
                Some(mneme_core::SourceSpan::new(0, 3).expect("span")),
                None,
            )?;
            harness.decide(
                "accept",
                assertion,
                mneme_core::Lifecycle::Accepted,
                0x30,
                mneme_memory::DecisionKind::Acceptance,
                "accepted",
                &[],
            )?;
            let memory = mneme_memory::Memory::new(&mut harness.workspace);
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
        other => Err(format!(
            "unknown evidence/explanation expectation {other:?}"
        )),
    }
}

#[allow(unknown_lints, unbounded_collection_growth)] // Octet structural exception: cohesive state-machine code; split tracked separately
fn load_and_run(
    root: &std::path::Path,
    fixtures: &[crate::fixture::ResolvedFixture],
    suite: &str,
    capability: &str,
    run: fn(&std::path::Path, &crate::fixture::Case) -> Result<(), String>,
) -> Result<crate::report::SuiteOutcome, crate::HarnessError> {
    let mut outcomes = Vec::new();
    for fixture in fixtures {
        for case in crate::suites::load_cases(&fixture.path, &fixture.entry.suite)? {
            outcomes.push(crate::suites::finish(&case, run(root, &case)));
        }
    }
    Ok(crate::report::SuiteOutcome::from_cases(
        suite, capability, outcomes,
    ))
}

/// Source/span suite.
pub fn sources(
    root: &std::path::Path,
    fixtures: &[crate::fixture::ResolvedFixture],
) -> Result<crate::report::SuiteOutcome, crate::HarnessError> {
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
    fixtures: &[crate::fixture::ResolvedFixture],
) -> Result<crate::report::SuiteOutcome, crate::HarnessError> {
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
    fixtures: &[crate::fixture::ResolvedFixture],
) -> Result<crate::report::SuiteOutcome, crate::HarnessError> {
    load_and_run(root, fixtures, "evidence/time", "evidence-memory", run_time)
}

/// Support/ancestry suite.
pub fn support(
    root: &std::path::Path,
    fixtures: &[crate::fixture::ResolvedFixture],
) -> Result<crate::report::SuiteOutcome, crate::HarnessError> {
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
    fixtures: &[crate::fixture::ResolvedFixture],
) -> Result<crate::report::SuiteOutcome, crate::HarnessError> {
    load_and_run(
        root,
        fixtures,
        "evidence/explanation",
        "evidence-memory",
        run_explanation,
    )
}
