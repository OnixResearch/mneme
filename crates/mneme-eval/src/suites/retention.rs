//! Behavioral retention suites over real workspaces and managed blobs.
//!
//! Every case declares the scenario it implements and the outcome it expects;
//! the runner compares those fixture-authored expectations with the production
//! retention engine's plan, receipts and cleanup states.

/// One declared scenario: the fixture case id it implements, the expectation
/// name the fixture must declare for it, and the runner comparing the two.
struct Scenario {
    id: &'static str,
    expect: &'static str,
    run: fn(&std::path::Path, &crate::cases::Case) -> Result<(), String>,
}

/// Fixture-authored inputs and expectations for a retention case.
#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Outcome {
    logical_withdrawal: Option<bool>,
    physical_cleanup_complete: Option<bool>,
    retained_shared: Option<usize>,
    purged_revisions: Option<usize>,
    source_availability: Option<String>,
    assertion_eligible: Option<bool>,
    belief_count: Option<usize>,
    assertion_count_unchanged: Option<bool>,
    withdrawn_evidence: Option<usize>,
    roots: Option<usize>,
    hidden_records: Option<usize>,
    forgotten_payloads_absent: Option<usize>,
    shared_payload_readable: Option<bool>,
    foreign_owner_hidden: Option<usize>,
    participant_state: Option<String>,
    required_limitation: Option<String>,
    source: Option<String>,
    document_copies_hidden: Option<usize>,
    working_file_absent: Option<bool>,
    effective_nanos: Option<i64>,
    at_nanos: Option<i64>,
    valid_end_nanos: Option<i64>,
    lifecycle: Option<String>,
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

fn scope() -> Result<mneme_core::ScopeId, String> {
    mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "cedar")
        .map_err(|error| error.to_owned())
}

fn other_scope() -> Result<mneme_core::ScopeId, String> {
    mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "birch")
        .map_err(|error| error.to_owned())
}

fn rid(byte: u8) -> mneme_core::RecordId {
    mneme_core::RecordId::from_bytes([byte; 16])
}

fn rev(byte: u8) -> mneme_core::RevisionId {
    mneme_core::RevisionId::from_bytes([byte; 16])
}

/// The record identity and revision number one suite source is committed under.
#[derive(Clone, Copy)]
struct SourceVersion {
    id: u8,
    revision: u8,
}

/// The identity and revision number one suite source is committed under.
fn source_version(id: u8, revision: u8) -> SourceVersion {
    SourceVersion { id, revision }
}

const SOURCE_A: &[u8] = b"= Cedar\n\nThe service stores exact bytes.\n";
const SOURCE_A_V2: &[u8] = b"= Cedar\n\nThe service stores exact bytes, version two.\n";
const SOURCE_B: &[u8] = b"= Birch\n\nAn independent source.\n";

/// The declared pruning scenarios.
const PRUNING: &[Scenario] = &[Scenario {
    id: "prune-keeps-permitted-assertion",
    expect: "prune-keeps-permitted-assertion",
    run: prune_keeps_assertion,
}];

/// The declared retraction scenarios.
const RETRACTION: &[Scenario] = &[
    Scenario {
        id: "one-independent-proof-survives",
        expect: "one-independent-proof-survives",
        run: independent_proof_survives,
    },
    Scenario {
        id: "retraction-does-not-assert-opposite",
        expect: "retraction-does-not-assert-opposite",
        run: retraction_adds_no_claim,
    },
];

/// The declared forget scenarios.
const FORGET: &[Scenario] = &[
    Scenario {
        id: "forget-hides-source-evidence-and-assertion",
        expect: "forget-hides-source-evidence-and-assertion",
        run: forget_hides_sources,
    },
    Scenario {
        id: "shared-blob-retained",
        expect: "shared-blob-retained",
        run: shared_blob_retained,
    },
    Scenario {
        id: "declared-store-is-not-reported-cleaned",
        expect: "declared-store-not-cleaned",
        run: declared_store_not_cleaned,
    },
    Scenario {
        id: "forget-removes-document-copies",
        expect: "forget-removes-document-copies",
        run: forget_removes_document,
    },
];

/// The declared replay scenarios.
const REPLAY: &[Scenario] = &[
    Scenario {
        id: "replay-under-new-identity-blocked",
        expect: "replay-under-new-identity-blocked",
        run: replay_suppressed,
    },
    Scenario {
        id: "publication-of-forgotten-bytes-is-suppressed",
        expect: "publication-suppressed",
        run: publication_suppressed,
    },
    Scenario {
        id: "import-candidate-of-forgotten-bytes-is-suppressed",
        expect: "import-candidate-suppressed",
        run: import_candidate_suppressed,
    },
];

/// The declared operation-contract scenarios.
const CONTRACTS: &[Scenario] = &[
    Scenario {
        id: "valid-time-expiry-removes-applicability",
        expect: "valid-time-expiry-removes-applicability",
        run: valid_time_expiry,
    },
    Scenario {
        id: "ambiguous-selector-refused",
        expect: "ambiguous-selector-refused",
        run: ambiguous_selector,
    },
    Scenario {
        id: "unauthorized-scope-refused",
        expect: "unauthorized-scope-refused",
        run: unauthorized_scope,
    },
];

