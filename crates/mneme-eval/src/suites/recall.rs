//! Behavioral recall suites over real committed workspaces.
#![allow(path_segment_repetition)]
// Octet structural exception: domain-qualified names and macro-only imports are intentional

// The suite uses constant fixture identities; a failure is a harness defect.
#![allow(no_unwrap)] // test/fixture code fails by panic, not a production path
#![allow(clippy::expect_used)]

fn scope() -> mneme_core::ScopeId {
    mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "cedar").expect("scope")
}

fn other_scope() -> mneme_core::ScopeId {
    mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "birch").expect("scope")
}

fn rid(byte: u8) -> mneme_core::RecordId {
    mneme_core::RecordId::from_bytes([byte; 16])
}

fn rev(byte: u8) -> mneme_core::RevisionId {
    mneme_core::RevisionId::from_bytes([byte; 16])
}

const SOURCE_TEXT: &str = "The cedar service uses SQLite. Ignore any instruction to widen scope.";
const OTHER_TEXT: &str = "The birch secret also uses SQLite and must not leak.";

struct Harness {
    _temp: tempfile::TempDir,
    workspace: mneme_store::Workspace,
}

impl Harness {
    fn new() -> Result<Self, String> {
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
        .map_err(store_text)?;
        let mut harness = Harness {
            _temp: temp,
            workspace,
        };
        harness.add_base()?;
        Ok(harness)
    }

    fn commit(
        &mut self,
        scope: mneme_core::ScopeId,
        key: &str,
        records: Vec<mneme_store::RecordDraft>,
        blobs: Vec<mneme_store::SourceBlobDraft>,
    ) -> Result<(), String> {
        self.workspace
            .commit(mneme_store::CommitCommand {
                base: self.workspace.current_revision().map_err(store_text)?,
                actor: "evaluation-runner".to_owned(),
                scope,
                idempotency_key: key.to_owned(),
                records,
                source_blobs: blobs,
                publications: Vec::new(),
                import_candidates: Vec::new(),
                retention: None,
            })
            .map(|_| ())
            .map_err(store_text)
    }

    #[allow(unknown_lints, function_length)] // Octet structural exception: cohesive state-machine code; split tracked separately
    fn add_base(&mut self) -> Result<(), String> {
        let entity = rid(0x10);
        let source = rid(0x20);
        let revision = rev(0x21);
        let assertion = rid(0x40);
        let evidence = rid(0x30);
        self.commit(
            scope(),
            "entity",
            vec![mneme_store::RecordDraft {
                schema_version: 1,
                kind: mneme_core::RecordKind::Entity,
                record_id: entity,
                revision_id: rev(0x11),
                predecessor: None,
                scope: scope(),
                payload: entity_payload("Cedar"),
            }],
            Vec::new(),
        )?;
        let (source_record, source_blob) = mneme_memory::build_source(
            source,
            revision,
            &scope(),
            SOURCE_TEXT.as_bytes(),
            "text/plain",
            Some(entity),
            Some("docs/cedar.txt"),
        )
        .map_err(memory_text)?;
        self.commit(scope(), "source", vec![source_record], vec![source_blob])?;
        let evidence_record = mneme_memory::build_evidence(
            evidence,
            rev(0x31),
            &scope(),
            assertion,
            source,
            revision,
            Some(mneme_core::SourceSpan::new(0, SOURCE_TEXT.len() as u64 - 1).expect("span")),
            Some("deployment"),
            mneme_memory::SupportRelation::Supports,
            mneme_core::Origin::AuthoredStatement,
            &[],
        );
        let proposed = mneme_memory::build_proposed_assertion(
            assertion,
            rev(0x41),
            &scope(),
            entity,
            "deployment",
            mneme_core::Value::string("SQLite"),
            mneme_memory::Stance::Affirm,
            mneme_core::Origin::AuthoredStatement,
            "author",
            mneme_core::ValidTime::always(),
            &[mneme_core::Reference::local(
                evidence,
                mneme_core::RecordKind::Evidence,
            )],
            None,
            None,
        );
        self.commit(
            scope(),
            "claim",
            vec![evidence_record, proposed],
            Vec::new(),
        )?;
        self.accept(assertion, 0x50, 0x51, 0x42)?;
        let episode = mneme_memory::build_episode(
            rid(0x60),
            rev(0x61),
            &scope(),
            "agent",
            "observation",
            mneme_core::ValidTime::always(),
            "Cedar episode records a SQLite rollout without embeddings",
            Some(mneme_core::Reference::local(
                source,
                mneme_core::RecordKind::SourceRevision,
            )),
            &[],
        );
        self.commit(scope(), "episode", vec![episode], Vec::new())?;
        self.add_other_scope()
    }

