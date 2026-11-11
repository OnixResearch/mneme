#![allow(no_unwrap)] // test/fixture code fails by panic, not a production path
#![allow(clippy::expect_used)]

//! Prolog capability, cancellation, and proposal conformance suites.

fn scope() -> mneme_core::ScopeId {
    mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "cedar").expect("scope")
}

fn other_scope() -> mneme_core::ScopeId {
    mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "birch").expect("scope")
}

fn revision() -> mneme_core::WorkspaceRevisionId {
    mneme_core::WorkspaceRevisionId::from_bytes([0xb0; 16])
}

fn source() -> (mneme_core::RecordId, mneme_core::RevisionId) {
    (
        mneme_core::RecordId::from_bytes([0x20; 16]),
        mneme_core::RevisionId::from_bytes([0x21; 16]),
    )
}

fn metadata() -> mneme_prolog::CapabilityMetadata {
    mneme_prolog::CapabilityMetadata {
        adapter_version: "1".to_owned(),
        profile: "positive-minimal/v1".to_owned(),
        engine: Some(mneme_prolog::EngineIdentity {
            name: "fake".to_owned(),
            version: "1".to_owned(),
            source_revision: "test".to_owned(),
        }),
        state: mneme_prolog::CapabilityState::Enabled,
        features: std::collections::BTreeSet::from([mneme_prolog::Feature::PositiveQuery]),
        allowed_predicates: std::collections::BTreeSet::from([
            "path".to_owned(),
            "member".to_owned(),
        ]),
        limits: mneme_prolog::ProfileLimits {
            max_time_ms: 1000,
            max_solutions: 8,
            max_output_bytes: 128,
            max_term_depth: 4,
            max_rule_count: 4,
        },
        terms: mneme_prolog::TermProfile {
            max_depth: 4,
            max_collection: 8,
            references_allowed: false,
        },
    }
}

fn request(
    features: std::collections::BTreeSet<mneme_prolog::Feature>,
) -> mneme_prolog::PrologRequest {
    mneme_prolog::PrologRequest {
        actor: "agent".to_owned(),
        scope: scope(),
        revision: revision(),
        eligibility_generation: 0,
        image_digest: "sha256:image".to_owned(),
        goal: mneme_prolog::Atom {
            predicate: "path".to_owned(),
            terms: vec![mneme_prolog::Term::String("a".to_owned())],
        },
        rules: Vec::new(),
        assumptions: Vec::new(),
        features,
        limits: mneme_prolog::RequestLimits {
            max_time_ms: 100,
            max_solutions: 2,
            max_output_bytes: 64,
        },
    }
}