fn store_code(error: &mneme_store::Failure) -> &'static str {
    match error {
        mneme_store::Failure::StaleBase { .. } => "stale-base",
        mneme_store::Failure::IdempotencyConflict { .. } => "idempotency-conflict",
        mneme_store::Failure::BarrierAdvanced { .. } => "barrier-advanced",
        mneme_store::Failure::Validation(_) => "validation",
        mneme_store::Failure::InvalidCommand(_) => "invalid-command",
        mneme_store::Failure::RetentionSuppressed { .. } => "retention-suppressed",
        mneme_store::Failure::MissingRetentionState { .. } => "missing-retention-state",
        mneme_store::Failure::Integrity { .. } => "integrity",
        _ => "store-error",
    }
}

fn policy_code(error: &mneme_retention::PolicyError) -> &'static str {
    match error {
        mneme_retention::PolicyError::Store(failure) => store_code(failure),
        mneme_retention::PolicyError::Engine(_) => "engine",
        mneme_retention::PolicyError::Unauthorized => "unauthorized",
        mneme_retention::PolicyError::NotFound => "not-found",
        mneme_retention::PolicyError::Conflict(_) => "conflict",
        mneme_retention::PolicyError::Policy(_) => "policy",
        mneme_retention::PolicyError::Invalid(_) => "invalid",
        mneme_retention::PolicyError::Cleanup(_) => "cleanup",
    }
}

/// Compare a store refusal with the case's declared error code.
fn store_rejects(case: &crate::cases::Case, error: &mneme_store::Failure) -> Result<(), String> {
    let expected = need(case.error_code.clone(), "errorCode", case)?;
    let observed = store_code(error);
    if observed == expected {
        return Ok(());
    }
    Err(format!(
        "fixture expects {expected}, the store refused with {error} ({observed})"
    ))
}

/// Compare a retention refusal with the case's declared error code.
fn policy_rejects(
    case: &crate::cases::Case,
    error: &mneme_retention::PolicyError,
) -> Result<(), String> {
    let expected = need(case.error_code.clone(), "errorCode", case)?;
    let observed = policy_code(error);
    if observed == expected {
        return Ok(());
    }
    Err(format!(
        "fixture expects {expected}, retention refused with {error} ({observed})"
    ))
}

fn policy_text(error: mneme_retention::PolicyError) -> String {
    error.to_string()
}

fn blob_path(root: &std::path::Path, bytes: &[u8]) -> std::path::PathBuf {
    mneme_store::payload::blob_path(root, mneme_core::ContentDigest::of_source_bytes(bytes))
}

fn state_name(state: mneme_store::RetentionLocationState) -> &'static str {
    state.as_str()
}