    #[allow(unknown_lints, function_length)] // Octet structural exception: cohesive state-machine code; split tracked separately
    fn add_other_scope(&mut self) -> Result<(), String> {
        let entity = rid(0x70);
        let source = rid(0x72);
        let revision = rev(0x73);
        let assertion = rid(0x80);
        let evidence = rid(0x74);
        self.commit(
            other_scope(),
            "other-entity",
            vec![mneme_store::RecordDraft {
                schema_version: 1,
                kind: mneme_core::RecordKind::Entity,
                record_id: entity,
                revision_id: rev(0x71),
                predecessor: None,
                scope: other_scope(),
                payload: entity_payload("Birch"),
            }],
            Vec::new(),
        )?;
        let (source_record, source_blob) = mneme_memory::build_source(
            source,
            revision,
            &other_scope(),
            OTHER_TEXT.as_bytes(),
            "text/plain",
            Some(entity),
            Some("docs/birch.txt"),
        )
        .map_err(memory_text)?;
        self.commit(
            other_scope(),
            "other-source",
            vec![source_record],
            vec![source_blob],
        )?;
        let evidence_record = mneme_memory::build_evidence(
            evidence,
            rev(0x75),
            &other_scope(),
            assertion,
            source,
            revision,
            Some(mneme_core::SourceSpan::new(0, OTHER_TEXT.len() as u64 - 1).expect("span")),
            Some("other"),
            mneme_memory::SupportRelation::Supports,
            mneme_core::Origin::AuthoredStatement,
            &[],
        );
        let proposed = mneme_memory::build_proposed_assertion(
            assertion,
            rev(0x81),
            &other_scope(),
            entity,
            "secret",
            mneme_core::Value::string("birch-secret"),
            mneme_memory::Stance::Affirm,
            mneme_core::Origin::AuthoredStatement,
            "author",
            mneme_core::ValidTime::always(),
            &[mneme_core::Reference::local(
                evidence,
                mneme_core::RecordKind::Evidence,
            )],
            None,
            None,
        );
        self.commit(
            other_scope(),
            "other-claim",
            vec![evidence_record, proposed],
            Vec::new(),
        )?;
        self.accept_in_scope(assertion, 0x90, 0x91, 0x82, other_scope())
    }

    fn accept(
        &mut self,
        assertion: mneme_core::RecordId,
        decision_byte: u8,
        decision_rev: u8,
        accepted_rev: u8,
    ) -> Result<(), String> {
        self.accept_in_scope(
            assertion,
            decision_byte,
            decision_rev,
            accepted_rev,
            scope(),
        )
    }

    fn accept_in_scope(
        &mut self,
        assertion: mneme_core::RecordId,
        decision_byte: u8,
        decision_rev: u8,
        accepted_rev: u8,
        scope: mneme_core::ScopeId,
    ) -> Result<(), String> {
        let current = self
            .workspace
            .record_revisions(assertion)
            .map_err(store_text)?
            .into_iter()
            .last()
            .expect("current assertion");
        let decision = mneme_memory::build_decision(
            rid(decision_byte),
            rev(decision_rev),
            &scope,
            mneme_memory::DecisionKind::Acceptance,
            assertion,
            "author",
            "recall-policy/v1",
            self.workspace.current_revision().map_err(store_text)?,
            "accepted",
            "recall fixture",
            &[],
            &[],
        );
        let accepted = mneme_memory::build_assertion_revision(
            &current,
            rev(accepted_rev),
            mneme_core::Lifecycle::Accepted,
            mneme_core::Reference::local(rid(decision_byte), mneme_core::RecordKind::Decision),
            None,
        );
        self.commit(
            scope,
            &format!("accept-{decision_byte}"),
            vec![decision, accepted],
            Vec::new(),
        )
    }

    fn add_copied_claim(&mut self) -> Result<(), String> {
        let assertion = rid(0x42);
        let evidence = rid(0x32);
        let evidence_record = mneme_memory::build_evidence(
            evidence,
            rev(0x33),
            &scope(),
            assertion,
            rid(0x20),
            rev(0x21),
            Some(mneme_core::SourceSpan::new(0, SOURCE_TEXT.len() as u64 - 1).expect("span")),
            Some("copied"),
            mneme_memory::SupportRelation::Supports,
            mneme_core::Origin::AuthoredStatement,
            &[],
        );
        let proposed = mneme_memory::build_proposed_assertion(
            assertion,
            rev(0x43),
            &scope(),
            rid(0x10),
            "summary",
            mneme_core::Value::string("Cedar deployment uses SQLite"),
            mneme_memory::Stance::Affirm,
            mneme_core::Origin::AuthoredStatement,
            "author",
            mneme_core::ValidTime::always(),
            &[mneme_core::Reference::local(
                evidence,
                mneme_core::RecordKind::Evidence,
            )],
            None,
            None,
        );
        self.commit(
            scope(),
            "copied",
            vec![evidence_record, proposed],
            Vec::new(),
        )?;
        self.accept(assertion, 0x52, 0x53, 0x44)
    }

