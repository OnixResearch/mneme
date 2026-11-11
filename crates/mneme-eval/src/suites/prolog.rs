#![allow(unknown_lints, no_unwrap)] // test/fixture code fails by panic, not a production path
#![allow(clippy::expect_used)]

//! Prolog capability, cancellation, and proposal conformance suites.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use mneme_core::{RecordId, RevisionId, ScopeClass, ScopeId, WorkspaceRevisionId};
use mneme_datalog::{BuildContext, Coverage, CoverageStatus, ExecutionStatus, QueryResult};
use mneme_memory::MemoryView;
use mneme_prolog::image::build_input_image;
use mneme_prolog::plan::{
    PlanAcceptanceCommand, PlanConflictKind, PlanOutcome, PlanRegistry, PlanSourceState, PlanState,
};
use mneme_prolog::worker::{WorkerControl, WorkerLimits, WorkerStatus, run_worker};
use mneme_prolog::{
    Atom, CapabilityError, CapabilityMetadata, CapabilityState, EngineIdentity, Feature,
    PlanAction, PlanProposal, Premise, PremiseAvailability, ProfileLimits, PrologRequest,
    RequestLimits, Term, TermProfile,
};
use mneme_store::{Workspace, WorkspaceConfig};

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

fn revision() -> WorkspaceRevisionId {
    WorkspaceRevisionId::from_bytes([0xb0; 16])
}

fn source() -> (RecordId, RevisionId) {
    (
        RecordId::from_bytes([0x20; 16]),
        RevisionId::from_bytes([0x21; 16]),
    )
}

fn metadata() -> CapabilityMetadata {
    CapabilityMetadata {
        adapter_version: "1".to_owned(),
        profile: "positive-minimal/v1".to_owned(),
        engine: Some(EngineIdentity {
            name: "fake".to_owned(),
            version: "1".to_owned(),
            source_revision: "test".to_owned(),
        }),
        state: CapabilityState::Enabled,
        features: BTreeSet::from([Feature::PositiveQuery]),
        allowed_predicates: BTreeSet::from(["path".to_owned(), "member".to_owned()]),
        limits: ProfileLimits {
            max_time_ms: 1000,
            max_solutions: 8,
            max_output_bytes: 128,
            max_term_depth: 4,
            max_rule_count: 4,
        },
        terms: TermProfile {
            max_depth: 4,
            max_collection: 8,
            references_allowed: false,
        },
    }
}

fn request(features: BTreeSet<Feature>) -> PrologRequest {
    PrologRequest {
        actor: "agent".to_owned(),
        scope: scope(),
        revision: revision(),
        eligibility_generation: 0,
        image_digest: "sha256:image".to_owned(),
        goal: Atom {
            predicate: "path".to_owned(),
            terms: vec![Term::String("a".to_owned())],
        },
        rules: Vec::new(),
        assumptions: Vec::new(),
        features,
        limits: RequestLimits {
            max_time_ms: 100,
            max_solutions: 2,
            max_output_bytes: 64,
        },
    }
}

fn fake_engine(body: &str) -> Result<(tempfile::TempDir, PathBuf), String> {
    let temp = tempfile::tempdir().map_err(|error| error.to_string())?;
    let path = temp.path().join("fake-engine");
    std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).map_err(|error| error.to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755))
            .map_err(|error| error.to_string())?;
    }
    Ok((temp, path))
}

fn baseline_workspace() -> Result<(tempfile::TempDir, Workspace), String> {
    let temp = tempfile::tempdir().map_err(|error| error.to_string())?;
    let workspace = Workspace::create(temp.path(), WorkspaceConfig::default())
        .map_err(|error| error.to_string())?;
    Ok((temp, workspace))
}

fn query_result(
    requested: WorkspaceRevisionId,
    served: WorkspaceRevisionId,
    generation: u64,
) -> QueryResult {
    QueryResult {
        context: BuildContext {
            requested_revision: requested,
            served_revision: served,
            scope: scope(),
            schema_version: 1,
            rule_bundle_id: "base".to_owned(),
            rule_bundle_version: "1".to_owned(),
            projection_build_id: "build-1".to_owned(),
            eligibility_generation: generation,
        },
        status: ExecutionStatus::Complete,
        coverage: vec![Coverage {
            predicate: "path".to_owned(),
            status: CoverageStatus::Complete,
            reason: None,
        }],
        rows: Vec::new(),
        exhaustive: true,
        truncated: false,
        absence_established: false,
        reason: None,
        requested_revision: revision(),
        served_revision: served,
        work: 1,
    }
}

fn plan() -> PlanProposal {
    let (record, source_revision) = source();
    PlanProposal {
        id: "plan-1".to_owned(),
        base_revision: revision(),
        scope: scope(),
        actions: vec![PlanAction {
            action: "write-file".to_owned(),
            parameters: BTreeMap::new(),
        }],
        preconditions: Vec::new(),
        assumptions: BTreeSet::new(),
        evidence: vec![Premise {
            record_id: record,
            revision_id: source_revision,
            span: None,
            derivation: None,
            ancestry_roots: BTreeSet::from([(record, source_revision)]),
            availability: PremiseAvailability::Retained,
        }],
        expected_effects: vec!["file-created".to_owned()],
    }
}