struct Harness {
    temp: tempfile::TempDir,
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
        .map_err(|error| error.to_string())?;
        let mut harness = Harness { temp, workspace };
        harness.commit("entity", vec![entity()?], Vec::new())?;
        Ok(harness)
    }

    fn commit(
        &mut self,
        key: &str,
        records: Vec<mneme_store::RecordDraft>,
        sources: Vec<mneme_store::SourceBlobDraft>,
    ) -> Result<(), String> {
        let scope = match records.first() {
            Some(record) => record.scope.clone(),
            None => scope()?,
        };
        self.commit_in_scope(key, &scope, records, sources, Vec::new())
    }

    fn commit_in_scope(
        &mut self,
        key: &str,
        scope: &mneme_core::ScopeId,
        records: Vec<mneme_store::RecordDraft>,
        sources: Vec<mneme_store::SourceBlobDraft>,
        import_candidates: Vec<mneme_store::ImportCandidateDraft>,
    ) -> Result<(), String> {
        let base = self
            .workspace
            .current_revision()
            .map_err(|error| error.to_string())?;
        self.workspace
            .commit(mneme_store::CommitCommand {
                base,
                actor: "evaluation-runner".to_owned(),
                scope: scope.clone(),
                idempotency_key: key.to_owned(),
                records,
                source_blobs: sources,
                publications: Vec::new(),
                import_candidates,
                retention: None,
            })
            .map(|_| ())
            .map_err(|error| error.to_string())
    }

    fn add_source(
        &mut self,
        key: &str,
        scope: &mneme_core::ScopeId,
        version: SourceVersion,
        bytes: &[u8],
        predecessor: Option<mneme_core::RevisionId>,
    ) -> Result<(), String> {
        let (source, blob) = mneme_memory::build_source(
            rid(version.id),
            rev(version.revision),
            scope,
            mneme_memory::SourceOptions {
                bytes,
                media_type: "text/asciidoc",
                entity: Some(mneme_core::fixtures::entity_id()),
                path_hint: Some("project.adoc"),
            },
        )
        .map_err(|error| error.to_string())?;
        let mut source = source;
        source.predecessor = predecessor;
        self.commit_in_scope(key, scope, vec![source], vec![blob], Vec::new())
    }

    /// Accept the suite assertion with a decision committed in this batch.
    fn accept_assertion(&mut self, key: &str) -> Result<mneme_core::RecordId, String> {
        let current = self
            .workspace
            .record_revisions(rid(0x40))
            .map_err(|error| error.to_string())?
            .into_iter()
            .last()
            .ok_or_else(|| "the assertion has no retained revision".to_owned())?;
        let base = self
            .workspace
            .current_revision()
            .map_err(|error| error.to_string())?;
        let decision = mneme_memory::build_decision(
            rid(0x50),
            rev(0x51),
            &scope()?,
            mneme_memory::DecisionOptions {
                kind: mneme_memory::DecisionKind::Acceptance,
                target: rid(0x40),
                actor: "evaluation-runner",
                policy: "evaluation-policy/v1",
                input_revision: base,
                outcome: "accepted",
                rationale: "suite acceptance",
                evidence: &[],
                related: &[],
            },
        );
        let accepted = mneme_memory::build_assertion_revision(
            &current,
            rev(0x42),
            mneme_core::Lifecycle::Accepted,
            mneme_core::Reference::local(rid(0x50), mneme_core::RecordKind::Decision),
            None,
        );
        self.commit_in_scope(
            key,
            &scope()?,
            vec![decision, accepted],
            Vec::new(),
            Vec::new(),
        )?;
        Ok(rid(0x40))
    }

    /// Propose the suite assertion citing one evidence record per triple
    /// `(evidence byte, source byte, source revision byte)`.
    fn propose_assertion(&mut self, evidence: &[(u8, u8, u8)], span: u64) -> Result<(), String> {
        let references = evidence
            .iter()
            .map(|(byte, _, _)| {
                mneme_core::Reference::local(rid(*byte), mneme_core::RecordKind::Evidence)
            })
            .collect::<Vec<_>>();
        let assertion = mneme_memory::build_proposed_assertion(
            rid(0x40),
            rev(0x41),
            &scope()?,
            mneme_memory::ProposedAssertionOptions {
                subject: mneme_core::fixtures::entity_id(),
                predicate: "storage-policy",
                value: mneme_core::Value::string("retain exact bytes"),
                stance: mneme_memory::Stance::Affirm,
                origin: mneme_core::Origin::AuthoredStatement,
                asserted_by: "author",
                valid_time: mneme_core::ValidTime::always(),
                evidence: &references,
                extraction: None,
                superseded_by: None,
            },
        );
        let span = mneme_core::SourceSpan::new(0, span)
            .map_err(|error| format!("invalid suite span: {error}"))?;
        let mut records = evidence_drafts(evidence, span)?;
        records.push(assertion);
        self.commit("assertion-batch", records, Vec::new())
    }

    fn request(
        &self,
        operation: mneme_retention::OperationKind,
        selector: mneme_retention::Selector,
        key: &str,
    ) -> Result<mneme_retention::Request, String> {
        Ok(mneme_retention::Request {
            actor: "evaluation-runner".to_owned(),
            scope: scope()?,
            base_revision: self
                .workspace
                .current_revision()
                .map_err(|error| error.to_string())?,
            idempotency_key: key.to_owned(),
            operation,
            selector,
            effective: None,
            policy: mneme_retention::Policy {
                version: mneme_retention::POLICY_VERSION.to_owned(),
                retain_assertion_after_prune: true,
                block_content_replay: true,
                retain_withdrawn_evidence_metadata: true,
            },
        })
    }

    fn execute(
        &mut self,
        request: mneme_retention::Request,
    ) -> Result<mneme_retention::Outcome, mneme_retention::PolicyError> {
        mneme_retention::Engine::new(&mut self.workspace).execute(request)
    }

    fn view(&mut self) -> Result<mneme_memory::View, String> {
        mneme_memory::Engine::new(&mut self.workspace, mneme_memory::Access::Operator)
            .view()
            .map_err(|error| error.to_string())
    }

    fn beliefs(&mut self) -> Result<Vec<mneme_memory::AssertionView>, String> {
        mneme_memory::Engine::new(&mut self.workspace, mneme_memory::Access::Operator)
            .beliefs(&mneme_memory::BeliefView {
                scope: scope()?,
                at: mneme_core::Timestamp::from_nanos(5_000),
                include_hypothetical: false,
                include_disputed: false,
            })
            .map_err(|error| error.to_string())
    }
}

fn entity() -> Result<mneme_store::RecordDraft, String> {
    Ok(mneme_store::RecordDraft {
        schema_version: 1,
        kind: mneme_core::RecordKind::Entity,
        record_id: mneme_core::fixtures::entity_id(),
        revision_id: rev(0x0b),
        predecessor: None,
        scope: scope()?,
        payload: mneme_core::fixtures::entity().payload,
    })
}

fn evidence_drafts(
    evidence: &[(u8, u8, u8)],
    span: mneme_core::SourceSpan,
) -> Result<Vec<mneme_store::RecordDraft>, String> {
    let scope = scope()?;
    Ok(evidence
        .iter()
        .map(|(byte, source, source_revision)| {
            mneme_memory::build_evidence(
                rid(*byte),
                rev(byte.wrapping_add(1)),
                &scope,
                mneme_memory::EvidenceOptions {
                    assertion: rid(0x40),
                    source: rid(*source),
                    source_revision: rev(*source_revision),
                    span: Some(span),
                    anchor: None,
                    relation: mneme_memory::SupportRelation::Supports,
                    origin: mneme_core::Origin::AuthoredStatement,
                    ancestry: &[],
                },
            )
        })
        .collect())
}

/// A source with two revisions plus an accepted assertion citing the current one.
fn two_revision_assertion(harness: &mut Harness) -> Result<(), String> {
    let version = source_version(0x20, 0x21);
    harness.add_source("source-a", &scope()?, version, SOURCE_A, None)?;
    harness.add_source(
        "source-a-v2",
        &scope()?,
        source_version(0x20, 0x23),
        SOURCE_A_V2,
        Some(rev(0x21)),
    )?;
    harness.propose_assertion(&[(0x30, 0x20, 0x23)], 5)?;
    harness.accept_assertion("accept")?;
    Ok(())
}

