//! Consolidation evaluation suites over the real proposal/acceptance types.

use mneme_consolidation::generator::Extractor;

fn fixture() -> Result<mneme_consolidation::ConsolidationFixture, String> {
    mneme_consolidation::fixture()
}

fn source_key() -> mneme_consolidation::InputKey {
    mneme_consolidation::InputKey {
        record_id: mneme_core::RecordId::from_bytes([0x20; 16]),
        revision_id: mneme_core::RevisionId::from_bytes([0x21; 16]),
    }
}

fn state(
    fixture: &mneme_consolidation::ConsolidationFixture,
    pruned: bool,
) -> mneme_consolidation::commands::AcceptanceState {
    let sources = fixture
        .job
        .batch
        .units
        .iter()
        .map(|unit| {
            let digest = format!("sha256:{}", unit.key.record_id.to_hex());
            let status = if pruned && unit.key == source_key() {
                mneme_consolidation::commands::SourceState::Pruned { digest }
            } else {
                mneme_consolidation::commands::SourceState::Retained { digest }
            };
            (unit.key, status)
        })
        .collect();
    mneme_consolidation::commands::AcceptanceState {
        scope: fixture.job.scope.clone(),
        base_revision: fixture.job.base_revision,
        eligibility_generation: fixture.job.batch.eligibility_generation,
        forgotten: std::collections::BTreeSet::new(),
        targets: std::collections::BTreeMap::new(),
        sources,
    }
}

fn registry(
    fixture: &mneme_consolidation::ConsolidationFixture,
    proposal: &mneme_consolidation::ConsolidationProposal,
    pruned: bool,
) -> Result<mneme_consolidation::commands::ProposalRegistry, String> {
    let state = state(fixture, pruned);
    let mut registry = mneme_consolidation::commands::ProposalRegistry::new(state.clone());
    registry.register(proposal.clone(), 1, state)?;
    Ok(registry)
}

fn acceptance(
    registry: &mneme_consolidation::commands::ProposalRegistry,
    id: &str,
) -> Result<mneme_consolidation::commands::AcceptanceCommand, String> {
    let inspection = registry
        .inspect("proposal-summary")
        .map_err(|error| error.to_string())?;
    Ok(mneme_consolidation::commands::AcceptanceCommand {
        idempotency_key: id.to_owned(),
        proposal_id: "proposal-summary".to_owned(),
        proposal_revision: 1,
        expected: inspection.expected,
        decision: mneme_core::RecordId::from_bytes([0x50; 16]),
    })
}

fn summary_proposal(
    fixture: &mneme_consolidation::ConsolidationFixture,
) -> mneme_consolidation::ConsolidationProposal {
    fixture.proposals[0].clone()
}

struct UnsupportedExtractor;

impl Extractor for UnsupportedExtractor {
    fn extract(
        &self,
        _input: &mneme_consolidation::generator::GeneratorInput,
    ) -> Result<Vec<mneme_consolidation::generator::ExtractedClaim>, String> {
        Ok(vec![mneme_consolidation::generator::ExtractedClaim {
            claim_id: "unsupported-storage".to_owned(),
            subject: mneme_core::RecordId::from_bytes([0x10; 16]),
            predicate: "storage-engine".to_owned(),
            value: mneme_core::Value::string("PostgreSQL"),
            span: match mneme_core::SourceSpan::new(23, 28) {
                Ok(span) => span,
                Err(error) => return Err(error.to_owned()),
            },
            quote: "SQLite".to_owned(),
        }])
    }
}