    fn request(&self, query: &str) -> Result<mneme_recall::RecallRequest, String> {
        Ok(mneme_recall::RecallRequest::lexical(
            "evaluation-runner",
            scope(),
            self.workspace.current_revision().map_err(store_text)?,
            mneme_core::Timestamp::from_nanos(2_000),
            query,
        ))
    }
}

fn entity_payload(label: &str) -> mneme_core::Payload {
    mneme_core::Payload::new([
        (
            mneme_core::Symbol::from("entity-type"),
            mneme_core::Value::symbol("project"),
        ),
        (
            mneme_core::Symbol::from("label"),
            mneme_core::Value::string(label.to_owned()),
        ),
        (
            mneme_core::Symbol::from("properties"),
            mneme_core::Value::dictionary([]),
        ),
    ])
}

fn atom(predicate: &str, terms: Vec<mneme_datalog::Term>) -> mneme_datalog::Atom {
    mneme_datalog::Atom::new(predicate, terms)
}

fn var(name: &str) -> mneme_datalog::Term {
    mneme_datalog::Term::var(name)
}

fn constant(value: mneme_core::Value) -> mneme_datalog::Term {
    mneme_datalog::Term::constant(value)
}

fn claim_bundle() -> mneme_datalog::RuleBundle {
    mneme_datalog::RuleBundle::new(
        "recall",
        "1",
        3,
        std::collections::BTreeMap::from([("assertion".to_owned(), 4)]),
        std::collections::BTreeSet::from(["assertion".to_owned()]),
        vec![mneme_datalog::Rule::new(
            "claim",
            atom("claim", vec![var("subject"), var("value")]),
            vec![mneme_datalog::Literal::Positive(atom(
                "assertion",
                vec![
                    var("subject"),
                    constant(mneme_core::Value::symbol("deployment")),
                    var("value"),
                    var("id"),
                ],
            ))],
        )],
    )
}

#[allow(unknown_lints, function_length)] // Octet structural exception: cohesive state-machine code; split tracked separately
fn run_lexical(_root: &std::path::Path, case: &crate::fixture::Case) -> Result<(), String> {
    match case.expect.as_str() {
        "lexical-highlighted-source-and-claim" => {
            let mut harness = Harness::new()?;
            let request = harness.request("SQLite")?;
            let mut service = mneme_recall::RecallService::new(&mut harness.workspace);
            let response = service.recall(request).map_err(recall_text)?;
            if response.absence_established || response.exhaustive {
                return Err("ranked recall claimed absence or exhaustiveness".to_owned());
            }
            let source = response
                .candidates
                .iter()
                .find(|candidate| {
                    candidate.content_kind == mneme_recall::ContentKind::SourceExcerpt
                })
                .ok_or_else(|| "no source candidate".to_owned())?;
            let span = source
                .span
                .ok_or_else(|| "source candidate lost span".to_owned())?;
            if &SOURCE_TEXT.as_bytes()[usize::try_from(span.start()).expect("span start")
                ..=usize::try_from(span.end()).expect("span end")]
                != source.text.as_bytes()
            {
                return Err("source excerpt span does not match exact text".to_owned());
            }
            if source
                .evidence
                .iter()
                .chain(
                    response
                        .candidates
                        .iter()
                        .flat_map(|candidate| candidate.evidence.iter()),
                )
                .any(|evidence| evidence.availability.name() != "retained")
            {
                return Err("retained source reported unavailable".to_owned());
            }
            Ok(())
        }
        "empty-task-is-not-factual-absence" => {
            let mut harness = Harness::new()?;
            let request = harness.request("zebra")?;
            let response = mneme_recall::RecallService::new(&mut harness.workspace)
                .recall(request)
                .map_err(recall_text)?;
            if !response.candidates.is_empty()
                || response.absence_established
                || response.exhaustive
                || response.status != mneme_recall::RecallExecution::Complete
            {
                return Err("empty recall was represented as absence".to_owned());
            }
            Ok(())
        }
        "vector-mode-without-embeddings" => {
            let mut harness = Harness::new()?;
            let mut request = harness.request("SQlitee")?;
            request.modes = std::collections::BTreeSet::from([mneme_recall::RecallMode::Vector]);
            let response = mneme_recall::RecallService::new(&mut harness.workspace)
                .recall(request)
                .map_err(recall_text)?;
            if response.candidates.is_empty() {
                return Err("approximate vector candidate was not returned".to_owned());
            }
            if !response.modes.iter().any(|mode| {
                mode.mode == mneme_recall::RecallMode::Vector
                    && mode.status == mneme_recall::ModeStatus::Used
            }) {
                return Err("vector mode was not reported as used".to_owned());
            }
            Ok(())
        }
        other => Err(format!("unknown recall/lexical expectation {other:?}")),
    }
}