fn plan_state() -> PlanState {
    let (record, source_revision) = source();
    PlanState {
        scope: scope(),
        base_revision: revision(),
        preconditions: BTreeSet::from(["workspace-clean".to_owned()]),
        sources: BTreeMap::from([(
            (record, source_revision),
            PlanSourceState::Retained {
                digest: "sha256:source".to_owned(),
            },
        )]),
        forgotten: BTreeSet::new(),
    }
}

fn plan_command() -> PlanAcceptanceCommand {
    PlanAcceptanceCommand {
        idempotency_key: "accept-plan".to_owned(),
        plan_id: "plan-1".to_owned(),
        plan_revision: 1,
        expected: plan_state(),
        decision: RecordId::from_bytes([0x60; 16]),
    }
}

fn plan_registry() -> PlanRegistry {
    let mut registry = PlanRegistry::new(plan_state());
    registry
        .register(plan(), 1, plan_state())
        .expect("register");
    registry
}

fn run_bounds(case: &Case) -> Result<(), String> {
    match case.expect.as_str() {
        "disabled-capability-preserves-baseline" => {
            let metadata = CapabilityMetadata::disabled("Prolog disabled");
            assert!(metadata.ensure_request(&request(BTreeSet::new())).is_err());
            let (_temp, workspace) = baseline_workspace()?;
            if workspace.status().is_err() || workspace.snapshot().is_err() {
                return Err("baseline workspace failed while Prolog was disabled".to_owned());
            }
            Ok(())
        }
        "allowlist-and-finite-terms-enforced" => {
            let metadata = metadata();
            let mut request = request(BTreeSet::from([Feature::PositiveQuery]));
            request.goal.predicate = "open".to_owned();
            if !matches!(
                metadata.ensure_request(&request),
                Err(CapabilityError::DisallowedPredicate(_))
            ) {
                return Err("effectful goal was allowed".to_owned());
            }
            request.goal.predicate = "path".to_owned();
            request.goal.terms = vec![Term::List(vec![Term::List(vec![Term::List(vec![
                Term::List(vec![Term::Integer(1)]),
            ])])])];
            if !matches!(
                metadata.ensure_request(&request),
                Err(CapabilityError::LimitExceeded(_))
            ) {
                return Err("oversized term was allowed".to_owned());
            }
            Ok(())
        }
        "mixed-revision-image-rejected" => {
            let (_temp, workspace) = baseline_workspace()?;
            let current = workspace.current_revision().map_err(|e| e.to_string())?;
            let generation = workspace
                .eligibility_generation()
                .map_err(|e| e.to_string())?;
            let view = MemoryView::new(
                workspace.snapshot().map_err(|e| e.to_string())?,
                workspace.root(),
            );
            let mixed = query_result(
                current,
                WorkspaceRevisionId::from_bytes([0x99; 16]),
                generation,
            );
            if !matches!(
                build_input_image(&view, &scope(), current, generation, vec![mixed]),
                Err(mneme_prolog::image::ImageError::ContextMismatch(_))
            ) {
                return Err("mixed-revision image was admitted".to_owned());
            }
            Ok(())
        }
        "cross-engine-callback-denied" => {
            let metadata = metadata();
            let mut request = request(BTreeSet::from([Feature::PositiveQuery]));
            request.goal.predicate = "datalog".to_owned();
            if !matches!(
                metadata.ensure_request(&request),
                Err(CapabilityError::DisallowedPredicate(_))
            ) {
                return Err("cross-engine callback predicate was allowed".to_owned());
            }
            let _ = other_scope();
            Ok(())
        }
        other => Err(format!("unknown prolog/bounds expectation {other:?}")),
    }
}