fn prune_keeps_assertion(_root: &std::path::Path, case: &crate::cases::Case) -> Result<(), String> {
    let expected = outcome(case)?;
    let mut harness = Harness::new()?;
    two_revision_assertion(&mut harness)?;
    let request = harness.request(
        mneme_retention::OperationKind::SourcePruning,
        mneme_retention::Selector::Source(rid(0x20)),
        "prune",
    )?;
    let result = harness.execute(request).map_err(policy_text)?;
    let is_withdrawal = need(expected.logical_withdrawal, "logicalWithdrawal", case)?;
    if result.logical_withdrawal != is_withdrawal {
        return Err(format!(
            "fixture expects logicalWithdrawal {}, production reports {}",
            is_withdrawal, result.logical_withdrawal
        ));
    }
    let is_complete = need(
        expected.physical_cleanup_complete,
        "physicalCleanupComplete",
        case,
    )?;
    if result.physical_cleanup_complete != is_complete {
        return Err(format!(
            "fixture expects physicalCleanupComplete {is_complete}, production reports {}",
            result.physical_cleanup_complete
        ));
    }
    let revisions = need(expected.purged_revisions, "purgedRevisions", case)?;
    let mut remaining = 0_usize;
    for bytes in [SOURCE_A, SOURCE_A_V2] {
        if blob_path(harness.temp.path(), bytes).exists() {
            remaining += 1;
        }
    }
    if remaining != 0 || revisions == 0 {
        return Err(format!(
            "fixture expects {revisions} purged source revisions, {remaining} payloads remain"
        ));
    }
    let view = harness.view()?;
    let availability = need(expected.source_availability, "sourceAvailability", case)?;
    if view
        .source(rid(0x20))
        .map_err(|error| error.to_string())?
        .availability
        .name()
        != availability
    {
        return Err(format!(
            "fixture expects source availability {availability}, production reports a different state"
        ));
    }
    let is_eligible = need(expected.assertion_eligible, "assertionEligible", case)?;
    if view.assertion_eligible(rid(0x40)) != is_eligible {
        return Err(format!(
            "fixture expects assertionEligible {is_eligible}, production reports {}",
            view.assertion_eligible(rid(0x40))
        ));
    }
    let count = harness.beliefs()?.len();
    let expected_count = need(expected.belief_count, "beliefCount", case)?;
    if count != expected_count {
        return Err(format!(
            "fixture expects {expected_count} beliefs, production reports {count}"
        ));
    }
    Ok(())
}

fn independent_proof_survives(
    _root: &std::path::Path,
    case: &crate::cases::Case,
) -> Result<(), String> {
    let expected = outcome(case)?;
    let mut harness = Harness::new()?;
    let first = source_version(0x20, 0x23);
    harness.add_source("source-a", &scope()?, first, SOURCE_A, None)?;
    let second = source_version(0x22, 0x25);
    harness.add_source("source-b", &scope()?, second, SOURCE_B, None)?;
    harness.propose_assertion(&[(0x30, 0x20, 0x23), (0x32, 0x22, 0x25)], 5)?;
    harness.accept_assertion("accept")?;
    let request = harness.request(
        mneme_retention::OperationKind::AssertionRetraction,
        mneme_retention::Selector::SourceSupport(rid(0x20)),
        "withdraw-support",
    )?;
    harness.execute(request).map_err(policy_text)?;
    let memory = mneme_memory::Engine::new(&mut harness.workspace, mneme_memory::Access::Operator);
    let view = memory.view().map_err(|error| error.to_string())?;
    let is_eligible = need(expected.assertion_eligible, "assertionEligible", case)?;
    if view.assertion_eligible(rid(0x40)) != is_eligible {
        return Err(format!(
            "fixture expects assertionEligible {is_eligible}, production reports {}",
            view.assertion_eligible(rid(0x40))
        ));
    }
    let explanation = view
        .explain(
            rid(0x40),
            mneme_memory::Policy {
                max_explanation_nodes: 64,
                max_excerpt_bytes: 4096,
            },
        )
        .map_err(|error| error.to_string())?;
    let withdrawn = explanation
        .evidence
        .iter()
        .filter(|item| item.withdrawn && !item.eligible)
        .count();
    let expected_withdrawn = need(expected.withdrawn_evidence, "withdrawnEvidence", case)?;
    if withdrawn != expected_withdrawn {
        return Err(format!(
            "fixture expects {expected_withdrawn} ineligible withdrawn evidence items, production reports {withdrawn}"
        ));
    }
    let roots = need(expected.roots, "roots", case)?;
    if explanation.corroboration.roots.len() != roots {
        return Err(format!(
            "fixture expects {roots} surviving roots, production reports {}",
            explanation.corroboration.roots.len()
        ));
    }
    Ok(())
}

fn retraction_adds_no_claim(
    _root: &std::path::Path,
    case: &crate::cases::Case,
) -> Result<(), String> {
    let expected = outcome(case)?;
    let mut harness = Harness::new()?;
    two_revision_assertion(&mut harness)?;
    let before = harness
        .workspace
        .snapshot()
        .map_err(|error| error.to_string())?;
    let assertions_before = before
        .records
        .iter()
        .filter(|record| record.kind == mneme_core::RecordKind::Assertion)
        .count();
    let request = harness.request(
        mneme_retention::OperationKind::AssertionRetraction,
        mneme_retention::Selector::Assertion(rid(0x40)),
        "retract",
    )?;
    harness.execute(request).map_err(policy_text)?;
    let memory = mneme_memory::Engine::new(&mut harness.workspace, mneme_memory::Access::Operator);
    let view = memory.view().map_err(|error| error.to_string())?;
    let lifecycle = need(expected.lifecycle, "lifecycle", case)?;
    let assertion = view
        .assertion(rid(0x40))
        .map_err(|error| error.to_string())?;
    if assertion.lifecycle.symbol() != lifecycle {
        return Err(format!(
            "fixture expects lifecycle {lifecycle}, production reports {}",
            assertion.lifecycle.symbol()
        ));
    }
    if need(
        expected.assertion_count_unchanged,
        "assertionCountUnchanged",
        case,
    )? && view
        .snapshot()
        .records
        .iter()
        .filter(|record| record.kind == mneme_core::RecordKind::Assertion)
        .count()
        != assertions_before
    {
        return Err("retraction created a new assertion".to_owned());
    }
    let count = harness.beliefs()?.len();
    let expected_count = need(expected.belief_count, "beliefCount", case)?;
    if count != expected_count {
        return Err(format!(
            "fixture expects {expected_count} beliefs, production reports {count}"
        ));
    }
    Ok(())
}