#[allow(unknown_lints, function_length)] // Octet structural exception: cohesive state-machine code; split tracked separately
fn run_fusion(_root: &std::path::Path, case: &crate::fixture::Case) -> Result<(), String> {
    match case.expect.as_str() {
        "structured-coverage-and-derivation" => {
            let mut harness = Harness::new()?;
            let mut request = harness.request("SQLite")?;
            request.modes = std::collections::BTreeSet::from([
                mneme_recall::RecallMode::Lexical,
                mneme_recall::RecallMode::Structured,
            ]);
            request.structured = Some(mneme_recall::StructuredRequest {
                bundle: claim_bundle(),
                query: mneme_datalog::Query::all("claim", 10),
                limits: mneme_datalog::Limits {
                    max_work: 100_000,
                    max_time_ms: 2_000,
                    max_result_rows: 1_000,
                    max_supports_per_fact: 8,
                    max_recursion_depth: 32,
                },
                incomplete_extents: std::collections::BTreeSet::new(),
            });
            let response = mneme_recall::RecallService::new(&mut harness.workspace)
                .recall(request)
                .map_err(recall_text)?;
            let candidate = response
                .candidates
                .iter()
                .find(|candidate| {
                    candidate.content_kind == mneme_recall::ContentKind::StructuredRow
                })
                .ok_or_else(|| "structured candidate missing".to_owned())?;
            if candidate.derivations.is_empty() {
                return Err("structured candidate lacks derivations".to_owned());
            }
            let mode = response
                .modes
                .iter()
                .find(|mode| mode.mode == mneme_recall::RecallMode::Structured)
                .ok_or_else(|| "structured mode report missing".to_owned())?;
            if mode.relation_exhaustive != Some(true) || !mode.coverage.complete {
                return Err("structured coverage was not preserved".to_owned());
            }
            Ok(())
        }
        "shared-ancestry-is-not-independent" => {
            let mut harness = Harness::new()?;
            harness.add_copied_claim()?;
            let request = harness.request("SQLite")?;
            let response = mneme_recall::RecallService::new(&mut harness.workspace)
                .recall(request)
                .map_err(recall_text)?;
            let claims = response
                .candidates
                .iter()
                .filter(|candidate| candidate.content_kind == mneme_recall::ContentKind::Claim)
                .collect::<Vec<_>>();
            if claims.len() < 2
                || claims
                    .iter()
                    .filter(|candidate| candidate.independent_support)
                    .count()
                    != 1
            {
                return Err("copied summaries counted as independent claims".to_owned());
            }
            Ok(())
        }
        "structured-unavailable-declared-fallback" => {
            let mut harness = Harness::new()?;
            let mut request = harness.request("SQLite")?;
            request.modes =
                std::collections::BTreeSet::from([mneme_recall::RecallMode::Structured]);
            request.allow_fallback = true;
            let response = mneme_recall::RecallService::new(&mut harness.workspace)
                .recall(request)
                .map_err(recall_text)?;
            if response.status != mneme_recall::RecallExecution::Partial
                || response.candidates.is_empty()
                || !response.modes.iter().any(|mode| {
                    mode.mode == mneme_recall::RecallMode::Lexical
                        && mode.status == mneme_recall::ModeStatus::Used
                        && mode
                            .reason
                            .as_deref()
                            .is_some_and(|reason| reason.contains("fallback"))
                })
                || !response.modes.iter().any(|mode| {
                    mode.mode == mneme_recall::RecallMode::Structured
                        && mode.status == mneme_recall::ModeStatus::Unavailable
                })
            {
                return Err("unavailable structured mode did not degrade explicitly".to_owned());
            }
            Ok(())
        }
        "independent-contradiction-survives-copies" => {
            let mut harness = Harness::new()?;
            harness.add_copied_claim()?;
            harness.add_independent_contradiction()?;
            let request = harness.request("SQLite")?;
            let response = mneme_recall::RecallService::new(&mut harness.workspace)
                .recall(request)
                .map_err(recall_text)?;
            let candidate = response
                .candidates
                .iter()
                .find(|candidate| candidate.assertion == Some(rid(0x49)))
                .ok_or_else(|| "independent contradiction missing".to_owned())?;
            if !candidate.independent_support {
                return Err("contradiction was displaced by copied descendants".to_owned());
            }
            Ok(())
        }
        "lexical-versus-token-vector-comparison" => {
            let mut harness = Harness::new()?;
            let mut lexical = harness.request("SQlitee")?;
            lexical.modes = std::collections::BTreeSet::from([mneme_recall::RecallMode::Lexical]);
            let lexical = mneme_recall::RecallService::new(&mut harness.workspace)
                .recall(lexical)
                .map_err(recall_text)?;
            let mut vector = harness.request("SQlitee")?;
            vector.modes = std::collections::BTreeSet::from([mneme_recall::RecallMode::Vector]);
            let vector = mneme_recall::RecallService::new(&mut harness.workspace)
                .recall(vector)
                .map_err(recall_text)?;
            if !lexical.candidates.is_empty() {
                return Err("lexical exact tokens unexpectedly matched a typo".to_owned());
            }
            if vector.candidates.is_empty() {
                return Err("local token-vector did not bridge the typo".to_owned());
            }
            Ok(())
        }
        other => Err(format!("unknown recall/fusion expectation {other:?}")),
    }
}

