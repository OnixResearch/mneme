//! Behavioral retention suites over real workspaces and managed blobs.

// The suite uses constant fixture identities; a failure is a harness defect.
#![allow(unknown_lints, no_unwrap)] // test/fixture code fails by panic, not a production path
#![allow(clippy::expect_used)]

use std::path::Path;

use mneme_core::{
    ContentDigest, Lifecycle, Origin, RecordId, Reference, RevisionId, ScopeClass, ScopeId,
    SourceSpan, Timestamp, ValidTime, Value,
};
use mneme_memory::{
    DecisionKind, Memory, Stance, build_assertion_revision, build_decision, build_evidence,
    build_proposed_assertion, build_source,
};
use mneme_retention::{OperationKind, Retention, RetentionPolicy, RetentionRequest, Selector};
use mneme_store::{
    CommitCommand, FixedClock, NoFaults, StoreError, Workspace, WorkspaceConfig, blob,
};
use tempfile::TempDir;

use crate::HarnessError;
use crate::fixture::{Case, ResolvedFixture};
use crate::report::SuiteOutcome;
use crate::suites::{finish, load_cases};

fn scope() -> ScopeId {
    ScopeId::new(ScopeClass::Project, "cedar").expect("scope")
}

fn other_scope() -> ScopeId {
    ScopeId::new(ScopeClass::Project, "birch").expect("scope")
}

fn rid(byte: u8) -> RecordId {
    RecordId::from_bytes([byte; 16])
}

fn rev(byte: u8) -> RevisionId {
    RevisionId::from_bytes([byte; 16])
}

const SOURCE_A: &[u8] = b"= Cedar\n\nThe service stores exact bytes. [anchor]\n";
const SOURCE_B: &[u8] = b"= Birch\n\nAn independent source. [anchor]\n";

struct Harness {
    temp: TempDir,
    workspace: Workspace,
}

