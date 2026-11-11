//! Consolidation evaluation suites over the real proposal/acceptance types.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use mneme_consolidation::commands::{
    AcceptanceCommand, AcceptanceState, ConflictKind, ProposalRegistry, SourceState,
};
use mneme_consolidation::generator::{
    DeterministicGenerator, ExtractedClaim, Extractor, GeneratorInput, generate_extracted,
    record_support_review,
};
use mneme_consolidation::job::{JobControl, JobRunner};
use mneme_consolidation::{
    ConsolidationFixture, InputKey, JobStatus, ProposalAuthority, ProposalDisposition,
    ProposalOperation, SupersessionBasis, SupersessionProposal, SupportOutcome, SupportReview,
    fixture as sample_fixture, validate_proposal_against_batch,
};
use mneme_core::{RecordId, RevisionId, SourceSpan, Value};

use crate::HarnessError;
use crate::fixture::{Case, ResolvedFixture};
use crate::report::SuiteOutcome;
use crate::suites::{finish, load_cases};

fn fixture() -> Result<ConsolidationFixture, String> {
    sample_fixture()
}

fn source_key() -> InputKey {
    InputKey {
        record_id: RecordId::from_bytes([0x20; 16]),
        revision_id: RevisionId::from_bytes([0x21; 16]),
    }
}

fn state(fixture: &ConsolidationFixture, pruned: bool) -> AcceptanceState {
    let sources = fixture
        .job
        .batch
        .units
        .iter()
        .map(|unit| {
            let digest = format!("sha256:{}", unit.key.record_id.to_hex());
            let status = if pruned && unit.key == source_key() {
                SourceState::Pruned { digest }
            } else {
                SourceState::Retained { digest }
            };
            (unit.key, status)
        })
        .collect();
    AcceptanceState {
        scope: fixture.job.scope.clone(),
        base_revision: fixture.job.base_revision,
        eligibility_generation: fixture.job.batch.eligibility_generation,
        forgotten: BTreeSet::new(),
        targets: BTreeMap::new(),
        sources,
    }
}

fn registry(
    fixture: &ConsolidationFixture,
    proposal: &mneme_consolidation::ConsolidationProposal,
    pruned: bool,
) -> Result<ProposalRegistry, String> {
    let state = state(fixture, pruned);
    let mut registry = ProposalRegistry::new(state.clone());
    registry.register(proposal.clone(), 1, state)?;
    Ok(registry)
}

fn acceptance(registry: &ProposalRegistry, id: &str) -> Result<AcceptanceCommand, String> {
    let inspection = registry
        .inspect("proposal-summary")
        .map_err(|error| error.to_string())?;
    Ok(AcceptanceCommand {
        idempotency_key: id.to_owned(),
        proposal_id: "proposal-summary".to_owned(),
        proposal_revision: 1,
        expected: inspection.expected,
        decision: RecordId::from_bytes([0x50; 16]),
    })
}

fn summary_proposal(fixture: &ConsolidationFixture) -> mneme_consolidation::ConsolidationProposal {
    fixture.proposals[0].clone()
}

struct UnsupportedExtractor;

impl Extractor for UnsupportedExtractor {
    fn extract(&self, _input: &GeneratorInput) -> Result<Vec<ExtractedClaim>, String> {
        Ok(vec![ExtractedClaim {
            claim_id: "unsupported-storage".to_owned(),
            subject: RecordId::from_bytes([0x10; 16]),
            predicate: "storage-engine".to_owned(),
            value: Value::string("PostgreSQL"),
            span: match SourceSpan::new(23, 28) {
                Ok(span) => span,
                Err(error) => return Err(error.to_owned()),
            },
            quote: "SQLite".to_owned(),
        }])
    }
}