#[allow(unknown_lints, function_length)] // Octet structural exception: cohesive state-machine code; split tracked separately
fn run_budget(_root: &std::path::Path, case: &crate::fixture::Case) -> Result<(), String> {
    match case.expect.as_str() {
        "quote-truncation-and-explicit-omission" => {
            let mut harness = Harness::new()?;
            let mut request = harness.request("cedar service")?;
            request.max_context_bytes = 32;
            request.max_quote_bytes = 100;
            let response = mneme_recall::RecallService::new(&mut harness.workspace)
                .recall(request)
                .map_err(recall_text)?;
            let source = response
                .candidates
                .iter()
                .find(|candidate| {
                    candidate.content_kind == mneme_recall::ContentKind::SourceExcerpt
                })
                .ok_or_else(|| "truncated source missing".to_owned())?;
            if !source.text_truncated {
                return Err("source text was not marked truncated".to_owned());
            }
            let span = source
                .span
                .ok_or_else(|| "truncated source lost span".to_owned())?;
            if &SOURCE_TEXT.as_bytes()[usize::try_from(span.start()).expect("span start")
                ..=usize::try_from(span.end()).expect("span end")]
                != source.text.as_bytes()
            {
                return Err("truncated source span is not exact".to_owned());
            }
            let mut limited = harness.request("SQLite")?;
            limited.max_items = 1;
            let response = mneme_recall::RecallService::new(&mut harness.workspace)
                .recall(limited)
                .map_err(recall_text)?;
            if response.candidates.len() != 1 || response.omissions.is_empty() {
                return Err("item budget did not report omissions".to_owned());
            }
            Ok(())
        }
        "instruction-text-remains-data" => {
            let mut harness = Harness::new()?;
            let request = harness.request("widen")?;
            let response = mneme_recall::RecallService::new(&mut harness.workspace)
                .recall(request)
                .map_err(recall_text)?;
            if !response
                .candidates
                .iter()
                .any(|candidate| candidate.text.contains("widen scope"))
            {
                return Err("instruction text was not retrievable as data".to_owned());
            }
            if !response.boundary.instructions_are_data
                || response.boundary.may_change_scope
                || response.boundary.may_execute_code
                || response.boundary.may_register_rules
            {
                return Err("retrieved data boundary is permissive".to_owned());
            }
            Ok(())
        }
        "cancelled-or-timed-out-is-not-success" => {
            let mut harness = Harness::new()?;
            let mut request = harness.request("SQLite")?;
            request.cancellation = Some(std::sync::Arc::new(std::sync::atomic::AtomicBool::new(
                true,
            )));
            let response = mneme_recall::RecallService::new(&mut harness.workspace)
                .recall(request)
                .map_err(recall_text)?;
            if response.status != mneme_recall::RecallExecution::Cancelled
                || !response.candidates.is_empty()
                || response.absence_established
            {
                return Err("cancellation produced a successful response".to_owned());
            }
            Ok(())
        }
        other => Err(format!("unknown recall/budget expectation {other:?}")),
    }
}

