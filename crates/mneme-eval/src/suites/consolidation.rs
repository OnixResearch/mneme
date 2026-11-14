//! Consolidation suites over a real workspace, a real proposal registry, and
//! the production acceptance gate.
//!
//! The generation path runs [`mneme_consolidation::adapter::consolidate_workspace`]
//! against a temporary workspace whose source really exists, so committed
//! proposals, idempotent replays, erasure suppression, and the refusal of an
//! unsupported acceptance are observed rather than simulated.

fn scope() -> Result<mneme_core::ScopeId, String> {
    mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "cedar")
        .map_err(|error| format!("invalid fixture scope: {error}"))
}

fn rid(byte: u8) -> mneme_core::RecordId {
    mneme_core::RecordId::from_bytes([byte; 16])
}

fn rev(byte: u8) -> mneme_core::RevisionId {
    mneme_core::RevisionId::from_bytes([byte; 16])
}

fn store_text(error: mneme_store::Failure) -> String {
    error.to_string()
}

fn memory_text(error: mneme_memory::EvidenceError) -> String {
    error.to_string()
}

fn adapter_text(error: mneme_consolidation::adapter::Failure) -> String {
    error.to_string()
}

fn retention_text(error: mneme_retention::PolicyError) -> String {
    error.to_string()
}

const SOURCE_TEXT: &str = "The Cedar project uses SQLite for its revision manifest.";
const SOURCE_KEY: mneme_consolidation::InputKey = mneme_consolidation::InputKey {
    record_id: mneme_core::RecordId::from_bytes([0x20; 16]),
    revision_id: mneme_core::RevisionId::from_bytes([0x21; 16]),
};

/// The stable name of one job status.
fn job_status_name(status: mneme_consolidation::JobStatus) -> &'static str {
    match status {
        mneme_consolidation::JobStatus::Running => "running",
        mneme_consolidation::JobStatus::Complete => "complete",
        mneme_consolidation::JobStatus::Partial => "partial",
        mneme_consolidation::JobStatus::Timeout => "timeout",
        mneme_consolidation::JobStatus::Cancelled => "cancelled",
        mneme_consolidation::JobStatus::Failed => "failed",
    }
}

/// The stable name of one proposal disposition.
fn disposition_name(disposition: &mneme_consolidation::ProposalDisposition) -> &'static str {
    match disposition {
        mneme_consolidation::ProposalDisposition::Pending => "pending",
        mneme_consolidation::ProposalDisposition::Accepted { .. } => "accepted",
        mneme_consolidation::ProposalDisposition::Rejected { .. } => "rejected",
        mneme_consolidation::ProposalDisposition::Blocked { .. } => "blocked",
    }
}

/// The stable name of one semantic-support review outcome.
fn support_name(outcome: &mneme_consolidation::SupportOutcome) -> &'static str {
    match outcome {
        mneme_consolidation::SupportOutcome::Supported => "supported",
        mneme_consolidation::SupportOutcome::Rejected => "rejected",
        mneme_consolidation::SupportOutcome::UnsupportedHypothesis => "unsupported-hypothesis",
    }
}

/// The stable name of one acceptance conflict.
fn conflict_name(kind: mneme_consolidation::commands::ConflictKind) -> &'static str {
    match kind {
        mneme_consolidation::commands::ConflictKind::MissingProposal => "missing-proposal",
        mneme_consolidation::commands::ConflictKind::StaleProposalRevision => {
            "stale-proposal-revision"
        }
        mneme_consolidation::commands::ConflictKind::StaleBase => "stale-base",
        mneme_consolidation::commands::ConflictKind::StaleGeneration => "stale-generation",
        mneme_consolidation::commands::ConflictKind::ChangedPolicy => "changed-policy",
        mneme_consolidation::commands::ConflictKind::Unauthorized => "unauthorized",
        mneme_consolidation::commands::ConflictKind::ChangedTarget => "changed-target",
        mneme_consolidation::commands::ConflictKind::AlteredSource => "altered-source",
        mneme_consolidation::commands::ConflictKind::ForgottenSource => "forgotten-source",
        mneme_consolidation::commands::ConflictKind::PrunedSource => "pruned-source",
        mneme_consolidation::commands::ConflictKind::CorruptSource => "corrupt-source",
        mneme_consolidation::commands::ConflictKind::IncompleteCoverage => "incomplete-coverage",
        mneme_consolidation::commands::ConflictKind::AlreadyDecided => "already-decided",
        mneme_consolidation::commands::ConflictKind::ProcedureRequiresValidator => {
            "procedure-requires-validator"
        }
        mneme_consolidation::commands::ConflictKind::UnsupportedAcceptance => {
            "unsupported-acceptance"
        }
        mneme_consolidation::commands::ConflictKind::IdempotencyMismatch => "idempotency-mismatch",
    }
}

fn outcome_conflict(outcome: &mneme_consolidation::commands::CommandOutcome) -> Option<String> {
    match outcome {
        mneme_consolidation::commands::CommandOutcome::Conflict { kind, .. } => {
            Some(conflict_name(*kind).to_owned())
        }
        mneme_consolidation::commands::CommandOutcome::Accepted { .. }
        | mneme_consolidation::commands::CommandOutcome::Rejected { .. } => None,
    }
}