#[allow(unknown_lints, function_length)] // Octet structural exception: cohesive state-machine code; split tracked separately
fn run_summary(case: &crate::fixture::Case) -> Result<(), String> {
    let fixture = fixture()?;
    match case.expect.as_str() {
        "supported-extraction-preserves-evidence" => {
            let input = mneme_consolidation::generator::GeneratorInput {
                key: source_key(),
                text: "The Cedar project uses SQLite.".to_owned(),
                span: mneme_core::SourceSpan::new(0, 29).ok(),
            };
            let proposals = mneme_consolidation::generator::DeterministicGenerator.generate(
                &fixture.job,
                &fixture.job.batch,
                std::slice::from_ref(&input),
            )?;
            let proposal = proposals.first().ok_or("missing summary")?;
            mneme_consolidation::validate_proposal_against_batch(proposal, &fixture.job.batch)?;
            let premise = proposal.premises.first().ok_or("missing premise")?;
            if premise.record_id != input.key.record_id
                || premise.revision_id != input.key.revision_id
                || !premise.ancestry_roots.contains(&input.key)
                || !matches!(
                    proposal.operation,
                    mneme_consolidation::ProposalOperation::Summary(_)
                )
            {
                return Err("summary lost exact source ancestry".to_owned());
            }
            if proposal.support.outcome
                != mneme_consolidation::SupportOutcome::UnsupportedHypothesis
                || !matches!(
                    proposal.disposition,
                    mneme_consolidation::ProposalDisposition::Pending
                )
            {
                return Err("deterministic extraction was treated as reviewed".to_owned());
            }
            Ok(())
        }
        "unsupported-detail-cannot-be-certified" => {
            let input = mneme_consolidation::generator::GeneratorInput {
                key: source_key(),
                text: "The Cedar project uses SQLite.".to_owned(),
                span: mneme_core::SourceSpan::new(0, 29).ok(),
            };
            let mut proposal = mneme_consolidation::generator::generate_extracted(
                &fixture.job,
                &fixture.job.batch,
                std::slice::from_ref(&input),
                &UnsupportedExtractor,
            )?
            .remove(0);
            mneme_consolidation::generator::record_support_review(
                &mut proposal,
                mneme_consolidation::SupportReview {
                    actor: "evaluation-reviewer".to_owned(),
                    policy: "semantic-support/v1".to_owned(),
                    outcome: mneme_consolidation::SupportOutcome::Rejected,
                    detail: "cited bytes say SQLite, not PostgreSQL".to_owned(),
                },
            )?;
            if proposal.support.outcome != mneme_consolidation::SupportOutcome::Rejected
                || !matches!(
                    proposal.disposition,
                    mneme_consolidation::ProposalDisposition::Pending
                )
            {
                return Err("unsupported detail was promoted".to_owned());
            }
            if proposal.validate().is_err() {
                return Err("rejected proposal should remain inspectable and pending".to_owned());
            }
            Ok(())
        }
        "partial-run-retains-validated-evidence" => {
            let inputs = fixture
                .job
                .batch
                .units
                .iter()
                .map(|unit| mneme_consolidation::generator::GeneratorInput {
                    key: unit.key,
                    text: format!("reviewed evidence {}", unit.key.record_id.to_hex()),
                    span: None,
                })
                .collect::<Vec<_>>();
            let control = mneme_consolidation::job::JobControl::new();
            let mut runner = mneme_consolidation::job::JobRunner::start(fixture.job.clone())?;
            let first = runner.process_summary(&inputs[0], &control, 10)?;
            if first.is_empty()
                || runner.progress().status != mneme_consolidation::JobStatus::Partial
            {
                return Err("partial run did not retain a proposal".to_owned());
            }
            let progress = runner.progress().clone();
            let mut resumed =
                mneme_consolidation::job::JobRunner::resume(fixture.job.clone(), progress)?;
            if !resumed
                .process_summary(&inputs[0], &control, 10)?
                .is_empty()
            {
                return Err("retry duplicated a partial-run proposal".to_owned());
            }
            resumed.process_summary(&inputs[1], &control, 10)?;
            if resumed.progress().status != mneme_consolidation::JobStatus::Complete
                || resumed.progress().completed.len() != inputs.len()
                || resumed.progress().proposal_ids.len() != inputs.len()
            {
                return Err("partial-run resume lost coverage".to_owned());
            }
            Ok(())
        }
        other => Err(format!(
            "unknown consolidation/summary expectation {other:?}"
        )),
    }
}

