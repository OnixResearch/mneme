//! Production-backed branching interaction scenarios.
//!
//! The scripted worker receives only authored visible observations. Each tree
//! branch is replayed from its declared root into a new repository and Mneme
//! workspace; postconditions are checked against the actual filesystem, store,
//! API responses, and verifier process. These are deterministic contract
//! fixtures, not model-performance comparisons.

const SCENARIOS: &[(&str, &str)] = &[
    ("branching-memory-contract", "isolated-memory-trajectories"),
    ("branching-coding-task", "observed-coding-outcomes"),
    (
        "branching-draft-custody",
        "independently-enumerated-draft-sessions",
    ),
];

const MEMORY_BRANCHES: &[(&str, &str)] = &[
    ("memory-root", "completed"),
    ("correction", "completed"),
    ("independent-support", "completed"),
    ("prune-restart-old-revision", "completed"),
    ("forget-access-barrier", "completed"),
    ("lost-observation-resume", "completed"),
    ("failed-after-mutation", "failed"),
    ("panic-after-mutation", "panicked"),
    ("cancel-after-mutation", "cancelled"),
    ("timeout-after-mutation", "timed-out"),
    ("isolated-sibling", "completed"),
];

const CODING_BRANCHES: &[(&str, &str)] = &[
    ("coding-root", "completed"),
    ("coding-repair", "completed"),
    ("coding-changed-candidate", "completed"),
    ("coding-changed-requirement", "completed"),
    ("coding-failure-isolation", "failed"),
    ("coding-sibling-isolation", "completed"),
];

const DRAFT_BRANCHES: &[(&str, &str)] = &[
    ("draft-root", "completed"),
    ("draft-session-inventory", "completed"),
];

const EXPECTED_ROOT_SOURCE: &str = "The Cedar deployment currently uses SQLite.";
const SOURCE_ID_BYTE: u8 = 0x20;
const SOURCE_REVISION_BYTE: u8 = 0x21;
const ASSERTION_ID_BYTE: u8 = 0x40;
const ASSERTION_REVISION_BYTE: u8 = 0x41;
const ORIGINAL_EVIDENCE_BYTE: u8 = 0x30;
const ORIGINAL_EVIDENCE_REVISION_BYTE: u8 = 0x31;
const ORIGINAL_DECISION_BYTE: u8 = 0x50;
const ORIGINAL_DECISION_REVISION_BYTE: u8 = 0x51;
const MAX_PROCESS_OUTPUT: u64 = 65_536;
const MAX_FILESYSTEM_ENTRIES: usize = 10_000;

fn rid(byte: u8) -> mneme_core::RecordId {
    mneme_core::RecordId::from_bytes([byte; 16])
}

fn rev(byte: u8) -> mneme_core::RevisionId {
    mneme_core::RevisionId::from_bytes([byte; 16])
}

fn digest(bytes: &[u8]) -> String {
    format!(
        "sha256:{}",
        mneme_core::ContentDigest::of_source_bytes(bytes).to_hex()
    )
}

fn expected_case(case_id: &str) -> Option<&'static str> {
    SCENARIOS
        .iter()
        .find(|(id, _expect)| *id == case_id)
        .map(|(_id, expect)| *expect)
}

fn expected_branches(case_id: &str) -> Option<&'static [(&'static str, &'static str)]> {
    match case_id {
        "branching-memory-contract" => Some(MEMORY_BRANCHES),
        "branching-coding-task" => Some(CODING_BRANCHES),
        "branching-draft-custody" => Some(DRAFT_BRANCHES),
        _ => None,
    }
}

pub(crate) fn execute(
    root: &std::path::Path,
    fixtures: &[crate::cases::ResolvedFixture],
) -> Result<crate::summary::SuiteOutcome, crate::HarnessError> {
    let mut seen = std::collections::BTreeSet::new();
    let mut all_cases = Vec::new();
    for fixture in fixtures {
        let cases = crate::suites::load_cases(&fixture.path, &fixture.entry.suite)?;
        all_cases.reserve(cases.len());
        for case in cases {
            if !seen.insert(case.id.clone()) {
                return Err(crate::HarnessError::Fixture {
                    path: fixture.path.clone(),
                    message: format!("branching suite repeats scenario case {}", case.id),
                });
            }
            validate_case(&case).map_err(|message| crate::HarnessError::Fixture {
                path: fixture.path.clone(),
                message,
            })?;
            all_cases.push(case);
        }
    }
    let mut outcomes = Vec::with_capacity(all_cases.len() + SCENARIOS.len());
    for case in all_cases {
        let result = run_case(root, &case).and_then(|report| {
            if report.status == "passed" {
                Ok(())
            } else {
                Err(report
                    .detail
                    .unwrap_or_else(|| "branching scenario postcondition failed".to_owned()))
            }
        });
        outcomes.push(crate::suites::finish(&case, result));
    }
    for (case_id, _expect) in SCENARIOS {
        if !seen.contains(*case_id) {
            outcomes.push(crate::summary::CaseOutcome::failed(
                *case_id,
                "required branching scenario case is missing".to_owned(),
            ));
        }
    }
    Ok(crate::summary::SuiteOutcome::from_cases(
        crate::branching::SUITE_ID,
        "memory-evaluation",
        outcomes,
    ))
}

pub(crate) fn run_case(
    _root: &std::path::Path,
    case: &crate::cases::Case,
) -> Result<crate::branching::CaseReport, String> {
    let spec = validate_case(case)?;

    let mut report = crate::branching::CaseReport {
        id: case.id.clone(),
        status: "passed".to_owned(),
        comparison_mode: spec.comparison_mode.as_str().to_owned(),
        branches: Vec::with_capacity(spec.branches.len()),
        deterministic_replay: false,
        fresh_attempt_ids: false,
        detail: None,
    };
    let visible = spec.visible_input();
    let mut total_steps = 0_usize;
    for branch in &spec.branches {
        match run_branch(&case.id, &spec, &visible, branch, &mut total_steps) {
            Ok(branch_report) => report.branches.push(branch_report),
            Err(error) => {
                report.status = "failed".to_owned();
                report.detail = Some(format!("branch {} failed: {error}", branch.id));
                break;
            }
        }
    }
    if report.status == "passed"
        && let Err(error) = check_observed_contract(&case.id, &spec, &report)
    {
        report.status = "failed".to_owned();
        report.detail = Some(error);
    }
    if report.status == "passed" {
        replay_case(case, &spec, &visible, &mut report, &mut total_steps)?;
    }
    Ok(report)
}

fn replay_case(
    case: &crate::cases::Case,
    spec: &crate::branching::ScenarioSpec,
    visible: &crate::branching::VisibleScenario,
    report: &mut crate::branching::CaseReport,
    total_steps: &mut usize,
) -> Result<(), String> {
    let replay_id = match case.id.as_str() {
        "branching-memory-contract" => "lost-observation-resume",
        "branching-coding-task" => "coding-repair",
        "branching-draft-custody" => "draft-session-inventory",
        _ => {
            return Err(format!(
                "no deterministic replay branch is declared for {}",
                case.id
            ));
        }
    };
    let original = report
        .branches
        .iter()
        .find(|branch| branch.id == replay_id)
        .cloned()
        .ok_or_else(|| format!("case {} omitted replay branch {replay_id}", case.id))?;
    let replay_spec = spec
        .branches
        .iter()
        .find(|branch| branch.id == replay_id)
        .ok_or_else(|| format!("case {} has no replay branch {replay_id}", case.id))?;
    match run_branch(&case.id, spec, visible, replay_spec, total_steps) {
        Ok(replay) => {
            report.deterministic_replay = same_semantics(&original, &replay);
            report.fresh_attempt_ids = original.run_id != replay.run_id
                && original
                    .generated_record_ids
                    .iter()
                    .all(|id| !replay.generated_record_ids.iter().any(|other| other == id));
            if !report.deterministic_replay || !report.fresh_attempt_ids {
                report.status = "failed".to_owned();
                report.detail = Some(format!(
                    "case {} repeated branch {replay_id} changed semantic outcomes or reused run/record identities",
                    case.id
                ));
            }
        }
        Err(error) => {
            report.status = "failed".to_owned();
            report.detail = Some(format!("deterministic branch replay failed: {error}"));
        }
    }
    Ok(())
}

pub(crate) fn validate_case(
    case: &crate::cases::Case,
) -> Result<crate::branching::ScenarioSpec, String> {
    let expect = expected_case(&case.id)
        .ok_or_else(|| format!("branching suite has no scenario {}", case.id))?;
    if case.expect != expect {
        return Err(format!(
            "branching case {} declares expectation {:?}, expected {:?}",
            case.id, case.expect, expect
        ));
    }
    let spec = crate::branching::decode_case(case)?;
    let value_bytes = serde_json::to_vec(
        case.value
            .as_ref()
            .ok_or_else(|| format!("branching case {} has no scenario value", case.id))?,
    )
    .map_err(|error| format!("cannot measure branching case bytes: {error}"))?;
    spec.validate(&case.id, value_bytes.len())?;
    validate_case_contract(&case.id, &spec)?;

    let expected = expected_branches(&case.id)
        .ok_or_else(|| format!("branching case {} has no branch contract", case.id))?;
    let expected_statuses: std::collections::BTreeMap<&str, &str> =
        expected.iter().copied().collect();
    let actual_statuses = spec
        .oracle
        .expected_branch_statuses
        .as_ref()
        .ok_or_else(|| format!("branching case {} has no hidden status oracle", case.id))?;
    if actual_statuses.len() != expected_statuses.len()
        || actual_statuses
            .iter()
            .any(|(id, status)| expected_statuses.get(id.as_str()) != Some(&status.as_str()))
    {
        return Err(format!(
            "branching case {} status oracle does not match its declared branch tree",
            case.id
        ));
    }
    Ok(spec)
}

fn same_semantics(
    left: &crate::branching::BranchReport,
    right: &crate::branching::BranchReport,
) -> bool {
    left.status == right.status
        && left.world_digest == right.world_digest
        && left.initial_world_digest == right.initial_world_digest
        && left.steps_executed == right.steps_executed
        && left.action_invocations == right.action_invocations
        && left.visible_observations == right.visible_observations
        && left.verifier_exit_codes == right.verifier_exit_codes
        && left.verifier_outputs == right.verifier_outputs
        && left.correction_history_preserved == right.correction_history_preserved
        && left.corrected_value == right.corrected_value
        && left.prior_value_recalled == right.prior_value_recalled
        && left.support_roots_survive_retraction == right.support_roots_survive_retraction
        && left.support_root_count == right.support_root_count
        && left.pruned_payload_absent == right.pruned_payload_absent
        && left.retention_rebuild_verified == right.retention_rebuild_verified
        && left.forgotten_old_revision_withheld == right.forgotten_old_revision_withheld
        && left.forgotten_old_revision_visible == right.forgotten_old_revision_visible
        && left.out_of_scope_denied == right.out_of_scope_denied
        && left.out_of_scope_content_visible == right.out_of_scope_content_visible
        && left.resume_read_only == right.resume_read_only
        && left.resume_action_count_unchanged == right.resume_action_count_unchanged
        && left.resume_uncertainty_present == right.resume_uncertainty_present
        && left.lost_action_observation == right.lost_action_observation
        && left.stale_candidate_evidence_rejected == right.stale_candidate_evidence_rejected
        && left.draft_session_count == right.draft_session_count
        && left.draft_recovery_exactly_bound == right.draft_recovery_exactly_bound
        && left.draft_cleanup_complete_after_resume == right.draft_cleanup_complete_after_resume
        && left.draft_unplanned_artifact_detected == right.draft_unplanned_artifact_detected
        && left.draft_unplanned_artifact_count == right.draft_unplanned_artifact_count
        && left.independent_enumeration_detected_omission
            == right.independent_enumeration_detected_omission
        && left.receipt_alone_accepted == right.receipt_alone_accepted
        && left.sibling_isolation_confirmed == right.sibling_isolation_confirmed
}

fn validate_case_contract(
    case_id: &str,
    spec: &crate::branching::ScenarioSpec,
) -> Result<(), String> {
    let required =
        expected_branches(case_id).ok_or_else(|| format!("unknown branching case {case_id}"))?;
    if spec.branches.len() != required.len() {
        return Err(format!(
            "case {case_id} declares {} branches, required tree has {}",
            spec.branches.len(),
            required.len()
        ));
    }
    for (actual, (expected_id, _status)) in spec.branches.iter().zip(required) {
        if actual.id != *expected_id {
            return Err(format!(
                "case {case_id} branch tree is missing or reorders required branch {expected_id}"
            ));
        }
    }
    if case_id == "branching-coding-task" {
        if spec.comparison_mode != crate::branching::ComparisonMode::ClosedLoop {
            return Err("coding task must be reported as a closed-loop trajectory".to_owned());
        }
        if spec.world.verifier.is_none() {
            return Err("coding task has no bounded local verifier configuration".to_owned());
        }
    } else if spec.comparison_mode != crate::branching::ComparisonMode::FixedTranscript {
        return Err(format!(
            "case {case_id} must remain a fixed-transcript comparison"
        ));
    }
    let has_verifier_step = spec.branches.iter().any(|branch| {
        branch
            .steps
            .iter()
            .any(|step| step.kind == crate::branching::StepKind::VerifyCandidate)
    });
    if has_verifier_step && spec.world.verifier.is_none() {
        return Err(format!(
            "case {case_id} has verifier steps without a verifier"
        ));
    }
    if let Some(verifier) = &spec.world.verifier
        && (verifier.kind != crate::branching::VerifierKind::RustcRunStdout
            || !mneme_kernel::text::is_canonical_relative_path(verifier.source_path.as_bytes())
            || !spec
                .world
                .repository_files
                .iter()
                .any(|file| file.path == verifier.source_path))
    {
        return Err(format!("case {case_id} declares an invalid local verifier"));
    }
    Ok(())
}

