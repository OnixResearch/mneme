//! Behavioral retention suites over real workspaces and managed blobs.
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

const SOURCE_A: &[u8] = b"= Cedar\n\nThe service stores exact bytes. [anchor]\n";
const SOURCE_B: &[u8] = b"= Birch\n\nAn independent source. [anchor]\n";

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
        .map_err(store_text)?;
        let mut harness = Harness { temp, workspace };
        harness.commit("entity", vec![entity()], Vec::new())?;
        Ok(harness)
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
        self.commit_in_scope(key, scope, records, sources)
    }

    fn commit_in_scope(
        &mut self,
        key: &str,
        scope: mneme_core::ScopeId,
        records: Vec<mneme_store::RecordDraft>,
        sources: Vec<mneme_store::SourceBlobDraft>,
    ) -> Result<(), String> {
        let base = self.workspace.current_revision().map_err(store_text)?;
        self.workspace
            .commit(mneme_store::CommitCommand {
                base,
                actor: "evaluation-runner".to_owned(),
                scope,
                idempotency_key: key.to_owned(),
                records,
                source_blobs: sources,
                publications: Vec::new(),
                import_candidates: Vec::new(),
                retention: None,
            })
            .map(|_| ())
            .map_err(store_text)
    }

    fn add_source(&mut self, key: &str, id: u8, revision: u8, bytes: &[u8]) -> Result<(), String> {
        let (source, blob) = mneme_memory::build_source(
            rid(id),
            rev(revision),
            &scope(),
            bytes,
            "text/asciidoc",
            Some(mneme_core::fixtures::entity_id()),
            None,
        )
        .map_err(|error| error.to_string())?;
        self.commit(key, vec![source], vec![blob])
    }

    #[allow(unknown_lints, function_length)] // Octet structural exception: cohesive state-machine code; split tracked separately
    fn add_assertion(&mut self, with_second_source: bool) -> Result<mneme_core::RecordId, String> {
        self.add_source("source-a", 0x20, 0x21, SOURCE_A)?;
        if with_second_source {
            self.add_source("source-b", 0x22, 0x23, SOURCE_B)?;
        }
        let span = mneme_core::SourceSpan::new(0, 10).expect("constant span");
        let mut evidence = vec![mneme_memory::build_evidence(
            rid(0x30),
            rev(0x31),
            &scope(),
            rid(0x40),
            rid(0x20),
            rev(0x21),
            Some(span),
            Some("anchor"),
            mneme_memory::SupportRelation::Supports,
            mneme_core::Origin::AuthoredStatement,
            &[],
        )];
        if with_second_source {
            evidence.push(mneme_memory::build_evidence(
                rid(0x32),
                rev(0x33),
                &scope(),
                rid(0x40),
                rid(0x22),
                rev(0x23),
                Some(span),
                Some("anchor"),
                mneme_memory::SupportRelation::Supports,
                mneme_core::Origin::AuthoredStatement,
                &[],
            ));
        }
        let references = evidence
            .iter()
            .map(|draft| {
                mneme_core::Reference::local(draft.record_id, mneme_core::RecordKind::Evidence)
            })
            .collect::<Vec<_>>();
        let assertion = mneme_memory::build_proposed_assertion(
            rid(0x40),
            rev(0x41),
            &scope(),
            mneme_core::fixtures::entity_id(),
            "storage-policy",
            mneme_core::Value::string("retain exact bytes"),
            mneme_memory::Stance::Affirm,
            mneme_core::Origin::AuthoredStatement,
            "author",
            mneme_core::ValidTime::always(),
            &references,
            None,
            None,
        );
        self.commit(
            "assertion-batch",
            evidence
                .into_iter()
                .chain(std::iter::once(assertion))
                .collect(),
            Vec::new(),
        )?;
        let current = self
            .workspace
            .record_revisions(rid(0x40))
            .map_err(store_text)?
            .into_iter()
            .last()
            .expect("current assertion");
        let decision = mneme_memory::build_decision(
            rid(0x50),
            rev(0x51),
            &scope(),
            mneme_memory::DecisionKind::Acceptance,
            rid(0x40),
            "author",
            "evaluation-policy/v1",
            self.workspace.current_revision().map_err(store_text)?,
            "accepted",
            "suite acceptance",
            &[],
            &[],
        );
        let accepted = mneme_memory::build_assertion_revision(
            &current,
            rev(0x42),
            mneme_core::Lifecycle::Accepted,
            mneme_core::Reference::local(rid(0x50), mneme_core::RecordKind::Decision),
            None,
        );
        self.commit("accept", vec![decision, accepted], Vec::new())?;
        Ok(rid(0x40))
    }

    fn request(
        &self,
        operation: mneme_retention::OperationKind,
        selector: mneme_retention::Selector,
        key: &str,
    ) -> Result<mneme_retention::RetentionRequest, String> {
        Ok(mneme_retention::RetentionRequest {
            actor: "evaluation-runner".to_owned(),
            scope: scope(),
            base_revision: self.workspace.current_revision().map_err(store_text)?,
            idempotency_key: key.to_owned(),
            operation,
            selector,
            effective: None,
            policy: mneme_retention::RetentionPolicy {
                version: mneme_retention::POLICY_VERSION.to_owned(),
                retain_assertion_after_prune: true,
                block_content_replay: true,
                retain_withdrawn_evidence_metadata: true,
            },
        })
    }

    fn beliefs(&mut self) -> Result<Vec<mneme_memory::AssertionView>, String> {
        let memory = mneme_memory::Memory::new(&mut self.workspace);
        memory
            .view()
            .map_err(|error| error.to_string())?
            .current_beliefs(&mneme_memory::BeliefView {
                scope: scope(),
                at: mneme_core::Timestamp::from_nanos(5_000),
                include_hypothetical: false,
                include_disputed: false,
            })
            .map_err(|error| error.to_string())
    }
}