fn run_promotion(case: &crate::fixture::Case) -> Result<(), String> {
    let fixture = fixture()?;
    let proposal = summary_proposal(&fixture);
    match case.expect.as_str() {
        "supported-proposal-acceptance" => supported_proposal_acceptance(&fixture, &proposal),
        "stale-acceptance-conflict" => stale_acceptance_conflict(&fixture, &proposal),
        "repeated-acceptance-is-idempotent" => repeated_acceptance(fixture, &proposal),
        "later-ingestion-does-not-supersede-authored" => later_ingestion(proposal),
        other => Err(format!(
            "unknown consolidation/promotion expectation {other:?}"
        )),
    }
}

fn supported_proposal_acceptance(
    fixture: &mneme_consolidation::ConsolidationFixture,
    proposal: &mneme_consolidation::ConsolidationProposal,
) -> Result<(), String> {
    let mut registry = registry(fixture, proposal, false)?;
    let outcome = registry.accept(acceptance(&registry, "promote-1")?);
    if !matches!(
        outcome,
        mneme_consolidation::commands::CommandOutcome::Accepted { .. }
    ) {
        return Err(format!("supported proposal was not accepted: {outcome:?}"));
    }
    let inspection = registry.inspect("proposal-summary")?;
    if !matches!(
        inspection.proposal.disposition,
        mneme_consolidation::ProposalDisposition::Accepted { .. }
    ) || inspection.proposal_revision != 2
    {
        return Err("acceptance did not update the proposal exactly once".to_owned());
    }
    Ok(())
}

fn stale_acceptance_conflict(
    fixture: &mneme_consolidation::ConsolidationFixture,
    proposal: &mneme_consolidation::ConsolidationProposal,
) -> Result<(), String> {
    let mut registry = registry(fixture, proposal, false)?;
    registry.current.base_revision = mneme_core::WorkspaceRevisionId::from_bytes([0x99; 16]);
    let outcome = registry.accept(acceptance(&registry, "stale-1")?);
    if !matches!(
        outcome,
        mneme_consolidation::commands::CommandOutcome::Conflict {
            kind: mneme_consolidation::commands::ConflictKind::StaleBase,
            ..
        }
    ) {
        return Err(format!("stale base was not refused: {outcome:?}"));
    }
    Ok(())
}

fn repeated_acceptance(
    fixture: mneme_consolidation::ConsolidationFixture,
    proposal: &mneme_consolidation::ConsolidationProposal,
) -> Result<(), String> {
    let mut registry = registry(&fixture, proposal, false)?;
    let command = acceptance(&registry, "repeat-1")?;
    registry.accept(command.clone());
    let before = registry.inspect("proposal-summary")?.proposal_revision;
    let outcome = registry.accept(command);
    if !matches!(
        outcome,
        mneme_consolidation::commands::CommandOutcome::PriorOutcome { .. }
    ) || registry.inspect("proposal-summary")?.proposal_revision != before
    {
        return Err("repeated acceptance duplicated the outcome".to_owned());
    }
    Ok(())
}

fn later_ingestion(proposal: mneme_consolidation::ConsolidationProposal) -> Result<(), String> {
    let mut proposal = proposal;
    proposal.operation = mneme_consolidation::ProposalOperation::Supersession(
        mneme_consolidation::SupersessionProposal {
            prior: mneme_core::RecordId::from_bytes([0x40; 16]),
            prior_authority: mneme_consolidation::ProposalAuthority::Authored,
            replacement: mneme_core::Value::string("PostgreSQL"),
            reason: "newer import".to_owned(),
            basis: mneme_consolidation::SupersessionBasis::LaterIngestion,
        },
    );
    if proposal.validate().is_ok() {
        return Err("later ingestion superseded an authored assertion".to_owned());
    }
    Ok(())
}