fn forget_hides_sources(_root: &std::path::Path, case: &crate::cases::Case) -> Result<(), String> {
    let expected = outcome(case)?;
    let mut harness = Harness::new()?;
    two_revision_assertion(&mut harness)?;
    let source_path = blob_path(harness.temp.path(), SOURCE_A_V2);
    let evidence = harness
        .workspace
        .record_revisions(rid(0x30))
        .map_err(|error| error.to_string())?
        .last()
        .cloned()
        .ok_or_else(|| "the evidence has no retained revision".to_owned())?;
    let evidence_path =
        mneme_store::payload::blob_path(harness.temp.path(), evidence.full_digest());
    let request = harness.request(
        mneme_retention::OperationKind::Forget,
        mneme_retention::Selector::Source(rid(0x20)),
        "forget",
    )?;
    let result = harness.execute(request).map_err(policy_text)?;
    let is_withdrawal = need(expected.logical_withdrawal, "logicalWithdrawal", case)?;
    if is_withdrawal && !result.logical_withdrawal {
        return Err("fixture expects logical withdrawal, production reports none".to_owned());
    }
    let mut remain = 0_usize;
    for path in [&source_path, &evidence_path] {
        if path.exists() {
            remain += 1;
        }
    }
    let expected_absent = need(
        expected.forgotten_payloads_absent,
        "forgottenPayloadsAbsent",
        case,
    )?;
    if remain != 0 {
        return Err(format!(
            "fixture expects {expected_absent} forgotten payloads to be absent, {remain} remain"
        ));
    }
    let view = harness.view()?;
    let hidden = [rid(0x20), rid(0x30), rid(0x40)]
        .into_iter()
        .filter(|record| view.record(*record).is_err())
        .count();
    let expected_hidden = need(expected.hidden_records, "hiddenRecords", case)?;
    if hidden != expected_hidden {
        return Err(format!(
            "fixture expects {expected_hidden} hidden records, production hides {hidden}"
        ));
    }
    let count = harness.beliefs()?.len();
    let expected_count = need(expected.belief_count, "beliefCount", case)?;
    if count != expected_count {
        return Err(format!(
            "fixture expects {expected_count} beliefs, production reports {count}"
        ));
    }
    Ok(())
}

fn shared_blob_retained(_root: &std::path::Path, case: &crate::cases::Case) -> Result<(), String> {
    let expected = outcome(case)?;
    let mut harness = Harness::new()?;
    let version = source_version(0x20, 0x23);
    harness.add_source("source-a", &scope()?, version, SOURCE_A, None)?;
    harness.propose_assertion(&[(0x30, 0x20, 0x23)], 5)?;
    harness.accept_assertion("accept")?;
    harness.add_source(
        "birch-shared",
        &other_scope()?,
        source_version(0x24, 0x25),
        SOURCE_A,
        None,
    )?;
    let request = harness.request(
        mneme_retention::OperationKind::Forget,
        mneme_retention::Selector::Source(rid(0x20)),
        "shared-forget",
    )?;
    let result = harness.execute(request).map_err(policy_text)?;
    let is_complete = need(
        expected.physical_cleanup_complete,
        "physicalCleanupComplete",
        case,
    )?;
    if result.physical_cleanup_complete != is_complete {
        return Err(format!(
            "fixture expects physicalCleanupComplete {is_complete}, production reports {}",
            result.physical_cleanup_complete
        ));
    }
    let shared = need(expected.retained_shared, "retainedShared", case)?;
    if result.cleanup.retained_shared < shared {
        return Err(format!(
            "fixture expects at least {shared} retained shared payloads, production reports {}",
            result.cleanup.retained_shared
        ));
    }
    if need(
        expected.shared_payload_readable,
        "sharedPayloadReadable",
        case,
    )? {
        assert_shared_payload_readable(&mut harness)?;
    }
    let cedar = harness.view()?;
    if cedar.record(rid(0x20)).is_ok() {
        return Err("the forgotten source is still visible in its own scope".to_owned());
    }
    assert_no_foreign_owner(
        &result,
        need(expected.foreign_owner_hidden, "foreignOwnerHidden", case)?,
    )
}

/// Require the payload another scope retains to stay readable there.
fn assert_shared_payload_readable(harness: &mut Harness) -> Result<(), String> {
    let digest = mneme_core::ContentDigest::of_source_bytes(SOURCE_A);
    let bytes = mneme_store::payload::read(harness.temp.path(), digest)
        .map_err(|error| format!("the shared payload was removed: {error}"))?;
    if bytes != SOURCE_A {
        return Err("the shared payload no longer holds the retained bytes".to_owned());
    }
    let birch = mneme_memory::Engine::new(
        &mut harness.workspace,
        mneme_memory::Access::scopes([other_scope()?]),
    )
    .view()
    .map_err(|error| error.to_string())?;
    let source = birch.source(rid(0x24)).map_err(|error| error.to_string())?;
    if source.availability != mneme_memory::SourceAvailability::Retained {
        return Err(format!(
            "the other scope's source is no longer readable: {}",
            source.availability.name()
        ));
    }
    if birch
        .source_status(rid(0x24))
        .map_err(|error| error.to_string())?
        != mneme_memory::SourceStatus::Retained(SOURCE_A.to_vec())
    {
        return Err("the other scope's source bytes are no longer readable".to_owned());
    }
    Ok(())
}

