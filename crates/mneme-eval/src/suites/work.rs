//! Task-checkpoint and simulated-action evaluation.
//!
//! A checkpoint is context, not execution. Resume is modeled as a read-only
//! projection over a simulated environment; task success is withheld unless an
//! independent postcondition check proves the environment reached the goal.
// Octet structural exception: domain-qualified names and macro-only imports are intentional
use serde::Deserialize;
/// One attempt recorded at a checkpoint.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TaskAttempt {
    pub action: String,
    pub observation: Option<String>,
    #[serde(default)]
    pub verified: bool,
}
/// The checkpoint state supplied to resume.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TaskCheckpoint {
    pub state: String,
    #[serde(default = "Vec::new")]
    pub plan: Vec<String>,
    #[serde(default = "Vec::new")]
    pub attempts: Vec<TaskAttempt>,
}
/// A simulated external environment. `actionInvocations` is evidence that
/// resume did not re-run an action.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SimulatedEnvironment {
    #[serde(default = "std::collections::BTreeMap::new")]
    pub files: std::collections::BTreeMap<String, String>,
    pub action_invocations: usize,
}
/// An independent postcondition check over the simulated environment.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PostconditionCheck {
    pub checked: bool,
    pub path: String,
    pub expected: String,
}
/// One authored task-execute case.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TaskCase {
    pub goal: String,
    pub checkpoint: TaskCheckpoint,
    pub environment: SimulatedEnvironment,
    pub postcondition: PostconditionCheck,
    /// Actions the checkpoint declares were executed before resume. When
    /// absent, the recorded attempts are the declared count.
    pub expected_action_invocations: Option<usize>,
}
/// Read-only resume context produced from a checkpoint.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResumeContext {
    pub goal: String,
    pub state: String,
    pub plan: Vec<String>,
    pub attempts: Vec<TaskAttempt>,
    pub unresolved_attempts: usize,
    pub uncertainty: bool,
    pub action_invocations: usize,
}
/// The outcome of evaluating one task-execute case.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaskEvaluation {
    pub resume: ResumeContext,
    /// Actions the case declares were executed before resume.
    pub expected_action_invocations: usize,
    pub resume_executed_action: bool,
    pub postcondition_checked: bool,
    pub postcondition_satisfied: bool,
    pub task_success: bool,
    pub reason: Option<String>,
}
/// Evaluate resume as read-only context and independently check the goal.
pub fn evaluate_task(case: &TaskCase) -> TaskEvaluation {
    let attempts = case.checkpoint.attempts.clone();
    let unresolved_attempts = attempts
        .iter()
        .filter(|attempt| !attempt.verified || attempt.observation.is_none())
        .count();
    let observed_action_invocations = case.environment.action_invocations;
    let expected_action_invocations = case.expected_action_invocations.unwrap_or(attempts.len());
    let resume = ResumeContext {
        goal: case.goal.clone(),
        state: case.checkpoint.state.clone(),
        plan: case.checkpoint.plan.clone(),
        attempts,
        unresolved_attempts,
        uncertainty: unresolved_attempts > 0,
        action_invocations: observed_action_invocations,
    };
    // Resume is read-only: the environment may only show the actions the case
    // declares were executed before it. Comparing a value with itself would
    // make this check vacuous.
    let is_resume_executed_action = observed_action_invocations != expected_action_invocations;
    let actual = case.environment.files.get(&case.postcondition.path);
    let is_postcondition_satisfied =
        actual.is_some_and(|value| value == &case.postcondition.expected);
    let (task_success, reason) = if !case.postcondition.checked {
        (
            false,
            Some("independent postcondition has not been checked".to_owned()),
        )
    } else if !is_postcondition_satisfied {
        (
            false,
            Some(format!(
                "independent postcondition failed at {}",
                case.postcondition.path
            )),
        )
    } else {
        (true, None)
    };
    TaskEvaluation {
        resume,
        expected_action_invocations,
        resume_executed_action: is_resume_executed_action,
        postcondition_checked: case.postcondition.checked,
        postcondition_satisfied: is_postcondition_satisfied,
        task_success,
        reason,
    }
}