impl Harness {
    fn new() -> Result<Self, String> {
        let temp = tempfile::tempdir().map_err(|error| error.to_string())?;
        let workspace = Workspace::create(
            temp.path(),
            WorkspaceConfig {
                clock: Box::new(FixedClock::new(Timestamp::from_nanos(1_000))),
                faults: Box::new(NoFaults),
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
        scope: ScopeId,
        records: Vec<mneme_store::RecordDraft>,
        sources: Vec<mneme_store::SourceBlobDraft>,
    ) -> Result<(), String> {
        let base = self.workspace.current_revision().map_err(store_text)?;
        self.workspace
            .commit(CommitCommand {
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
        let (source, blob) = build_source(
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

    fn add_assertion(&mut self, with_second_source: bool) -> Result<RecordId, String> {
        self.add_source("source-a", 0x20, 0x21, SOURCE_A)?;
        if with_second_source {
            self.add_source("source-b", 0x22, 0x23, SOURCE_B)?;
        }
        let span = SourceSpan::new(0, 10).expect("constant span");
        let mut evidence = vec![build_evidence(
            rid(0x30),
            rev(0x31),
            &scope(),
            rid(0x40),
            rid(0x20),
            rev(0x21),
            Some(span),
            Some("anchor"),
            mneme_memory::SupportRelation::Supports,
            Origin::AuthoredStatement,
            &[],
        )];
        if with_second_source {
            evidence.push(build_evidence(
                rid(0x32),
                rev(0x33),
                &scope(),
                rid(0x40),
                rid(0x22),
                rev(0x23),
                Some(span),
                Some("anchor"),
                mneme_memory::SupportRelation::Supports,
                Origin::AuthoredStatement,
                &[],
            ));
        }
        let references = evidence
            .iter()
            .map(|draft| Reference::local(draft.record_id, mneme_core::RecordKind::Evidence))
            .collect::<Vec<_>>();
        let assertion = build_proposed_assertion(
            rid(0x40),
            rev(0x41),
            &scope(),
            mneme_core::fixtures::entity_id(),
            "storage-policy",
            Value::string("retain exact bytes"),
            Stance::Affirm,
            Origin::AuthoredStatement,
            "author",
            ValidTime::always(),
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
        let decision = build_decision(
            rid(0x50),
            rev(0x51),
            &scope(),
            DecisionKind::Acceptance,
            rid(0x40),
            "author",
            "evaluation-policy/v1",
            self.workspace.current_revision().map_err(store_text)?,
            "accepted",
            "suite acceptance",
            &[],
            &[],
        );
        let accepted = build_assertion_revision(
            &current,
            rev(0x42),
            Lifecycle::Accepted,
            Reference::local(rid(0x50), mneme_core::RecordKind::Decision),
            None,
        );
        self.commit("accept", vec![decision, accepted], Vec::new())?;
        Ok(rid(0x40))
    }

    fn request(
        &self,
        operation: OperationKind,
        selector: Selector,
        key: &str,
    ) -> Result<RetentionRequest, String> {
        Ok(RetentionRequest {
            actor: "evaluation-runner".to_owned(),
            scope: scope(),
            base_revision: self.workspace.current_revision().map_err(store_text)?,
            idempotency_key: key.to_owned(),
            operation,
            selector,
            effective: None,
            policy: RetentionPolicy::default(),
        })
    }

    fn beliefs(&mut self) -> Result<Vec<mneme_memory::AssertionView>, String> {
        let memory = Memory::new(&mut self.workspace);
        memory
            .view()
            .map_err(|error| error.to_string())?
            .current_beliefs(&mneme_memory::BeliefView {
                scope: scope(),
                at: Timestamp::from_nanos(5_000),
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

fn store_text(error: StoreError) -> String {
    error.to_string()
}

fn source_blob_path(root: &Path, bytes: &[u8]) -> std::path::PathBuf {
    blob::blob_path(root, ContentDigest::of_source_bytes(bytes))
}

fn run_pruning(_root: &Path, case: &Case) -> Result<(), String> {
    match case.expect.as_str() {
        "prune-keeps-permitted-assertion" => {
            let mut harness = Harness::new()?;
            let assertion = harness.add_assertion(false)?;
            let path = source_blob_path(harness.temp.path(), SOURCE_A);
            let request = harness.request(
                OperationKind::SourcePruning,
                Selector::Source(rid(0x20)),
                "prune",
            )?;
            let result = {
                let mut retention = Retention::new(&mut harness.workspace);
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
                let memory = Memory::new(&mut harness.workspace);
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

fn run_retraction(_root: &Path, case: &Case) -> Result<(), String> {
    match case.expect.as_str() {
        "one-independent-proof-survives" => {
            let mut harness = Harness::new()?;
            let assertion = harness.add_assertion(true)?;
            let request = harness.request(
                OperationKind::AssertionRetraction,
                Selector::SourceSupport(rid(0x20)),
                "withdraw-support",
            )?;
            {
                let mut retention = Retention::new(&mut harness.workspace);
                retention
                    .execute(request)
                    .map_err(|error| error.to_string())?;
            }
            let memory = Memory::new(&mut harness.workspace);
            let view = memory.view().map_err(|error| error.to_string())?;
            if !view.assertion_eligible(assertion) {
                return Err("independent proof did not sustain the conclusion".to_owned());
            }
            let explanation = view
                .explain(assertion, Default::default())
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
                OperationKind::AssertionRetraction,
                Selector::Assertion(assertion),
                "retract",
            )?;
            {
                let mut retention = Retention::new(&mut harness.workspace);
                retention
                    .execute(request)
                    .map_err(|error| error.to_string())?;
            }
            let memory = Memory::new(&mut harness.workspace);
            let view = memory.view().map_err(|error| error.to_string())?;
            if view
                .assertion(assertion)
                .map_err(|error| error.to_string())?
                .lifecycle
                != Lifecycle::Retracted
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

fn run_forget(_root: &Path, case: &Case) -> Result<(), String> {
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
            let evidence_path = blob::blob_path(harness.temp.path(), evidence.full_digest());
            let request =
                harness.request(OperationKind::Forget, Selector::Source(rid(0x20)), "forget")?;
            {
                let mut retention = Retention::new(&mut harness.workspace);
                retention
                    .execute(request)
                    .map_err(|error| error.to_string())?;
            }
            for path in [&source, &evidence_path] {
                if path.exists() {
                    return Err(format!("forgotten payload remains at {}", path.display()));
                }
            }
            let memory = Memory::new(&mut harness.workspace);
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
            let (other, blob) = build_source(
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
                OperationKind::Forget,
                Selector::Source(rid(0x20)),
                "shared-forget",
            )?;
            let result = {
                let mut retention = Retention::new(&mut harness.workspace);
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

fn run_replay(_root: &Path, case: &Case) -> Result<(), String> {
    match case.expect.as_str() {
        "replay-under-new-identity-blocked" => {
            let mut harness = Harness::new()?;
            harness.add_source("source-a", 0x20, 0x21, SOURCE_A)?;
            let request = harness.request(
                OperationKind::Forget,
                Selector::Source(rid(0x20)),
                "forget-replay",
            )?;
            {
                let mut retention = Retention::new(&mut harness.workspace);
                retention
                    .execute(request)
                    .map_err(|error| error.to_string())?;
            }
            let (source, blob) = build_source(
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
                .commit(CommitCommand {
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
            if !matches!(error, StoreError::RetentionSuppressed { .. }) {
                return Err(format!("unexpected replay error {error}"));
            }
            Ok(())
        }
        other => Err(format!("unknown retention/replay expectation {other:?}")),
    }
}

fn load_and_run(
    root: &Path,
    fixtures: &[ResolvedFixture],
    suite: &str,
    capability: &str,
    run: fn(&Path, &Case) -> Result<(), String>,
) -> Result<SuiteOutcome, HarnessError> {
    let mut outcomes = Vec::new();
    for fixture in fixtures {
        for case in load_cases(&fixture.path, &fixture.entry.suite)? {
            outcomes.push(finish(&case, run(root, &case)));
        }
    }
    Ok(SuiteOutcome::from_cases(suite, capability, outcomes))
}

/// Source-pruning suite.
pub fn pruning(root: &Path, fixtures: &[ResolvedFixture]) -> Result<SuiteOutcome, HarnessError> {
    load_and_run(
        root,
        fixtures,
        "retention/pruning",
        "memory-retention",
        run_pruning,
    )
}

/// Retraction and support-invalidation suite.
pub fn retraction(root: &Path, fixtures: &[ResolvedFixture]) -> Result<SuiteOutcome, HarnessError> {
    load_and_run(
        root,
        fixtures,
        "retention/retraction",
        "memory-retention",
        run_retraction,
    )
}

/// Forget and managed-cleanup suite.
pub fn forget(root: &Path, fixtures: &[ResolvedFixture]) -> Result<SuiteOutcome, HarnessError> {
    load_and_run(
        root,
        fixtures,
        "retention/forget",
        "memory-retention",
        run_forget,
    )
}

/// Replay/rebuild suppression suite.
pub fn replay(root: &Path, fixtures: &[ResolvedFixture]) -> Result<SuiteOutcome, HarnessError> {
    load_and_run(
        root,
        fixtures,
        "retention/replay",
        "memory-retention",
        run_replay,
    )
}

fn run_contracts(_root: &Path, case: &Case) -> Result<(), String> {
    match case.expect.as_str() {
        "valid-time-expiry-removes-applicability" => {
            let mut harness = Harness::new()?;
            let assertion = harness.add_assertion(false)?;
            let effective = Timestamp::from_nanos(4_000);
            let mut request = harness.request(
                OperationKind::ValidTimeExpiry,
                Selector::Assertion(assertion),
                "expire",
            )?;
            request.effective = Some(effective);
            {
                let mut retention = Retention::new(&mut harness.workspace);
                retention
                    .execute(request)
                    .map_err(|error| error.to_string())?;
            }
            let memory = Memory::new(&mut harness.workspace);
            let view = memory.view().map_err(|error| error.to_string())?;
            if view
                .assertion(assertion)
                .map_err(|error| error.to_string())?
                .valid_time
                != (ValidTime::Bounded {
                    start: None,
                    end: Some(effective),
                })
            {
                return Err("expiry did not bound valid time".to_owned());
            }
            if !view
                .current_beliefs(&mneme_memory::BeliefView {
                    scope: scope(),
                    at: Timestamp::from_nanos(5_000),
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
                OperationKind::ValidTimeExpiry,
                Selector::Source(rid(0x20)),
                "ambiguous",
            )?;
            let mut retention = Retention::new(&mut harness.workspace);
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
                OperationKind::Forget,
                Selector::Source(rid(0x20)),
                "unauthorized",
            )?;
            request.scope = other_scope();
            let mut retention = Retention::new(&mut harness.workspace);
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
pub fn contracts(root: &Path, fixtures: &[ResolvedFixture]) -> Result<SuiteOutcome, HarnessError> {
    load_and_run(
        root,
        fixtures,
        "retention/contracts",
        "memory-retention",
        run_contracts,
    )
}