fn run_summary(case: &Case) -> Result<(), String> {
    let fixture = fixture()?;
    match case.expect.as_str() {
        "supported-extraction-preserves-evidence" => {
            let input = GeneratorInput {
                key: source_key(),
                text: "The Cedar project uses SQLite.".to_owned(),
                span: SourceSpan::new(0, 29).ok(),
            };
            let proposals = DeterministicGenerator.generate(
                &fixture.job,
                &fixture.job.batch,
                std::slice::from_ref(&input),
            )?;
            let proposal = proposals.first().ok_or("missing summary")?;
            validate_proposal_against_batch(proposal, &fixture.job.batch)?;
            let premise = proposal.premises.first().ok_or("missing premise")?;
            if premise.record_id != input.key.record_id
                || premise.revision_id != input.key.revision_id
                || !premise.ancestry_roots.contains(&input.key)
                || !matches!(proposal.operation, ProposalOperation::Summary(_))
            {
                return Err("summary lost exact source ancestry".to_owned());
            }
            if proposal.support.outcome != SupportOutcome::UnsupportedHypothesis
                || !matches!(proposal.disposition, ProposalDisposition::Pending)
            {
                return Err("deterministic extraction was treated as reviewed".to_owned());
            }
            Ok(())
        }
        "unsupported-detail-cannot-be-certified" => {
            let input = GeneratorInput {
                key: source_key(),
                text: "The Cedar project uses SQLite.".to_owned(),
                span: SourceSpan::new(0, 29).ok(),
            };
            let mut proposal = generate_extracted(
                &fixture.job,
                &fixture.job.batch,
                std::slice::from_ref(&input),
                &UnsupportedExtractor,
            )?
            .remove(0);
            record_support_review(
                &mut proposal,
                SupportReview {
                    actor: "evaluation-reviewer".to_owned(),
                    policy: "semantic-support/v1".to_owned(),
                    outcome: SupportOutcome::Rejected,
                    detail: "cited bytes say SQLite, not PostgreSQL".to_owned(),
                },
            )?;
            if proposal.support.outcome != SupportOutcome::Rejected
                || !matches!(proposal.disposition, ProposalDisposition::Pending)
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
                .map(|unit| GeneratorInput {
                    key: unit.key,
                    text: format!("reviewed evidence {}", unit.key.record_id.to_hex()),
                    span: None,
                })
                .collect::<Vec<_>>();
            let control = JobControl::new();
            let mut runner = JobRunner::start(fixture.job.clone())?;
            let first = runner.process_summary(&inputs[0], &control, 10)?;
            if first.is_empty() || runner.progress().status != JobStatus::Partial {
                return Err("partial run did not retain a proposal".to_owned());
            }
            let progress = runner.progress().clone();
            let mut resumed = JobRunner::resume(fixture.job.clone(), progress)?;
            if !resumed
                .process_summary(&inputs[0], &control, 10)?
                .is_empty()
            {
                return Err("retry duplicated a partial-run proposal".to_owned());
            }
            resumed.process_summary(&inputs[1], &control, 10)?;
            if resumed.progress().status != JobStatus::Complete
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

fn run_promotion(case: &Case) -> Result<(), String> {
    let fixture = fixture()?;
    let proposal = summary_proposal(&fixture);
    match case.expect.as_str() {
        "supported-proposal-acceptance" => {
            let mut registry = registry(&fixture, &proposal, false)?;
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
                ProposalDisposition::Accepted { .. }
            ) || inspection.proposal_revision != 2
            {
                return Err("acceptance did not update the proposal exactly once".to_owned());
            }
            Ok(())
        }
        "stale-acceptance-conflict" => {
            let mut registry = registry(&fixture, &proposal, false)?;
            registry.current.base_revision =
                mneme_core::WorkspaceRevisionId::from_bytes([0x99; 16]);
            let outcome = registry.accept(acceptance(&registry, "stale-1")?);
            if !matches!(
                outcome,
                mneme_consolidation::commands::CommandOutcome::Conflict {
                    kind: ConflictKind::StaleBase,
                    ..
                }
            ) {
                return Err(format!("stale base was not refused: {outcome:?}"));
            }
            Ok(())
        }
        "repeated-acceptance-is-idempotent" => {
            let mut registry = registry(&fixture, &proposal, false)?;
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
        "later-ingestion-does-not-supersede-authored" => {
            let mut proposal = proposal;
            proposal.operation = ProposalOperation::Supersession(SupersessionProposal {
                prior: RecordId::from_bytes([0x40; 16]),
                prior_authority: ProposalAuthority::Authored,
                replacement: Value::string("PostgreSQL"),
                reason: "newer import".to_owned(),
                basis: SupersessionBasis::LaterIngestion,
            });
            if proposal.validate().is_ok() {
                return Err("later ingestion superseded an authored assertion".to_owned());
            }
            Ok(())
        }
        other => Err(format!(
            "unknown consolidation/promotion expectation {other:?}"
        )),
    }
}

fn run_invalidation(case: &Case) -> Result<(), String> {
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
                    kind: ConflictKind::ForgottenSource,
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
                    kind: ConflictKind::PrunedSource,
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

fn load_and_run(
    _root: &Path,
    fixtures: &[ResolvedFixture],
    run: fn(&Case) -> Result<(), String>,
) -> Result<SuiteOutcome, HarnessError> {
    let mut outcomes = Vec::new();
    for fixture in fixtures {
        for case in load_cases(&fixture.path, &fixture.entry.suite)? {
            outcomes.push(finish(&case, run(&case)));
        }
    }
    Ok(SuiteOutcome::from_cases("", "", outcomes))
}

fn run_suite(
    root: &Path,
    fixtures: &[ResolvedFixture],
    suite: &str,
    run: fn(&Case) -> Result<(), String>,
) -> Result<SuiteOutcome, HarnessError> {
    let mut outcome = load_and_run(root, fixtures, run)?;
    outcome.id = suite.to_owned();
    outcome.capability = "memory-consolidation".to_owned();
    Ok(outcome)
}

pub fn summary(root: &Path, fixtures: &[ResolvedFixture]) -> Result<SuiteOutcome, HarnessError> {
    run_suite(root, fixtures, "consolidation/summary", run_summary)
}

pub fn promotion(root: &Path, fixtures: &[ResolvedFixture]) -> Result<SuiteOutcome, HarnessError> {
    run_suite(root, fixtures, "consolidation/promotion", run_promotion)
}

pub fn invalidation(
    root: &Path,
    fixtures: &[ResolvedFixture],
) -> Result<SuiteOutcome, HarnessError> {
    run_suite(
        root,
        fixtures,
        "consolidation/invalidation",
        run_invalidation,
    )
}