fn run_invalidation(case: &crate::fixture::Case) -> Result<(), String> {
    let fixture = fixture()?;
    let proposal = summary_proposal(&fixture);
    match case.expect.as_str() {
        "explicit-forget-blocks-acceptance" => {
            let mut registry = registry(&fixture, &proposal, false)?;
            registry.current.forgotten.insert(source_key().record_id);
            let outcome = registry.accept(acceptance(&registry, "forget-1")?);
            if !matches!(
                outcome,
                mneme_consolidation::commands::CommandOutcome::Conflict {
                    kind: mneme_consolidation::commands::ConflictKind::ForgottenSource,
                    ..
                }
            ) {
                return Err(format!("forgotten evidence was accepted: {outcome:?}"));
            }
            Ok(())
        }
        "pruned-bytes-preserve-claim-envelope" => {
            let mut quoted = registry(&fixture, &proposal, true)?;
            let outcome = quoted.accept(acceptance(&quoted, "prune-quote")?);
            if !matches!(
                outcome,
                mneme_consolidation::commands::CommandOutcome::Conflict {
                    kind: mneme_consolidation::commands::ConflictKind::PrunedSource,
                    ..
                }
            ) {
                return Err(format!("pruned bytes were quoted: {outcome:?}"));
            }
            let mut envelope = proposal;
            envelope.premises[0].span = None;
            let mut registry = registry(&fixture, &envelope, true)?;
            let outcome = registry.accept(acceptance(&registry, "prune-envelope")?);
            if !matches!(
                outcome,
                mneme_consolidation::commands::CommandOutcome::Accepted { .. }
            ) {
                return Err(format!("retained claim envelope was refused: {outcome:?}"));
            }
            Ok(())
        }
        other => Err(format!(
            "unknown consolidation/invalidation expectation {other:?}"
        )),
    }
}

#[allow(unknown_lints, unbounded_collection_growth)] // Octet structural exception: cohesive state-machine code; split tracked separately
fn load_and_run(
    _root: &std::path::Path,
    fixtures: &[crate::fixture::ResolvedFixture],
    run: fn(&crate::fixture::Case) -> Result<(), String>,
) -> Result<crate::report::SuiteOutcome, crate::HarnessError> {
    let mut outcomes = Vec::new();
    for fixture in fixtures {
        for case in crate::suites::load_cases(&fixture.path, &fixture.entry.suite)? {
            outcomes.push(crate::suites::finish(&case, run(&case)));
        }
    }
    Ok(crate::report::SuiteOutcome::from_cases("", "", outcomes))
}

fn run_suite(
    root: &std::path::Path,
    fixtures: &[crate::fixture::ResolvedFixture],
    suite: &str,
    run: fn(&crate::fixture::Case) -> Result<(), String>,
) -> Result<crate::report::SuiteOutcome, crate::HarnessError> {
    let mut outcome = load_and_run(root, fixtures, run)?;
    outcome.id = suite.to_owned();
    outcome.capability = "memory-consolidation".to_owned();
    Ok(outcome)
}

pub fn summary(
    root: &std::path::Path,
    fixtures: &[crate::fixture::ResolvedFixture],
) -> Result<crate::report::SuiteOutcome, crate::HarnessError> {
    run_suite(root, fixtures, "consolidation/summary", run_summary)
}

pub fn promotion(
    root: &std::path::Path,
    fixtures: &[crate::fixture::ResolvedFixture],
) -> Result<crate::report::SuiteOutcome, crate::HarnessError> {
    run_suite(root, fixtures, "consolidation/promotion", run_promotion)
}

pub fn invalidation(
    root: &std::path::Path,
    fixtures: &[crate::fixture::ResolvedFixture],
) -> Result<crate::report::SuiteOutcome, crate::HarnessError> {
    run_suite(
        root,
        fixtures,
        "consolidation/invalidation",
        run_invalidation,
    )
}