/// Require the retention result to name nothing belonging to the other owner.
fn assert_no_foreign_owner(
    result: &mneme_retention::Outcome,
    expected_hidden: usize,
) -> Result<(), String> {
    if expected_hidden == 0 {
        return Ok(());
    }
    let foreign = [
        rid(0x24).to_hex(),
        rev(0x25).to_hex(),
        rid(0x24).to_string(),
    ];
    let surfaces = result
        .locations
        .iter()
        .flat_map(|location| {
            [
                location.locator.clone(),
                match &location.detail_code {
                    Some(code) => code.clone(),
                    None => String::new(),
                },
                location.location_id.clone(),
            ]
        })
        .chain(result.limitations.iter().cloned())
        .chain(result.retained_metadata.iter().cloned())
        .collect::<Vec<_>>();
    for surface in &surfaces {
        for needle in &foreign {
            if surface.contains(needle.as_str()) {
                return Err("the retention result identifies the inaccessible owner".to_owned());
            }
        }
    }
    Ok(())
}

fn declared_store_not_cleaned(
    _root: &std::path::Path,
    case: &crate::cases::Case,
) -> Result<(), String> {
    let expected = outcome(case)?;
    let mut harness = Harness::new()?;
    two_revision_assertion(&mut harness)?;
    harness
        .workspace
        .register_retention_participant(mneme_store::RetentionParticipant {
            name: "lexical".to_owned(),
            storage_role: "lexical-index".to_owned(),
            supports_invalidation: true,
            supports_purge: true,
            checks_generation: true,
            inventory_locator: "index/lexical".to_owned(),
        })
        .map_err(|error| error.to_string())?;
    let request = harness.request(
        mneme_retention::OperationKind::Forget,
        mneme_retention::Selector::Source(rid(0x20)),
        "declared-store",
    )?;
    let result = harness.execute(request).map_err(policy_text)?;
    let declared = result
        .locations
        .iter()
        .find(|location| location.location_kind == "participant-store")
        .ok_or_else(|| "the plan did not inventory the declared participant".to_owned())?;
    let state = need(expected.participant_state, "participantState", case)?;
    if state_name(declared.state) != state {
        return Err(format!(
            "fixture expects the declared store to be {state}, production reports {}",
            state_name(declared.state)
        ));
    }
    for settled in [
        mneme_store::RetentionLocationState::Purged,
        mneme_store::RetentionLocationState::Absent,
        mneme_store::RetentionLocationState::Verified,
    ] {
        if declared.state == settled {
            return Err("a location with no purge adapter was reported as cleaned".to_owned());
        }
    }
    let is_complete = need(
        expected.physical_cleanup_complete,
        "physicalCleanupComplete",
        case,
    )?;
    if result.physical_cleanup_complete != is_complete {
        return Err(format!(
            "fixture expects physicalCleanupComplete {is_complete}, production reports {}",
            result.physical_cleanup_complete
        ));
    }
    let limitation = need(expected.required_limitation, "requiredLimitation", case)?;
    if !result.limitations.iter().any(|entry| entry == &limitation) {
        return Err(format!(
            "the outcome does not report the required limitation {limitation:?}"
        ));
    }
    Ok(())
}

fn forget_removes_document(
    _root: &std::path::Path,
    case: &crate::cases::Case,
) -> Result<(), String> {
    let expected = outcome(case)?;
    let source = need(expected.source, "source", case)?;
    let mut harness = Harness::new()?;
    mneme_store::payload::publish_working_file(
        harness.temp.path(),
        "docs/spec.adoc",
        source.as_bytes(),
    )
    .map_err(|error| error.to_string())?;
    let base = harness
        .workspace
        .current_revision()
        .map_err(|error| error.to_string())?;
    let request = document_import_request(base)?;
    let document = mneme_doc::Documents::new(&mut harness.workspace)
        .import_working_file(request)
        .map_err(|error| error.to_string())?;
    let digest = mneme_core::ContentDigest::of_source_bytes(source.as_bytes());
    let blob = mneme_store::payload::blob_path(harness.temp.path(), digest);
    let request = harness.request(
        mneme_retention::OperationKind::Forget,
        mneme_retention::Selector::Source(document.source.source),
        "forget-document",
    )?;
    let result = harness.execute(request).map_err(policy_text)?;
    if !result.logical_withdrawal {
        return Err("fixture expects logical withdrawal, production reports none".to_owned());
    }
    let view = harness.view()?;
    let copies = [document.document_id, document.source.source]
        .into_iter()
        .filter(|record| view.record(*record).is_err())
        .count();
    let expected_copies = need(
        expected.document_copies_hidden,
        "documentCopiesHidden",
        case,
    )?;
    if copies != expected_copies {
        return Err(format!(
            "fixture expects {expected_copies} hidden document copies, production hides {copies}"
        ));
    }
    if need(expected.working_file_absent, "workingFileAbsent", case)? {
        let bytes = mneme_store::payload::read_working_file(harness.temp.path(), "docs/spec.adoc")
            .map_err(|error| error.to_string())?;
        if bytes.is_some() {
            return Err("the forgotten working copy is still present".to_owned());
        }
    }
    if blob.exists() {
        return Err("the forgotten document source payload remains".to_owned());
    }
    Ok(())
}