fn entity() -> mneme_store::RecordDraft {
    mneme_store::RecordDraft {
        schema_version: 1,
        kind: mneme_core::RecordKind::Entity,
        record_id: mneme_core::fixtures::entity_id(),
        revision_id: rev(0x0b),
        predecessor: None,
        scope: scope(),
        payload: mneme_core::fixtures::entity().payload,
    }
}

fn store_text(error: mneme_store::StoreError) -> String {
    error.to_string()
}

fn source_blob_path(root: &std::path::Path, bytes: &[u8]) -> std::path::PathBuf {
    mneme_store::blob::blob_path(root, mneme_core::ContentDigest::of_source_bytes(bytes))
}

fn run_pruning(_root: &std::path::Path, case: &crate::fixture::Case) -> Result<(), String> {
    match case.expect.as_str() {
        "prune-keeps-permitted-assertion" => {
            let mut harness = Harness::new()?;
            let assertion = harness.add_assertion(false)?;
            let path = source_blob_path(harness.temp.path(), SOURCE_A);
            let request = harness.request(
                mneme_retention::OperationKind::SourcePruning,
                mneme_retention::Selector::Source(rid(0x20)),
                "prune",
            )?;
            let result = {
                let mut retention = mneme_retention::Retention::new(&mut harness.workspace);
                retention
                    .execute(request)
                    .map_err(|error| error.to_string())?
            };
            if !result.logical_withdrawal || !result.physical_cleanup_complete {
                return Err(format!("unexpected pruning outcome {result:?}"));
            }
            if path.exists() {
                return Err("pruned source blob remains".to_owned());
            }
            {
                let memory = mneme_memory::Memory::new(&mut harness.workspace);
                let view = memory.view().map_err(|error| error.to_string())?;
                if view
                    .source(rid(0x20))
                    .map_err(|error| error.to_string())?
                    .availability
                    != mneme_memory::SourceAvailability::Pruned
                {
                    return Err("source is not reported pruned".to_owned());
                }
                if !view.assertion_eligible(assertion) {
                    return Err("policy-permitted assertion lost eligibility".to_owned());
                }
            }
            if harness.beliefs()?.len() != 1 {
                return Err("pruning changed the current belief set".to_owned());
            }
            Ok(())
        }
        other => Err(format!("unknown retention/pruning expectation {other:?}")),
    }
}