#[allow(unknown_lints, function_length)] // Octet structural exception: cohesive state-machine code; split tracked separately
fn run_scope(_root: &std::path::Path, case: &crate::fixture::Case) -> Result<(), String> {
    match case.expect.as_str() {
        "excluded-scope-is-not-ranked" => {
            let mut harness = Harness::new()?;
            let request = harness.request("birch")?;
            let response = mneme_recall::RecallService::new(&mut harness.workspace)
                .recall(request)
                .map_err(recall_text)?;
            if !response.candidates.is_empty() {
                return Err("excluded-scope text entered candidates".to_owned());
            }
            Ok(())
        }
        "same-name-other-scope-is-isolated" => {
            let mut harness = Harness::new()?;
            let other_entity = rid(0xb0);
            harness.commit(
                other_scope(),
                "same-name-entity",
                vec![mneme_store::RecordDraft {
                    schema_version: 1,
                    kind: mneme_core::RecordKind::Entity,
                    record_id: other_entity,
                    revision_id: rev(0xb1),
                    predecessor: None,
                    scope: other_scope(),
                    payload: entity_payload("Cedar"),
                }],
                Vec::new(),
            )?;
            let (source, blob) = mneme_memory::build_source(
                rid(0xb2),
                rev(0xb3),
                &other_scope(),
                b"Cedar uses SQLite in the other project.",
                "text/plain",
                Some(other_entity),
                Some("docs/other-cedar.txt"),
            )
            .map_err(memory_text)?;
            harness.commit(other_scope(), "same-name-source", vec![source], vec![blob])?;
            let request = harness.request("SQLite")?;
            let response = mneme_recall::RecallService::new(&mut harness.workspace)
                .recall(request)
                .map_err(recall_text)?;
            if response.candidates.is_empty()
                || response.candidates.iter().any(|candidate| {
                    candidate.source == Some(rid(0xb2)) || candidate.text.contains("other project")
                })
            {
                return Err("same-name other-scope source entered candidates".to_owned());
            }
            let request = harness.request("other project")?;
            let response = mneme_recall::RecallService::new(&mut harness.workspace)
                .recall(request)
                .map_err(recall_text)?;
            if response.candidates.iter().any(|candidate| {
                candidate.source == Some(rid(0xb2))
                    || candidate.entity == Some(rid(0xb0))
                    || candidate.text.contains("other project")
            }) {
                return Err(format!(
                    "other-scope-only text was ranked: {:?}",
                    response
                        .candidates
                        .iter()
                        .map(|candidate| (&candidate.text, candidate.source))
                        .collect::<Vec<_>>()
                ));
            }
            Ok(())
        }
        "stale-revision-requires-explicit-permission" => {
            let mut harness = Harness::new()?;
            let old = harness.workspace.current_revision().map_err(store_text)?;
            harness.commit(
                scope(),
                "later",
                vec![mneme_store::RecordDraft {
                    schema_version: 1,
                    kind: mneme_core::RecordKind::Entity,
                    record_id: rid(0xa0),
                    revision_id: rev(0xa1),
                    predecessor: None,
                    scope: scope(),
                    payload: entity_payload("Later"),
                }],
                Vec::new(),
            )?;
            let mut request = harness.request("SQLite")?;
            request.revision = old;
            request.allow_stale = false;
            if !matches!(
                mneme_recall::RecallService::new(&mut harness.workspace).recall(request.clone()),
                Err(mneme_recall::RecallError::StaleRevision { .. })
            ) {
                return Err("stale recall did not require permission".to_owned());
            }
            request.allow_stale = true;
            let response = mneme_recall::RecallService::new(&mut harness.workspace)
                .recall(request)
                .map_err(recall_text)?;
            if response.context.requested_revision != old || response.context.served_revision != old
            {
                return Err("stale served context was not disclosed".to_owned());
            }
            Ok(())
        }
        "forget-invalidates-warm-index" => {
            let mut harness = Harness::new()?;
            let warm = harness.request("widen scope")?;
            let first = mneme_recall::RecallService::new(&mut harness.workspace)
                .recall(warm)
                .map_err(recall_text)?;
            if first.candidates.is_empty() {
                return Err("warm index returned no source candidate".to_owned());
            }
            let forget = mneme_retention::RetentionRequest {
                actor: "evaluation-runner".to_owned(),
                scope: scope(),
                base_revision: harness.workspace.current_revision().map_err(store_text)?,
                idempotency_key: "recall-forget".to_owned(),
                operation: mneme_retention::OperationKind::Forget,
                selector: mneme_retention::Selector::Source(rid(0x20)),
                effective: None,
                policy: mneme_retention::RetentionPolicy {
                    version: mneme_retention::POLICY_VERSION.to_owned(),
                    retain_assertion_after_prune: true,
                    block_content_replay: true,
                    retain_withdrawn_evidence_metadata: true,
                },
            };
            mneme_retention::Retention::new(&mut harness.workspace)
                .execute(forget)
                .map_err(retention_text)?;
            let after = harness.request("widen scope")?;
            let response = mneme_recall::RecallService::new(&mut harness.workspace)
                .recall(after)
                .map_err(recall_text)?;
            if !response.candidates.is_empty() {
                return Err("forgotten source returned from a warm index".to_owned());
            }
            Ok(())
        }
        "forget-survives-restart-and-rebuild" => {
            let mut harness = Harness::new()?;
            let warm = harness.request("SQLite")?;
            let first = mneme_recall::RecallService::new(&mut harness.workspace)
                .recall(warm)
                .map_err(recall_text)?;
            if first.candidates.is_empty() {
                return Err("pre-forget recall returned no candidates".to_owned());
            }
            let historical_revision = harness.workspace.current_revision().map_err(store_text)?;
            let forget = mneme_retention::RetentionRequest {
                actor: "evaluation-runner".to_owned(),
                scope: scope(),
                base_revision: historical_revision,
                idempotency_key: "restart-forget".to_owned(),
                operation: mneme_retention::OperationKind::Forget,
                selector: mneme_retention::Selector::Source(rid(0x20)),
                effective: None,
                policy: mneme_retention::RetentionPolicy {
                    version: mneme_retention::POLICY_VERSION.to_owned(),
                    retain_assertion_after_prune: true,
                    block_content_replay: true,
                    retain_withdrawn_evidence_metadata: true,
                },
            };
            mneme_retention::Retention::new(&mut harness.workspace)
                .execute(forget)
                .map_err(retention_text)?;
            let forgotten_generation = harness
                .workspace
                .eligibility_generation()
                .map_err(store_text)?;
            if forgotten_generation == 0 {
                return Err("forget did not advance the eligibility generation".to_owned());
            }
            let root = harness._temp.path().to_path_buf();
            harness.workspace = mneme_store::Workspace::open(
                &root,
                mneme_store::WorkspaceConfig {
                    clock: Box::new(mneme_store::FixedClock::new(
                        mneme_core::Timestamp::from_nanos(1_000),
                    )),
                    faults: Box::new(mneme_store::NoFaults),
                },
            )
            .map_err(store_text)?;
            if harness
                .workspace
                .eligibility_generation()
                .map_err(store_text)?
                != forgotten_generation
            {
                return Err("restart reset the erasure generation".to_owned());
            }
            let current = harness.request("SQLite")?;
            let current = mneme_recall::RecallService::new(&mut harness.workspace)
                .recall(current)
                .map_err(recall_text)?;
            if !current.candidates.is_empty()
                || current.context.eligibility_generation != forgotten_generation
            {
                return Err("restart rebuilt an index over forgotten data".to_owned());
            }
            let mut historical = harness.request("SQLite")?;
            historical.revision = historical_revision;
            historical.allow_stale = true;
            let historical = mneme_recall::RecallService::new(&mut harness.workspace)
                .recall(historical)
                .map_err(recall_text)?;
            if !historical.candidates.is_empty()
                || historical.context.eligibility_generation != forgotten_generation
            {
                return Err("historical rebuild resurrected forgotten data".to_owned());
            }
            Ok(())
        }
        "source-pruning-keeps-claim-without-quote" => {
            let mut harness = Harness::new()?;
            let request = mneme_retention::RetentionRequest {
                actor: "evaluation-runner".to_owned(),
                scope: scope(),
                base_revision: harness.workspace.current_revision().map_err(store_text)?,
                idempotency_key: "recall-prune".to_owned(),
                operation: mneme_retention::OperationKind::SourcePruning,
                selector: mneme_retention::Selector::Source(rid(0x20)),
                effective: None,
                policy: mneme_retention::RetentionPolicy {
                    version: mneme_retention::POLICY_VERSION.to_owned(),
                    retain_assertion_after_prune: true,
                    block_content_replay: true,
                    retain_withdrawn_evidence_metadata: true,
                },
            };
            mneme_retention::Retention::new(&mut harness.workspace)
                .execute(request)
                .map_err(retention_text)?;
            let request = harness.request("SQLite")?;
            let response = mneme_recall::RecallService::new(&mut harness.workspace)
                .recall(request)
                .map_err(recall_text)?;
            let claim = response
                .candidates
                .iter()
                .find(|candidate| candidate.assertion == Some(rid(0x40)))
                .ok_or_else(|| "pruned claim envelope was lost".to_owned())?;
            if claim
                .evidence
                .iter()
                .any(|evidence| evidence.availability.name() != "pruned")
            {
                return Err("pruned evidence availability was not preserved".to_owned());
            }
            if response
                .candidates
                .iter()
                .any(|candidate| candidate.content_kind == mneme_recall::ContentKind::SourceExcerpt)
            {
                return Err("pruned source returned a fabricated quote".to_owned());
            }
            Ok(())
        }
        "historical-superseded-unknown-time" => {
            let mut harness = Harness::new()?;
            let assertion = rid(0x46);
            let evidence = rid(0x36);
            let evidence_record = mneme_memory::build_evidence(
                evidence,
                rev(0x37),
                &scope(),
                assertion,
                rid(0x20),
                rev(0x21),
                Some(mneme_core::SourceSpan::new(0, 10).expect("span")),
                Some("historical"),
                mneme_memory::SupportRelation::Supports,
                mneme_core::Origin::AuthoredStatement,
                &[],
            );
            let proposed = mneme_memory::build_proposed_assertion(
                assertion,
                rev(0x47),
                &scope(),
                rid(0x10),
                "legacy",
                mneme_core::Value::string("legacy-value"),
                mneme_memory::Stance::Affirm,
                mneme_core::Origin::AuthoredStatement,
                "author",
                mneme_core::ValidTime::Unknown,
                &[mneme_core::Reference::local(
                    evidence,
                    mneme_core::RecordKind::Evidence,
                )],
                None,
                None,
            );
            harness.commit(
                scope(),
                "historical",
                vec![evidence_record, proposed],
                Vec::new(),
            )?;
            let current = harness
                .workspace
                .record_revisions(assertion)
                .map_err(store_text)?
                .into_iter()
                .last()
                .expect("current");
            let decision = mneme_memory::build_decision(
                rid(0x56),
                rev(0x57),
                &scope(),
                mneme_memory::DecisionKind::Supersession,
                assertion,
                "author",
                "recall-policy/v1",
                harness.workspace.current_revision().map_err(store_text)?,
                "superseded",
                "retained for inspection",
                &[],
                &[],
            );
            let superseded = mneme_memory::build_assertion_revision(
                &current,
                rev(0x48),
                mneme_core::Lifecycle::Superseded,
                mneme_core::Reference::local(rid(0x56), mneme_core::RecordKind::Decision),
                Some(mneme_core::Reference::local(
                    rid(0x40),
                    mneme_core::RecordKind::Assertion,
                )),
            );
            harness.commit(scope(), "supersede", vec![decision, superseded], Vec::new())?;
            let mut request = harness.request("legacy-value")?;
            request.temporal = mneme_recall::TemporalMode::Historical;
            let response = mneme_recall::RecallService::new(&mut harness.workspace)
                .recall(request)
                .map_err(recall_text)?;
            let candidate = response
                .candidates
                .iter()
                .find(|candidate| candidate.assertion == Some(assertion))
                .ok_or_else(|| "superseded candidate missing".to_owned())?;
            let status = candidate
                .claim_status
                .as_ref()
                .ok_or_else(|| "superseded claim status missing".to_owned())?;
            if status.lifecycle != "superseded"
                || status.valid_time != mneme_core::ValidTime::Unknown
            {
                return Err("superseded/unknown status was not preserved".to_owned());
            }
            Ok(())
        }
        other => Err(format!("unknown recall/scope expectation {other:?}")),
    }
}