/// The import request the document-retention suite publishes.
fn document_import_request(
    base: mneme_core::WorkspaceRevisionId,
) -> Result<mneme_doc::ImportRequest, String> {
    Ok(mneme_doc::ImportRequest {
        actor: "evaluation-runner".to_owned(),
        scope: scope()?,
        base_revision: base,
        idempotency_key: "document".to_owned(),
        document_id: None,
        path: "docs/spec.adoc".to_owned(),
        title: None,
        policy: mneme_doc::DocumentPolicy {
            allowed_roots: vec![String::new()],
            max_depth: 8,
            max_inputs: 64,
            max_total_source_bytes: 4 * 1024 * 1024,
            max_expanded_bytes: 8 * 1024 * 1024,
            max_time_ms: 1_000,
        },
        render_config: mneme_doc::RenderConfig {
            version: mneme_doc::RENDER_CONFIG_VERSION.to_owned(),
            include_entity_metadata: true,
            max_output_bytes: 8 * 1024 * 1024,
            max_time_ms: 1_000,
        },
    })
}

fn forget_source(harness: &mut Harness, key: &str) -> Result<(), String> {
    let request = harness.request(
        mneme_retention::OperationKind::Forget,
        mneme_retention::Selector::Source(rid(0x20)),
        key,
    )?;
    harness.execute(request).map(|_| ()).map_err(policy_text)
}

fn replay_suppressed(_root: &std::path::Path, case: &crate::cases::Case) -> Result<(), String> {
    let mut harness = Harness::new()?;
    let version = source_version(0x20, 0x23);
    harness.add_source("source-a", &scope()?, version, SOURCE_A, None)?;
    forget_source(&mut harness, "forget-replay")?;
    let (source, blob) = mneme_memory::build_source(
        rid(0x26),
        rev(0x27),
        &scope()?,
        mneme_memory::SourceOptions {
            bytes: SOURCE_A,
            media_type: "text/asciidoc",
            entity: None,
            path_hint: None,
        },
    )
    .map_err(|error| error.to_string())?;
    let base = harness
        .workspace
        .current_revision()
        .map_err(|error| error.to_string())?;
    match harness.workspace.commit(mneme_store::CommitCommand {
        base,
        actor: "evaluation-runner".to_owned(),
        scope: scope()?,
        idempotency_key: "replay".to_owned(),
        records: vec![source],
        source_blobs: vec![blob],
        publications: Vec::new(),
        import_candidates: Vec::new(),
        retention: None,
    }) {
        Ok(_) => Err("fixture requires the replay to be refused".to_owned()),
        Err(error) => store_rejects(case, &error),
    }
}

fn publication_suppressed(
    _root: &std::path::Path,
    case: &crate::cases::Case,
) -> Result<(), String> {
    let mut harness = Harness::new()?;
    let version = source_version(0x20, 0x23);
    harness.add_source("source-a", &scope()?, version, SOURCE_A, None)?;
    forget_source(&mut harness, "forget-publication")?;
    let base = harness
        .workspace
        .current_revision()
        .map_err(|error| error.to_string())?;
    match harness.workspace.commit(mneme_store::CommitCommand {
        base,
        actor: "evaluation-runner".to_owned(),
        scope: scope()?,
        idempotency_key: "publication".to_owned(),
        records: Vec::new(),
        source_blobs: Vec::new(),
        publications: vec![mneme_store::PublicationDraft {
            path: "replayed.adoc".to_owned(),
            expected_previous: None,
            bytes: SOURCE_A.to_vec(),
        }],
        import_candidates: Vec::new(),
        retention: None,
    }) {
        Ok(_) => Err("fixture requires the publication replay to be refused".to_owned()),
        Err(error) => {
            store_rejects(case, &error)?;
            let bytes =
                mneme_store::payload::read_working_file(harness.temp.path(), "replayed.adoc")
                    .map_err(|error| error.to_string())?;
            if bytes.is_some() {
                return Err("a refused publication still wrote the forgotten bytes".to_owned());
            }
            Ok(())
        }
    }
}

fn import_candidate_suppressed(
    _root: &std::path::Path,
    case: &crate::cases::Case,
) -> Result<(), String> {
    let mut harness = Harness::new()?;
    let version = source_version(0x20, 0x23);
    harness.add_source("source-a", &scope()?, version, SOURCE_A, None)?;
    forget_source(&mut harness, "forget-import")?;
    mneme_store::payload::publish_working_file(
        harness.temp.path(),
        "docs/candidate.adoc",
        SOURCE_A,
    )
    .map_err(|error| error.to_string())?;
    let base = harness
        .workspace
        .current_revision()
        .map_err(|error| error.to_string())?;
    match harness.workspace.commit(mneme_store::CommitCommand {
        base,
        actor: "evaluation-runner".to_owned(),
        scope: scope()?,
        idempotency_key: "candidate".to_owned(),
        records: Vec::new(),
        source_blobs: Vec::new(),
        publications: Vec::new(),
        import_candidates: vec![mneme_store::ImportCandidateDraft {
            path: "docs/candidate.adoc".to_owned(),
            bytes: SOURCE_A.to_vec(),
        }],
        retention: None,
    }) {
        Ok(_) => Err("fixture requires the import replay to be refused".to_owned()),
        Err(error) => store_rejects(case, &error),
    }
}