#[allow(unknown_lints, function_length)] // Octet structural exception: cohesive state-machine code; split tracked separately
fn run_retraction(_root: &std::path::Path, case: &crate::fixture::Case) -> Result<(), String> {
    match case.expect.as_str() {
        "one-independent-proof-survives" => {
            let mut harness = Harness::new()?;
            let assertion = harness.add_assertion(true)?;
            let request = harness.request(
                mneme_retention::OperationKind::AssertionRetraction,
                mneme_retention::Selector::SourceSupport(rid(0x20)),
                "withdraw-support",
            )?;
            {
                let mut retention = mneme_retention::Retention::new(&mut harness.workspace);
                retention
                    .execute(request)
                    .map_err(|error| error.to_string())?;
            }
            let memory = mneme_memory::Memory::new(&mut harness.workspace);
            let view = memory.view().map_err(|error| error.to_string())?;
            if !view.assertion_eligible(assertion) {
                return Err("independent proof did not sustain the conclusion".to_owned());
            }
            let explanation = view
                .explain(
                    assertion,
                    mneme_memory::Policy {
                        max_explanation_nodes: 64,
                        max_excerpt_bytes: 4096,
                    },
                )
                .map_err(|error| error.to_string())?;
            if explanation
                .evidence
                .iter()
                .find(|evidence| evidence.evidence == rid(0x30))
                .is_none_or(|evidence| !evidence.withdrawn || evidence.eligible)
            {
                return Err("withdrawn support is not reported as ineligible".to_owned());
            }
            if explanation.corroboration.roots
                != std::collections::BTreeSet::from([(rid(0x22), rev(0x23))])
            {
                return Err("corroboration used the withdrawn source".to_owned());
            }
            Ok(())
        }
        "retraction-does-not-assert-opposite" => {
            let mut harness = Harness::new()?;
            let assertion = harness.add_assertion(false)?;
            let request = harness.request(
                mneme_retention::OperationKind::AssertionRetraction,
                mneme_retention::Selector::Assertion(assertion),
                "retract",
            )?;
            {
                let mut retention = mneme_retention::Retention::new(&mut harness.workspace);
                retention
                    .execute(request)
                    .map_err(|error| error.to_string())?;
            }
            let memory = mneme_memory::Memory::new(&mut harness.workspace);
            let view = memory.view().map_err(|error| error.to_string())?;
            if view
                .assertion(assertion)
                .map_err(|error| error.to_string())?
                .lifecycle
                != mneme_core::Lifecycle::Retracted
            {
                return Err("assertion lifecycle was not retracted".to_owned());
            }
            if !harness.beliefs()?.is_empty() {
                return Err("retracted assertion remains a current belief".to_owned());
            }
            Ok(())
        }
        other => Err(format!(
            "unknown retention/retraction expectation {other:?}"
        )),
    }
}

#[allow(unknown_lints, function_length)] // Octet structural exception: cohesive state-machine code; split tracked separately
fn run_forget(_root: &std::path::Path, case: &crate::fixture::Case) -> Result<(), String> {
    match case.expect.as_str() {
        "forget-hides-source-evidence-and-assertion" => {
            let mut harness = Harness::new()?;
            let assertion = harness.add_assertion(false)?;
            let source = source_blob_path(harness.temp.path(), SOURCE_A);
            let evidence = harness
                .workspace
                .record_revisions(rid(0x30))
                .map_err(store_text)?
                .last()
                .expect("evidence")
                .clone();
            let evidence_path =
                mneme_store::blob::blob_path(harness.temp.path(), evidence.full_digest());
            let request = harness.request(
                mneme_retention::OperationKind::Forget,
                mneme_retention::Selector::Source(rid(0x20)),
                "forget",
            )?;
            {
                let mut retention = mneme_retention::Retention::new(&mut harness.workspace);
                retention
                    .execute(request)
                    .map_err(|error| error.to_string())?;
            }
            for path in [&source, &evidence_path] {
                if path.exists() {
                    return Err(format!("forgotten payload remains at {}", path.display()));
                }
            }
            let memory = mneme_memory::Memory::new(&mut harness.workspace);
            let view = memory.view().map_err(|error| error.to_string())?;
            if view.source(rid(0x20)).is_ok()
                || view.evidence(rid(0x30)).is_ok()
                || view.assertion(assertion).is_ok()
            {
                return Err("forgotten record remains visible".to_owned());
            }
            Ok(())
        }
        "shared-blob-retained" => {
            let mut harness = Harness::new()?;
            harness.add_assertion(false)?;
            let (other, blob) = mneme_memory::build_source(
                rid(0x24),
                rev(0x25),
                &other_scope(),
                SOURCE_A,
                "text/asciidoc",
                None,
                None,
            )
            .map_err(|error| error.to_string())?;
            harness.commit_in_scope("other", other_scope(), vec![other], vec![blob])?;
            let request = harness.request(
                mneme_retention::OperationKind::Forget,
                mneme_retention::Selector::Source(rid(0x20)),
                "shared-forget",
            )?;
            let result = {
                let mut retention = mneme_retention::Retention::new(&mut harness.workspace);
                retention
                    .execute(request)
                    .map_err(|error| error.to_string())?
            };
            if result.physical_cleanup_complete || result.cleanup.retained_shared == 0 {
                return Err("shared payload was falsely reported erased".to_owned());
            }
            if result
                .locations
                .iter()
                .any(|location| location.locator.contains("birch"))
            {
                return Err("result exposes another scope's owner".to_owned());
            }
            Ok(())
        }
        other => Err(format!("unknown retention/forget expectation {other:?}")),
    }
}