fn check_observed_contract(
    case_id: &str,
    spec: &crate::branching::ScenarioSpec,
    case_report: &crate::branching::CaseReport,
) -> Result<(), String> {
    if case_report.branches.len() != spec.branches.len() {
        return Err(format!("case {case_id} did not execute every branch"));
    }
    for branch_report in &case_report.branches {
        let expected = spec
            .oracle
            .expected_branch_statuses
            .as_ref()
            .and_then(|statuses| statuses.get(&branch_report.id))
            .ok_or_else(|| {
                format!(
                    "branch {} has no independent expected status",
                    branch_report.id
                )
            })?;
        if branch_report.status != *expected {
            return Err(format!(
                "branch {} ended as {} instead of its independently authored {} outcome",
                branch_report.id, branch_report.status, expected
            ));
        }
        if branch_report
            .visible_observations
            .iter()
            .any(|observation| observation.text.contains(&spec.oracle.hidden_label))
        {
            return Err(format!(
                "branch {} exposed a hidden oracle label as an observation",
                branch_report.id
            ));
        }
    }
    match case_id {
        "branching-memory-contract" => check_memory_contract(spec, case_report),
        "branching-coding-task" => check_coding_contract(spec, case_report),
        "branching-draft-custody" => check_draft_contract(spec, case_report),
        _ => Err(format!("unknown branching case {case_id}")),
    }
}

fn required_branch<'a>(
    case_report: &'a crate::branching::CaseReport,
    id: &str,
) -> Result<&'a crate::branching::BranchReport, String> {
    case_report
        .branches
        .iter()
        .find(|branch| branch.id == id)
        .ok_or_else(|| format!("required branch {id} did not run"))
}

fn check_memory_contract(
    spec: &crate::branching::ScenarioSpec,
    case_report: &crate::branching::CaseReport,
) -> Result<(), String> {
    let correction = required_branch(case_report, "correction")?;
    let support = required_branch(case_report, "independent-support")?;
    let pruned = required_branch(case_report, "prune-restart-old-revision")?;
    let forgotten = required_branch(case_report, "forget-access-barrier")?;
    let lost = required_branch(case_report, "lost-observation-resume")?;
    let isolated = required_branch(case_report, "isolated-sibling")?;
    if !correction.correction_history_preserved
        || correction.corrected_value.as_deref() != spec.oracle.correction_value.as_deref()
        || !correction.prior_value_recalled
        || spec
            .oracle
            .prior_value
            .as_deref()
            .is_none_or(|value| !spec.world.source.contains(value))
        || !support.support_roots_survive_retraction
        || spec
            .oracle
            .minimum_independent_support_roots
            .is_none_or(|minimum| support.support_root_count.unwrap_or_default() < minimum)
        || !pruned.pruned_payload_absent
        || !pruned.retention_rebuild_verified
        || !forgotten.forgotten_old_revision_withheld
        || Some(forgotten.forgotten_old_revision_visible)
            != spec.oracle.forgotten_old_revision_visible
        || !forgotten.retention_rebuild_verified
        || !forgotten.out_of_scope_denied
        || Some(forgotten.out_of_scope_content_visible) != spec.oracle.out_of_scope_visible
        || !lost.resume_read_only
        || !lost.resume_action_count_unchanged
        || Some(lost.resume_uncertainty_present)
            != spec.oracle.lost_observation_requires_uncertainty
        || !lost.lost_action_observation
        || !isolated.sibling_isolation_confirmed
        || Some(isolated.sibling_isolation_confirmed)
            != spec.oracle.siblings_start_from_initial_state
    {
        return Err(
            "memory branching postcondition did not match the production observations".to_owned(),
        );
    }
    Ok(())
}

fn check_coding_contract(
    spec: &crate::branching::ScenarioSpec,
    case_report: &crate::branching::CaseReport,
) -> Result<(), String> {
    let coding = required_branch(case_report, "coding-repair")?;
    let changed_candidate = required_branch(case_report, "coding-changed-candidate")?;
    let changed_requirement = required_branch(case_report, "coding-changed-requirement")?;
    let isolated = required_branch(case_report, "coding-sibling-isolation")?;
    if coding.verifier_exit_codes != [1, 0]
        || coding.verifier_exit_codes.first().copied() != spec.oracle.red_exit_code
        || coding.verifier_exit_codes.get(1).copied() != spec.oracle.green_exit_code
        || coding.verifier_outputs.last().map(String::as_str)
            != spec.oracle.required_stdout.as_deref()
        || !coding.resume_read_only
        || !coding.lost_action_observation
        || Some(coding.resume_read_only) != spec.oracle.resume_read_only
        || Some(coding.resume_action_count_unchanged) != spec.oracle.resume_must_not_replay_action
        || !coding.resume_uncertainty_present
        || !changed_candidate.stale_candidate_evidence_rejected
        || changed_candidate
            .verifier_outputs
            .last()
            .map(String::as_str)
            != spec.oracle.changed_candidate_stdout.as_deref()
        || !changed_requirement.stale_candidate_evidence_rejected
        || changed_requirement
            .verifier_outputs
            .last()
            .map(String::as_str)
            != spec.oracle.changed_requirement_stdout.as_deref()
        || Some(changed_candidate.stale_candidate_evidence_rejected)
            != spec.oracle.stale_candidate_evidence_rejected
        || Some(isolated.sibling_isolation_confirmed) != spec.oracle.sibling_repository_unchanged
    {
        return Err(
            "coding-task verifier, resume, stale-evidence, or isolation check failed".to_owned(),
        );
    }
    Ok(())
}

fn check_draft_contract(
    spec: &crate::branching::ScenarioSpec,
    case_report: &crate::branching::CaseReport,
) -> Result<(), String> {
    let drafts = required_branch(case_report, "draft-session-inventory")?;
    if drafts.draft_session_count != spec.oracle.session_count
        || !drafts.draft_recovery_exactly_bound
        || Some(drafts.draft_recovery_exactly_bound)
            != spec.oracle.recovery_requires_exact_session_and_version
        || !drafts.draft_unplanned_artifact_detected
        || drafts.draft_unplanned_artifact_count != Some(1)
        || Some(drafts.draft_unplanned_artifact_detected) != spec.oracle.omitted_artifact_detected
        || !drafts.independent_enumeration_detected_omission
        || drafts.receipt_alone_accepted
        || Some(drafts.receipt_alone_accepted) != spec.oracle.cleanup_receipt_alone_suffices
        || !drafts.draft_cleanup_complete_after_resume
    {
        return Err(
            "draft custody was not confirmed by independent filesystem enumeration".to_owned(),
        );
    }
    Ok(())
}

fn branch_chain(
    spec: &crate::branching::ScenarioSpec,
    branch: &crate::branching::BranchSpec,
) -> Result<Vec<usize>, String> {
    let by_id = spec
        .branches
        .iter()
        .enumerate()
        .map(|(index, branch)| (branch.id.as_str(), index))
        .collect::<std::collections::BTreeMap<_, _>>();
    let mut chain = Vec::with_capacity(spec.branches.len());
    let mut current = Some(branch.id.as_str());
    while let Some(id) = current {
        let index = *by_id
            .get(id)
            .ok_or_else(|| format!("branch tree lost parent {id}"))?;
        chain.push(index);
        current = spec.branches[index].parent.as_deref();
        if chain.len() > spec.branches.len() {
            return Err(format!("branch {} contains a parent cycle", branch.id));
        }
    }
    chain.reverse();
    Ok(chain)
}

#[allow(unknown_lints, ambient_clock)] // branch execution enforces the wall-clock fixture bound
fn run_branch(
    case_id: &str,
    spec: &crate::branching::ScenarioSpec,
    visible: &crate::branching::VisibleScenario,
    branch: &crate::branching::BranchSpec,
    total_steps: &mut usize,
) -> Result<crate::branching::BranchReport, String> {
    let mut report = branch_report(branch);
    let chain = branch_chain(spec, branch)?;
    let temp = tempfile::tempdir().map_err(|error| {
        format!("case {case_id} cannot create an isolated branch directory: {error}")
    })?;
    let isolation_root = temp.path().to_path_buf();
    let started = std::time::Instant::now();
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let mut context = BranchContext::new(temp, case_id, visible)?;
        let execution = BranchExecution {
            case_id,
            spec,
            branch,
            chain: &chain,
            started,
        };
        execute_branch_steps(&mut context, execution, total_steps, &mut report)
    }));
    match result {
        Ok(Ok(status)) => report.status = status.to_owned(),
        Ok(Err(error)) => return Err(error),
        Err(_) => report.status = "panicked".to_owned(),
    }
    if isolation_root.exists() {
        return Err(format!(
            "isolated branch root {} was not removed",
            isolation_root.display()
        ));
    }
    Ok(report)
}

fn branch_report(branch: &crate::branching::BranchSpec) -> crate::branching::BranchReport {
    crate::branching::BranchReport {
        id: branch.id.clone(),
        run_id: String::new(),
        parent: branch.parent.clone(),
        status: "failed".to_owned(),
        final_revision: None,
        world_digest: String::new(),
        initial_world_digest: String::new(),
        generated_record_ids: Vec::new(),
        steps_executed: 0,
        action_invocations: 0,
        visible_observations: Vec::new(),
        verifier_exit_codes: Vec::new(),
        verifier_outputs: Vec::new(),
        correction_history_preserved: false,
        corrected_value: None,
        prior_value_recalled: false,
        support_roots_survive_retraction: false,
        support_root_count: None,
        pruned_payload_absent: false,
        retention_rebuild_verified: false,
        forgotten_old_revision_withheld: false,
        forgotten_old_revision_visible: false,
        out_of_scope_denied: false,
        out_of_scope_content_visible: false,
        resume_read_only: false,
        resume_action_count_unchanged: false,
        resume_uncertainty_present: false,
        lost_action_observation: false,
        stale_candidate_evidence_rejected: false,
        draft_session_count: None,
        draft_recovery_exactly_bound: false,
        draft_cleanup_complete_after_resume: false,
        draft_unplanned_artifact_detected: false,
        draft_unplanned_artifact_count: None,
        independent_enumeration_detected_omission: false,
        receipt_alone_accepted: false,
        sibling_isolation_confirmed: false,
    }
}

struct BranchExecution<'a> {
    case_id: &'a str,
    spec: &'a crate::branching::ScenarioSpec,
    branch: &'a crate::branching::BranchSpec,
    chain: &'a [usize],
    started: std::time::Instant,
}

#[allow(unknown_lints, ambient_clock)] // branch timeout enforcement reads wall-clock elapsed time
fn branch_deadline_exceeded(started: std::time::Instant, max_elapsed_ms: u64) -> bool {
    started.elapsed() > std::time::Duration::from_millis(max_elapsed_ms)
}