fn fake_engine(body: &str) -> Result<(tempfile::TempDir, std::path::PathBuf), String> {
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

fn baseline_workspace() -> Result<(tempfile::TempDir, mneme_store::Workspace), String> {
    let temp = tempfile::tempdir().map_err(|error| error.to_string())?;
    let workspace = mneme_store::Workspace::create(
        temp.path(),
        mneme_store::WorkspaceConfig::new(
            Box::new(mneme_store::SystemClock),
            Box::new(mneme_store::NoFaults),
        ),
    )
    .map_err(|error| error.to_string())?;
    Ok((temp, workspace))
}

fn query_result(
    requested: mneme_core::WorkspaceRevisionId,
    served: mneme_core::WorkspaceRevisionId,
    generation: u64,
) -> mneme_datalog::QueryResult {
    mneme_datalog::QueryResult {
        context: mneme_datalog::BuildContext {
            requested_revision: requested,
            served_revision: served,
            scope: scope(),
            schema_version: 1,
            rule_bundle_id: "base".to_owned(),
            rule_bundle_version: "1".to_owned(),
            projection_build_id: "build-1".to_owned(),
            eligibility_generation: generation,
        },
        status: mneme_datalog::ExecutionStatus::Complete,
        coverage: vec![mneme_datalog::Coverage {
            predicate: "path".to_owned(),
            status: mneme_datalog::CoverageStatus::Complete,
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

fn plan() -> mneme_prolog::PlanProposal {
    let (record, source_revision) = source();
    mneme_prolog::PlanProposal {
        id: "plan-1".to_owned(),
        base_revision: revision(),
        scope: scope(),
        actions: vec![mneme_prolog::PlanAction {
            action: "write-file".to_owned(),
            parameters: std::collections::BTreeMap::new(),
        }],
        preconditions: Vec::new(),
        assumptions: std::collections::BTreeSet::new(),
        evidence: vec![mneme_prolog::Premise {
            record_id: record,
            revision_id: source_revision,
            span: None,
            derivation: None,
            ancestry_roots: std::collections::BTreeSet::from([(record, source_revision)]),
            availability: mneme_prolog::PremiseAvailability::Retained,
        }],
        expected_effects: vec!["file-created".to_owned()],
    }
}

fn plan_state() -> mneme_prolog::plan::PlanState {
    let (record, source_revision) = source();
    mneme_prolog::plan::PlanState {
        scope: scope(),
        base_revision: revision(),
        preconditions: std::collections::BTreeSet::from(["workspace-clean".to_owned()]),
        sources: std::collections::BTreeMap::from([(
            (record, source_revision),
            mneme_prolog::plan::PlanSourceState::Retained {
                digest: "sha256:source".to_owned(),
            },
        )]),
        forgotten: std::collections::BTreeSet::new(),
    }
}

fn plan_command() -> mneme_prolog::plan::PlanAcceptanceCommand {
    mneme_prolog::plan::PlanAcceptanceCommand {
        idempotency_key: "accept-plan".to_owned(),
        plan_id: "plan-1".to_owned(),
        plan_revision: 1,
        expected: plan_state(),
        decision: mneme_core::RecordId::from_bytes([0x60; 16]),
    }
}

fn plan_registry() -> mneme_prolog::plan::PlanRegistry {
    let mut registry = mneme_prolog::plan::PlanRegistry::new(plan_state());
    registry
        .register(plan(), 1, plan_state())
        .expect("register");
    registry
}

#[allow(unknown_lints, function_length)] // Octet structural exception: cohesive state-machine code; split tracked separately
fn run_bounds(case: &crate::fixture::Case) -> Result<(), String> {
    match case.expect.as_str() {
        "disabled-capability-preserves-baseline" => {
            let metadata = mneme_prolog::CapabilityMetadata::disabled("Prolog disabled");
            assert!(
                metadata
                    .ensure_request(&request(std::collections::BTreeSet::new()))
                    .is_err()
            );
            let (_temp, workspace) = baseline_workspace()?;
            if workspace.status().is_err() || workspace.snapshot().is_err() {
                return Err("baseline workspace failed while Prolog was disabled".to_owned());
            }
            Ok(())
        }
        "allowlist-and-finite-terms-enforced" => {
            let metadata = metadata();
            let mut request = request(std::collections::BTreeSet::from([
                mneme_prolog::Feature::PositiveQuery,
            ]));
            request.goal.predicate = "open".to_owned();
            if !matches!(
                metadata.ensure_request(&request),
                Err(mneme_prolog::CapabilityError::DisallowedPredicate(_))
            ) {
                return Err("effectful goal was allowed".to_owned());
            }
            request.goal.predicate = "path".to_owned();
            request.goal.terms = vec![mneme_prolog::Term::List(vec![mneme_prolog::Term::List(
                vec![mneme_prolog::Term::List(vec![mneme_prolog::Term::List(
                    vec![mneme_prolog::Term::Integer(1)],
                )])],
            )])];
            if !matches!(
                metadata.ensure_request(&request),
                Err(mneme_prolog::CapabilityError::LimitExceeded(_))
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
            let view = mneme_memory::MemoryView::new(
                workspace.snapshot().map_err(|e| e.to_string())?,
                workspace.root(),
            );
            let mixed = query_result(
                current,
                mneme_core::WorkspaceRevisionId::from_bytes([0x99; 16]),
                generation,
            );
            if !matches!(
                mneme_prolog::image::build_input_image(
                    &view,
                    &scope(),
                    current,
                    generation,
                    vec![mixed]
                ),
                Err(mneme_prolog::image::ImageError::ContextMismatch(_))
            ) {
                return Err("mixed-revision image was admitted".to_owned());
            }
            Ok(())
        }
        "cross-engine-callback-denied" => {
            let metadata = metadata();
            let mut request = request(std::collections::BTreeSet::from([
                mneme_prolog::Feature::PositiveQuery,
            ]));
            request.goal.predicate = "datalog".to_owned();
            if !matches!(
                metadata.ensure_request(&request),
                Err(mneme_prolog::CapabilityError::DisallowedPredicate(_))
            ) {
                return Err("cross-engine callback predicate was allowed".to_owned());
            }
            let _ = other_scope();
            Ok(())
        }
        other => Err(format!("unknown prolog/bounds expectation {other:?}")),
    }
}

fn run_cancellation(case: &crate::fixture::Case) -> Result<(), String> {
    match case.expect.as_str() {
        "worker-timeout-is-qualified" => {
            let (_temp, engine) = fake_engine("sleep 10")?;
            let outcome = mneme_prolog::worker::run_worker(
                &engine,
                &metadata(),
                &request(std::collections::BTreeSet::from([
                    mneme_prolog::Feature::PositiveQuery,
                ])),
                &mneme_prolog::worker::WorkerControl::new(),
                mneme_prolog::worker::WorkerLimits {
                    max_wall_ms: 20,
                    max_output_bytes: 8,
                },
            )
            .map_err(|error| error.to_string())?;
            if outcome.status != mneme_prolog::worker::WorkerStatus::Timeout {
                return Err(format!("unexpected timeout status: {outcome:?}"));
            }
            Ok(())
        }
        "worker-cancellation-is-qualified" => {
            let (_temp, engine) = fake_engine("sleep 10")?;
            let control = mneme_prolog::worker::WorkerControl::new();
            control.cancel();
            let outcome = mneme_prolog::worker::run_worker(
                &engine,
                &metadata(),
                &request(std::collections::BTreeSet::from([
                    mneme_prolog::Feature::PositiveQuery,
                ])),
                &control,
                mneme_prolog::worker::WorkerLimits {
                    max_wall_ms: 1000,
                    max_output_bytes: 8,
                },
            )
            .map_err(|error| error.to_string())?;
            if outcome.status != mneme_prolog::worker::WorkerStatus::Cancelled {
                return Err(format!("unexpected cancellation status: {outcome:?}"));
            }
            Ok(())
        }
        "timeout-leaves-baseline-workspace-usable" => {
            let (_engine_temp, engine) = fake_engine("sleep 10")?;
            let timeout = mneme_prolog::worker::run_worker(
                &engine,
                &metadata(),
                &request(std::collections::BTreeSet::from([
                    mneme_prolog::Feature::PositiveQuery,
                ])),
                &mneme_prolog::worker::WorkerControl::new(),
                mneme_prolog::worker::WorkerLimits {
                    max_wall_ms: 20,
                    max_output_bytes: 8,
                },
            )
            .map_err(|error| error.to_string())?;
            if timeout.status != mneme_prolog::worker::WorkerStatus::Timeout {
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

#[allow(unknown_lints, function_length)] // Octet structural exception: cohesive state-machine code; split tracked separately
fn run_proposals(case: &crate::fixture::Case) -> Result<(), String> {
    match case.expect.as_str() {
        "plan-acceptance-does-not-execute" => {
            let temp = tempfile::tempdir().map_err(|error| error.to_string())?;
            let path = temp.path().join("must-not-exist");
            let mut plan = plan();
            plan.actions[0].action = format!("write-file:{}", path.display());
            let mut registry = mneme_prolog::plan::PlanRegistry::new(plan_state());
            registry.register(plan, 1, plan_state())?;
            let outcome = registry.accept(plan_command());
            if !matches!(outcome, mneme_prolog::plan::PlanOutcome::Accepted { .. }) || path.exists()
            {
                return Err(format!("plan acceptance had an effect: {outcome:?}"));
            }
            Ok(())
        }
        "stale-preconditions-conflict" => {
            let mut registry = plan_registry();
            registry.current.preconditions.insert("changed".to_owned());
            if !matches!(
                registry.accept(plan_command()),
                mneme_prolog::plan::PlanOutcome::Conflict {
                    kind: mneme_prolog::plan::PlanConflictKind::ChangedPreconditions,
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
                mneme_prolog::plan::PlanOutcome::Conflict {
                    kind: mneme_prolog::plan::PlanConflictKind::ForgottenSource,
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
                mneme_prolog::plan::PlanOutcome::Accepted { .. }
            ) {
                return Err("initial plan acceptance failed".to_owned());
            }
            if !matches!(
                registry.accept(plan_command()),
                mneme_prolog::plan::PlanOutcome::PriorOutcome { .. }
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
                mneme_prolog::plan::PlanOutcome::Accepted { .. }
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
            let metadata = mneme_prolog::CapabilityMetadata::disabled("adapter rolled back");
            if metadata
                .ensure_request(&request(std::collections::BTreeSet::new()))
                .is_ok()
            {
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
    outcome.capability = "prolog-reasoning".to_owned();
    Ok(outcome)
}

pub fn bounds(
    root: &std::path::Path,
    fixtures: &[crate::fixture::ResolvedFixture],
) -> Result<crate::report::SuiteOutcome, crate::HarnessError> {
    run_suite(root, fixtures, "prolog/bounds", run_bounds)
}

pub fn cancellation(
    root: &std::path::Path,
    fixtures: &[crate::fixture::ResolvedFixture],
) -> Result<crate::report::SuiteOutcome, crate::HarnessError> {
    run_suite(root, fixtures, "prolog/cancellation", run_cancellation)
}

pub fn proposals(
    root: &std::path::Path,
    fixtures: &[crate::fixture::ResolvedFixture],
) -> Result<crate::report::SuiteOutcome, crate::HarnessError> {
    run_suite(root, fixtures, "prolog/proposals", run_proposals)
}