fn outcome_kind(outcome: &mneme_consolidation::commands::CommandOutcome) -> &'static str {
    match outcome {
        mneme_consolidation::commands::CommandOutcome::Accepted { .. } => "accepted",
        mneme_consolidation::commands::CommandOutcome::Rejected { .. } => "rejected",
        mneme_consolidation::commands::CommandOutcome::Conflict { .. } => "conflict",
    }
}

pub(super) struct Harness {
    pub(super) _temp: tempfile::TempDir,
    pub(super) workspace: mneme_store::Workspace,
}

fn workspace_config() -> mneme_store::WorkspaceConfig {
    mneme_store::WorkspaceConfig::new(
        Box::new(mneme_store::FixedClock::new(
            mneme_core::Timestamp::from_nanos(1_000),
        )),
        Box::new(mneme_store::NoFaults),
    )
}

impl Harness {
    /// One workspace holding the entity and source every case consolidates.
    pub(super) fn new() -> Result<Self, String> {
        let temp = tempfile::tempdir().map_err(|error| error.to_string())?;
        let workspace =
            mneme_store::Workspace::create(temp.path(), workspace_config()).map_err(store_text)?;
        let mut harness = Harness {
            _temp: temp,
            workspace,
        };
        harness.seed()?;
        Ok(harness)
    }

    fn seed(&mut self) -> Result<(), String> {
        let scope = scope()?;
        self.commit(
            "entity",
            vec![mneme_store::RecordDraft {
                schema_version: 1,
                kind: mneme_core::RecordKind::Entity,
                record_id: rid(0x10),
                revision_id: rev(0x11),
                predecessor: None,
                scope: scope.clone(),
                payload: entity_payload("Cedar"),
            }],
            Vec::new(),
        )?;
        let (source, blob) = mneme_memory::build_source(
            SOURCE_KEY.record_id,
            SOURCE_KEY.revision_id,
            &scope,
            mneme_memory::SourceOptions {
                bytes: SOURCE_TEXT.as_bytes(),
                media_type: "text/plain",
                entity: Some(rid(0x10)),
                path_hint: Some("docs/cedar.txt"),
            },
        )
        .map_err(memory_text)?;
        self.commit("source", vec![source], vec![blob])
    }