fn run_replay(_root: &std::path::Path, case: &crate::fixture::Case) -> Result<(), String> {
    match case.expect.as_str() {
        "replay-under-new-identity-blocked" => {
            let mut harness = Harness::new()?;
            harness.add_source("source-a", 0x20, 0x21, SOURCE_A)?;
            let request = harness.request(
                mneme_retention::OperationKind::Forget,
                mneme_retention::Selector::Source(rid(0x20)),
                "forget-replay",
            )?;
            {
                let mut retention = mneme_retention::Retention::new(&mut harness.workspace);
                retention
                    .execute(request)
                    .map_err(|error| error.to_string())?;
            }
            let (source, blob) = mneme_memory::build_source(
                rid(0x26),
                rev(0x27),
                &scope(),
                SOURCE_A,
                "text/asciidoc",
                None,
                None,
            )
            .map_err(|error| error.to_string())?;
            let base = harness.workspace.current_revision().map_err(store_text)?;
            let error = harness
                .workspace
                .commit(mneme_store::CommitCommand {
                    base,
                    actor: "evaluation-runner".to_owned(),
                    scope: scope(),
                    idempotency_key: "replay".to_owned(),
                    records: vec![source],
                    source_blobs: vec![blob],
                    publications: Vec::new(),
                    import_candidates: Vec::new(),
                    retention: None,
                })
                .expect_err("replay must be refused");
            if !matches!(error, mneme_store::StoreError::RetentionSuppressed { .. }) {
                return Err(format!("unexpected replay error {error}"));
            }
            Ok(())
        }
        other => Err(format!("unknown retention/replay expectation {other:?}")),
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

/// Source-pruning suite.
pub fn pruning(
    root: &std::path::Path,
    fixtures: &[crate::fixture::ResolvedFixture],
) -> Result<crate::report::SuiteOutcome, crate::HarnessError> {
    load_and_run(
        root,
        fixtures,
        "retention/pruning",
        "memory-retention",
        run_pruning,
    )
}

/// Retraction and support-invalidation suite.
pub fn retraction(
    root: &std::path::Path,
    fixtures: &[crate::fixture::ResolvedFixture],
) -> Result<crate::report::SuiteOutcome, crate::HarnessError> {
    load_and_run(
        root,
        fixtures,
        "retention/retraction",
        "memory-retention",
        run_retraction,
    )
}

/// Forget and managed-cleanup suite.
pub fn forget(
    root: &std::path::Path,
    fixtures: &[crate::fixture::ResolvedFixture],
) -> Result<crate::report::SuiteOutcome, crate::HarnessError> {
    load_and_run(
        root,
        fixtures,
        "retention/forget",
        "memory-retention",
        run_forget,
    )
}

/// Replay/rebuild suppression suite.
pub fn replay(
    root: &std::path::Path,
    fixtures: &[crate::fixture::ResolvedFixture],
) -> Result<crate::report::SuiteOutcome, crate::HarnessError> {
    load_and_run(
        root,
        fixtures,
        "retention/replay",
        "memory-retention",
        run_replay,
    )
}

#[allow(unknown_lints, function_length)] // Octet structural exception: cohesive state-machine code; split tracked separately
fn run_contracts(_root: &std::path::Path, case: &crate::fixture::Case) -> Result<(), String> {
    match case.expect.as_str() {
        "valid-time-expiry-removes-applicability" => {
            let mut harness = Harness::new()?;
            let assertion = harness.add_assertion(false)?;
            let effective = mneme_core::Timestamp::from_nanos(4_000);
            let mut request = harness.request(
                mneme_retention::OperationKind::ValidTimeExpiry,
                mneme_retention::Selector::Assertion(assertion),
                "expire",
            )?;
            request.effective = Some(effective);
            {
                let mut retention = mneme_retention::Retention::new(&mut harness.workspace);
                retention
                    .execute(request)
                    .map_err(|error| error.to_string())?;
            }
            let memory = mneme_memory::Memory::new(&mut harness.workspace);
            let view = memory.view().map_err(|error| error.to_string())?;
            if view
                .assertion(assertion)
                .map_err(|error| error.to_string())?
                .valid_time
                != (mneme_core::ValidTime::Bounded {
                    start: None,
                    end: Some(effective),
                })
            {
                return Err("expiry did not bound valid time".to_owned());
            }
            if !view
                .current_beliefs(&mneme_memory::BeliefView {
                    scope: scope(),
                    at: mneme_core::Timestamp::from_nanos(5_000),
                    include_hypothetical: false,
                    include_disputed: false,
                })
                .map_err(|error| error.to_string())?
                .is_empty()
            {
                return Err("expired assertion remains a current belief".to_owned());
            }
            Ok(())
        }
        "ambiguous-selector-refused" => {
            let mut harness = Harness::new()?;
            harness.add_source("source-a", 0x20, 0x21, SOURCE_A)?;
            let request = harness.request(
                mneme_retention::OperationKind::ValidTimeExpiry,
                mneme_retention::Selector::Source(rid(0x20)),
                "ambiguous",
            )?;
            let mut retention = mneme_retention::Retention::new(&mut harness.workspace);
            if !matches!(
                retention.plan(request).expect_err("ambiguous"),
                mneme_retention::RetentionError::Invalid(_)
            ) {
                return Err("ambiguous selector was not refused".to_owned());
            }
            Ok(())
        }
        "unauthorized-scope-refused" => {
            let mut harness = Harness::new()?;
            harness.add_source("source-a", 0x20, 0x21, SOURCE_A)?;
            let before = harness.workspace.current_revision().map_err(store_text)?;
            let generation = harness
                .workspace
                .eligibility_generation()
                .map_err(store_text)?;
            let mut request = harness.request(
                mneme_retention::OperationKind::Forget,
                mneme_retention::Selector::Source(rid(0x20)),
                "unauthorized",
            )?;
            request.scope = other_scope();
            let mut retention = mneme_retention::Retention::new(&mut harness.workspace);
            if !matches!(
                retention.plan(request).expect_err("unauthorized"),
                mneme_retention::RetentionError::Unauthorized
            ) {
                return Err("cross-scope selector was not refused".to_owned());
            }
            if harness.workspace.current_revision().map_err(store_text)? != before
                || harness
                    .workspace
                    .eligibility_generation()
                    .map_err(store_text)?
                    != generation
            {
                return Err("unauthorized request mutated the workspace".to_owned());
            }
            Ok(())
        }
        other => Err(format!("unknown retention/contracts expectation {other:?}")),
    }
}

/// Operation/selector and scope contract suite.
pub fn contracts(
    root: &std::path::Path,
    fixtures: &[crate::fixture::ResolvedFixture],
) -> Result<crate::report::SuiteOutcome, crate::HarnessError> {
    load_and_run(
        root,
        fixtures,
        "retention/contracts",
        "memory-retention",
        run_contracts,
    )
}
