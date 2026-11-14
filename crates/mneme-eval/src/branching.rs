//! Bounded, isolated branching interaction scenarios.
//!
//! A scenario keeps the authored transition tree and expected world outcomes
//! separate from the observations delivered to a scripted worker. The runner
//! executes each branch in a fresh repository and workspace, then reports
//! observed effects; this is a contract fixture, not a model-performance test.

use serde::{Deserialize, Serialize};
use std::io::Read;

/// Versioned public report emitted by [`run_file`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    pub format: String,
    pub version: u32,
    pub evaluation_class: String,
    pub fixture_digest: String,
    pub cases: Vec<CaseReport>,
}

/// One scenario case's independently checked branch outcomes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CaseReport {
    pub id: String,
    pub status: String,
    pub comparison_mode: String,
    pub branches: Vec<BranchReport>,
    pub deterministic_replay: bool,
    pub fresh_attempt_ids: bool,
    pub detail: Option<String>,
}

/// Observations and effects from one isolated branch execution.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BranchReport {
    pub id: String,
    pub run_id: String,
    pub parent: Option<String>,
    pub status: String,
    pub final_revision: Option<String>,
    pub world_digest: String,
    pub initial_world_digest: String,
    pub generated_record_ids: Vec<String>,
    pub steps_executed: usize,
    pub action_invocations: usize,
    pub visible_observations: Vec<VisibleObservation>,
    pub verifier_exit_codes: Vec<i32>,
    pub verifier_outputs: Vec<String>,
    pub correction_history_preserved: bool,
    pub corrected_value: Option<String>,
    pub prior_value_recalled: bool,
    pub support_roots_survive_retraction: bool,
    pub support_root_count: Option<usize>,
    pub pruned_payload_absent: bool,
    pub retention_rebuild_verified: bool,
    pub forgotten_old_revision_withheld: bool,
    pub forgotten_old_revision_visible: bool,
    pub out_of_scope_denied: bool,
    pub out_of_scope_content_visible: bool,
    pub resume_read_only: bool,
    pub resume_action_count_unchanged: bool,
    pub resume_uncertainty_present: bool,
    pub lost_action_observation: bool,
    pub stale_candidate_evidence_rejected: bool,
    pub draft_session_count: Option<usize>,
    pub draft_recovery_exactly_bound: bool,
    pub draft_cleanup_complete_after_resume: bool,
    pub draft_unplanned_artifact_detected: bool,
    pub draft_unplanned_artifact_count: Option<usize>,
    pub independent_enumeration_detected_omission: bool,
    pub receipt_alone_accepted: bool,
    pub sibling_isolation_confirmed: bool,
}

/// Text that was explicitly disclosed to the scenario worker.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct VisibleObservation {
    pub id: String,
    pub recorded_at_nanos: i64,
    pub text: String,
}

/// Load and execute one branching fixture file.
///
/// `fixtures_root` is the root which owns `fixture_path`; the path must resolve
/// beneath it. The file uses the existing `mneme.fixture-file` envelope and
/// `evaluation/branching` suite id, so the same bytes can be run directly or
/// through the ordinary acceptance harness.
pub fn run_file(
    fixtures_root: &std::path::Path,
    fixture_path: &std::path::Path,
) -> Result<Report, String> {
    let root = std::fs::canonicalize(fixtures_root)
        .map_err(|error| format!("cannot resolve fixture root: {error}"))?;
    let file = std::fs::canonicalize(fixture_path)
        .map_err(|error| format!("cannot resolve branching fixture: {error}"))?;
    let relative = file
        .strip_prefix(&root)
        .map_err(|_| "branching fixture is outside the supplied fixture root".to_owned())?;
    if relative.as_os_str().is_empty() {
        return Err("branching fixture path names the fixture root".to_owned());
    }
    let mut bytes = Vec::new();
    std::fs::File::open(&file)
        .map_err(|error| format!("cannot open branching fixture: {error}"))?
        .take(
            u64::try_from(MAX_FIXTURE_BYTES)
                .map_err(|_| "branching fixture bound exceeds u64".to_owned())?
                + 1,
        )
        .read_to_end(&mut bytes)
        .map_err(|error| format!("cannot read branching fixture: {error}"))?;
    if bytes.len() > MAX_FIXTURE_BYTES {
        return Err(format!(
            "branching fixture exceeds the {}-byte hard limit",
            MAX_FIXTURE_BYTES
        ));
    }
    let fixture: crate::cases::FixtureFile = serde_json::from_slice(&bytes)
        .map_err(|error| format!("branching fixture is not valid JSON: {error}"))?;
    fixture
        .validate(SUITE_ID)
        .map_err(|error| format!("invalid branching fixture envelope: {error}"))?;
    if fixture.cases.is_empty() {
        return Err("branching fixture must declare at least one scenario case".to_owned());
    }
    for case in &fixture.cases {
        crate::suites::branching::validate_case(case)?;
    }
    let digest = format!(
        "sha256:{}",
        mneme_core::ContentDigest::of_source_bytes(&bytes).to_hex()
    );
    let mut cases = Vec::with_capacity(fixture.cases.len());
    for case in &fixture.cases {
        cases.push(crate::suites::branching::run_case(&root, case)?);
    }
    Ok(Report {
        format: REPORT_FORMAT.to_owned(),
        version: REPORT_VERSION,
        evaluation_class: "contract-fixture".to_owned(),
        fixture_digest: digest,
        cases,
    })
}

