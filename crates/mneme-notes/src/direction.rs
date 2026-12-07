//! Project direction is versioned memory, not a scheduler or an evidence owner.
//! Eligibility and support are facts supplied by the engine. Ranking never
//! changes those facts. No function here performs I/O or executes stored work.

use serde::{Deserialize, Serialize};

pub mod epistemics;
pub mod selection;

pub const VERSION: u32 = 1;
pub const MAX_REFERENCES: usize = 128;
pub const MAX_TEXT_BYTES: usize = 4096;
pub const MAX_PROFILE_BYTES: usize = 65_536;

/// Exact record identity, revision identity and canonical envelope digest.
/// Hex is the transport spelling; validation uses the engine identity types.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Pin {
    pub record: String,
    pub revision: String,
    pub digest: String,
}

impl Pin {
    pub fn of(record: &mneme_core::RecordEnvelope) -> Self {
        Self {
            record: record.record_id.to_hex(),
            revision: record.revision_id.to_hex(),
            digest: record.full_digest().to_hex(),
        }
    }

    pub fn validate(&self) -> Result<(), String> {
        mneme_core::RecordId::from_hex(&self.record).map_err(str::to_owned)?;
        mneme_core::RevisionId::from_hex(&self.revision).map_err(str::to_owned)?;
        let left = self
            .digest
            .get(..32)
            .ok_or("digest must contain 64 lowercase hex digits")?;
        let right = self
            .digest
            .get(32..)
            .ok_or("digest must contain 64 lowercase hex digits")?;
        mneme_core::RecordId::from_hex(left).map_err(str::to_owned)?;
        mneme_core::RecordId::from_hex(right).map_err(str::to_owned)?;
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Role {
    Decision,
    Assumption,
    Alternative,
    FailedAttempt,
    UnknownOutcome,
    IntendedAction,
    Attempt,
    ObservedOutcome,
    Obligation,
    ProposedWork,
    ParkedWork,
    Method,
    Checkpoint,
    Investigation,
    Evidence,
    Work,
    Candidate,
    Policy,
    Verifier,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Reference {
    pub role: Role,
    pub pin: Pin,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Question {
    pub id: String,
    pub choice: String,
    pub options: Vec<String>,
    pub recommendation: String,
    pub meanwhile: String,
    /// Exact decision/assumption/method revisions under which an answer applies.
    pub validity: Vec<Pin>,
}

/// Content of one immutable direction revision. Changes require a reason,
/// including changes to questions or the standing delegation policy reference.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Profile {
    pub version: u32,
    pub objective: String,
    pub interpretation: String,
    pub change_reason: String,
    pub references: Vec<Reference>,
    pub questions: Vec<Question>,
    /// A reference, not an executable grant. The delegation owner still admits actions.
    pub delegation: Option<Pin>,
}

impl Profile {
    pub fn validate(&self) -> Result<(), String> {
        if self.version != VERSION {
            return Err("unsupported direction version".to_owned());
        }
        for (name, value) in [
            ("objective", &self.objective),
            ("interpretation", &self.interpretation),
            ("change reason", &self.change_reason),
        ] {
            text(name, value)?;
        }
        if self.references.len() > MAX_REFERENCES || self.questions.len() > 32 {
            return Err("direction reference/question bound exceeded".to_owned());
        }
        let mut seen = std::collections::BTreeSet::new();
        for reference in &self.references {
            reference.pin.validate()?;
            if !seen.insert((reference.role, &reference.pin)) {
                return Err("duplicate direction reference".to_owned());
            }
        }
        let mut questions = std::collections::BTreeSet::new();
        for question in &self.questions {
            question.validate()?;
            if !questions.insert(&question.id) {
                return Err("duplicate direction question".to_owned());
            }
        }
        if let Some(pin) = &self.delegation {
            pin.validate()?;
        }
        Ok(())
    }

    pub fn pins(&self) -> Vec<&Pin> {
        self.references
            .iter()
            .map(|reference| &reference.pin)
            .chain(self.delegation.iter())
            .chain(
                self.questions
                    .iter()
                    .flat_map(|question| question.validity.iter()),
            )
            .collect()
    }
}

impl Question {
    pub fn validate(&self) -> Result<(), String> {
        text("question id", &self.id)?;
        text("choice", &self.choice)?;
        text("recommendation", &self.recommendation)?;
        text("meanwhile", &self.meanwhile)?;
        if !(2..=16).contains(&self.options.len()) || self.validity.len() > 32 {
            return Err("question needs 2–16 options and at most 32 validity pins".to_owned());
        }
        let mut options = std::collections::BTreeSet::new();
        for option in &self.options {
            text("option", option)?;
            if !options.insert(option) {
                return Err("duplicate question option".to_owned());
            }
        }
        if !self.options.contains(&self.recommendation) {
            return Err("recommendation must name one offered option".to_owned());
        }
        for pin in &self.validity {
            pin.validate()?;
        }
        Ok(())
    }
}

/// Exact owner identity, never inferred from a task's title, checkbox or order.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NativeRef {
    pub owner: String,
    pub id: String,
    pub revision: String,
    pub digest: String,
}

impl NativeRef {
    pub fn validate(&self) -> Result<(), String> {
        for (name, value) in [
            ("owner", &self.owner),
            ("native id", &self.id),
            ("native revision", &self.revision),
            ("native digest", &self.digest),
        ] {
            text(name, value)?;
        }
        Ok(())
    }
}

/// Candidate, policy and verifier have separate owners from direction/work.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Subject {
    pub candidate: NativeRef,
    pub policy: NativeRef,
    pub verifier: NativeRef,
}

impl Subject {
    pub fn validate(&self) -> Result<(), String> {
        self.candidate.validate()?;
        self.policy.validate()?;
        self.verifier.validate()
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Binding {
    pub version: u32,
    pub direction: Pin,
    pub decisions: Vec<Pin>,
    pub assumptions: Vec<Pin>,
    pub work: NativeRef,
    pub attempt: NativeRef,
    pub subject: Option<Subject>,
    /// The workspace used by the attempt, not the current workspace.
    pub workspace: String,
    pub open: bool,
}

impl Binding {
    pub fn validate(&self) -> Result<(), String> {
        if self.version != VERSION || self.decisions.len() + self.assumptions.len() > MAX_REFERENCES
        {
            return Err("unsupported or overbound direction binding".to_owned());
        }
        self.direction.validate()?;
        let mut seen = std::collections::BTreeSet::new();
        for pin in self.decisions.iter().chain(&self.assumptions) {
            pin.validate()?;
            if !seen.insert(pin) {
                return Err("duplicate binding premise".to_owned());
            }
        }
        self.work.validate()?;
        self.attempt.validate()?;
        mneme_core::WorkspaceRevisionId::from_hex(&self.workspace).map_err(str::to_owned)?;
        if let Some(subject) = &self.subject {
            subject.validate()?;
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Freshness {
    Same,
    Changed,
    Superseded,
    Unavailable,
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Recommendation {
    Continue,
    Adjust,
    Stop,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Impact {
    pub binding: Pin,
    pub planning: Freshness,
    pub workspace: Freshness,
    pub decisions: Freshness,
    pub assumptions: Freshness,
    pub work: Freshness,
    pub candidate: Freshness,
    pub policy: Freshness,
    pub verifier: Freshness,
    pub recommendation: Recommendation,
    pub reason: String,
    /// Context cannot establish a candidate proof's current status.
    pub verification: String,
}

pub struct ImpactFacts<'a> {
    pub binding_pin: &'a Pin,
    pub binding: &'a Binding,
    pub direction: &'a Pin,
    pub profile: &'a Profile,
    pub workspace: &'a str,
    pub current_work: Option<&'a NativeRef>,
    pub requested_subject: Option<&'a Subject>,
    pub unavailable: &'a std::collections::BTreeSet<Pin>,
    /// Current eligible record has a different exact revision/digest. This is
    /// not the same as withdrawal, missing bytes, or denied access.
    pub changed: &'a std::collections::BTreeSet<Pin>,
    pub superseded: &'a std::collections::BTreeSet<Pin>,
}

/// An unrelated planning edit does not invalidate an unaffected binding.
/// Subject equality is only equality, never an acceptance/proof decision.
pub fn impact(facts: ImpactFacts<'_>) -> Impact {
    let binding = facts.binding;
    let references = |pins: &[Pin], role| {
        if pins.iter().any(|pin| facts.unavailable.contains(pin)) {
            Freshness::Unavailable
        } else if pins.iter().any(|pin| facts.superseded.contains(pin)) {
            Freshness::Superseded
        } else if pins.iter().any(|pin| {
            facts.changed.contains(pin)
                || !facts
                    .profile
                    .references
                    .iter()
                    .any(|reference| reference.role == role && reference.pin == *pin)
        }) {
            Freshness::Changed
        } else {
            Freshness::Same
        }
    };
    let decisions = references(&binding.decisions, Role::Decision);
    let assumptions = references(&binding.assumptions, Role::Assumption);
    let (candidate, policy, verifier) = match (&binding.subject, facts.requested_subject) {
        (Some(bound), Some(current)) => (
            compare(&bound.candidate, &current.candidate),
            compare(&bound.policy, &current.policy),
            compare(&bound.verifier, &current.verifier),
        ),
        _ => (Freshness::Unknown, Freshness::Unknown, Freshness::Unknown),
    };
    let work = facts
        .current_work
        .filter(|current| current.owner == binding.work.owner && current.id == binding.work.id)
        .map_or(Freshness::Unknown, |current| {
            compare(&binding.work, current)
        });
    let recommendation = recommend(
        [decisions, assumptions],
        [work, candidate, policy, verifier],
    );
    Impact {
        binding: facts.binding_pin.clone(),
        planning: compare(&binding.direction, facts.direction),
        workspace: compare(binding.workspace.as_str(), facts.workspace),
        decisions,
        assumptions,
        work,
        candidate,
        policy,
        verifier,
        recommendation,
        reason: recommendation.reason().to_owned(),
        verification:
            "unknown; consult the exact candidate/policy/verifier owner's admitted observations"
                .to_owned(),
    }
}

/// Stop when a bound premise (decision or assumption) is gone; adjust when any
/// known axis changed.
fn recommend(premises: [Freshness; 2], others: [Freshness; 4]) -> Recommendation {
    if premises
        .iter()
        .any(|state| matches!(state, Freshness::Unavailable | Freshness::Superseded))
    {
        Recommendation::Stop
    } else if premises.contains(&Freshness::Changed) || others.contains(&Freshness::Changed) {
        Recommendation::Adjust
    } else {
        Recommendation::Continue
    }
}

impl Recommendation {
    const fn reason(self) -> &'static str {
        match self {
            Self::Stop => {
                "a bound premise is superseded or unavailable; the work owner must reconsider"
            }
            Self::Adjust => {
                "a bound premise/work/subject changed; revalidation belongs to its owner"
            }
            Self::Continue => "no known relevant change; unknown axes still need owner admission",
        }
    }
}

fn compare<T: PartialEq + ?Sized>(left: &T, right: &T) -> Freshness {
    if left == right {
        Freshness::Same
    } else {
        Freshness::Changed
    }
}

/// A human answer is recorded separately and never modifies decision authority.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Answer {
    pub version: u32,
    pub direction: Pin,
    pub question: Question,
    pub selected: String,
    pub rationale: String,
    /// A caller-supplied narrower campaign/task identity; no wildcard matching.
    pub handoff_scope: String,
}

impl Answer {
    pub fn validate(&self) -> Result<(), String> {
        if self.version != VERSION {
            return Err("unsupported answer version".to_owned());
        }
        self.direction.validate()?;
        self.question.validate()?;
        text("answer rationale", &self.rationale)?;
        text("handoff scope", &self.handoff_scope)?;
        if !self.question.options.contains(&self.selected) {
            return Err("answer must name one offered option".to_owned());
        }
        Ok(())
    }

    pub fn applies(&self, direction_id: &str, question: &Question, handoff_scope: &str) -> bool {
        self.direction.record == direction_id
            && self.question == *question
            && self.handoff_scope == handoff_scope
    }
}

pub(crate) fn text(name: &str, value: &str) -> Result<(), String> {
    if value.trim().is_empty() || value.len() > MAX_TEXT_BYTES || value.contains('\0') {
        Err(format!(
            "{name} must contain 1–{MAX_TEXT_BYTES} UTF-8 bytes without NUL"
        ))
    } else {
        Ok(())
    }
}