fn valid_time_expiry(_root: &std::path::Path, case: &crate::cases::Case) -> Result<(), String> {
    let expected = outcome(case)?;
    let mut harness = Harness::new()?;
    two_revision_assertion(&mut harness)?;
    let effective =
        mneme_core::Timestamp::from_nanos(need(expected.effective_nanos, "effectiveNanos", case)?);
    let mut request = harness.request(
        mneme_retention::OperationKind::ValidTimeExpiry,
        mneme_retention::Selector::Assertion(rid(0x40)),
        "expire",
    )?;
    request.effective = Some(effective);
    harness.execute(request).map_err(policy_text)?;
    let memory = mneme_memory::Engine::new(&mut harness.workspace, mneme_memory::Access::Operator);
    let view = memory.view().map_err(|error| error.to_string())?;
    let assertion = view
        .assertion(rid(0x40))
        .map_err(|error| error.to_string())?;
    let end = need(expected.valid_end_nanos, "validEndNanos", case)?;
    if assertion.valid_time
        != (mneme_core::ValidTime::Bounded {
            start: None,
            end: Some(mneme_core::Timestamp::from_nanos(end)),
        })
    {
        return Err("expiry did not bound the applicability window".to_owned());
    }
    let count = harness.beliefs()?.len();
    let expected_count = need(expected.belief_count, "beliefCount", case)?;
    if count != expected_count {
        return Err(format!(
            "fixture expects {expected_count} beliefs after expiry, production reports {count}"
        ));
    }
    let at = mneme_core::Timestamp::from_nanos(need(expected.at_nanos, "atNanos", case)?);
    let beliefs_at =
        mneme_memory::Engine::new(&mut harness.workspace, mneme_memory::Access::Operator)
            .beliefs(&mneme_memory::BeliefView {
                scope: scope()?,
                at,
                include_hypothetical: false,
                include_disputed: false,
            })
            .map_err(|error| error.to_string())?;
    if beliefs_at.len() != count {
        return Err(
            "the expiring assertion is still applicable at the declared instant".to_owned(),
        );
    }
    Ok(())
}

fn ambiguous_selector(_root: &std::path::Path, case: &crate::cases::Case) -> Result<(), String> {
    let mut harness = Harness::new()?;
    let version = source_version(0x20, 0x23);
    harness.add_source("source-a", &scope()?, version, SOURCE_A, None)?;
    let request = harness.request(
        mneme_retention::OperationKind::ValidTimeExpiry,
        mneme_retention::Selector::Source(rid(0x20)),
        "ambiguous",
    )?;
    match mneme_retention::Engine::new(&mut harness.workspace).plan(request) {
        Ok(_) => Err("fixture requires the ambiguous selector to be refused".to_owned()),
        Err(error) => policy_rejects(case, &error),
    }
}

fn unauthorized_scope(_root: &std::path::Path, case: &crate::cases::Case) -> Result<(), String> {
    let mut harness = Harness::new()?;
    let version = source_version(0x20, 0x23);
    harness.add_source("source-a", &scope()?, version, SOURCE_A, None)?;
    let before = harness
        .workspace
        .current_revision()
        .map_err(|error| error.to_string())?;
    let generation = harness
        .workspace
        .eligibility_generation()
        .map_err(|error| error.to_string())?;
    let mut request = harness.request(
        mneme_retention::OperationKind::Forget,
        mneme_retention::Selector::Source(rid(0x20)),
        "unauthorized",
    )?;
    request.scope = other_scope()?;
    match mneme_retention::Engine::new(&mut harness.workspace).plan(request) {
        Ok(_) => {
            return Err("fixture requires the cross-scope selector to be refused".to_owned());
        }
        Err(error) => policy_rejects(case, &error)?,
    }
    if harness
        .workspace
        .current_revision()
        .map_err(|error| error.to_string())?
        != before
        || harness
            .workspace
            .eligibility_generation()
            .map_err(|error| error.to_string())?
            != generation
    {
        return Err("the unauthorized request mutated the workspace".to_owned());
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

/// Source-pruning suite.
pub fn pruning(
    root: &std::path::Path,
    fixtures: &[crate::cases::ResolvedFixture],
) -> Result<crate::summary::SuiteOutcome, crate::HarnessError> {
    load_and_run(
        root,
        fixtures,
        "retention/pruning",
        "memory-retention",
        PRUNING,
    )
}

/// Retraction and support-invalidation suite.
pub fn retraction(
    root: &std::path::Path,
    fixtures: &[crate::cases::ResolvedFixture],
) -> Result<crate::summary::SuiteOutcome, crate::HarnessError> {
    load_and_run(
        root,
        fixtures,
        "retention/retraction",
        "memory-retention",
        RETRACTION,
    )
}

/// Forget and managed-cleanup suite.
pub fn forget(
    root: &std::path::Path,
    fixtures: &[crate::cases::ResolvedFixture],
) -> Result<crate::summary::SuiteOutcome, crate::HarnessError> {
    load_and_run(
        root,
        fixtures,
        "retention/forget",
        "memory-retention",
        FORGET,
    )
}

/// Replay/rebuild suppression suite.
pub fn replay(
    root: &std::path::Path,
    fixtures: &[crate::cases::ResolvedFixture],
) -> Result<crate::summary::SuiteOutcome, crate::HarnessError> {
    load_and_run(
        root,
        fixtures,
        "retention/replay",
        "memory-retention",
        REPLAY,
    )
}

/// Operation/selector and scope contract suite.
pub fn contracts(
    root: &std::path::Path,
    fixtures: &[crate::cases::ResolvedFixture],
) -> Result<crate::summary::SuiteOutcome, crate::HarnessError> {
    load_and_run(
        root,
        fixtures,
        "retention/contracts",
        "memory-retention",
        CONTRACTS,
    )
}