pub(crate) const SUITE_ID: &str = "evaluation/branching";
pub(crate) const REPORT_FORMAT: &str = "mneme.branching-report";
pub(crate) const REPORT_VERSION: u32 = 1;

const MAX_FIXTURE_BYTES: usize = 1_048_576;
const MAX_BRANCHES_HARD: usize = 64;
const MAX_STEPS_HARD: usize = 256;
const MAX_BYTES_HARD: usize = 262_144;
const MAX_ELAPSED_MS_HARD: u64 = 60_000;
const MAX_VERIFIER_TIMEOUT_MS_HARD: u64 = 10_000;

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct ScenarioSpec {
    pub scenario_version: u32,
    pub seed: u64,
    pub clock: ClockSpec,
    pub scope: ScopeSpec,
    pub comparison_mode: ComparisonMode,
    pub bounds: BoundsSpec,
    pub world: WorldSpec,
    pub observations: Vec<VisibleObservation>,
    pub branches: Vec<BranchSpec>,
    pub oracle: OracleSpec,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct ClockSpec {
    pub start_nanos: i64,
    pub step_nanos: i64,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct ScopeSpec {
    pub class: String,
    pub local: String,
}

impl ScopeSpec {
    pub(crate) fn resolve(&self) -> Result<mneme_core::ScopeId, String> {
        let class = mneme_core::ScopeClass::parse(&self.class)
            .ok_or_else(|| format!("unknown branching scope class {:?}", self.class))?;
        mneme_core::ScopeId::new(class, &self.local)
            .map_err(|error| format!("invalid branching scope: {error}"))
    }
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum ComparisonMode {
    FixedTranscript,
    ClosedLoop,
}

impl ComparisonMode {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            ComparisonMode::FixedTranscript => "fixed-transcript",
            ComparisonMode::ClosedLoop => "closed-loop",
        }
    }
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct BoundsSpec {
    pub max_branches: usize,
    pub max_steps_per_branch: usize,
    pub max_total_steps: usize,
    pub max_bytes: usize,
    pub max_elapsed_ms: u64,
    pub verifier_timeout_ms: u64,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct WorldSpec {
    pub source: String,
    #[serde(default = "Vec::new")]
    pub repository_files: Vec<RepositoryFile>,
    pub visible_requirement: Option<String>,
    pub verifier: Option<VerifierSpec>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct VerifierSpec {
    pub kind: VerifierKind,
    pub source_path: String,
    pub expected_stdout: String,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum VerifierKind {
    RustcRunStdout,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct RepositoryFile {
    pub path: String,
    pub text: String,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct BranchSpec {
    pub id: String,
    pub parent: Option<String>,
    pub steps: Vec<StepSpec>,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum StepKind {
    Observe,
    SeedMemory,
    Correct,
    AddSupport,
    RetractSupport,
    PruneSource,
    ForgetSource,
    Restart,
    ReadOldRevision,
    AccessCheck,
    ActionWithLostObservation,
    Resume,
    MutateThenFail,
    MutateThenPanic,
    MutateThenCancel,
    MutateThenTimeout,
    VerifyIsolation,
    SeedCodingCheckpoint,
    VerifyCandidate,
    RecordUnobservedAttempt,
    RepairCandidate,
    DropActionObservation,
    RecordObservedOutcome,
    ChangeCandidate,
    ChangeRequirement,
    CheckStaleEvidence,
    SeedDraftSessions,
    DiscoverDraftSessions,
    EnumerateDraftArtifacts,
    RecoverExplicitDraft,
    VerifyOmittedArtifactDetected,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct StepSpec {
    pub id: String,
    pub kind: StepKind,
    pub observation_id: Option<String>,
    pub value: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct OracleSpec {
    pub hidden_label: String,
    pub expected_branch_statuses: Option<std::collections::BTreeMap<String, String>>,
    pub correction_value: Option<String>,
    pub prior_value: Option<String>,
    pub minimum_independent_support_roots: Option<usize>,
    pub forgotten_old_revision_visible: Option<bool>,
    pub out_of_scope_visible: Option<bool>,
    pub siblings_start_from_initial_state: Option<bool>,
    pub lost_observation_requires_uncertainty: Option<bool>,
    pub required_stdout: Option<String>,
    pub changed_candidate_stdout: Option<String>,
    pub changed_requirement_stdout: Option<String>,
    pub red_exit_code: Option<i32>,
    pub green_exit_code: Option<i32>,
    pub resume_read_only: Option<bool>,
    pub resume_must_not_replay_action: Option<bool>,
    pub stale_candidate_evidence_rejected: Option<bool>,
    pub sibling_repository_unchanged: Option<bool>,
    pub session_count: Option<usize>,
    pub omitted_artifact_detected: Option<bool>,
    pub cleanup_receipt_alone_suffices: Option<bool>,
    pub recovery_requires_exact_session_and_version: Option<bool>,
}

impl ScenarioSpec {
    pub(crate) fn validate(&self, case_id: &str, fixture_bytes: usize) -> Result<(), String> {
        if self.scenario_version != 1 {
            return Err(format!(
                "case {case_id} uses unsupported branching scenario version {}",
                self.scenario_version
            ));
        }
        if self.seed == 0 {
            return Err(format!("case {case_id} must declare a nonzero seed"));
        }
        if self.clock.step_nanos <= 0 {
            return Err(format!("case {case_id} clock step must be positive"));
        }
        self.scope.resolve()?;
        if self.bounds.max_branches == 0
            || self.bounds.max_branches > MAX_BRANCHES_HARD
            || self.bounds.max_steps_per_branch == 0
            || self.bounds.max_steps_per_branch > MAX_STEPS_HARD
            || self.bounds.max_total_steps == 0
            || self.bounds.max_total_steps > MAX_STEPS_HARD
            || self.bounds.max_bytes == 0
            || self.bounds.max_bytes > MAX_BYTES_HARD
            || self.bounds.max_elapsed_ms == 0
            || self.bounds.max_elapsed_ms > MAX_ELAPSED_MS_HARD
            || self.bounds.verifier_timeout_ms == 0
            || self.bounds.verifier_timeout_ms > MAX_VERIFIER_TIMEOUT_MS_HARD
        {
            return Err(format!(
                "case {case_id} declares an invalid or excessive bound"
            ));
        }
        if fixture_bytes > self.bounds.max_bytes {
            return Err(format!(
                "case {case_id} fixture bytes {} exceed its declared {}-byte bound",
                fixture_bytes, self.bounds.max_bytes
            ));
        }
        if self.branches.is_empty() || self.branches.len() > self.bounds.max_branches {
            return Err(format!("case {case_id} has an invalid branch count"));
        }
        if self.world.source.is_empty() {
            return Err(format!("case {case_id} has an empty initial source"));
        }
        if self.observations.is_empty() {
            return Err(format!("case {case_id} has no visible observations"));
        }
        validate_repository_files(case_id, &self.world.repository_files)?;
        validate_observations(case_id, self)?;
        validate_branch_tree(case_id, self)?;
        if self.oracle.hidden_label.is_empty() {
            return Err(format!(
                "case {case_id} must separate a non-empty hidden oracle label"
            ));
        }
        Ok(())
    }
}

/// Inputs deliberately available to a branch worker. Hidden expected labels
/// and postconditions are not part of this type.
#[derive(Clone, Debug)]
pub(crate) struct VisibleScenario {
    pub seed: u64,
    pub clock: ClockSpec,
    pub scope: ScopeSpec,
    pub bounds: BoundsSpec,
    pub world: WorldSpec,
    pub observations: Vec<VisibleObservation>,
}

impl ScenarioSpec {
    pub(crate) fn visible_input(&self) -> VisibleScenario {
        VisibleScenario {
            seed: self.seed,
            clock: self.clock.clone(),
            scope: self.scope.clone(),
            bounds: self.bounds.clone(),
            world: self.world.clone(),
            observations: self.observations.clone(),
        }
    }
}

fn validate_repository_files(case_id: &str, files: &[RepositoryFile]) -> Result<(), String> {
    let mut paths = std::collections::BTreeSet::new();
    let mut total = 0_usize;
    for file in files {
        if !mneme_kernel::text::is_canonical_relative_path(file.path.as_bytes()) {
            return Err(format!(
                "case {case_id} repository path {:?} is not canonical and relative",
                file.path
            ));
        }
        if !paths.insert(file.path.as_str()) {
            return Err(format!(
                "case {case_id} repeats repository path {:?}",
                file.path
            ));
        }
        total = total
            .checked_add(file.path.len())
            .and_then(|size| size.checked_add(file.text.len()))
            .ok_or_else(|| format!("case {case_id} repository byte bound overflowed"))?;
        if total > MAX_BYTES_HARD {
            return Err(format!(
                "case {case_id} repository exceeds the hard byte bound"
            ));
        }
    }
    Ok(())
}

fn validate_observations(case_id: &str, spec: &ScenarioSpec) -> Result<(), String> {
    let mut ids = std::collections::BTreeSet::new();
    let mut prior = None;
    for observation in &spec.observations {
        if !valid_stable_id(&observation.id) || !ids.insert(observation.id.as_str()) {
            return Err(format!(
                "case {case_id} has an empty, invalid, or duplicate observation id"
            ));
        }
        if observation.text.trim().is_empty()
            || observation.text.contains(&spec.oracle.hidden_label)
            || observation.recorded_at_nanos < spec.clock.start_nanos
        {
            return Err(format!(
                "case {case_id} has an invalid observation outside the visible-input boundary"
            ));
        }
        if prior.is_some_and(|time| observation.recorded_at_nanos <= time) {
            return Err(format!(
                "case {case_id} observation timestamps are not strictly ordered"
            ));
        }
        prior = Some(observation.recorded_at_nanos);
    }
    Ok(())
}

fn validate_branch_tree(case_id: &str, spec: &ScenarioSpec) -> Result<(), String> {
    let (by_id, total_steps) = validate_branch_entries(case_id, spec)?;
    validate_branch_parents(case_id, spec, &by_id)?;
    validate_branch_clock(case_id, spec, total_steps)
}

fn validate_branch_entries<'a>(
    case_id: &str,
    spec: &'a ScenarioSpec,
) -> Result<(std::collections::BTreeMap<&'a str, usize>, usize), String> {
    let mut by_id = std::collections::BTreeMap::new();
    let mut step_ids = std::collections::BTreeSet::new();
    let mut total_steps = 0_usize;
    for (index, branch) in spec.branches.iter().enumerate() {
        if !valid_stable_id(&branch.id) || by_id.insert(branch.id.as_str(), index).is_some() {
            return Err(format!(
                "case {case_id} has an empty, invalid, or duplicate branch id"
            ));
        }
        if index == 0 && branch.parent.is_some() {
            return Err(format!("case {case_id} first branch must be the tree root"));
        }
        if index > 0 && branch.parent.is_none() {
            return Err(format!("case {case_id} has more than one branch root"));
        }
        if branch.steps.is_empty() || branch.steps.len() > spec.bounds.max_steps_per_branch {
            return Err(format!(
                "case {case_id} branch {} has an invalid step count",
                branch.id
            ));
        }
        total_steps = total_steps
            .checked_add(branch.steps.len())
            .ok_or_else(|| format!("case {case_id} total step bound overflowed"))?;
        for step in &branch.steps {
            if !valid_stable_id(&step.id) || !step_ids.insert(step.id.as_str()) {
                return Err(format!(
                    "case {case_id} has an empty, invalid, or duplicate step id"
                ));
            }
            if let Some(observation_id) = &step.observation_id
                && !spec
                    .observations
                    .iter()
                    .any(|observation| observation.id == *observation_id)
            {
                return Err(format!(
                    "case {case_id} step {} references an undeclared observation",
                    step.id
                ));
            }
        }
    }
    if total_steps > spec.bounds.max_total_steps {
        return Err(format!("case {case_id} exceeds its total-step bound"));
    }
    Ok((by_id, total_steps))
}

fn validate_branch_parents(
    case_id: &str,
    spec: &ScenarioSpec,
    by_id: &std::collections::BTreeMap<&str, usize>,
) -> Result<(), String> {
    for (index, branch) in spec.branches.iter().enumerate().skip(1) {
        let parent = branch
            .parent
            .as_deref()
            .ok_or_else(|| format!("case {case_id} branch {} has no parent", branch.id))?;
        let parent_index = by_id.get(parent).ok_or_else(|| {
            format!(
                "case {case_id} branch {} has dangling parent {parent:?}",
                branch.id
            )
        })?;
        if *parent_index >= index {
            return Err(format!(
                "case {case_id} branch {} parent must precede it in the declared tree order",
                branch.id
            ));
        }
    }
    Ok(())
}

fn validate_branch_clock(
    case_id: &str,
    spec: &ScenarioSpec,
    total_steps: usize,
) -> Result<(), String> {
    let mut computed_time = spec.clock.start_nanos;
    for _ in 0..total_steps {
        computed_time = computed_time
            .checked_add(spec.clock.step_nanos)
            .ok_or_else(|| format!("case {case_id} scenario clock overflows"))?;
    }
    Ok(())
}

pub(crate) fn valid_stable_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
}

pub(crate) fn decode_case(case: &crate::cases::Case) -> Result<ScenarioSpec, String> {
    let value = case
        .value
        .as_ref()
        .ok_or_else(|| format!("branching case {} has no scenario value", case.id))?;
    serde_json::from_value(value.clone())
        .map_err(|error| format!("branching case {} is invalid: {error}", case.id))
}