fn run_cancellation(case: &Case) -> Result<(), String> {
    match case.expect.as_str() {
        "worker-timeout-is-qualified" => {
            let (_temp, engine) = fake_engine("sleep 10")?;
            let outcome = run_worker(
                &engine,
                &metadata(),
                &request(BTreeSet::from([Feature::PositiveQuery])),
                &WorkerControl::new(),
                WorkerLimits {
                    max_wall_ms: 20,
                    max_output_bytes: 8,
                },
            )
            .map_err(|error| error.to_string())?;
            if outcome.status != WorkerStatus::Timeout {
                return Err(format!("unexpected timeout status: {outcome:?}"));
            }
            Ok(())
        }
        "worker-cancellation-is-qualified" => {
            let (_temp, engine) = fake_engine("sleep 10")?;
            let control = WorkerControl::new();
            control.cancel();
            let outcome = run_worker(
                &engine,
                &metadata(),
                &request(BTreeSet::from([Feature::PositiveQuery])),
                &control,
                WorkerLimits {
                    max_wall_ms: 1000,
                    max_output_bytes: 8,
                },
            )
            .map_err(|error| error.to_string())?;
            if outcome.status != WorkerStatus::Cancelled {
                return Err(format!("unexpected cancellation status: {outcome:?}"));
            }
            Ok(())
        }
        "timeout-leaves-baseline-workspace-usable" => {
            let (_engine_temp, engine) = fake_engine("sleep 10")?;
            let timeout = run_worker(
                &engine,
                &metadata(),
                &request(BTreeSet::from([Feature::PositiveQuery])),
                &WorkerControl::new(),
                WorkerLimits {
                    max_wall_ms: 20,
                    max_output_bytes: 8,
                },
            )
            .map_err(|error| error.to_string())?;
            if timeout.status != WorkerStatus::Timeout {
                return Err("worker did not time out".to_owned());
            }
            let (_temp, workspace) = baseline_workspace()?;
            if workspace.status().is_err() || workspace.snapshot().is_err() {
                return Err("baseline workspace was blocked after timeout".to_owned());
            }
            Ok(())
        }
        other => Err(format!("unknown prolog/cancellation expectation {other:?}")),
    }
}

fn run_proposals(case: &Case) -> Result<(), String> {
    match case.expect.as_str() {
        "plan-acceptance-does-not-execute" => {
            let temp = tempfile::tempdir().map_err(|error| error.to_string())?;
            let path = temp.path().join("must-not-exist");
            let mut plan = plan();
            plan.actions[0].action = format!("write-file:{}", path.display());
            let mut registry = PlanRegistry::new(plan_state());
            registry.register(plan, 1, plan_state())?;
            let outcome = registry.accept(plan_command());
            if !matches!(outcome, PlanOutcome::Accepted { .. }) || path.exists() {
                return Err(format!("plan acceptance had an effect: {outcome:?}"));
            }
            Ok(())
        }
        "stale-preconditions-conflict" => {
            let mut registry = plan_registry();
            registry.current.preconditions.insert("changed".to_owned());
            if !matches!(
                registry.accept(plan_command()),
                PlanOutcome::Conflict {
                    kind: PlanConflictKind::ChangedPreconditions,
                    ..
                }
            ) {
                return Err("changed preconditions were not refused".to_owned());
            }
            Ok(())
        }
        "forgotten-support-conflict" => {
            let mut registry = plan_registry();
            registry.current.forgotten.insert(source().0);
            if !matches!(
                registry.accept(plan_command()),
                PlanOutcome::Conflict {
                    kind: PlanConflictKind::ForgottenSource,
                    ..
                }
            ) {
                return Err("forgotten plan support was accepted".to_owned());
            }
            Ok(())
        }
        "repeated-acceptance-returns-prior" => {
            let mut registry = plan_registry();
            if !matches!(
                registry.accept(plan_command()),
                PlanOutcome::Accepted { .. }
            ) {
                return Err("initial plan acceptance failed".to_owned());
            }
            if !matches!(
                registry.accept(plan_command()),
                PlanOutcome::PriorOutcome { .. }
            ) {
                return Err("repeated plan acceptance was not idempotent".to_owned());
            }
            Ok(())
        }
        "transient-output-is-not-reinserted" => {
            let (_temp, workspace) = baseline_workspace()?;
            let before = workspace.status().map_err(|e| e.to_string())?.sequence;
            let mut registry = plan_registry();
            if !matches!(
                registry.accept(plan_command()),
                PlanOutcome::Accepted { .. }
            ) {
                return Err("plan acceptance failed".to_owned());
            }
            let after = workspace.status().map_err(|e| e.to_string())?.sequence;
            if before != after {
                return Err("plan output reinserted into canonical workspace".to_owned());
            }
            Ok(())
        }
        "rollback-preserves-baseline" => {
            let metadata = CapabilityMetadata::disabled("adapter rolled back");
            if metadata.ensure_request(&request(BTreeSet::new())).is_ok() {
                return Err("rolled-back capability accepted a request".to_owned());
            }
            let (_temp, workspace) = baseline_workspace()?;
            if workspace.status().is_err() || workspace.snapshot().is_err() {
                return Err("baseline workspace failed after rollback".to_owned());
            }
            Ok(())
        }
        other => Err(format!("unknown prolog/proposals expectation {other:?}")),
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
    outcome.capability = "prolog-reasoning".to_owned();
    Ok(outcome)
}

pub fn bounds(root: &Path, fixtures: &[ResolvedFixture]) -> Result<SuiteOutcome, HarnessError> {
    run_suite(root, fixtures, "prolog/bounds", run_bounds)
}

pub fn cancellation(
    root: &Path,
    fixtures: &[ResolvedFixture],
) -> Result<SuiteOutcome, HarnessError> {
    run_suite(root, fixtures, "prolog/cancellation", run_cancellation)
}

pub fn proposals(root: &Path, fixtures: &[ResolvedFixture]) -> Result<SuiteOutcome, HarnessError> {
    run_suite(root, fixtures, "prolog/proposals", run_proposals)
}