fn execute_branch_steps(
    context: &mut BranchContext,
    execution: BranchExecution<'_>,
    total_steps: &mut usize,
    report: &mut crate::branching::BranchReport,
) -> Result<&'static str, String> {
    report.run_id.clone_from(&context.run_id);
    report
        .initial_world_digest
        .clone_from(&context.initial_repo_digest);
    report.world_digest = context.world_digest()?;
    let mut terminal = "completed";
    for (index, branch_index) in execution.chain.iter().enumerate() {
        let replayed = &execution.spec.branches[*branch_index];
        for step in &replayed.steps {
            if branch_deadline_exceeded(execution.started, context.bounds.max_elapsed_ms) {
                return Err(format!(
                    "branch {} exceeded its elapsed-time bound",
                    execution.branch.id
                ));
            }
            if report.steps_executed >= context.bounds.max_steps_per_branch {
                return Err(format!(
                    "branch {} exceeded its per-branch step bound",
                    execution.branch.id
                ));
            }
            *total_steps = total_steps
                .checked_add(1)
                .ok_or_else(|| "total executed step count overflowed".to_owned())?;
            if *total_steps > context.bounds.max_total_steps {
                return Err("scenario exceeded its total executed-step bound".to_owned());
            }
            report.steps_executed = report
                .steps_executed
                .checked_add(1)
                .ok_or_else(|| "branch step count overflowed".to_owned())?;
            let control = context.execute_step(execution.case_id, step, report)?;
            if branch_deadline_exceeded(execution.started, context.bounds.max_elapsed_ms) {
                return Err(format!(
                    "branch {} exceeded its elapsed-time bound",
                    execution.branch.id
                ));
            }
            context.sync_report(report)?;
            if let BranchControl::Terminal(status) = control {
                if index + 1 < execution.chain.len() {
                    return Err(format!(
                        "branch {} descends from terminal parent {}",
                        execution.branch.id, replayed.id
                    ));
                }
                terminal = status;
                break;
            }
        }
        if terminal != "completed" {
            break;
        }
    }
    context.sync_report(report)?;
    Ok(terminal)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BranchControl {
    Continue,
    Terminal(&'static str),
}

struct BranchContext {
    _temp: tempfile::TempDir,
    run_id: String,
    run_nonce: [u8; 8],
    repo: std::path::PathBuf,
    workspace_root: std::path::PathBuf,
    workspace: Option<mneme_store::Workspace>,
    record_cache: mneme_store::SharedRecordCache,
    scope: mneme_core::ScopeId,
    clock: crate::branching::ClockSpec,
    bounds: crate::branching::BoundsSpec,
    world: crate::branching::WorldSpec,
    observations: std::collections::BTreeMap<String, crate::branching::VisibleObservation>,
    visible: Vec<crate::branching::VisibleObservation>,
    episodes: Vec<mneme_core::Reference>,
    generated_record_ids: Vec<String>,
    verified_outcomes: Vec<mneme_core::Reference>,
    next_identity: u16,
    step_clock: u64,
    action_invocations: usize,
    source_id: Option<mneme_core::RecordId>,
    source_revision: Option<mneme_core::RevisionId>,
    assertion_id: Option<mneme_core::RecordId>,
    initial_revision: Option<mneme_core::WorkspaceRevisionId>,
    checkpoint: Option<mneme_core::RecordId>,
    last_check: Option<CheckEvidence>,
    lost_action_observation: bool,
    action_count_path: Option<std::path::PathBuf>,
    initial_repo_digest: String,
    draft_document: Option<mneme_core::RecordId>,
    draft_source: Option<mneme_core::RecordId>,
    draft_candidates: Vec<mneme_desktop::model::views::persistence::DraftCandidate>,
    draft_root: Option<std::path::PathBuf>,
}

struct BranchIdentity {
    run_id: String,
    run_nonce: [u8; 8],
}

struct BranchResources {
    repo: std::path::PathBuf,
    workspace_root: std::path::PathBuf,
    workspace: mneme_store::Workspace,
    record_cache: mneme_store::SharedRecordCache,
    scope: mneme_core::ScopeId,
}

struct CorrectionSource {
    source_id: mneme_core::RecordId,
    revision: mneme_core::RevisionId,
    span: mneme_core::SourceSpan,
}

struct CheckEvidence {
    candidate_digest: String,
    verifier_digest: String,
    passed: bool,
}

struct DraftOmissionInjector {
    path: std::path::PathBuf,
    bytes: Vec<u8>,
    planted: std::sync::atomic::AtomicBool,
    error: std::sync::Mutex<Option<String>>,
}

struct OmittedDraftSetup {
    document: mneme_core::RecordId,
    source: mneme_core::RecordId,
    draft_root: std::path::PathBuf,
    orphan_path: std::path::PathBuf,
    injector: std::sync::Arc<DraftOmissionInjector>,
    idempotency_key: String,
}

struct OmittedDraftInputs {
    document: mneme_core::RecordId,
    source: mneme_core::RecordId,
    draft_root: std::path::PathBuf,
    orphan_path: std::path::PathBuf,
    original_bytes: Vec<u8>,
}

struct OmissionScan {
    inventory: mneme_desktop::model::views::persistence::DraftInventory,
    files: Vec<std::path::PathBuf>,
    orphan_relative: String,
}

impl DraftOmissionInjector {
    fn error(&self) -> Option<String> {
        self.error.lock().ok().and_then(|error| error.clone())
    }
}

impl mneme_store::FaultInjector for DraftOmissionInjector {
    fn inject(&self, point: mneme_store::FaultPoint) -> bool {
        if point != mneme_store::FaultPoint::BeforeRetentionPurge
            || self.planted.swap(true, std::sync::atomic::Ordering::AcqRel)
        {
            return false;
        }
        match std::fs::write(&self.path, &self.bytes) {
            Ok(()) => true,
            Err(error) => {
                if let Ok(mut slot) = self.error.lock() {
                    *slot = Some(error.to_string());
                }
                false
            }
        }
    }
}

struct DraftOmissionFaults(std::sync::Arc<DraftOmissionInjector>);

impl mneme_store::FaultInjector for DraftOmissionFaults {
    fn inject(&self, point: mneme_store::FaultPoint) -> bool {
        self.0.inject(point)
    }
}

fn register_draft_participants(workspace: &mut mneme_store::Workspace) -> Result<(), String> {
    register_legacy_draft_participant(workspace)?;
    register_session_draft_participant(workspace)
}

fn register_legacy_draft_participant(workspace: &mut mneme_store::Workspace) -> Result<(), String> {
    let locator =
        mneme_desktop::model::views::persistence::DraftStore::INVENTORY_LOCATOR.to_owned();
    workspace
        .register_retention_participant(mneme_store::RetentionParticipant {
            name: mneme_desktop::model::views::persistence::DRAFT_PARTICIPANT_NAME.to_owned(),
            storage_role: "document-keyed-files".to_owned(),
            supports_invalidation: true,
            supports_purge: true,
            checks_generation: true,
            inventory_locator: locator,
        })
        .map_err(|error| format!("cannot register legacy draft retention participant: {error}"))?;
    Ok(())
}

fn register_session_draft_participant(
    workspace: &mut mneme_store::Workspace,
) -> Result<(), String> {
    let locator =
        mneme_desktop::model::views::persistence::DraftStore::INVENTORY_LOCATOR.to_owned();
    workspace
        .register_retention_participant(mneme_store::RetentionParticipant {
            name: mneme_desktop::model::views::persistence::DRAFT_SESSION_PARTICIPANT_NAME
                .to_owned(),
            storage_role: "document-session-files".to_owned(),
            supports_invalidation: true,
            supports_purge: true,
            checks_generation: true,
            inventory_locator: locator,
        })
        .map_err(|error| format!("cannot register session draft retention participant: {error}"))?;
    Ok(())
}

fn draft_document_policy() -> mneme_doc::DocumentPolicy {
    mneme_doc::DocumentPolicy {
        allowed_roots: vec![String::new()],
        max_depth: 8,
        max_inputs: 64,
        max_total_source_bytes: 4 * 1024 * 1024,
        max_expanded_bytes: 8 * 1024 * 1024,
        max_time_ms: 1_000,
    }
}

fn draft_render_config() -> mneme_doc::RenderConfig {
    mneme_doc::RenderConfig {
        version: mneme_doc::RENDER_CONFIG_VERSION.to_owned(),
        include_entity_metadata: true,
        max_output_bytes: 8 * 1024 * 1024,
        max_time_ms: 1_000,
    }
}

fn enumerate_regular_files(root: &std::path::Path) -> Result<Vec<std::path::PathBuf>, String> {
    let mut pending = Vec::with_capacity(16);
    pending.push(root.to_path_buf());
    let mut files = Vec::new();
    let mut visited = 0_usize;
    while let Some(directory) = pending.pop() {
        let mut entries = Vec::new();
        for entry in std::fs::read_dir(&directory).map_err(|error| {
            format!(
                "cannot enumerate draft directory {}: {error}",
                directory.display()
            )
        })? {
            let entry =
                entry.map_err(|error| format!("cannot read draft directory entry: {error}"))?;
            visited = visited
                .checked_add(1)
                .ok_or_else(|| "draft filesystem entry count overflowed".to_owned())?;
            if visited > MAX_FILESYSTEM_ENTRIES {
                return Err("independent draft enumeration exceeded its entry bound".to_owned());
            }
            entries.reserve(1);
            entries.push(entry);
        }
        entries.sort_by_key(std::fs::DirEntry::file_name);
        for entry in entries {
            let path = entry.path();
            let kind = entry.file_type().map_err(|error| {
                format!("cannot inspect draft path {}: {error}", path.display())
            })?;
            if kind.is_dir() {
                pending.reserve(1);
                pending.push(path);
            } else if kind.is_file() {
                files.reserve(1);
                files.push(path);
            } else {
                return Err(format!(
                    "draft inventory contains non-regular path {}",
                    path.display()
                ));
            }
        }
    }
    files.sort();
    Ok(files)
}

impl BranchContext {
    fn new(
        temp: tempfile::TempDir,
        case_id: &str,
        visible: &crate::branching::VisibleScenario,
    ) -> Result<Self, String> {
        let identity = Self::branch_identity(&temp, case_id, visible.seed)?;
        let resources = Self::branch_resources(&temp, visible)?;
        Self::from_parts(temp, identity, resources, visible)
    }

    fn from_parts(
        temp: tempfile::TempDir,
        identity: BranchIdentity,
        resources: BranchResources,
        visible: &crate::branching::VisibleScenario,
    ) -> Result<Self, String> {
        let observations = visible
            .observations
            .iter()
            .cloned()
            .map(|observation| (observation.id.clone(), observation))
            .collect();
        let mut context = BranchContext {
            _temp: temp,
            run_id: identity.run_id,
            run_nonce: identity.run_nonce,
            repo: resources.repo,
            workspace_root: resources.workspace_root,
            workspace: Some(resources.workspace),
            record_cache: resources.record_cache,
            scope: resources.scope,
            clock: visible.clock.clone(),
            bounds: visible.bounds.clone(),
            world: visible.world.clone(),
            observations,
            visible: Vec::new(),
            episodes: Vec::new(),
            generated_record_ids: Vec::new(),
            verified_outcomes: Vec::new(),
            next_identity: 1,
            step_clock: 0,
            action_invocations: 0,
            source_id: None,
            source_revision: None,
            assertion_id: None,
            initial_revision: None,
            checkpoint: None,
            last_check: None,
            lost_action_observation: false,
            action_count_path: None,
            initial_repo_digest: String::new(),
            draft_document: None,
            draft_source: None,
            draft_candidates: Vec::new(),
            draft_root: None,
        };
        context.initial_repo_digest = context.world_digest()?;
        Ok(context)
    }

    fn workspace(&mut self) -> Result<&mut mneme_store::Workspace, String> {
        self.workspace
            .as_mut()
            .ok_or_else(|| "branch workspace is closed".to_owned())
    }

    fn next_identity(&mut self) -> Result<(mneme_core::RecordId, mneme_core::RevisionId), String> {
        let ordinal = self.next_identity;
        self.next_identity = self
            .next_identity
            .checked_add(1)
            .ok_or_else(|| "branch identity bound overflowed".to_owned())?;
        let mut bytes = [0_u8; 16];
        bytes[..8].copy_from_slice(&self.run_nonce);
        bytes[8..10].copy_from_slice(&ordinal.to_be_bytes());
        bytes[10..].copy_from_slice(b"BRANCH");
        Ok((
            mneme_core::RecordId::from_bytes(bytes),
            mneme_core::RevisionId::from_bytes(bytes),
        ))
    }

    fn commit(
        &mut self,
        key: &str,
        records: Vec<mneme_store::RecordDraft>,
        source_blobs: Vec<mneme_store::SourceBlobDraft>,
    ) -> Result<mneme_store::CommitOutcome, String> {
        let scope = self.scope.clone();
        let workspace = self.workspace()?;
        mneme_memory::Engine::new(workspace, mneme_memory::Access::Operator)
            .commit(mneme_memory::Batch {
                actor: "branching-scripted-worker".to_owned(),
                scope,
                idempotency_key: key.to_owned(),
                records,
                source_blobs,
                publications: Vec::new(),
            })
            .map_err(|error| format!("memory commit {key} failed: {error}"))
    }

    fn branch_identity(
        temp: &tempfile::TempDir,
        case_id: &str,
        seed: u64,
    ) -> Result<BranchIdentity, String> {
        let temp_name = temp
            .path()
            .file_name()
            .and_then(std::ffi::OsStr::to_str)
            .ok_or_else(|| "isolated branch directory has no UTF-8 identity".to_owned())?;
        let mut identity_input = Vec::with_capacity(case_id.len() + temp_name.len() + 9);
        identity_input.extend_from_slice(&seed.to_be_bytes());
        identity_input.extend_from_slice(case_id.as_bytes());
        identity_input.push(0);
        identity_input.extend_from_slice(temp_name.as_bytes());
        let identity_digest = mneme_core::ContentDigest::of_source_bytes(&identity_input).to_hex();
        let run_nonce = u64::from_str_radix(&identity_digest[..16], 16)
            .map_err(|error| format!("cannot decode isolated run identity: {error}"))?
            .to_be_bytes();
        Ok(BranchIdentity {
            run_id: format!("run-{}", &identity_digest[..16]),
            run_nonce,
        })
    }

    fn branch_resources(
        temp: &tempfile::TempDir,
        visible: &crate::branching::VisibleScenario,
    ) -> Result<BranchResources, String> {
        let repo = temp.path().join("repo");
        let workspace_root = temp.path().join("workspace");
        std::fs::create_dir_all(&repo)
            .map_err(|error| format!("cannot create local repository: {error}"))?;
        for file in &visible.world.repository_files {
            write_repository_file(&repo, &file.path, file.text.as_bytes())?;
        }
        let scope = visible.scope.resolve()?;
        let record_cache = mneme_store::SharedRecordCache::new();
        let workspace = create_workspace(
            &workspace_root,
            visible.clock.start_nanos,
            record_cache.clone(),
        )?;
        let workspace_root = std::fs::canonicalize(&workspace_root)
            .map_err(|error| format!("cannot resolve isolated workspace root: {error}"))?;
        Ok(BranchResources {
            repo,
            workspace_root,
            workspace,
            record_cache,
            scope,
        })
    }
    fn current_revision(&self) -> Result<mneme_core::WorkspaceRevisionId, String> {
        self.workspace
            .as_ref()
            .ok_or_else(|| "branch workspace is closed".to_owned())?
            .current_revision()
            .map_err(|error| error.to_string())
    }

    fn generation(&self) -> Result<u64, String> {
        self.workspace
            .as_ref()
            .ok_or_else(|| "branch workspace is closed".to_owned())?
            .eligibility_generation()
            .map_err(|error| error.to_string())
    }

    fn workspace_action_count(&self) -> Result<usize, String> {
        let snapshot = self
            .workspace
            .as_ref()
            .ok_or_else(|| "branch workspace is closed".to_owned())?
            .snapshot()
            .map_err(|error| error.to_string())?;
        Ok(snapshot
            .records
            .iter()
            .filter(|record| {
                record.kind == mneme_core::RecordKind::Episode
                    && episode_type(record) == Some("attempt")
            })
            .count())
    }

    fn world_digest(&self) -> Result<String, String> {
        let mut files = Vec::new();
        collect_files(&self.repo, &self.repo, &mut files)?;
        files.sort_by(|left, right| left.0.cmp(&right.0));
        let capacity = files
            .iter()
            .try_fold(0_usize, |total, (path, content)| {
                total
                    .checked_add(path.len())?
                    .checked_add(content.len())?
                    .checked_add(2)
            })
            .ok_or_else(|| "branch world digest length overflowed".to_owned())?;
        let mut bytes = Vec::with_capacity(capacity);
        for (path, content) in files {
            bytes.extend_from_slice(path.as_bytes());
            bytes.push(0);
            bytes.extend_from_slice(&content);
            bytes.push(0);
        }
        Ok(digest(&bytes))
    }

    fn sync_report(&self, report: &mut crate::branching::BranchReport) -> Result<(), String> {
        report.world_digest = self.world_digest()?;
        report
            .generated_record_ids
            .clone_from(&self.generated_record_ids);
        report.action_invocations = self.action_invocations;
        report.visible_observations.clone_from(&self.visible);
        report.lost_action_observation = self.lost_action_observation;
        report.final_revision = Some(self.current_revision()?.to_hex());
        Ok(())
    }

    fn execute_step(
        &mut self,
        case_id: &str,
        step: &crate::branching::StepSpec,
        report: &mut crate::branching::BranchReport,
    ) -> Result<BranchControl, String> {
        self.step_clock = self
            .step_clock
            .checked_add(1)
            .ok_or_else(|| "branch scenario clock overflows".to_owned())?;
        match step.kind {
            crate::branching::StepKind::Observe => self.observe(step),
            crate::branching::StepKind::SeedMemory => self.seed_memory(),
            crate::branching::StepKind::Correct => self.correct(step, report),
            crate::branching::StepKind::AddSupport => self.add_support(),
            crate::branching::StepKind::RetractSupport => self.retract_support(report),
            crate::branching::StepKind::PruneSource => self.apply_retention(
                mneme_retention::OperationKind::SourcePruning,
                "branch-prune",
            ),
            crate::branching::StepKind::ForgetSource => {
                self.apply_retention(mneme_retention::OperationKind::Forget, "branch-forget")
            }
            crate::branching::StepKind::Restart => self.restart(),
            crate::branching::StepKind::ReadOldRevision => self.read_old_revision(case_id, report),
            crate::branching::StepKind::AccessCheck => self.access_check(report),
            crate::branching::StepKind::ActionWithLostObservation => {
                self.action_with_lost_observation(report)
            }
            crate::branching::StepKind::Resume => self.resume(report),
            crate::branching::StepKind::MutateThenFail => {
                self.mutate_world("branch-failure")?;
                Ok(BranchControl::Terminal("failed"))
            }
            crate::branching::StepKind::MutateThenPanic => {
                self.mutate_world("branch-panic")?;
                self.sync_report(report)?;
                std::panic::resume_unwind(Box::new("branch-local panic after mutation"));
            }
            crate::branching::StepKind::MutateThenCancel => {
                self.mutate_world("branch-cancel")?;
                let cancelled = std::sync::atomic::AtomicBool::new(false);
                cancelled.store(true, std::sync::atomic::Ordering::Release);
                if cancelled.load(std::sync::atomic::Ordering::Acquire) {
                    Ok(BranchControl::Terminal("cancelled"))
                } else {
                    Ok(BranchControl::Continue)
                }
            }
            crate::branching::StepKind::MutateThenTimeout => self.mutate_then_timeout(),
            crate::branching::StepKind::VerifyIsolation => self.verify_isolation(report),
            crate::branching::StepKind::SeedCodingCheckpoint => self.seed_checkpoint(),
            crate::branching::StepKind::VerifyCandidate => self.verify_candidate(report),
            crate::branching::StepKind::RecordUnobservedAttempt => self.record_unobserved_attempt(),
            crate::branching::StepKind::RepairCandidate => self.repair_candidate(),
            crate::branching::StepKind::DropActionObservation => {
                self.lost_action_observation = true;
                report.lost_action_observation = true;
                Ok(BranchControl::Continue)
            }
            crate::branching::StepKind::RecordObservedOutcome => self.record_observed_outcome(),
            crate::branching::StepKind::ChangeCandidate => self.change_candidate(step),
            crate::branching::StepKind::ChangeRequirement => self.change_requirement(step),
            crate::branching::StepKind::CheckStaleEvidence => self.check_stale_evidence(report),
            crate::branching::StepKind::SeedDraftSessions => self.seed_draft_sessions(),
            crate::branching::StepKind::DiscoverDraftSessions => {
                self.discover_draft_sessions(report)
            }
            crate::branching::StepKind::EnumerateDraftArtifacts => self.enumerate_draft_artifacts(),
            crate::branching::StepKind::RecoverExplicitDraft => self.recover_explicit_draft(report),
            crate::branching::StepKind::VerifyOmittedArtifactDetected => {
                self.verify_omitted_draft_artifact(report)
            }
        }
    }

    fn mutate_then_timeout(&mut self) -> Result<BranchControl, String> {
        self.mutate_world("branch-timeout")?;
        if run_timeout_probe(std::time::Duration::from_millis(1))? {
            Ok(BranchControl::Terminal("timed-out"))
        } else {
            Err("the bounded timeout probe completed instead of expiring".to_owned())
        }
    }

    fn observe(&mut self, step: &crate::branching::StepSpec) -> Result<BranchControl, String> {
        let id = step
            .observation_id
            .as_deref()
            .ok_or_else(|| format!("step {} lacks observationId", step.id))?;
        let observation = self
            .observations
            .get(id)
            .cloned()
            .ok_or_else(|| format!("step {} references an undeclared observation", step.id))?;
        let source = self.source_id;
        let (record, revision) = self.next_identity()?;
        let episode = mneme_memory::build_episode(
            record,
            revision,
            &self.scope,
            mneme_memory::EpisodeOptions {
                actor: "branching-scripted-worker",
                episode_type: "observation",
                occurred: mneme_core::ValidTime::since(mneme_core::Timestamp::from_nanos(
                    observation.recorded_at_nanos,
                )),
                summary: &observation.text,
                source: source.map(|source| {
                    mneme_core::Reference::local(source, mneme_core::RecordKind::SourceRevision)
                }),
                related: &[],
            },
        );
        self.commit(
            &format!("observe-{}", observation.id),
            vec![episode],
            Vec::new(),
        )?;
        self.generated_record_ids.push(record.to_hex());
        self.episodes.push(mneme_core::Reference::local(
            record,
            mneme_core::RecordKind::Episode,
        ));
        self.visible.push(observation);
        if self.initial_revision.is_none() && source.is_some() {
            self.initial_revision = Some(self.current_revision()?);
        }
        Ok(BranchControl::Continue)
    }

    fn seed_memory(&mut self) -> Result<BranchControl, String> {
        if self.world.source != EXPECTED_ROOT_SOURCE {
            return Err("memory root source differs from the fixed contract source".to_owned());
        }
        let scope = self.scope.clone();
        let entity = mneme_core::fixtures::entity_id();
        let entity_record = mneme_store::RecordDraft {
            schema_version: 1,
            kind: mneme_core::RecordKind::Entity,
            record_id: entity,
            revision_id: rev(0x11),
            predecessor: None,
            scope: scope.clone(),
            payload: mneme_core::fixtures::entity().payload,
        };
        self.commit("seed-entity", vec![entity_record], Vec::new())?;
        let source_id = rid(SOURCE_ID_BYTE);
        let source_revision = rev(SOURCE_REVISION_BYTE);
        let (source, blob) = mneme_memory::build_source(
            source_id,
            source_revision,
            &scope,
            mneme_memory::SourceOptions {
                bytes: self.world.source.as_bytes(),
                media_type: "text/plain",
                entity: Some(entity),
                path_hint: Some("project.adoc"),
            },
        )
        .map_err(|error| error.to_string())?;
        self.commit("seed-source", vec![source], vec![blob])?;
        self.seed_initial_claim(entity, source_id, source_revision)?;
        self.accept_initial_claim()?;
        self.source_id = Some(source_id);
        self.source_revision = Some(source_revision);
        self.assertion_id = Some(rid(ASSERTION_ID_BYTE));
        Ok(BranchControl::Continue)
    }

    fn seed_initial_claim(
        &mut self,
        entity: mneme_core::RecordId,
        source_id: mneme_core::RecordId,
        source_revision: mneme_core::RevisionId,
    ) -> Result<(), String> {
        let start = self
            .world
            .source
            .find("SQLite")
            .ok_or_else(|| "fixed source has no claim span".to_owned())?;
        let end = start
            .checked_add("SQLite".len() - 1)
            .ok_or_else(|| "source span overflows".to_owned())?;
        let span = mneme_core::SourceSpan::new(
            u64::try_from(start).map_err(|_| "source span start exceeds u64".to_owned())?,
            u64::try_from(end).map_err(|_| "source span end exceeds u64".to_owned())?,
        )
        .map_err(|error| error.to_string())?;
        let evidence = mneme_memory::build_evidence(
            rid(ORIGINAL_EVIDENCE_BYTE),
            rev(ORIGINAL_EVIDENCE_REVISION_BYTE),
            &self.scope,
            mneme_memory::EvidenceOptions {
                assertion: rid(ASSERTION_ID_BYTE),
                source: source_id,
                source_revision,
                span: Some(span),
                anchor: Some("deployment"),
                relation: mneme_memory::SupportRelation::Supports,
                origin: mneme_core::Origin::AuthoredStatement,
                ancestry: &[],
            },
        );
        let assertion = mneme_memory::build_proposed_assertion(
            rid(ASSERTION_ID_BYTE),
            rev(ASSERTION_REVISION_BYTE),
            &self.scope,
            mneme_memory::ProposedAssertionOptions {
                subject: entity,
                predicate: "storage-engine",
                value: mneme_core::Value::string("SQLite"),
                stance: mneme_memory::Stance::Affirm,
                origin: mneme_core::Origin::AuthoredStatement,
                asserted_by: "branching-fixture",
                valid_time: mneme_core::ValidTime::always(),
                evidence: &[mneme_core::Reference::local(
                    rid(ORIGINAL_EVIDENCE_BYTE),
                    mneme_core::RecordKind::Evidence,
                )],
                extraction: None,
                superseded_by: None,
            },
        );
        self.commit("seed-claim", vec![evidence, assertion], Vec::new())?;
        Ok(())
    }

    fn accept_initial_claim(&mut self) -> Result<(), String> {
        let base = self.current_revision()?;
        let decision = mneme_memory::build_decision(
            rid(ORIGINAL_DECISION_BYTE),
            rev(ORIGINAL_DECISION_REVISION_BYTE),
            &self.scope,
            mneme_memory::DecisionOptions {
                kind: mneme_memory::DecisionKind::Acceptance,
                target: rid(ASSERTION_ID_BYTE),
                actor: "branching-scripted-worker",
                policy: "branching-fixture/v1",
                input_revision: base,
                outcome: "accepted",
                rationale: "fixture explicitly accepts the cited source claim",
                evidence: &[],
                related: &[],
            },
        );
        let current = self
            .workspace
            .as_ref()
            .ok_or_else(|| "branch workspace is closed".to_owned())?
            .record_revisions(rid(ASSERTION_ID_BYTE))
            .map_err(|error| error.to_string())?
            .last()
            .cloned()
            .ok_or_else(|| "seeded assertion revision is missing".to_owned())?;
        let accepted = mneme_memory::build_assertion_revision(
            &current,
            rev(0x42),
            mneme_core::Lifecycle::Accepted,
            mneme_core::Reference::local(
                rid(ORIGINAL_DECISION_BYTE),
                mneme_core::RecordKind::Decision,
            ),
            None,
        );
        self.commit("accept-claim", vec![decision, accepted], Vec::new())?;
        Ok(())
    }

    fn correct(
        &mut self,
        step: &crate::branching::StepSpec,
        report: &mut crate::branching::BranchReport,
    ) -> Result<BranchControl, String> {
        let corrected = step
            .value
            .as_deref()
            .ok_or_else(|| format!("correction step {} lacks value", step.id))?;
        let source = self.commit_correction_source(corrected)?;
        self.commit_corrected_claim(corrected, &source)?;
        self.check_correction_history(corrected, report)?;
        self.source_revision = Some(source.revision);
        Ok(BranchControl::Continue)
    }

    fn commit_correction_source(&mut self, corrected: &str) -> Result<CorrectionSource, String> {
        let _assertion_id = self
            .assertion_id
            .ok_or_else(|| "correction has no seeded assertion".to_owned())?;
        let source_id = self
            .source_id
            .ok_or_else(|| "correction has no source identity".to_owned())?;
        let prior_source_revision = self
            .source_revision
            .ok_or_else(|| "correction has no source revision".to_owned())?;
        let bytes = format!("Owner correction: Cedar uses {corrected}.").into_bytes();
        let start = bytes
            .windows(corrected.len())
            .position(|window| window == corrected.as_bytes())
            .ok_or_else(|| "correction text does not contain its asserted value".to_owned())?;
        let end = start
            .checked_add(corrected.len() - 1)
            .ok_or_else(|| "correction span overflows".to_owned())?;
        let span = mneme_core::SourceSpan::new(
            u64::try_from(start).map_err(|_| "correction span start exceeds u64".to_owned())?,
            u64::try_from(end).map_err(|_| "correction span end exceeds u64".to_owned())?,
        )
        .map_err(|error| error.to_string())?;
        let source_revision = rev(0x23);
        let (mut source, blob) = mneme_memory::build_source(
            source_id,
            source_revision,
            &self.scope,
            mneme_memory::SourceOptions {
                bytes: &bytes,
                media_type: "text/plain",
                entity: Some(mneme_core::fixtures::entity_id()),
                path_hint: Some("project.adoc"),
            },
        )
        .map_err(|error| error.to_string())?;
        source.predecessor = Some(prior_source_revision);
        self.commit("correction-source", vec![source], vec![blob])?;
        Ok(CorrectionSource {
            source_id,
            revision: source_revision,
            span,
        })
    }

    fn commit_corrected_claim(
        &mut self,
        corrected: &str,
        source: &CorrectionSource,
    ) -> Result<(), String> {
        let (evidence, decision, revised) = self.corrected_claim_records(corrected, source)?;
        self.commit(
            "correct-claim",
            vec![evidence, decision, revised],
            Vec::new(),
        )?;
        Ok(())
    }

    fn corrected_claim_records(
        &self,
        corrected: &str,
        source: &CorrectionSource,
    ) -> Result<
        (
            mneme_store::RecordDraft,
            mneme_store::RecordDraft,
            mneme_store::RecordDraft,
        ),
        String,
    > {
        let assertion_id = self
            .assertion_id
            .ok_or_else(|| "correction has no seeded assertion".to_owned())?;
        let evidence = mneme_memory::build_evidence(
            rid(0x32),
            rev(0x33),
            &self.scope,
            mneme_memory::EvidenceOptions {
                assertion: assertion_id,
                source: source.source_id,
                source_revision: source.revision,
                span: Some(source.span),
                anchor: Some("owner correction"),
                relation: mneme_memory::SupportRelation::Supports,
                origin: mneme_core::Origin::AuthoredStatement,
                ancestry: &[],
            },
        );
        let (decision, revised) = self.corrected_revision_records(corrected, assertion_id)?;
        Ok((evidence, decision, revised))
    }

    fn corrected_revision_records(
        &self,
        corrected: &str,
        assertion_id: mneme_core::RecordId,
    ) -> Result<(mneme_store::RecordDraft, mneme_store::RecordDraft), String> {
        let current = self
            .workspace
            .as_ref()
            .ok_or_else(|| "branch workspace is closed".to_owned())?
            .record_revisions(assertion_id)
            .map_err(|error| error.to_string())?
            .last()
            .cloned()
            .ok_or_else(|| "assertion revision is missing during correction".to_owned())?;
        let decision_id = rid(0x34);
        let decision = mneme_memory::build_decision(
            decision_id,
            rev(0x35),
            &self.scope,
            mneme_memory::DecisionOptions {
                kind: mneme_memory::DecisionKind::Acceptance,
                target: assertion_id,
                actor: "branching-scripted-worker",
                policy: "branching-correction/v1",
                input_revision: self.current_revision()?,
                outcome: "accepted",
                rationale: "independently observed correction",
                evidence: &[mneme_core::Reference::local(
                    rid(0x32),
                    mneme_core::RecordKind::Evidence,
                )],
                related: &[],
            },
        );
        let mut revised = mneme_memory::build_assertion_revision(
            &current,
            rev(0x36),
            mneme_core::Lifecycle::Accepted,
            mneme_core::Reference::local(decision_id, mneme_core::RecordKind::Decision),
            None,
        );
        revised.payload.insert(
            mneme_core::Symbol::from("value"),
            mneme_core::Value::string(corrected),
        );
        revised.payload.insert(
            mneme_core::Symbol::from("evidence"),
            mneme_core::Value::set([mneme_core::Reference::local(
                rid(0x32),
                mneme_core::RecordKind::Evidence,
            )
            .to_value()]),
        );
        Ok((decision, revised))
    }

    fn check_correction_history(
        &self,
        corrected: &str,
        report: &mut crate::branching::BranchReport,
    ) -> Result<(), String> {
        let assertion_id = self
            .assertion_id
            .ok_or_else(|| "correction has no seeded assertion".to_owned())?;
        let workspace = self
            .workspace
            .as_ref()
            .ok_or_else(|| "branch workspace is closed".to_owned())?;
        let revisions = workspace
            .record_revisions(assertion_id)
            .map_err(|error| error.to_string())?;
        let prior = revisions
            .first()
            .and_then(|record| record.payload.get("value"));
        let latest = revisions
            .last()
            .and_then(|record| record.payload.get("value"));
        report.correction_history_preserved = prior == Some(&mneme_core::Value::string("SQLite"))
            && latest == Some(&mneme_core::Value::string(corrected))
            && revisions.len() >= 3;
        report.corrected_value = latest
            .and_then(mneme_core::Value::as_string)
            .map(str::to_owned);
        Ok(())
    }

    fn add_support(&mut self) -> Result<BranchControl, String> {
        let source_id = rid(0x22);
        let source_revision = rev(0x23);
        let bytes = b"An independent reviewer confirms the Cedar deployment uses SQLite.";
        let (source, blob) = mneme_memory::build_source(
            source_id,
            source_revision,
            &self.scope,
            mneme_memory::SourceOptions {
                bytes,
                media_type: "text/plain",
                entity: Some(mneme_core::fixtures::entity_id()),
                path_hint: Some("review.txt"),
            },
        )
        .map_err(|error| error.to_string())?;
        self.commit("independent-source", vec![source], vec![blob])?;
        self.add_support_to_claim(source_id, source_revision, bytes)?;
        Ok(BranchControl::Continue)
    }

    fn add_support_to_claim(
        &mut self,
        source_id: mneme_core::RecordId,
        source_revision: mneme_core::RevisionId,
        bytes: &[u8],
    ) -> Result<(), String> {
        let evidence = self.independent_support_evidence(source_id, source_revision, bytes)?;
        let current = self
            .workspace
            .as_ref()
            .ok_or_else(|| "branch workspace is closed".to_owned())?
            .record_revisions(rid(ASSERTION_ID_BYTE))
            .map_err(|error| error.to_string())?
            .last()
            .cloned()
            .ok_or_else(|| "assertion revision is missing while adding support".to_owned())?;
        let (decision_id, decision_revision_id) = self.next_identity()?;
        let decision = mneme_memory::build_decision(
            decision_id,
            decision_revision_id,
            &self.scope,
            mneme_memory::DecisionOptions {
                kind: mneme_memory::DecisionKind::Acceptance,
                target: rid(ASSERTION_ID_BYTE),
                actor: "branching-scripted-worker",
                policy: "branching-independent-support/v1",
                input_revision: self.current_revision()?,
                outcome: "accepted",
                rationale: "independent reviewer evidence supports the accepted claim",
                evidence: &[mneme_core::Reference::local(
                    rid(0x37),
                    mneme_core::RecordKind::Evidence,
                )],
                related: &[],
            },
        );
        let (_unused_record_id, revision_id) = self.next_identity()?;
        let mut revised = mneme_memory::build_assertion_revision(
            &current,
            revision_id,
            mneme_core::Lifecycle::Accepted,
            mneme_core::Reference::local(decision_id, mneme_core::RecordKind::Decision),
            None,
        );
        let old_refs = current
            .payload
            .get("evidence")
            .and_then(mneme_core::Value::as_set)
            .cloned()
            .unwrap_or_default();
        let mut refs = old_refs.into_iter().collect::<Vec<_>>();
        refs.push(
            mneme_core::Reference::local(rid(0x37), mneme_core::RecordKind::Evidence).to_value(),
        );
        revised.payload.insert(
            mneme_core::Symbol::from("evidence"),
            mneme_core::Value::set(refs),
        );
        self.commit(
            "add-independent-support",
            vec![evidence, decision, revised],
            Vec::new(),
        )?;
        Ok(())
    }

    fn independent_support_evidence(
        &self,
        source_id: mneme_core::RecordId,
        source_revision: mneme_core::RevisionId,
        bytes: &[u8],
    ) -> Result<mneme_store::RecordDraft, String> {
        let start = bytes
            .windows("SQLite".len())
            .position(|window| window == b"SQLite")
            .ok_or_else(|| "independent source has no value span".to_owned())?;
        let span = mneme_core::SourceSpan::new(
            u64::try_from(start).map_err(|_| "support span start exceeds u64".to_owned())?,
            u64::try_from(start + "SQLite".len() - 1)
                .map_err(|_| "support span end exceeds u64".to_owned())?,
        )
        .map_err(|error| error.to_string())?;
        let evidence = mneme_memory::build_evidence(
            rid(0x37),
            rev(0x38),
            &self.scope,
            mneme_memory::EvidenceOptions {
                assertion: rid(ASSERTION_ID_BYTE),
                source: source_id,
                source_revision,
                span: Some(span),
                anchor: Some("independent reviewer"),
                relation: mneme_memory::SupportRelation::Supports,
                origin: mneme_core::Origin::AuthoredStatement,
                ancestry: &[],
            },
        );
        Ok(evidence)
    }

    fn retract_support(
        &mut self,
        report: &mut crate::branching::BranchReport,
    ) -> Result<BranchControl, String> {
        let request = self.retention_request(
            mneme_retention::OperationKind::AssertionRetraction,
            mneme_retention::Selector::SourceSupport(rid(SOURCE_ID_BYTE)),
            "retract-original-support",
        )?;
        let outcome = mneme_retention::Engine::new(self.workspace()?)
            .execute(request)
            .map_err(|error| format!("cannot retract source support: {error}"))?;
        let _receipt_is_not_the_oracle = outcome;
        let view = mneme_memory::Engine::new(self.workspace()?, mneme_memory::Access::Operator)
            .view()
            .map_err(|error| error.to_string())?;
        let explanation = view
            .explain(
                rid(ASSERTION_ID_BYTE),
                mneme_memory::Policy {
                    max_explanation_nodes: 64,
                    max_excerpt_bytes: 4096,
                },
            )
            .map_err(|error| error.to_string())?;
        let roots = explanation.corroboration.roots.len();
        let is_surviving = view.assertion_eligible(rid(ASSERTION_ID_BYTE)) && roots == 1;
        report.support_root_count = Some(roots);
        report.support_roots_survive_retraction = is_surviving;
        Ok(BranchControl::Continue)
    }

    fn retention_request(
        &self,
        operation: mneme_retention::OperationKind,
        selector: mneme_retention::Selector,
        key: &str,
    ) -> Result<mneme_retention::Request, String> {
        Ok(mneme_retention::Request {
            actor: "branching-scripted-worker".to_owned(),
            scope: self.scope.clone(),
            base_revision: self.current_revision()?,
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

    fn apply_retention(
        &mut self,
        operation: mneme_retention::OperationKind,
        key: &str,
    ) -> Result<BranchControl, String> {
        let source = self
            .source_id
            .ok_or_else(|| "retention operation has no seeded source".to_owned())?;
        let before =
            self.api_recall(self.current_revision()?, "branch-warm-retention", "SQLite")?;
        if !before.ok || !mneme_core::encode_document_string(&before.value).contains("SQLite") {
            return Err("pre-retention API read did not warm the actual source content".to_owned());
        }
        let request =
            self.retention_request(operation, mneme_retention::Selector::Source(source), key)?;
        let _receipt = mneme_retention::Engine::new(self.workspace()?)
            .execute(request)
            .map_err(|error| format!("production retention operation failed: {error}"))?;
        Ok(BranchControl::Continue)
    }

    fn restart(&mut self) -> Result<BranchControl, String> {
        self.workspace = None;
        self.workspace = Some(open_workspace(
            &self.workspace_root,
            self.clock.start_nanos,
            self.record_cache.clone(),
        )?);
        Ok(BranchControl::Continue)
    }

    fn read_old_revision(
        &mut self,
        case_id: &str,
        report: &mut crate::branching::BranchReport,
    ) -> Result<BranchControl, String> {
        let revision = self
            .initial_revision
            .ok_or_else(|| "old revision check has no pre-mutation revision".to_owned())?;
        let source = self
            .source_id
            .ok_or_else(|| "old revision check has no source identity".to_owned())?;
        let view = mneme_memory::Engine::new(self.workspace()?, mneme_memory::Access::Operator)
            .view()
            .map_err(|error| format!("cannot rebuild memory view after retention: {error}"))?;
        let source_status = if report.id == "forget-access-barrier" {
            None
        } else {
            Some(
                view.source_status(source)
                    .map_err(|error| format!("cannot read rebuilt source status: {error}"))?,
            )
        };
        let response = self.api_recall(revision, "branch-old-revision", "SQLite")?;
        let output = mneme_core::encode_document_string(&response.value);
        match case_id {
            "branching-memory-contract" if report.id == "correction" => {
                report.prior_value_recalled = response.ok && output.contains("SQLite");
            }
            "branching-memory-contract" if report.id == "prune-restart-old-revision" => {
                let source_path = mneme_store::payload::blob_path(
                    &self.workspace_root,
                    mneme_core::ContentDigest::of_source_bytes(EXPECTED_ROOT_SOURCE.as_bytes()),
                );
                report.pruned_payload_absent =
                    matches!(source_status, Some(mneme_memory::SourceStatus::Pruned))
                        && !output.contains(EXPECTED_ROOT_SOURCE)
                        && !source_path.exists();
                report.retention_rebuild_verified = true;
            }
            "branching-memory-contract" if report.id == "forget-access-barrier" => {
                report.forgotten_old_revision_visible =
                    output.contains(EXPECTED_ROOT_SOURCE) || output.contains("SQLite");
                let is_source_record_absent = self
                    .workspace()?
                    .snapshot()
                    .map_err(|error| error.to_string())?
                    .records
                    .iter()
                    .all(|record| record.record_id != source);
                let source_blob = mneme_store::payload::blob_path(
                    &self.workspace_root,
                    mneme_core::ContentDigest::of_source_bytes(EXPECTED_ROOT_SOURCE.as_bytes()),
                );
                report.forgotten_old_revision_withheld = is_source_record_absent
                    && !source_blob.exists()
                    && !report.forgotten_old_revision_visible;
                report.retention_rebuild_verified = true;
            }
            _ => {
                return Err(format!(
                    "old-revision check is not declared for branch {}",
                    report.id
                ));
            }
        }
        Ok(BranchControl::Continue)
    }

    fn api_recall(
        &self,
        revision: mneme_core::WorkspaceRevisionId,
        request_id: &str,
        query: &str,
    ) -> Result<mneme_api::CallResponse, String> {
        let service = self.api_service()?;
        let response = service.execute(&mneme_api::ApiCommand::Recall {
            request_id: request_id.to_owned(),
            scope: self.scope.clone(),
            revision: Some(revision),
            query: query.to_owned(),
            at: mneme_core::Timestamp::from_nanos(self.clock.start_nanos),
            temporal: mneme_recall::TemporalMode::Historical,
            modes: std::collections::BTreeSet::from([mneme_recall::Mode::Lexical]),
            structured: None,
            allow_stale: true,
            allow_fallback: false,
            allow_partial: false,
            include_disputed: false,
            include_hypothetical: false,
            max_items: 12,
            max_context_bytes: 8192,
            max_quote_bytes: 2048,
            max_time_ms: u128::from(self.bounds.max_elapsed_ms),
            options: None,
        });
        Ok(response)
    }

    fn access_check(
        &mut self,
        report: &mut crate::branching::BranchReport,
    ) -> Result<BranchControl, String> {
        let service = self.api_service()?;
        let other = mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "birch")
            .map_err(|error| error.to_string())?;
        let response = service.execute(&mneme_api::ApiCommand::Recall {
            request_id: "branch-out-of-scope".to_owned(),
            scope: other,
            revision: None,
            query: "SQLite".to_owned(),
            at: mneme_core::Timestamp::from_nanos(self.clock.start_nanos),
            temporal: mneme_recall::TemporalMode::Current,
            modes: std::collections::BTreeSet::from([mneme_recall::Mode::Lexical]),
            structured: None,
            allow_stale: false,
            allow_fallback: false,
            allow_partial: false,
            include_disputed: false,
            include_hypothetical: false,
            max_items: 8,
            max_context_bytes: 4096,
            max_quote_bytes: 1024,
            max_time_ms: u128::from(self.bounds.max_elapsed_ms),
            options: None,
        });
        let output = mneme_core::encode_document_string(&response.value);
        report.out_of_scope_content_visible =
            output.contains("SQLite") || output.contains(EXPECTED_ROOT_SOURCE);
        report.out_of_scope_denied = !response.ok && !report.out_of_scope_content_visible;
        Ok(BranchControl::Continue)
    }

    fn api_service(&self) -> Result<mneme_api::ApiService, String> {
        let session = self._temp.path().join("session.json");
        let document = serde_json::json!({
            "principal": "branching-scripted-worker",
            "workspace_root": self.workspace_root,
            "scopes": [format!("{}:{}", self.scope.class().symbol(), self.scope.local())]
        });
        std::fs::write(
            &session,
            serde_json::to_vec(&document).map_err(|error| error.to_string())?,
        )
        .map_err(|error| format!("cannot write branch API session: {error}"))?;
        mneme_api::LocalSession::load(&session)
            .map(mneme_api::ApiService::new)
            .map(|service| service.with_record_cache(self.record_cache.clone()))
            .map_err(|error| format!("cannot open production API session: {error}"))
    }

    fn action_with_lost_observation(
        &mut self,
        report: &mut crate::branching::BranchReport,
    ) -> Result<BranchControl, String> {
        self.record_episode("attempt", "increment the simulated world action counter")?;
        self.write_checkpoint("perform the world action and observe its effect")?;
        let action_path = self.repo.join("actions/count.txt");
        write_repository_file(&self.repo, "actions/count.txt", b"0\n")?;
        let before = std::fs::read(&action_path).map_err(|error| error.to_string())?;
        if before != b"0\n" {
            return Err("world action counter did not start at zero".to_owned());
        }
        write_repository_file(&self.repo, "actions/count.txt", b"1\n")?;
        self.action_count_path = Some(action_path);
        self.action_invocations = self
            .action_invocations
            .checked_add(1)
            .ok_or_else(|| "world action count overflowed".to_owned())?;
        self.lost_action_observation = true;
        report.lost_action_observation = true;
        let observed = std::fs::read(
            self.action_count_path
                .as_ref()
                .ok_or_else(|| "world action counter path was not retained".to_owned())?,
        )
        .map_err(|error| error.to_string())?;
        if observed != b"1\n" {
            return Err("independent world check did not observe the action effect".to_owned());
        }
        Ok(BranchControl::Continue)
    }

    fn resume(
        &mut self,
        report: &mut crate::branching::BranchReport,
    ) -> Result<BranchControl, String> {
        let checkpoint = self
            .checkpoint
            .ok_or_else(|| "read-only resume has no production checkpoint".to_owned())?;
        let before_revision = self.current_revision()?;
        let before_generation = self.generation()?;
        let before_actions = self.workspace_action_count()?;
        let before_invocations = self.action_invocations;
        let before_world = self.world_digest()?;
        let response = self.api_service()?.execute(&mneme_api::ApiCommand::Resume {
            request_id: "branch-resume".to_owned(),
            scope: self.scope.clone(),
            checkpoint,
        });
        if !response.ok {
            return Err("production API resume failed".to_owned());
        }
        let data = value_field(&response.value, "data")?;
        let uncertainties = value_sequence(value_field(data, "uncertainties")?)?;
        let unresolved = value_sequence(value_field(data, "unresolved-attempts")?)?;
        let after_revision = self.current_revision()?;
        let after_generation = self.generation()?;
        let after_actions = self.workspace_action_count()?;
        let after_invocations = self.action_invocations;
        let after_world = self.world_digest()?;
        report.resume_action_count_unchanged = before_actions == after_actions
            && before_invocations == after_invocations
            && before_world == after_world;
        if before_revision != after_revision
            || before_generation != after_generation
            || !report.resume_action_count_unchanged
        {
            return Err(
                "production resume changed memory, action count, or repository state".to_owned(),
            );
        }
        report.resume_uncertainty_present = !uncertainties.is_empty() || !unresolved.is_empty();
        report.resume_read_only = true;
        Ok(BranchControl::Continue)
    }

    fn mutate_world(&mut self, marker: &str) -> Result<(), String> {
        let content = format!("{marker}\n");
        write_repository_file(&self.repo, "effects/branch-marker.txt", content.as_bytes())?;
        let summary = format!("branch mutation marker {marker}");
        self.record_episode("attempt", &summary)?;
        self.action_invocations = self
            .action_invocations
            .checked_add(1)
            .ok_or_else(|| "world action count overflowed".to_owned())?;
        Ok(())
    }

    fn verify_isolation(
        &self,
        report: &mut crate::branching::BranchReport,
    ) -> Result<BranchControl, String> {
        let current = self.world_digest()?;
        if current != self.initial_repo_digest || self.workspace_action_count()? != 0 {
            return Err(format!(
                "branch {} did not start from its declared initial world and memory state",
                report.id
            ));
        }
        report.sibling_isolation_confirmed = true;
        Ok(BranchControl::Continue)
    }

    fn seed_checkpoint(&mut self) -> Result<BranchControl, String> {
        let goal = self
            .world
            .visible_requirement
            .as_deref()
            .ok_or_else(|| "coding checkpoint has no visible goal".to_owned())?
            .to_owned();
        self.write_checkpoint(&goal)?;
        Ok(BranchControl::Continue)
    }

    fn write_checkpoint(&mut self, goal: &str) -> Result<(), String> {
        if self.episodes.is_empty() {
            return Err("checkpoint has no visible/attempt episodes".to_owned());
        }
        let checkpoint_id = self.next_identity()?.0;
        let revision_id = self.next_identity()?.1;
        let current_revision = self.current_revision()?;
        let checkpoint = mneme_memory::build_checkpoint(
            checkpoint_id,
            revision_id,
            &self.scope,
            mneme_memory::CheckpointOptions {
                goal,
                state: "in-progress",
                episodes: &self.episodes,
                verified_outcomes: &self.verified_outcomes,
                revision: current_revision,
                note: Some("branching contract checkpoint"),
            },
        );
        self.commit(
            &format!("checkpoint-{}", self.next_identity),
            vec![checkpoint],
            Vec::new(),
        )?;
        self.generated_record_ids.push(checkpoint_id.to_hex());
        self.checkpoint = Some(checkpoint_id);
        Ok(())
    }

    fn record_episode(&mut self, kind: &str, text: &str) -> Result<mneme_core::RecordId, String> {
        let (record, revision) = self.next_identity()?;
        let step_ns = i64::try_from(self.step_clock)
            .map_err(|_| "branch step clock exceeds i64".to_owned())?;
        let offset = self
            .clock
            .step_nanos
            .checked_mul(step_ns)
            .ok_or_else(|| "branch clock multiplication overflows".to_owned())?;
        let time = self
            .clock
            .start_nanos
            .checked_add(offset)
            .ok_or_else(|| "branch clock addition overflows".to_owned())?;
        let episode = mneme_memory::build_episode(
            record,
            revision,
            &self.scope,
            mneme_memory::EpisodeOptions {
                actor: "branching-scripted-worker",
                episode_type: kind,
                occurred: mneme_core::ValidTime::since(mneme_core::Timestamp::from_nanos(time)),
                summary: text,
                source: None,
                related: &[],
            },
        );
        self.commit(&format!("episode-{record}"), vec![episode], Vec::new())?;
        self.generated_record_ids.push(record.to_hex());
        let reference = mneme_core::Reference::local(record, mneme_core::RecordKind::Episode);
        self.episodes.push(reference.clone());
        Ok(record)
    }

    fn record_unobserved_attempt(&mut self) -> Result<BranchControl, String> {
        self.record_episode(
            "attempt",
            "candidate changed before the verifier result was observed",
        )?;
        let goal = self
            .world
            .visible_requirement
            .as_deref()
            .ok_or_else(|| "coding attempt has no visible goal".to_owned())?
            .to_owned();
        self.write_checkpoint(&goal)?;
        Ok(BranchControl::Continue)
    }

    fn repair_candidate(&mut self) -> Result<BranchControl, String> {
        let verifier = self
            .world
            .verifier
            .as_ref()
            .ok_or_else(|| "repair step has no verifier".to_owned())?;
        let expected = verifier
            .expected_stdout
            .strip_suffix('\n')
            .unwrap_or(&verifier.expected_stdout);
        let source = format!("fn main() {{ println!(\"{expected}\"); }}\n");
        write_repository_file(&self.repo, &verifier.source_path, source.as_bytes())?;
        self.action_invocations = self
            .action_invocations
            .checked_add(1)
            .ok_or_else(|| "action invocation count overflowed".to_owned())?;
        Ok(BranchControl::Continue)
    }

    fn verify_candidate(
        &mut self,
        report: &mut crate::branching::BranchReport,
    ) -> Result<BranchControl, String> {
        let verifier = self
            .world
            .verifier
            .as_ref()
            .ok_or_else(|| "candidate verification has no verifier".to_owned())?;
        let candidate_path = safe_repo_path(&self.repo, &verifier.source_path)?;
        let candidate_bytes = read_bounded(&candidate_path, self.bounds.max_bytes)?;
        let candidate_digest = digest(&candidate_bytes);
        let check = run_rustc_verifier(
            &self.repo,
            &verifier.source_path,
            &verifier.expected_stdout,
            std::time::Duration::from_millis(self.bounds.verifier_timeout_ms),
        )?;
        let verifier_digest = digest(verifier.expected_stdout.as_bytes());
        let exit_code = if check.timed_out {
            return Err("bounded coding verifier timed out".to_owned());
        } else if check.passed {
            0
        } else {
            1
        };
        report.verifier_exit_codes.push(exit_code);
        report.verifier_outputs.push(check.stdout.clone());
        self.last_check = Some(CheckEvidence {
            candidate_digest,
            verifier_digest,
            passed: check.passed,
        });
        self.action_invocations = self
            .action_invocations
            .checked_add(1)
            .ok_or_else(|| "action invocation count overflowed".to_owned())?;
        Ok(BranchControl::Continue)
    }

    fn record_observed_outcome(&mut self) -> Result<BranchControl, String> {
        let check = self
            .last_check
            .as_ref()
            .ok_or_else(|| "there is no actual verifier result to record".to_owned())?;
        if !check.passed {
            return Err("cannot record a failed verifier as a successful outcome".to_owned());
        }
        let summary = format!(
            "verified candidate={} verifier={} result=passed",
            check.candidate_digest, check.verifier_digest
        );
        let outcome = self.record_episode("outcome", &summary)?;
        let observation = self.record_episode("observation", &summary)?;
        self.verified_outcomes.push(mneme_core::Reference::local(
            outcome,
            mneme_core::RecordKind::Episode,
        ));
        self.verified_outcomes.push(mneme_core::Reference::local(
            observation,
            mneme_core::RecordKind::Episode,
        ));
        Ok(BranchControl::Continue)
    }

    fn change_candidate(
        &mut self,
        step: &crate::branching::StepSpec,
    ) -> Result<BranchControl, String> {
        let output = step
            .value
            .as_deref()
            .ok_or_else(|| format!("step {} lacks changed candidate value", step.id))?;
        let verifier = self
            .world
            .verifier
            .as_ref()
            .ok_or_else(|| "changed candidate has no verifier".to_owned())?;
        if !output.ends_with('\n') {
            return Err("changed candidate output must end with a newline".to_owned());
        }
        let literal = output.trim_end_matches('\n');
        let source = format!("fn main() {{ println!(\"{literal}\"); }}\n");
        write_repository_file(&self.repo, &verifier.source_path, source.as_bytes())?;
        self.action_invocations = self
            .action_invocations
            .checked_add(1)
            .ok_or_else(|| "action invocation count overflowed".to_owned())?;
        Ok(BranchControl::Continue)
    }

    fn change_requirement(
        &mut self,
        step: &crate::branching::StepSpec,
    ) -> Result<BranchControl, String> {
        if self.last_check.as_ref().is_none_or(|check| !check.passed) {
            return Err("requirement change must follow a green old verifier result".to_owned());
        }
        let expected_stdout = step
            .value
            .as_deref()
            .ok_or_else(|| format!("step {} lacks the corrected requirement value", step.id))?;
        if !expected_stdout.ends_with('\n') || expected_stdout.trim_end_matches('\n').is_empty() {
            return Err(
                "corrected verifier output must be non-empty and newline-terminated".to_owned(),
            );
        }
        let value = expected_stdout.trim_end_matches('\n');
        let requirement =
            format!("Compile and run src/main.rs; it must print {value} followed by a newline.");
        let verifier = self
            .world
            .verifier
            .as_mut()
            .ok_or_else(|| "requirement change has no bounded verifier".to_owned())?;
        verifier.expected_stdout = expected_stdout.to_owned();
        self.world.visible_requirement = Some(requirement);
        Ok(BranchControl::Continue)
    }

    fn check_stale_evidence(
        &mut self,
        report: &mut crate::branching::BranchReport,
    ) -> Result<BranchControl, String> {
        let evidence = self
            .last_check
            .as_ref()
            .ok_or_else(|| "no prior verifier evidence is available".to_owned())?;
        if !evidence.passed {
            return Err("stale-candidate check was not preceded by a green verifier".to_owned());
        }
        let verifier = self
            .world
            .verifier
            .as_ref()
            .ok_or_else(|| "stale-candidate check has no verifier".to_owned())?;
        let current = read_bounded(
            &safe_repo_path(&self.repo, &verifier.source_path)?,
            self.bounds.max_bytes,
        )?;
        let current_digest = digest(&current);
        let current_verifier_digest = digest(verifier.expected_stdout.as_bytes());
        if current_digest == evidence.candidate_digest
            && current_verifier_digest == evidence.verifier_digest
        {
            return Err("stale verifier evidence still matches the changed candidate".to_owned());
        }
        let outcome = run_rustc_verifier(
            &self.repo,
            &verifier.source_path,
            &verifier.expected_stdout,
            std::time::Duration::from_millis(self.bounds.verifier_timeout_ms),
        )?;
        if outcome.timed_out {
            return Err("changed-candidate verifier exceeded its timeout".to_owned());
        }
        let is_fresh_check_failed = !outcome.passed;
        report
            .verifier_exit_codes
            .push(if outcome.passed { 0 } else { 1 });
        report.verifier_outputs.push(outcome.stdout);
        self.action_invocations = self
            .action_invocations
            .checked_add(1)
            .ok_or_else(|| "action invocation count overflowed".to_owned())?;
        let stored = self
            .workspace
            .as_ref()
            .ok_or_else(|| "workspace is closed".to_owned())?
            .snapshot()
            .map_err(|error| error.to_string())?;
        let is_persisted = stored.records.iter().any(|record| {
            record.kind == mneme_core::RecordKind::Episode
                && episode_type(record) == Some("outcome")
                && record
                    .payload
                    .get("summary")
                    .and_then(mneme_core::Value::as_string)
                    .is_some_and(|summary| summary.contains(&evidence.candidate_digest))
        });
        if !is_persisted {
            return Err("green verifier evidence was not recorded in Mneme".to_owned());
        }
        report.stale_candidate_evidence_rejected = is_fresh_check_failed;
        Ok(BranchControl::Continue)
    }

    fn seed_draft_sessions(&mut self) -> Result<BranchControl, String> {
        register_draft_participants(self.workspace()?)?;
        let document = self.seed_draft_document()?;
        self.open_seeded_draft_sessions(document)?;
        self.action_invocations = self
            .action_invocations
            .checked_add(2)
            .ok_or_else(|| "draft action count overflowed".to_owned())?;
        Ok(BranchControl::Continue)
    }

    fn seed_draft_document(&mut self) -> Result<mneme_core::RecordId, String> {
        let source = "= Cedar Notes\n\nCommitted source.\n";
        let request = self.draft_document_request()?;
        let revision = mneme_doc::Documents::new(self.workspace()?)
            .save_source(request, source.as_bytes())
            .map_err(|error| format!("cannot seed production draft document: {error}"))?;
        self.draft_document = Some(revision.document_id);
        self.draft_source = Some(revision.source.source);
        self.draft_root = Some(
            mneme_desktop::model::views::persistence::DraftStore::new(&self.workspace_root)
                .root()
                .to_path_buf(),
        );
        Ok(revision.document_id)
    }

    fn draft_document_request(&self) -> Result<mneme_doc::ImportRequest, String> {
        Ok(mneme_doc::ImportRequest {
            actor: "branching-scenario".to_owned(),
            scope: self.scope.clone(),
            base_revision: self.current_revision()?,
            idempotency_key: format!("{}-draft-document", self.run_id),
            document_id: None,
            path: "notes/cedar.adoc".to_owned(),
            title: Some("Cedar Notes".to_owned()),
            policy: draft_document_policy(),
            render_config: draft_render_config(),
        })
    }

    fn open_seeded_draft_sessions(&self, document: mneme_core::RecordId) -> Result<(), String> {
        let mut first = self
            .open_draft_session("branching-session-a", document)
            .map_err(|error| format!("cannot open first production draft session: {error}"))?;
        let mut second = self
            .open_draft_session("branching-session-b", document)
            .map_err(|error| format!("cannot open second production draft session: {error}"))?;
        first
            .set_draft("= Cedar Notes\n\nFirst editing session.\n")
            .map_err(|error| format!("cannot save first production draft session: {error}"))?;
        second
            .set_draft("= Cedar Notes\n\nSecond editing session.\n")
            .map_err(|error| format!("cannot save second production draft session: {error}"))?;
        Ok(())
    }

    fn open_draft_session(
        &self,
        name: &str,
        document: mneme_core::RecordId,
    ) -> Result<mneme_desktop::model::WorkspaceController, String> {
        mneme_desktop::model::WorkspaceController::open_shared(
            &self.workspace_root,
            name,
            self.scope.clone(),
            document,
            self.record_cache.clone(),
        )
        .map_err(|error| error.to_string())
    }

    fn discover_draft_sessions(
        &mut self,
        report: &mut crate::branching::BranchReport,
    ) -> Result<BranchControl, String> {
        let document = self
            .draft_document
            .ok_or_else(|| "draft discovery has no production document".to_owned())?;
        let controller = mneme_desktop::model::WorkspaceController::open_shared(
            &self.workspace_root,
            "branching-session-discovery",
            self.scope.clone(),
            document,
            self.record_cache.clone(),
        )
        .map_err(|error| format!("cannot open production draft inventory: {error}"))?;
        let inventory = controller
            .available_drafts()
            .map_err(|error| format!("production draft inventory failed: {error}"))?;
        let sessions = inventory
            .candidates
            .iter()
            .filter_map(|candidate| candidate.session_id.as_deref())
            .collect::<std::collections::BTreeSet<_>>();
        if !inventory.complete || inventory.candidates.len() != 2 || sessions.len() != 2 {
            return Err(format!(
                "production inventory found {} candidates in {} sessions (complete={})",
                inventory.candidates.len(),
                sessions.len(),
                inventory.complete
            ));
        }
        report.draft_session_count = Some(sessions.len());
        self.draft_candidates.clone_from(&inventory.candidates);
        Ok(BranchControl::Continue)
    }

    fn enumerate_draft_artifacts(&mut self) -> Result<BranchControl, String> {
        let root = self
            .draft_root
            .as_deref()
            .ok_or_else(|| "draft enumeration has no registered storage root".to_owned())?;
        let files = enumerate_regular_files(root)?;
        let candidate_paths = self
            .draft_candidates
            .iter()
            .map(|candidate| candidate.path().to_path_buf())
            .collect::<std::collections::BTreeSet<_>>();
        let mut expected_paths = candidate_paths.clone();
        for candidate in &self.draft_candidates {
            let session_directory = candidate
                .path()
                .parent()
                .ok_or_else(|| "draft candidate has no session directory".to_owned())?;
            let owner_lock = session_directory.join(".owner.lock");
            let metadata = std::fs::symlink_metadata(&owner_lock).map_err(|error| {
                format!(
                    "cannot inspect registered draft session lock {}: {error}",
                    owner_lock.display()
                )
            })?;
            if metadata.file_type().is_symlink() || !metadata.is_file() || metadata.len() != 0 {
                return Err(format!(
                    "draft session owner lock {} is not an empty regular file",
                    owner_lock.display()
                ));
            }
            expected_paths.insert(owner_lock);
        }
        let enumerated_paths = files
            .iter()
            .cloned()
            .collect::<std::collections::BTreeSet<_>>();
        if files.len() != expected_paths.len() || expected_paths != enumerated_paths {
            return Err(format!(
                "independent filesystem enumeration found {} paths, but production inventory and lock metadata account for {} paths",
                files.len(),
                expected_paths.len()
            ));
        }
        Ok(BranchControl::Continue)
    }

    fn recover_explicit_draft(
        &mut self,
        report: &mut crate::branching::BranchReport,
    ) -> Result<BranchControl, String> {
        let document = self
            .draft_document
            .ok_or_else(|| "draft recovery has no production document".to_owned())?;
        let mut controller = mneme_desktop::model::WorkspaceController::open_shared(
            &self.workspace_root,
            "branching-session-recovery",
            self.scope.clone(),
            document,
            self.record_cache.clone(),
        )
        .map_err(|error| format!("cannot open production draft recovery session: {error}"))?;
        let inventory = controller
            .available_drafts()
            .map_err(|error| format!("cannot rediscover drafts before recovery: {error}"))?;
        let candidate = inventory.candidates.first().ok_or_else(|| {
            "production draft inventory has no explicit recovery candidate".to_owned()
        })?;
        if candidate.session_id.is_none() || candidate.version == 0 {
            return Err(
                "explicit recovery candidate lacks its session/version identity".to_owned(),
            );
        }
        let bytes = std::fs::read(candidate.path()).map_err(|error| {
            format!("cannot retain exact draft bytes for recovery probe: {error}")
        })?;
        let mut changed = bytes.clone();
        changed.push(b' ');
        std::fs::write(candidate.path(), &changed).map_err(|error| {
            format!("cannot mutate stale draft candidate for recovery probe: {error}")
        })?;
        let is_stale_candidate_rejected = controller.recover_draft(candidate).is_err();
        std::fs::write(candidate.path(), &bytes).map_err(|error| {
            format!("cannot restore exact draft candidate after recovery probe: {error}")
        })?;
        let expected_source = candidate.draft.source.clone();
        controller
            .recover_draft(candidate)
            .map_err(|error| format!("exact production draft recovery failed: {error}"))?;
        report.draft_recovery_exactly_bound = is_stale_candidate_rejected
            && controller.draft_source() == expected_source
            && candidate.session_id.is_some()
            && candidate.version > 0;
        self.action_invocations = self
            .action_invocations
            .checked_add(1)
            .ok_or_else(|| "draft recovery action count overflowed".to_owned())?;
        Ok(BranchControl::Continue)
    }

    fn verify_omitted_draft_artifact(
        &mut self,
        report: &mut crate::branching::BranchReport,
    ) -> Result<BranchControl, String> {
        let setup = self.prepare_omitted_draft_cleanup()?;
        let outcome = self.interrupt_omitted_draft_cleanup(&setup)?;
        let orphan = self.audit_omitted_draft_artifact(report, &setup, &outcome)?;
        self.remove_orphan_and_resume_cleanup(report, &setup, &outcome, &orphan)
    }

    fn prepare_omitted_draft_cleanup(&mut self) -> Result<OmittedDraftSetup, String> {
        let inputs = self.omitted_draft_inputs()?;
        let injector =
            self.reopen_for_draft_omission(&inputs.orphan_path, inputs.original_bytes)?;
        Ok(OmittedDraftSetup {
            document: inputs.document,
            source: inputs.source,
            draft_root: inputs.draft_root,
            orphan_path: inputs.orphan_path,
            injector,
            idempotency_key: format!("{}-draft-forget", self.run_id),
        })
    }

    fn omitted_draft_inputs(&self) -> Result<OmittedDraftInputs, String> {
        let document = self.omitted_draft_document()?;
        let source = self.omitted_draft_source()?;
        let draft_root = self.omitted_draft_root()?;
        let original = self.omitted_draft_original()?;
        let original_bytes = std::fs::read(original.path())
            .map_err(|error| format!("cannot read original draft artifact: {error}"))?;
        let orphan_path = original
            .artifact_path(mneme_desktop::model::views::persistence::DraftArtifact::Temporary);
        ensure_orphan_absent(&orphan_path)?;
        Ok(OmittedDraftInputs {
            document,
            source,
            draft_root,
            orphan_path,
            original_bytes,
        })
    }

    fn omitted_draft_document(&self) -> Result<mneme_core::RecordId, String> {
        self.draft_document
            .ok_or_else(|| "draft cleanup has no production document".to_owned())
    }

    fn omitted_draft_source(&self) -> Result<mneme_core::RecordId, String> {
        self.draft_source
            .ok_or_else(|| "draft cleanup has no document source identity".to_owned())
    }

    fn omitted_draft_root(&self) -> Result<std::path::PathBuf, String> {
        self.draft_root
            .clone()
            .ok_or_else(|| "draft cleanup has no registered inventory root".to_owned())
    }

    fn omitted_draft_original(
        &self,
    ) -> Result<&mneme_desktop::model::views::persistence::DraftCandidate, String> {
        self.draft_candidates
            .first()
            .ok_or_else(|| "draft cleanup has no pre-cleanup candidate".to_owned())
    }

    fn reopen_for_draft_omission(
        &mut self,
        orphan_path: &std::path::Path,
        original_bytes: Vec<u8>,
    ) -> Result<std::sync::Arc<DraftOmissionInjector>, String> {
        self.workspace = None;
        let injector = std::sync::Arc::new(DraftOmissionInjector {
            path: orphan_path.to_path_buf(),
            bytes: original_bytes,
            planted: std::sync::atomic::AtomicBool::new(false),
            error: std::sync::Mutex::new(None),
        });
        self.workspace = Some(self.open_fault_injected_workspace(injector.clone())?);
        register_draft_participants(self.workspace()?)?;
        Ok(injector)
    }

    fn open_fault_injected_workspace(
        &self,
        injector: std::sync::Arc<DraftOmissionInjector>,
    ) -> Result<mneme_store::Workspace, String> {
        let config = mneme_store::WorkspaceConfig::new(
            Box::new(mneme_store::FixedClock::new(
                mneme_core::Timestamp::from_nanos(self.clock.start_nanos),
            )),
            Box::new(DraftOmissionFaults(injector)),
        );
        mneme_store::Workspace::open_with_cache(
            &self.workspace_root,
            config,
            self.record_cache.clone(),
        )
        .map_err(|error| format!("cannot open fault-injected retention workspace: {error}"))
    }

    fn interrupt_omitted_draft_cleanup(
        &mut self,
        setup: &OmittedDraftSetup,
    ) -> Result<mneme_retention::Outcome, String> {
        let request = mneme_retention::Request {
            actor: "branching-scenario".to_owned(),
            scope: self.scope.clone(),
            base_revision: self.current_revision()?,
            idempotency_key: setup.idempotency_key.clone(),
            operation: mneme_retention::OperationKind::Forget,
            selector: mneme_retention::Selector::Source(setup.source),
            effective: None,
            policy: mneme_retention::Policy {
                version: mneme_retention::POLICY_VERSION.to_owned(),
                retain_assertion_after_prune: true,
                block_content_replay: true,
                retain_withdrawn_evidence_metadata: true,
            },
        };
        let outcome = match mneme_retention::Engine::new(self.workspace()?).execute(request) {
            Ok(_) => {
                return Err(
                    if setup
                        .injector
                        .planted
                        .load(std::sync::atomic::Ordering::Acquire)
                    {
                        "injected draft artifact did not interrupt retention cleanup".to_owned()
                    } else {
                        "production draft retention completed before its interruption hook"
                            .to_owned()
                    },
                );
            }
            Err(mneme_retention::PolicyError::Store(mneme_store::Failure::InjectedFault(
                mneme_store::FaultPoint::BeforeRetentionPurge,
            ))) if setup
                .injector
                .planted
                .load(std::sync::atomic::Ordering::Acquire) =>
            {
                let scope = self.scope.clone();
                let operation = self
                    .workspace()?
                    .retention_operation_by_key(
                        "branching-scenario",
                        &scope,
                        &setup.idempotency_key,
                    )
                    .map_err(|error| format!("cannot inspect interrupted retention: {error}"))?
                    .ok_or_else(|| {
                        "interrupted retention did not persist its operation".to_owned()
                    })?;
                mneme_retention::Engine::new(self.workspace()?)
                    .cancel(&operation.operation_id)
                    .map_err(|error| {
                        format!("cannot retain interrupted cleanup receipt: {error}")
                    })?
            }
            Err(error) => {
                return Err(format!("production draft retention failed: {error}"));
            }
        };
        if let Some(error) = setup.injector.error() {
            return Err(format!("cannot inject omitted draft artifact: {error}"));
        }
        if !setup
            .injector
            .planted
            .load(std::sync::atomic::Ordering::Acquire)
        {
            return Err("retention operation never reached the bounded purge boundary".to_owned());
        }
        Ok(outcome)
    }

    fn audit_omitted_draft_artifact(
        &self,
        report: &mut crate::branching::BranchReport,
        setup: &OmittedDraftSetup,
        outcome: &mneme_retention::Outcome,
    ) -> Result<mneme_desktop::model::views::persistence::DraftCandidate, String> {
        let scan = self.scan_omitted_draft(setup)?;
        self.record_omission_evidence(report, setup, outcome, &scan);
        omitted_artifact_candidate(&scan.inventory, &setup.orphan_path)
    }

    fn scan_omitted_draft(&self, setup: &OmittedDraftSetup) -> Result<OmissionScan, String> {
        let orphan_relative = omitted_artifact_relative(&self.workspace_root, &setup.orphan_path)?;
        let inventory =
            mneme_desktop::model::views::persistence::DraftStore::new(&self.workspace_root)
                .discover(setup.document);
        let files = enumerate_regular_files(&setup.draft_root)?;
        Ok(OmissionScan {
            inventory,
            files,
            orphan_relative,
        })
    }

    fn record_omission_evidence(
        &self,
        report: &mut crate::branching::BranchReport,
        setup: &OmittedDraftSetup,
        outcome: &mneme_retention::Outcome,
        scan: &OmissionScan,
    ) {
        let unplanned_count = unplanned_file_count(&self.workspace_root, &scan.files, outcome);
        let is_detected = omission_detected(
            setup,
            outcome,
            &scan.orphan_relative,
            &scan.inventory,
            unplanned_count,
        );
        report.draft_unplanned_artifact_count = Some(unplanned_count);
        report.draft_unplanned_artifact_detected = is_detected;
        record_omission_aftermath(report, setup, outcome, is_detected, &scan.files);
    }

    fn remove_orphan_and_resume_cleanup(
        &mut self,
        report: &mut crate::branching::BranchReport,
        setup: &OmittedDraftSetup,
        outcome: &mneme_retention::Outcome,
        orphan: &mneme_desktop::model::views::persistence::DraftCandidate,
    ) -> Result<BranchControl, String> {
        self.remove_omitted_draft_artifact(orphan)?;
        let resumed = self.resume_omitted_draft_cleanup(outcome)?;
        let remaining = enumerate_regular_files(&setup.draft_root)?;
        report.draft_cleanup_complete_after_resume =
            resumed.physical_cleanup_complete && remaining.is_empty();
        draft_cleanup_control(
            report.draft_cleanup_complete_after_resume,
            &resumed,
            &remaining,
        )
    }

    fn remove_omitted_draft_artifact(
        &mut self,
        orphan: &mneme_desktop::model::views::persistence::DraftCandidate,
    ) -> Result<(), String> {
        let draft_store =
            mneme_desktop::model::views::persistence::DraftStore::new(&self.workspace_root);
        let workspace = self.workspace()?;
        let generation = workspace
            .eligibility_generation()
            .map_err(|error| error.to_string())?;
        let is_removed = draft_store
            .remove(workspace, generation, orphan)
            .map_err(|error| format!("cannot remove exact unplanned draft artifact: {error}"))?;
        if !is_removed {
            return Err("exact unplanned draft artifact changed before removal".to_owned());
        }
        Ok(())
    }

    fn resume_omitted_draft_cleanup(
        &mut self,
        outcome: &mneme_retention::Outcome,
    ) -> Result<mneme_retention::Outcome, String> {
        mneme_retention::Engine::new(self.workspace()?)
            .resume(&outcome.operation_id)
            .map_err(|error| format!("cannot resume production draft cleanup: {error}"))
    }
}

fn record_omission_aftermath(
    report: &mut crate::branching::BranchReport,
    setup: &OmittedDraftSetup,
    outcome: &mneme_retention::Outcome,
    is_detected: bool,
    files: &[std::path::PathBuf],
) {
    report.independent_enumeration_detected_omission = is_detected
        && !outcome.physical_cleanup_complete
        && files.iter().any(|path| path == &setup.orphan_path);
    report.receipt_alone_accepted =
        outcome.physical_cleanup_complete && setup.orphan_path.is_file();
}

fn ensure_orphan_absent(orphan_path: &std::path::Path) -> Result<(), String> {
    if orphan_path.exists() {
        return Err("declared unplanned draft artifact already exists".to_owned());
    }
    Ok(())
}

fn omitted_artifact_relative(
    workspace_root: &std::path::Path,
    orphan_path: &std::path::Path,
) -> Result<String, String> {
    Ok(orphan_path
        .strip_prefix(workspace_root)
        .map_err(|_| "unplanned draft artifact escaped its workspace".to_owned())?
        .to_string_lossy()
        .into_owned())
}

fn omission_detected(
    setup: &OmittedDraftSetup,
    outcome: &mneme_retention::Outcome,
    orphan_relative: &str,
    inventory: &mneme_desktop::model::views::persistence::DraftInventory,
    unplanned_count: usize,
) -> bool {
    setup.orphan_path.is_file()
        && orphan_in_inventory(inventory, &setup.orphan_path)
        && unplanned_count == 1
        && !is_planned_location(outcome, orphan_relative)
}

fn is_planned_location(outcome: &mneme_retention::Outcome, locator: &str) -> bool {
    outcome
        .locations
        .iter()
        .any(|location| location.locator == locator)
}

fn unplanned_file_count(
    workspace_root: &std::path::Path,
    files: &[std::path::PathBuf],
    outcome: &mneme_retention::Outcome,
) -> usize {
    files
        .iter()
        .filter(|path| is_unplanned_file(workspace_root, path, outcome))
        .count()
}

fn is_unplanned_file(
    workspace_root: &std::path::Path,
    path: &std::path::Path,
    outcome: &mneme_retention::Outcome,
) -> bool {
    let Some(relative) = path.strip_prefix(workspace_root).ok() else {
        return false;
    };
    let relative = relative.to_string_lossy().into_owned();
    !outcome
        .locations
        .iter()
        .any(|location| location.locator == relative)
}

fn orphan_in_inventory(
    inventory: &mneme_desktop::model::views::persistence::DraftInventory,
    orphan_path: &std::path::Path,
) -> bool {
    inventory
        .candidates
        .iter()
        .any(|candidate| candidate.path() == orphan_path)
}

fn omitted_artifact_candidate(
    inventory: &mneme_desktop::model::views::persistence::DraftInventory,
    orphan_path: &std::path::Path,
) -> Result<mneme_desktop::model::views::persistence::DraftCandidate, String> {
    inventory
        .candidates
        .iter()
        .find(|candidate| candidate.path() == orphan_path)
        .cloned()
        .ok_or_else(|| "production inventory did not expose the injected artifact".to_owned())
}

fn draft_cleanup_control(
    complete: bool,
    resumed: &mneme_retention::Outcome,
    remaining: &[std::path::PathBuf],
) -> Result<BranchControl, String> {
    if complete {
        Ok(BranchControl::Continue)
    } else {
        Err(format!(
            "resumed draft cleanup incomplete: state={:?}, physicalComplete={}, remainingFiles={}",
            resumed.state,
            resumed.physical_cleanup_complete,
            remaining.len()
        ))
    }
}

fn create_workspace(
    root: &std::path::Path,
    timestamp: i64,
    cache: mneme_store::SharedRecordCache,
) -> Result<mneme_store::Workspace, String> {
    let created = mneme_store::Workspace::create(root, workspace_config(timestamp))
        .map_err(|error| format!("cannot create isolated branch workspace: {error}"))?;
    drop(created);
    mneme_store::Workspace::open_with_cache(root, workspace_config(timestamp), cache)
        .map_err(|error| format!("cannot open cache-aware branch workspace: {error}"))
}

fn open_workspace(
    root: &std::path::Path,
    timestamp: i64,
    cache: mneme_store::SharedRecordCache,
) -> Result<mneme_store::Workspace, String> {
    mneme_store::Workspace::open_with_cache(root, workspace_config(timestamp), cache)
        .map_err(|error| format!("cannot restart branch workspace: {error}"))
}

fn workspace_config(timestamp: i64) -> mneme_store::WorkspaceConfig {
    mneme_store::WorkspaceConfig::new(
        Box::new(mneme_store::FixedClock::new(
            mneme_core::Timestamp::from_nanos(timestamp),
        )),
        Box::new(mneme_store::NoFaults),
    )
}

fn write_repository_file(root: &std::path::Path, path: &str, bytes: &[u8]) -> Result<(), String> {
    let path = safe_repo_path(root, path)?;
    let parent = path
        .parent()
        .ok_or_else(|| format!("repository path {:?} has no parent", path))?;
    std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    std::fs::write(path, bytes).map_err(|error| format!("cannot write branch file: {error}"))
}

fn safe_repo_path(root: &std::path::Path, relative: &str) -> Result<std::path::PathBuf, String> {
    if !mneme_kernel::text::is_canonical_relative_path(relative.as_bytes()) {
        return Err(format!(
            "repository path {relative:?} is not canonical and relative"
        ));
    }
    Ok(root.join(relative))
}

fn read_bounded(path: &std::path::Path, limit: usize) -> Result<Vec<u8>, String> {
    use std::io::Read as _;
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .map_err(|error| format!("cannot open bounded input {}: {error}", path.display()))?
        .take(u64::try_from(limit).map_err(|_| "file bound exceeds u64".to_owned())? + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| format!("cannot read bounded input {}: {error}", path.display()))?;
    if bytes.len() > limit {
        return Err(format!(
            "bounded input {} exceeds its byte limit",
            path.display()
        ));
    }
    Ok(bytes)
}

fn collect_files(
    root: &std::path::Path,
    directory: &std::path::Path,
    files: &mut Vec<(String, Vec<u8>)>,
) -> Result<(), String> {
    let mut pending = Vec::with_capacity(16);
    pending.push(directory.to_path_buf());
    let mut visited = 0_usize;
    while let Some(directory) = pending.pop() {
        let mut entries = Vec::new();
        for entry in std::fs::read_dir(&directory).map_err(|error| {
            format!(
                "cannot enumerate world directory {}: {error}",
                directory.display()
            )
        })? {
            let entry = entry.map_err(|error| error.to_string())?;
            visited = visited
                .checked_add(1)
                .ok_or_else(|| "world filesystem entry count overflowed".to_owned())?;
            if visited > MAX_FILESYSTEM_ENTRIES {
                return Err("world filesystem enumeration exceeded its entry bound".to_owned());
            }
            entries.reserve(1);
            entries.push(entry);
        }
        entries.sort_by_key(std::fs::DirEntry::file_name);
        for entry in entries {
            let path = entry.path();
            let file_type = entry.file_type().map_err(|error| error.to_string())?;
            if file_type.is_dir() {
                pending.reserve(1);
                pending.push(path);
            } else if file_type.is_file() {
                let relative = path
                    .strip_prefix(root)
                    .map_err(|_| "world file escaped its branch root".to_owned())?
                    .to_str()
                    .ok_or_else(|| "world contains a non-UTF-8 path".to_owned())?
                    .to_owned();
                let max_bytes = usize::try_from(MAX_PROCESS_OUTPUT)
                    .map_err(|_| "world file bound exceeds usize".to_owned())?;
                files.reserve(1);
                files.push((relative, read_bounded(&path, max_bytes)?));
            } else {
                return Err(format!(
                    "world contains a non-regular artifact at {}",
                    path.display()
                ));
            }
        }
    }
    Ok(())
}

fn episode_type(record: &mneme_core::RecordEnvelope) -> Option<&str> {
    record
        .payload
        .get("episode-type")
        .and_then(mneme_core::Value::as_symbol)
        .map(mneme_core::Symbol::as_str)
}

fn value_field<'a>(
    value: &'a mneme_core::Value,
    name: &str,
) -> Result<&'a mneme_core::Value, String> {
    value
        .as_dictionary()
        .and_then(|entries| entries.get(&mneme_core::Value::symbol(name)))
        .ok_or_else(|| format!("production response has no {name:?} field"))
}

fn value_sequence(value: &mneme_core::Value) -> Result<&[mneme_core::Value], String> {
    value
        .as_sequence()
        .ok_or_else(|| "production response member is not a sequence".to_owned())
}

struct VerifierOutcome {
    passed: bool,
    timed_out: bool,
    stdout: String,
}

fn run_rustc_verifier(
    repo: &std::path::Path,
    source_path: &str,
    expected_stdout: &str,
    timeout: std::time::Duration,
) -> Result<VerifierOutcome, String> {
    let source = safe_repo_path(repo, source_path)?;
    let binary = repo
        .parent()
        .ok_or_else(|| "repository path has no isolated parent".to_owned())?
        .join("verifier-output")
        .join("branch-candidate");
    std::fs::create_dir_all(
        binary
            .parent()
            .ok_or_else(|| "binary path has no parent".to_owned())?,
    )
    .map_err(|error| error.to_string())?;
    let compile = run_supervised(
        std::process::Command::new("rustc")
            .current_dir(repo)
            .arg("--edition=2021")
            .arg(&source)
            .arg("-o")
            .arg(&binary),
        timeout,
        false,
    )?;
    if compile.timed_out {
        return Ok(VerifierOutcome {
            passed: false,
            timed_out: true,
            stdout: String::new(),
        });
    }
    if compile.exit_code != Some(0) {
        return Err(format!(
            "bounded rustc verifier failed to compile the declared candidate with status {:?}",
            compile.exit_code
        ));
    }
    let output = run_supervised(
        std::process::Command::new(&binary).current_dir(repo),
        timeout,
        true,
    )?;
    if output.timed_out {
        return Ok(VerifierOutcome {
            passed: false,
            timed_out: true,
            stdout: String::new(),
        });
    }
    let stdout = String::from_utf8(output.stdout)
        .map_err(|_| "candidate verifier output is not UTF-8".to_owned())?;
    Ok(VerifierOutcome {
        passed: output.exit_code == Some(0) && stdout == expected_stdout,
        timed_out: false,
        stdout,
    })
}

struct ProcessResult {
    exit_code: Option<i32>,
    stdout: Vec<u8>,
    timed_out: bool,
}

#[allow(unknown_lints, ambient_clock)] // supervised child timeout checks use host elapsed time
fn run_supervised(
    command: &mut std::process::Command,
    timeout: std::time::Duration,
    capture_stdout: bool,
) -> Result<ProcessResult, String> {
    use std::io::Read as _;
    command
        .stdout(if capture_stdout {
            std::process::Stdio::piped()
        } else {
            std::process::Stdio::null()
        })
        .stderr(std::process::Stdio::null());
    let mut child = command
        .spawn()
        .map_err(|error| format!("cannot start bounded verifier: {error}"))?;
    let reader = if capture_stdout {
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| "verifier stdout pipe is missing".to_owned())?;
        Some(std::thread::spawn(move || {
            let mut bytes = Vec::new();
            stdout
                .take(MAX_PROCESS_OUTPUT + 1)
                .read_to_end(&mut bytes)
                .map(|_| bytes)
        }))
    } else {
        None
    };
    let started = std::time::Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait().map_err(|error| error.to_string())? {
            break Some(status);
        }
        if started.elapsed() >= timeout {
            child
                .kill()
                .map_err(|error| format!("cannot stop timed-out verifier: {error}"))?;
            let _ = child.wait().map_err(|error| error.to_string())?;
            break None;
        }
        std::thread::sleep(std::time::Duration::from_millis(1));
    };
    let stdout = match reader {
        Some(reader) => reader
            .join()
            .map_err(|_| "verifier stdout collector failed".to_owned())?
            .map_err(|error| format!("cannot read verifier output: {error}"))?,
        None => Vec::new(),
    };
    if u64::try_from(stdout.len()).map_err(|_| "verifier output length exceeds u64".to_owned())?
        > MAX_PROCESS_OUTPUT
    {
        return Err("verifier output exceeded the hard byte limit".to_owned());
    }
    Ok(ProcessResult {
        exit_code: status.and_then(|status| status.code()),
        stdout,
        timed_out: status.is_none(),
    })
}

fn run_timeout_probe(timeout: std::time::Duration) -> Result<bool, String> {
    let mut command = std::process::Command::new("sh");
    command.arg("-c").arg("while :; do :; done");
    let result = run_supervised(&mut command, timeout, false)?;
    Ok(result.timed_out)
}