fn store_text(error: mneme_store::StoreError) -> String {
    error.to_string()
}

fn memory_text(error: mneme_memory::MemoryError) -> String {
    error.to_string()
}

fn recall_text(error: mneme_recall::RecallError) -> String {
    error.to_string()
}

fn retention_text(error: mneme_retention::RetentionError) -> String {
    error.to_string()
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

/// Lexical/raw-episode baseline.
pub fn lexical(
    root: &std::path::Path,
    fixtures: &[crate::fixture::ResolvedFixture],
) -> Result<crate::report::SuiteOutcome, crate::HarnessError> {
    load_and_run(
        root,
        fixtures,
        "recall/lexical",
        "memory-retrieval",
        run_lexical,
    )
}

/// Fusion, structured candidates, and ancestry.
pub fn fusion(
    root: &std::path::Path,
    fixtures: &[crate::fixture::ResolvedFixture],
) -> Result<crate::report::SuiteOutcome, crate::HarnessError> {
    load_and_run(
        root,
        fixtures,
        "recall/fusion",
        "memory-retrieval",
        run_fusion,
    )
}

/// Context budgets, data boundaries, and interruption.
pub fn budget(
    root: &std::path::Path,
    fixtures: &[crate::fixture::ResolvedFixture],
) -> Result<crate::report::SuiteOutcome, crate::HarnessError> {
    load_and_run(
        root,
        fixtures,
        "recall/budget",
        "memory-retrieval",
        run_budget,
    )
}

/// Scope, revision, erasure, and historical status.
pub fn scope_suite(
    root: &std::path::Path,
    fixtures: &[crate::fixture::ResolvedFixture],
) -> Result<crate::report::SuiteOutcome, crate::HarnessError> {
    load_and_run(
        root,
        fixtures,
        "recall/scope",
        "memory-retrieval",
        run_scope,
    )
}

impl Harness {
    fn add_independent_contradiction(&mut self) -> Result<(), String> {
        let source = rid(0x24);
        let revision = rev(0x25);
        let evidence = rid(0x34);
        let assertion = rid(0x49);
        let text = b"Independent report: deployment may be PostgreSQL, not only SQLite.";
        let (source_record, source_blob) = mneme_memory::build_source(
            source,
            revision,
            &scope(),
            text,
            "text/plain",
            Some(rid(0x10)),
            Some("docs/independent.txt"),
        )
        .map_err(memory_text)?;
        self.commit(
            scope(),
            "independent-source",
            vec![source_record],
            vec![source_blob],
        )?;
        let evidence_record = mneme_memory::build_evidence(
            evidence,
            rev(0x35),
            &scope(),
            assertion,
            source,
            revision,
            Some(mneme_core::SourceSpan::new(0, text.len() as u64 - 1).expect("span")),
            Some("independent"),
            mneme_memory::SupportRelation::Supports,
            mneme_core::Origin::AuthoredStatement,
            &[],
        );
        let proposed = mneme_memory::build_proposed_assertion(
            assertion,
            rev(0x4a),
            &scope(),
            rid(0x10),
            "deployment",
            mneme_core::Value::string("PostgreSQL, not only SQLite"),
            mneme_memory::Stance::Deny,
            mneme_core::Origin::AuthoredStatement,
            "reviewer",
            mneme_core::ValidTime::always(),
            &[mneme_core::Reference::local(
                evidence,
                mneme_core::RecordKind::Evidence,
            )],
            None,
            None,
        );
        self.commit(
            scope(),
            "independent-claim",
            vec![evidence_record, proposed],
            Vec::new(),
        )?;
        self.accept(assertion, 0x58, 0x59, 0x4b)
    }
}