    fn commit(
        &mut self,
        key: &str,
        records: Vec<mneme_store::RecordDraft>,
        blobs: Vec<mneme_store::SourceBlobDraft>,
    ) -> Result<(), String> {
        self.workspace
            .commit(mneme_store::CommitCommand {
                base: self.workspace.current_revision().map_err(store_text)?,
                actor: "evaluation-runner".to_owned(),
                scope: scope()?,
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

    pub(super) fn current(&self) -> Result<mneme_core::WorkspaceRevisionId, String> {
        self.workspace.current_revision().map_err(store_text)
    }

    fn generation(&self) -> Result<u64, String> {
        self.workspace.eligibility_generation().map_err(store_text)
    }

    pub(super) fn job(
        &self,
        id: &str,
        key: &str,
    ) -> Result<mneme_consolidation::adapter::WorkspaceJob, String> {
        Ok(mneme_consolidation::adapter::WorkspaceJob::new(
            scope()?,
            mneme_memory::Access::Operator,
            mneme_consolidation::adapter::JobRequest {
                actor: "evaluation-runner",
                job_id: id,
                idempotency_key: key,
                query: "Cedar",
                at: mneme_core::Timestamp::from_nanos(2_000),
                recorded_at: mneme_core::Timestamp::from_nanos(3_000),
            },
        ))
    }

    pub(super) fn consolidate(
        &mut self,
        job: &mneme_consolidation::adapter::WorkspaceJob,
    ) -> Result<mneme_consolidation::adapter::WorkspaceReceipt, String> {
        mneme_consolidation::adapter::consolidate_workspace(&mut self.workspace, job)
            .map_err(adapter_text)
    }

    fn view(&mut self) -> Result<mneme_memory::View, String> {
        mneme_memory::Engine::new(&mut self.workspace, mneme_memory::Access::Operator)
            .view()
            .map_err(memory_text)
    }

    /// The state acceptance is revalidated against, observed from the view.
    fn acceptance_state(
        &mut self,
        proposal: &mneme_consolidation::Proposal,
    ) -> Result<mneme_consolidation::commands::AcceptanceState, String> {
        let view = self.view()?;
        let suppressions = self.workspace.active_suppressions().map_err(store_text)?;
        mneme_consolidation::commands::AcceptanceState::observe(
            &view,
            &scope()?,
            proposal,
            &suppressions,
        )
    }

    /// One reviewed proposal against one real retained source revision.
    ///
    /// The batch is pinned to the current revision and generation, so the
    /// proposal it generates cites the source that really exists here.
    fn reviewed_proposal(
        &mut self,
        job_id: &str,
        key: &str,
        review: mneme_consolidation::SupportOutcome,
    ) -> Result<mneme_consolidation::Proposal, String> {
        let revision = self.current()?;
        let generation = self.generation()?;
        let batch = reviewed_batch(revision, generation)?;
        let job = consolidated_job(job_id, key, revision, batch.clone(), None)?;
        let input = reviewed_input()?;
        let mut proposal = mneme_consolidation::proposals::DeterministicGenerator
            .generate(&job, &batch, std::slice::from_ref(&input))?
            .into_iter()
            .next()
            .ok_or_else(|| "the deterministic generator produced no proposal".to_owned())?;
        mneme_consolidation::proposals::record_support_review(
            &mut proposal,
            mneme_consolidation::SupportReview {
                actor: "evaluation-reviewer".to_owned(),
                policy: "semantic-support/v1".to_owned(),
                outcome: review,
                detail: "reviewed against the retained source bytes".to_owned(),
            },
        )?;
        Ok(proposal)
    }

    fn register(
        &mut self,
        proposal: &mneme_consolidation::Proposal,
    ) -> Result<mneme_consolidation::commands::ProposalRegistry, String> {
        let state = self.acceptance_state(proposal)?;
        Self::register_at(proposal, &state)
    }

    /// Register one reviewed proposal against a state observed by the caller.
    ///
    /// The registry's observed state is caller-supplied, so a caller that keeps
    /// serving after a forget passes the state it just observed.
    fn register_at(
        proposal: &mneme_consolidation::Proposal,
        state: &mneme_consolidation::commands::AcceptanceState,
    ) -> Result<mneme_consolidation::commands::ProposalRegistry, String> {
        let mut registry = mneme_consolidation::commands::ProposalRegistry::new(state.clone());
        registry
            .register(registration_request(proposal, state))
            .map_err(|refusal| format!("{}: {}", conflict_name(refusal.kind), refusal.detail))?;
        Ok(registry)
    }
}

/// One reviewed proposal registered against an observed state.
fn registration_request(
    proposal: &mneme_consolidation::Proposal,
    state: &mneme_consolidation::commands::AcceptanceState,
) -> mneme_consolidation::commands::Registration {
    mneme_consolidation::commands::Registration {
        proposal: proposal.clone(),
        proposal_revision: 1,
        expected: state.clone(),
        coverage: mneme_consolidation::commands::ReviewedCoverage::incomplete(
            "ranked recall is not a complete source extent",
        ),
    }
}

/// The registry a refused registration left untouched.
///
/// A refusal stores nothing, so the returned registry holds no proposal under
/// `proposal_id` and no suppression for it; the caller can assert exactly that
/// against the same object it tried to register into.
fn registration_attempt(
    proposal: &mneme_consolidation::Proposal,
    state: &mneme_consolidation::commands::AcceptanceState,
) -> (
    mneme_consolidation::commands::ProposalRegistry,
    Option<mneme_consolidation::commands::RegistrationRefusal>,
) {
    let mut registry = mneme_consolidation::commands::ProposalRegistry::new(state.clone());
    let refusal = registry
        .register(registration_request(proposal, state))
        .err();
    (registry, refusal)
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

/// A one-unit batch pinned to the given revision and generation.
fn reviewed_batch(
    revision: mneme_core::WorkspaceRevisionId,
    generation: u64,
) -> Result<mneme_consolidation::InputBatch, String> {
    let unit = mneme_consolidation::InputUnit::new(
        SOURCE_KEY,
        mneme_consolidation::InputKind::SourceRevision,
        mneme_consolidation::InputAvailability::Retained,
    );
    Ok(mneme_consolidation::InputBatch {
        scope: scope()?,
        requested_revision: revision,
        served_revision: revision,
        eligibility_generation: generation,
        units: vec![unit],
        reviewed: std::collections::BTreeSet::from([SOURCE_KEY]),
        declared_extent: None,
        coverage: mneme_consolidation::BatchCoverage::Partial {
            reason: "ranked recall is not a complete source extent".to_owned(),
        },
        limitations: mneme_consolidation::RecallLimitations::complete(),
    })
}

fn reviewed_input() -> Result<mneme_consolidation::proposals::GeneratorInput, String> {
    Ok(mneme_consolidation::proposals::GeneratorInput {
        key: SOURCE_KEY,
        text: SOURCE_TEXT.to_owned(),
        span: Some(
            mneme_core::SourceSpan::new(
                0,
                u64::try_from(SOURCE_TEXT.len())
                    .map_err(|_| "fixture text is too long".to_owned())?
                    .checked_sub(1)
                    .ok_or_else(|| "fixture text is empty".to_owned())?,
            )
            .map_err(|error| error.to_owned())?,
        ),
        authority: mneme_consolidation::ProposalAuthority::Observed,
        derivation: None,
        ancestry_roots: std::collections::BTreeSet::from([SOURCE_KEY]),
    })
}

fn consolidated_job(
    job_id: &str,
    key: &str,
    revision: mneme_core::WorkspaceRevisionId,
    batch: mneme_consolidation::InputBatch,
    extractor: Option<mneme_consolidation::ExtractorDescriptor>,
) -> Result<mneme_consolidation::Job, String> {
    Ok(mneme_consolidation::Job {
        job_id: job_id.to_owned(),
        recorded_at: mneme_core::Timestamp::from_nanos(3_000),
        idempotency_key: key.to_owned(),
        scope: scope()?,
        base_revision: revision,
        policy_version: "consolidation-policy/v1".to_owned(),
        extractor,
        batch,
        limits: mneme_consolidation::JobLimits {
            max_inputs: 4,
            max_proposals: 4,
            max_time_ms: 1_000,
            max_model_calls: 0,
        },
        status: mneme_consolidation::JobStatus::Running,
    })
}

fn acceptance_command(
    registry: &mneme_consolidation::commands::ProposalRegistry,
    proposal_id: &str,
    key: &str,
) -> Result<mneme_consolidation::commands::AcceptanceCommand, String> {
    let inspection = registry.inspect(proposal_id)?;
    Ok(mneme_consolidation::commands::AcceptanceCommand {
        idempotency_key: key.to_owned(),
        proposal_id: proposal_id.to_owned(),
        proposal_revision: inspection.proposal_revision,
        expected: inspection.expected,
        decision: rid(0x50),
    })
}

fn retention_request(
    operation: mneme_retention::OperationKind,
    base: mneme_core::WorkspaceRevisionId,
    key: &str,
) -> Result<mneme_retention::Request, String> {
    Ok(mneme_retention::Request {
        actor: "evaluation-runner".to_owned(),
        scope: scope()?,
        base_revision: base,
        idempotency_key: key.to_owned(),
        operation,
        selector: mneme_retention::Selector::Source(SOURCE_KEY.record_id),
        effective: None,
        policy: mneme_retention::Policy {
            version: mneme_retention::POLICY_VERSION.to_owned(),
            retain_assertion_after_prune: true,
            block_content_replay: true,
            retain_withdrawn_evidence_metadata: true,
        },
    })
}

fn committed_proposal(case: &crate::cases::Case) -> Result<(), String> {
    let expectation = crate::suites::datalog::expectation(case)?;
    let expected_status = crate::suites::datalog::expected_text(expectation, "status", case)?;
    let expected_committed =
        crate::suites::datalog::expected_count(expectation, "committed", case)?;
    let lifecycle = crate::suites::datalog::expected_text(expectation, "lifecycle", case)?;
    let predicate = crate::suites::datalog::expected_text(expectation, "predicate", case)?;
    let value_contains =
        crate::suites::datalog::expected_text(expectation, "value-contains", case)?;
    let mut harness = Harness::new()?;
    let base = harness.current()?;
    let job = harness.job("job-committed", "consolidate-committed")?;
    let receipt = harness.consolidate(&job)?;
    if job_status_name(receipt.status) != expected_status
        || receipt.committed.len() != expected_committed
    {
        return Err(format!(
            "the consolidation reported {:?} with {} committed proposals",
            job_status_name(receipt.status),
            receipt.committed.len()
        ));
    }
    if receipt.base_revision != base || receipt.revision != harness.current()? || receipt.replayed {
        return Err("the consolidation did not commit exactly one new revision".to_owned());
    }
    let committed = receipt
        .committed
        .first()
        .ok_or_else(|| "no committed proposal".to_owned())?;
    let view = harness.view()?;
    let assertion = view.assertion(committed.assertion).map_err(memory_text)?;
    if assertion.lifecycle.symbol() != lifecycle || assertion.predicate != predicate {
        return Err(format!(
            "the committed assertion is {:?} {:?}",
            assertion.lifecycle.symbol(),
            assertion.predicate
        ));
    }
    let value = assertion.value.as_string().unwrap_or_default();
    if !value.contains(&value_contains) {
        return Err(format!(
            "the committed summary value {value:?} does not contain {value_contains:?}"
        ));
    }
    // Nothing on this path accepts: the assertion is proposed, not believed.
    if assertion.lifecycle != mneme_core::Lifecycle::Proposed || assertion.decision.is_some() {
        return Err("the consolidation path accepted its own proposal".to_owned());
    }
    let evidence = view.evidence(committed.evidence).map_err(memory_text)?;
    if evidence.assertion != committed.assertion
        || evidence.source != SOURCE_KEY.record_id
        || evidence.span.is_none()
        || evidence.relation != mneme_memory::SupportRelation::Supports
    {
        return Err("the committed evidence does not pin the cited source revision".to_owned());
    }
    if !assertion.evidence.contains(&committed.evidence) {
        return Err("the committed assertion does not cite its evidence".to_owned());
    }
    // A retry of the same request replays the recorded commit.
    let replay = harness.consolidate(&job)?;
    if !replay.replayed || replay.revision != receipt.revision {
        return Err("a retried consolidation did not replay its commit".to_owned());
    }
    Ok(())
}

fn unsupported_detail(case: &crate::cases::Case) -> Result<(), String> {
    let expectation = crate::suites::datalog::expectation(case)?;
    let conflict = crate::suites::datalog::expected_text(expectation, "conflict", case)?;
    let disposition = crate::suites::datalog::expected_text(expectation, "disposition", case)?;
    let support = crate::suites::datalog::expected_text(expectation, "support", case)?;
    let mut harness = Harness::new()?;
    let proposal = harness.reviewed_proposal(
        "job-unsupported",
        "consolidate-unsupported",
        mneme_consolidation::SupportOutcome::Rejected,
    )?;
    proposal.validate()?;
    // The review outcome itself is recorded: `unsupported-acceptance` fires for
    // any non-supported outcome, so without this check a proposal carrying no
    // review at all would satisfy the acceptance refusal.
    if support_name(&proposal.support.outcome) != support
        || disposition_name(&proposal.disposition) != disposition
    {
        return Err(format!(
            "a rejected review recorded support {:?} and disposition {:?}",
            support_name(&proposal.support.outcome),
            disposition_name(&proposal.disposition)
        ));
    }
    let mut registry = harness.register(&proposal)?;
    let command = acceptance_command(&registry, &proposal.proposal_id, "accept-unsupported")?;
    let outcome = registry.accept(command);
    if outcome_conflict(&outcome).as_deref() != Some(conflict.as_str()) {
        return Err(format!(
            "an unsupported detail was not refused: {outcome:?}"
        ));
    }
    let stored = registry.inspect(&proposal.proposal_id)?.proposal;
    if disposition_name(&stored.disposition) != disposition
        || support_name(&stored.support.outcome) != support
    {
        return Err(format!(
            "the refused acceptance left support {:?} and disposition {:?}",
            support_name(&stored.support.outcome),
            disposition_name(&stored.disposition)
        ));
    }
    Ok(())
}

fn partial_run(case: &crate::cases::Case) -> Result<(), String> {
    let expectation = crate::suites::datalog::expectation(case)?;
    let fixture = mneme_consolidation::fixture()?;
    let inputs = fixture
        .job
        .batch
        .units
        .iter()
        .map(|unit| mneme_consolidation::proposals::GeneratorInput {
            key: unit.key,
            text: format!("reviewed evidence {}", unit.key.record_id.to_hex()),
            span: None,
            authority: mneme_consolidation::ProposalAuthority::Observed,
            derivation: None,
            ancestry_roots: std::collections::BTreeSet::from([unit.key]),
        })
        .collect::<Vec<_>>();
    if inputs.len() < 2 {
        return Err("the fixture batch needs at least two units".to_owned());
    }
    let control = mneme_consolidation::runner::JobControl::new();
    let mut runner = mneme_consolidation::runner::Executor::start(fixture.job.clone())?;
    let first = runner.process_summary(&inputs[0], &control, 10)?;
    if first.is_empty()
        || job_status_name(runner.progress().status)
            != crate::suites::datalog::expected_text(expectation, "first-status", case)?
    {
        return Err("a partial run did not retain its first proposal".to_owned());
    }
    let progress = runner.progress().clone();
    let mut resumed = mneme_consolidation::runner::Executor::resume(fixture.job.clone(), progress)?;
    if !resumed
        .process_summary(&inputs[0], &control, 10)?
        .is_empty()
    {
        return Err("a retry duplicated a partial-run proposal".to_owned());
    }
    for input in &inputs[1..] {
        resumed.process_summary(input, &control, 10)?;
    }
    let completed = crate::suites::datalog::expected_count(expectation, "completed", case)?;
    let proposals = crate::suites::datalog::expected_count(expectation, "proposals", case)?;
    if job_status_name(resumed.progress().status)
        != crate::suites::datalog::expected_text(expectation, "resumed-status", case)?
        || resumed.progress().completed.len() != completed
        || resumed.progress().proposal_ids.len() != proposals
    {
        return Err(format!(
            "the resumed run reports {:?} with {} completed units and {} proposals",
            job_status_name(resumed.progress().status),
            resumed.progress().completed.len(),
            resumed.progress().proposal_ids.len()
        ));
    }
    Ok(())
}

fn supported_acceptance(case: &crate::cases::Case) -> Result<(), String> {
    let expectation = crate::suites::datalog::expectation(case)?;
    let mut harness = Harness::new()?;
    let proposal = harness.reviewed_proposal(
        "job-supported",
        "consolidate-supported",
        mneme_consolidation::SupportOutcome::Supported,
    )?;
    let mut registry = harness.register(&proposal)?;
    let command = acceptance_command(&registry, &proposal.proposal_id, "accept-supported")?;
    let outcome = registry.accept(command);
    if outcome_kind(&outcome)
        != crate::suites::datalog::expected_text(expectation, "outcome", case)?
    {
        return Err(format!(
            "a supported proposal was not accepted: {outcome:?}"
        ));
    }
    let inspection = registry.inspect(&proposal.proposal_id)?;
    if disposition_name(&inspection.proposal.disposition)
        != crate::suites::datalog::expected_text(expectation, "disposition", case)?
        || inspection.proposal_revision
            != crate::suites::datalog::expected_u64(expectation, "revision", case)?
    {
        return Err("acceptance did not update the proposal exactly once".to_owned());
    }
    Ok(())
}

fn stale_acceptance(case: &crate::cases::Case) -> Result<(), String> {
    let expectation = crate::suites::datalog::expectation(case)?;
    let mut harness = Harness::new()?;
    let proposal = harness.reviewed_proposal(
        "job-stale",
        "consolidate-stale",
        mneme_consolidation::SupportOutcome::Supported,
    )?;
    let mut registry = harness.register(&proposal)?;
    let command = acceptance_command(&registry, &proposal.proposal_id, "accept-stale")?;
    // Another commit moves the observed state, so the reviewed base is stale.
    harness.commit(
        "later",
        vec![mneme_store::RecordDraft {
            schema_version: 1,
            kind: mneme_core::RecordKind::Entity,
            record_id: rid(0x60),
            revision_id: rev(0x61),
            predecessor: None,
            scope: scope()?,
            payload: entity_payload("Later"),
        }],
        Vec::new(),
    )?;
    registry.current = harness.acceptance_state(&proposal)?;
    let outcome = registry.accept(command);
    let expected = crate::suites::datalog::expected_text(expectation, "conflict", case)?;
    if outcome_conflict(&outcome).as_deref() != Some(expected.as_str()) {
        return Err(format!("a stale base was not refused: {outcome:?}"));
    }
    Ok(())
}

fn repeated_acceptance(case: &crate::cases::Case) -> Result<(), String> {
    let expectation = crate::suites::datalog::expectation(case)?;
    let mut harness = Harness::new()?;
    let proposal = harness.reviewed_proposal(
        "job-repeat",
        "consolidate-repeat",
        mneme_consolidation::SupportOutcome::Supported,
    )?;
    let mut registry = harness.register(&proposal)?;
    let command = acceptance_command(&registry, &proposal.proposal_id, "accept-repeat")?;
    let first = registry.accept(command.clone());
    if outcome_kind(&first) != crate::suites::datalog::expected_text(expectation, "outcome", case)?
    {
        return Err(format!("the first acceptance failed: {first:?}"));
    }
    let revision = registry.inspect(&proposal.proposal_id)?.proposal_revision;
    let repeated = registry.accept(command);
    if repeated != first {
        return Err("a repeated acceptance did not return the recorded outcome".to_owned());
    }
    if registry.inspect(&proposal.proposal_id)?.proposal_revision != revision {
        return Err("a repeated acceptance advanced the proposal again".to_owned());
    }
    Ok(())
}

fn later_ingestion(case: &crate::cases::Case) -> Result<(), String> {
    let expectation = crate::suites::datalog::expectation(case)?;
    let mut harness = Harness::new()?;
    let mut proposal = harness.reviewed_proposal(
        "job-supersede",
        "consolidate-supersede",
        mneme_consolidation::SupportOutcome::Supported,
    )?;
    proposal.operation = mneme_consolidation::ProposalOperation::Supersession(
        mneme_consolidation::SupersessionProposal {
            prior: rid(0x40),
            prior_authority: mneme_consolidation::ProposalAuthority::Authored,
            replacement: mneme_core::Value::string("PostgreSQL"),
            reason: "newer import".to_owned(),
            basis: mneme_consolidation::SupersessionBasis::LaterIngestion,
        },
    );
    let expected = crate::suites::datalog::expected_text(expectation, "error-contains", case)?;
    match proposal.validate() {
        Ok(()) => Err("ingestion order superseded an authored assertion".to_owned()),
        Err(detail) => {
            if !detail.contains(&expected) {
                return Err(format!(
                    "a later-ingestion supersession was refused for another reason: {detail}"
                ));
            }
            Ok(())
        }
    }
}

fn forget_blocks(case: &crate::cases::Case) -> Result<(), String> {
    let expectation = crate::suites::datalog::expectation(case)?;
    let registration_refusal =
        crate::suites::datalog::expected_text(expectation, "registration-refusal", case)?;
    let registration_detail =
        crate::suites::datalog::expected_text(expectation, "registration-detail-contains", case)?;
    let inspect_refusal =
        crate::suites::datalog::expected_text(expectation, "inspect-refusal-contains", case)?;
    let suppression_reason =
        crate::suites::datalog::expected_text(expectation, "suppression-reason-contains", case)?;
    let accept_conflict =
        crate::suites::datalog::expected_text(expectation, "accept-conflict", case)?;
    let declared = Expectation {
        registration: &registration_refusal,
        registration_detail: &registration_detail,
        inspection: &inspect_refusal,
        suppression: &suppression_reason,
        acceptance: &accept_conflict,
    };
    let mut harness = Harness::new()?;
    let proposal = harness.reviewed_proposal(
        "job-forget",
        "consolidate-forget",
        mneme_consolidation::SupportOutcome::Supported,
    )?;
    let reviewed = harness.acceptance_state(&proposal)?;
    let mut registry = Harness::register_at(&proposal, &reviewed)?;
    let base = harness.current()?;
    let forget = retention_request(
        mneme_retention::OperationKind::Forget,
        base,
        "consolidate-forget-source",
    )?;
    mneme_retention::Engine::new(&mut harness.workspace)
        .execute(forget)
        .map_err(retention_text)?;
    // The registry's observed state is caller-supplied, so a caller that keeps
    // serving proposals re-observes the workspace after the forget. Only the
    // refreshed state carries the suppression that blocks the in-flight
    // proposal.
    let observed = harness.acceptance_state(&proposal)?;
    if !observed.forgotten.contains(&SOURCE_KEY.record_id) {
        return Err(
            "the observed post-forget state does not report the forgotten source".to_owned(),
        );
    }
    let is_quotable = observed
        .sources
        .get(&SOURCE_KEY)
        .is_some_and(mneme_consolidation::commands::SourceState::is_quotable);
    if is_quotable != crate::suites::datalog::expected_flag(expectation, "source-quotable", case)? {
        return Err(format!(
            "the observed source state is quotable {is_quotable}, which the fixture contradicts"
        ));
    }
    registry.current = observed.clone();
    // The in-flight proposal is blocked and redacted before the next attempt,
    // and its refusal names the suppression rather than the proposal content.
    require_suppressed(&proposal, &mut registry, &declared)?;
    require_acceptance_blocked(&mut registry, &proposal, &reviewed, &declared)?;
    require_reregistration_refused(&mut harness, &declared)?;
    require_post_forget_empty(&mut harness, expectation, case)
}

/// The refusal texts the forget fixture declares for its blocked proposal.
struct Expectation<'a> {
    registration: &'a str,
    registration_detail: &'a str,
    inspection: &'a str,
    suppression: &'a str,
    acceptance: &'a str,
}

/// The in-flight proposal is suppressed and no longer servable.
fn require_suppressed(
    proposal: &mneme_consolidation::Proposal,
    registry: &mut mneme_consolidation::commands::ProposalRegistry,
    declared: &Expectation<'_>,
) -> Result<(), String> {
    let suppressed = registry.suppress_forgotten();
    if suppressed != vec![proposal.proposal_id.clone()] {
        return Err(format!(
            "the forget suppressed {suppressed:?} instead of the reviewed proposal"
        ));
    }
    // A suppressed proposal keeps its identity and the reason it is blocked,
    // without the derived content it was carrying.
    match registry.suppression_reason(&proposal.proposal_id) {
        Some(reason) => {
            if !reason.contains(declared.suppression) {
                return Err(format!(
                    "the suppressed proposal reports reason {reason:?}, expected it to contain {:?}",
                    declared.suppression
                ));
            }
        }
        None => return Err("a suppressed proposal reports no suppression reason".to_owned()),
    }
    // Serving the in-flight proposal is refused, and the refusal names the
    // retention suppression rather than the proposal's content.
    check_inspect_refused(registry, &proposal.proposal_id, declared.inspection)?;
    Ok(())
}

/// Acceptance of a suppressed proposal is a terminal-disposition conflict.
fn require_acceptance_blocked(
    registry: &mut mneme_consolidation::commands::ProposalRegistry,
    proposal: &mneme_consolidation::Proposal,
    reviewed: &mneme_consolidation::commands::AcceptanceState,
    declared: &Expectation<'_>,
) -> Result<(), String> {
    // Acceptance of a suppressed proposal is a terminal-disposition conflict:
    // the suppression already blocked it, so no second acceptance applies.
    let command = mneme_consolidation::commands::AcceptanceCommand {
        idempotency_key: "accept-suppressed".to_owned(),
        proposal_id: proposal.proposal_id.clone(),
        proposal_revision: 1,
        expected: reviewed.clone(),
        decision: rid(0x50),
    };
    let outcome = registry.accept(command);
    if outcome_conflict(&outcome).as_deref() != Some(declared.acceptance) {
        return Err(format!(
            "acceptance of a suppressed proposal reported {outcome:?}"
        ));
    }
    Ok(())
}

/// Re-registering the same content after the forget is refused and stores nothing.
fn require_reregistration_refused(
    harness: &mut Harness,
    declared: &Expectation<'_>,
) -> Result<(), String> {
    // A proposal of the same content, reviewed against the post-forget state,
    // is refused at registration with the forgotten-source conflict and stores
    // nothing: registration is the point where non-quotable premises are
    // refused, so the derived text never re-enters the registry.
    let fresh = harness.reviewed_proposal(
        "job-forget-fresh",
        "consolidate-forget-fresh",
        mneme_consolidation::SupportOutcome::Supported,
    )?;
    let fresh_state = harness.acceptance_state(&fresh)?;
    let (attempt, refusal) = registration_attempt(&fresh, &fresh_state);
    match refusal {
        Some(refusal) => {
            if conflict_name(refusal.kind) != declared.registration {
                return Err(format!(
                    "re-registering forgotten content was refused as {}: {}",
                    conflict_name(refusal.kind),
                    refusal.detail
                ));
            }
            if !refusal.detail.contains(declared.registration_detail) {
                return Err(format!(
                    "the registration refusal says {:?}, expected it to contain {:?}",
                    refusal.detail, declared.registration_detail
                ));
            }
        }
        None => {
            return Err("re-registering forgotten content was stored as a proposal".to_owned());
        }
    }
    if attempt.inspect(&fresh.proposal_id).is_ok()
        || attempt.suppression_reason(&fresh.proposal_id).is_some()
        || attempt.current != fresh_state
    {
        return Err("a refused registration stored proposal state".to_owned());
    }
    Ok(())
}

/// A consolidation run after the forget commits nothing.
fn require_post_forget_empty(
    harness: &mut Harness,
    expectation: &serde_json::Value,
    case: &crate::cases::Case,
) -> Result<(), String> {
    // A consolidation run over the same content after the forget commits
    // nothing: the adapter reviews only units whose exact bytes are still
    // retained, so the forgotten source never becomes a proposal again.
    let job = harness.job("job-forget-after", "consolidate-forget-after")?;
    let after = harness.consolidate(&job)?;
    if after.committed.len()
        != crate::suites::datalog::expected_count(expectation, "committed-after-forget", case)?
    {
        return Err(format!(
            "a post-forget run committed {} proposals",
            after.committed.len()
        ));
    }
    Ok(())
}

/// Require that serving one proposal is refused by its retention suppression.
fn check_inspect_refused(
    registry: &mneme_consolidation::commands::ProposalRegistry,
    proposal_id: &str,
    expected: &str,
) -> Result<(), String> {
    match registry.inspect(proposal_id) {
        Ok(_) => Err(format!(
            "a proposal citing a forgotten source stayed inspectable: {proposal_id}"
        )),
        Err(detail) => {
            if !detail.contains(expected) {
                return Err(format!(
                    "the suppressed proposal was refused for another reason: {detail}"
                ));
            }
            Ok(())
        }
    }
}

fn pruning_keeps_envelope(case: &crate::cases::Case) -> Result<(), String> {
    let expectation = crate::suites::datalog::expectation(case)?;
    let quoted_refusal =
        crate::suites::datalog::expected_text(expectation, "quoted-refusal", case)?;
    let mut harness = Harness::new()?;
    let base = harness.current()?;
    let prune = retention_request(
        mneme_retention::OperationKind::SourcePruning,
        base,
        "consolidate-prune-source",
    )?;
    mneme_retention::Engine::new(&mut harness.workspace)
        .execute(prune)
        .map_err(retention_text)?;
    let referenced = harness.reviewed_proposal(
        "job-pruned",
        "consolidate-pruned",
        mneme_consolidation::SupportOutcome::Supported,
    )?;
    // A proposal that quotes pruned bytes is refused at registration with the
    // pruned-source conflict and stores nothing: the registry never holds text
    // derived from bytes that are gone.
    let pruned_state = harness.acceptance_state(&referenced)?;
    let (attempt, refusal) = registration_attempt(&referenced, &pruned_state);
    match refusal {
        Some(refusal) => {
            if conflict_name(refusal.kind) != quoted_refusal {
                return Err(format!(
                    "a proposal quoting pruned bytes was refused as {}: {}",
                    conflict_name(refusal.kind),
                    refusal.detail
                ));
            }
        }
        None => return Err("a proposal quoting pruned bytes was registered".to_owned()),
    }
    if attempt.inspect(&referenced.proposal_id).is_ok()
        || attempt
            .suppression_reason(&referenced.proposal_id)
            .is_some()
    {
        return Err("a refused registration stored proposal state".to_owned());
    }
    // The same claim with no quoted span keeps its retained envelope.
    let mut envelope = referenced.clone();
    envelope.proposal_id = "pruned-envelope".to_owned();
    envelope.premises[0].span = None;
    if !crate::suites::datalog::expected_flag(expectation, "envelope-accepted", case)? {
        return Ok(());
    }
    let mut registry = harness.register(&envelope)?;
    let command = acceptance_command(&registry, &envelope.proposal_id, "accept-envelope")?;
    let outcome = registry.accept(command);
    if outcome_kind(&outcome) != "accepted" {
        return Err(format!(
            "the retained claim envelope was refused: {outcome:?}"
        ));
    }
    Ok(())
}

/// The consolidation/summary scenarios this runner implements.
const SUMMARY_SCENARIOS: &[crate::suites::datalog::Scenario] = &[
    crate::suites::datalog::Scenario {
        id: "supported-extraction-preserves-evidence",
        expect: "committed-proposal",
        run: committed_proposal,
    },
    crate::suites::datalog::Scenario {
        id: "unsupported-detail-cannot-be-certified",
        expect: "unsupported-acceptance",
        run: unsupported_detail,
    },
    crate::suites::datalog::Scenario {
        id: "partial-run-retains-validated-evidence",
        expect: "partial-resume",
        run: partial_run,
    },
];

/// The consolidation/promotion scenarios this runner implements.
const PROMOTION_SCENARIOS: &[crate::suites::datalog::Scenario] = &[
    crate::suites::datalog::Scenario {
        id: "supported-proposal-acceptance",
        expect: "supported-acceptance",
        run: supported_acceptance,
    },
    crate::suites::datalog::Scenario {
        id: "stale-acceptance-conflict",
        expect: "stale-acceptance",
        run: stale_acceptance,
    },
    crate::suites::datalog::Scenario {
        id: "repeated-acceptance-is-idempotent",
        expect: "repeat-idempotent",
        run: repeated_acceptance,
    },
    crate::suites::datalog::Scenario {
        id: "later-ingestion-does-not-supersede-authored",
        expect: "ingestion-order",
        run: later_ingestion,
    },
];

/// The consolidation/invalidation scenarios this runner implements.
const INVALIDATION_SCENARIOS: &[crate::suites::datalog::Scenario] = &[
    crate::suites::datalog::Scenario {
        id: "explicit-forget-blocks-acceptance",
        expect: "forget-suppression",
        run: forget_blocks,
    },
    crate::suites::datalog::Scenario {
        id: "pruned-bytes-preserve-claim-envelope",
        expect: "pruned-envelope",
        run: pruning_keeps_envelope,
    },
];

pub fn summary(
    _root: &std::path::Path,
    fixtures: &[crate::cases::ResolvedFixture],
) -> Result<crate::summary::SuiteOutcome, crate::HarnessError> {
    crate::suites::datalog::run_scenarios(
        fixtures,
        "consolidation/summary",
        "memory-consolidation",
        SUMMARY_SCENARIOS,
    )
}

pub fn promotion(
    _root: &std::path::Path,
    fixtures: &[crate::cases::ResolvedFixture],
) -> Result<crate::summary::SuiteOutcome, crate::HarnessError> {
    crate::suites::datalog::run_scenarios(
        fixtures,
        "consolidation/promotion",
        "memory-consolidation",
        PROMOTION_SCENARIOS,
    )
}

pub fn invalidation(
    _root: &std::path::Path,
    fixtures: &[crate::cases::ResolvedFixture],
) -> Result<crate::summary::SuiteOutcome, crate::HarnessError> {
    crate::suites::datalog::run_scenarios(
        fixtures,
        "consolidation/invalidation",
        "memory-consolidation",
        INVALIDATION_SCENARIOS,
    )
}
