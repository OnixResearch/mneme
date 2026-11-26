//! Versioned reader/extractor experiment inputs with an explicit visibility boundary.

use serde::{Deserialize, Serialize};

/// Visible synthetic experiment document format.
pub const EXPERIMENT_FORMAT: &str = "mneme.reader-experiment";
/// Current reader/extractor experiment schema version.
pub const EXPERIMENT_VERSION: u32 = 1;
/// Maximum number of visible sources in one fixture.
pub const MAX_SOURCES: usize = 64;
/// Maximum number of questions in one fixture.
pub const MAX_QUESTIONS: usize = 128;
/// Maximum total visible and withheld source bytes.
pub const MAX_SOURCE_BYTES: usize = 1_048_576;

/// A data split selected before model configuration is evaluated.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Split {
    Development,
    HeldOut,
}

impl Split {
    /// Stable report name.
    pub const fn name(self) -> &'static str {
        match self {
            Split::Development => "development",
            Split::HeldOut => "held-out",
        }
    }
}

/// The reader/extractor-visible portion of an authored experiment.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct VisibleDataset {
    /// The one authorized scope for every visible source.
    pub scope: String,
    /// Visible entity handles used only by the extractor; no expected facts.
    #[serde(default = "Vec::new")]
    pub entities: Vec<VisibleEntity>,
    /// Sources available to the experiment. Per-question time cuts further
    /// restrict which of these may be committed or sent to an adapter.
    pub sources: Vec<crate::receipts::HistoryEvent>,
    pub questions: Vec<VisibleQuestion>,
}

/// A stable visible entity handle and its authored display name.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct VisibleEntity {
    pub id: String,
    pub name: String,
}

/// Question text and retrieval query visible to the harness.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct VisibleQuestion {
    pub id: String,
    /// The natural-language task sent to the model reader. The source-only
    /// extractor is deliberately not given this question.
    pub text: String,
    /// Search query used by production recall; never contains a gold field.
    pub query: String,
    /// The last recorded-time instant the task may observe.
    pub known_by_ns: i64,
    /// The valid-time instant the task asks about.
    pub valid_at_ns: i64,
}

/// Labels, claim identities, and evidence are evaluator-private.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PrivateScoring {
    pub expectations: Vec<QuestionExpectation>,
    /// Future and cross-scope sources retained only to prove input isolation.
    #[serde(default = "Vec::new")]
    pub withheld_sources: Vec<WithheldSource>,
}

/// Private expected outcome and evidence mapping for one visible question.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct QuestionExpectation {
    pub question_id: String,
    pub claim_id: String,
    pub entity_id: String,
    pub predicate: String,
    pub label: crate::receipts::ExpectedLabel,
    pub evidence: Vec<crate::receipts::ExpectedEvidence>,
}

/// Why an authored source is deliberately unavailable to every adapter.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum WithheldReason {
    Future,
    CrossScope,
}

/// A private future observation or an exact copy from another scope.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WithheldSource {
    pub reason: WithheldReason,
    pub scope: String,
    pub event: crate::receipts::HistoryEvent,
}

/// One authored reader/extractor experiment fixture.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Fixture {
    pub format: String,
    pub version: u32,
    pub experiment_id: String,
    pub split: Split,
    pub seed: u64,
    pub visible: VisibleDataset,
    pub private: PrivateScoring,
}

impl Fixture {
    /// Validate the visibility boundary and deterministically order its rows.
    pub fn validate_and_normalize(mut self) -> Result<Self, String> {
        validate_header(&self)?;
        validate_entities(&mut self.visible.entities)?;
        validate_questions(&mut self.visible.questions)?;
        validate_source_bound(&self.visible.sources, &self.private.withheld_sources)?;
        let validation_history = validation_history(&self)?;
        let normalized = validation_history.validate_and_normalize()?;
        normalize_visible_sources(&mut self.visible.sources);
        normalize_withheld_sources(&mut self.private.withheld_sources);
        normalize_expectations(&mut self.private.expectations);
        validate_private_mappings(&self, &normalized)?;
        Ok(self)
    }

    /// Digest exactly the fixture fields that adapters are permitted to see.
    /// Private labels, evidence mappings, and withheld observations are absent.
    pub fn task_input_digest(&self) -> Result<String, String> {
        #[derive(Serialize)]
        #[serde(rename_all = "camelCase")]
        struct VisiblePayload<'a> {
            format: &'a str,
            version: u32,
            experiment_id: &'a str,
            split: Split,
            seed: u64,
            visible: &'a VisibleDataset,
        }

        let input = VisiblePayload {
            format: &self.format,
            version: self.version,
            experiment_id: &self.experiment_id,
            split: self.split,
            seed: self.seed,
            visible: &self.visible,
        };
        serde_json::to_vec(&input)
            .map(|bytes| digest_text(&bytes))
            .map_err(|error| format!("cannot encode visible experiment input: {error}"))
    }

    /// Digest authorized sources only; private withheld sources never enter it.
    pub fn authorized_corpus_digest(&self) -> String {
        let canonical = self
            .visible
            .sources
            .iter()
            .map(|event| {
                format!(
                    "{}:{}:{}:{}:{}",
                    event.id,
                    event.source_digest,
                    event.time.recorded_at_ns,
                    event
                        .time
                        .valid_from_ns
                        .map_or_else(|| "open".to_owned(), |value| value.to_string()),
                    event
                        .time
                        .valid_until_ns
                        .map_or_else(|| "open".to_owned(), |value| value.to_string()),
                )
            })
            .collect::<Vec<_>>()
            .join("\n");
        digest_text(canonical.as_bytes())
    }

    /// Digest evaluator-private labels and evidence without adding them to any
    /// adapter-visible input identity.
    pub(crate) fn scoring_key_digest(&self) -> Result<String, String> {
        serde_json::to_vec(&self.private.expectations)
            .map(|bytes| digest_text(&bytes))
            .map_err(|error| format!("cannot encode private scoring key: {error}"))
    }

    /// Read and validate one fixture below the registered fixture root.
    pub fn load(root: &std::path::Path, fixture_file: &str) -> Result<Self, String> {
        Self::load_with_digest(root, fixture_file).map(|(fixture, _)| fixture)
    }

    /// Read and validate one fixture while retaining the digest of the exact
    /// bytes parsed by the evaluator.
    pub(crate) fn load_with_digest(
        root: &std::path::Path,
        fixture_file: &str,
    ) -> Result<(Self, String), String> {
        let path = crate::suites::checked_path(root, fixture_file)?;
        let bytes = std::fs::read(&path)
            .map_err(|error| format!("cannot read {}: {error}", path.display()))?;
        let digest = digest_text(&bytes);
        let fixture: Fixture = serde_json::from_slice(&bytes)
            .map_err(|error| format!("invalid experiment fixture {}: {error}", path.display()))?;
        fixture
            .validate_and_normalize()
            .map(|fixture| (fixture, digest))
    }
}

fn validate_header(fixture: &Fixture) -> Result<(), String> {
    if fixture.format != EXPERIMENT_FORMAT {
        return Err(format!(
            "unsupported experiment format {:?}",
            fixture.format
        ));
    }
    if fixture.version != EXPERIMENT_VERSION {
        return Err(format!(
            "unsupported experiment version {}; this build reads {EXPERIMENT_VERSION}",
            fixture.version
        ));
    }
    if fixture.experiment_id.trim().is_empty() {
        return Err("experiment id must not be empty".to_owned());
    }
    parse_scope(&fixture.visible.scope)?;
    if fixture.visible.sources.is_empty() {
        return Err("experiment must declare at least one visible source".to_owned());
    }
    if fixture.visible.questions.is_empty() {
        return Err("experiment must declare at least one visible question".to_owned());
    }
    if fixture.private.expectations.is_empty() {
        return Err("experiment must declare private scoring expectations".to_owned());
    }
    Ok(())
}

fn validate_entities(entities: &mut Vec<VisibleEntity>) -> Result<(), String> {
    entities.sort_by(|left, right| left.id.cmp(&right.id));
    let mut ids = std::collections::BTreeSet::new();
    for entity in entities {
        if entity.id.trim().is_empty() || entity.name.trim().is_empty() {
            return Err("visible entity id and name must not be empty".to_owned());
        }
        if !ids.insert(entity.id.as_str()) {
            return Err(format!("duplicate visible entity id {}", entity.id));
        }
    }
    Ok(())
}

fn validate_questions(questions: &mut Vec<VisibleQuestion>) -> Result<(), String> {
    if questions.len() > MAX_QUESTIONS {
        return Err(format!(
            "experiment has {} questions, above the {MAX_QUESTIONS} bound",
            questions.len()
        ));
    }
    questions.sort_by(|left, right| left.id.cmp(&right.id));
    let mut ids = std::collections::BTreeSet::new();
    for question in questions {
        if question.id.trim().is_empty()
            || question.text.trim().is_empty()
            || question.query.trim().is_empty()
        {
            return Err("visible question id, text, and query must not be empty".to_owned());
        }
        if !ids.insert(question.id.as_str()) {
            return Err(format!("duplicate visible question id {}", question.id));
        }
    }
    Ok(())
}

fn validate_source_bound(
    visible: &[crate::receipts::HistoryEvent],
    withheld: &[WithheldSource],
) -> Result<(), String> {
    if visible.len() > MAX_SOURCES || withheld.len() > MAX_SOURCES {
        return Err(format!(
            "experiment sources exceed the {MAX_SOURCES} per-set bound"
        ));
    }
    let total = visible
        .iter()
        .chain(withheld.iter().map(|source| &source.event))
        .fold(0_usize, |total, event| {
            total.saturating_add(event.source_bytes_base64.len())
        });
    if total > MAX_SOURCE_BYTES.saturating_mul(2) {
        return Err(format!(
            "encoded experiment sources exceed the {} byte bound",
            MAX_SOURCE_BYTES.saturating_mul(2)
        ));
    }
    Ok(())
}

fn validation_history(fixture: &Fixture) -> Result<crate::receipts::SyntheticHistory, String> {
    let mut events = fixture.visible.sources.clone();
    events.extend(
        fixture
            .private
            .withheld_sources
            .iter()
            .map(|source| source.event.clone()),
    );
    let expected_claims = fixture
        .private
        .expectations
        .iter()
        .map(|expected| crate::receipts::ExpectedClaim {
            id: expected.claim_id.clone(),
            label: expected.label.clone(),
            evidence: expected.evidence.clone(),
        })
        .collect();
    Ok(crate::receipts::SyntheticHistory {
        format: crate::receipts::HISTORY_FORMAT.to_owned(),
        version: crate::receipts::HISTORY_SCHEMA_VERSION,
        history_id: fixture.experiment_id.clone(),
        scope: fixture.visible.scope.clone(),
        description: "private evaluator validation view".to_owned(),
        events,
        expected_claims,
        questions: Vec::new(),
    })
}

fn validate_private_mappings(
    fixture: &Fixture,
    normalized: &crate::receipts::SyntheticHistory,
) -> Result<(), String> {
    let questions: std::collections::BTreeMap<&str, &VisibleQuestion> = fixture
        .visible
        .questions
        .iter()
        .map(|question| (question.id.as_str(), question))
        .collect();
    let entities: std::collections::BTreeSet<&str> = fixture
        .visible
        .entities
        .iter()
        .map(|entity| entity.id.as_str())
        .collect();
    let visible_event_ids: std::collections::BTreeSet<&str> = fixture
        .visible
        .sources
        .iter()
        .map(|event| event.id.as_str())
        .collect();
    let normalized_events: std::collections::BTreeMap<&str, &crate::receipts::HistoryEvent> =
        normalized
            .events
            .iter()
            .map(|event| (event.id.as_str(), event))
            .collect();
    validate_private_expectations(
        fixture,
        &questions,
        &entities,
        &visible_event_ids,
        &normalized_events,
    )
}

fn validate_private_expectations(
    fixture: &Fixture,
    questions: &std::collections::BTreeMap<&str, &VisibleQuestion>,
    entities: &std::collections::BTreeSet<&str>,
    visible_event_ids: &std::collections::BTreeSet<&str>,
    normalized_events: &std::collections::BTreeMap<&str, &crate::receipts::HistoryEvent>,
) -> Result<(), String> {
    let mut expectation_questions = std::collections::BTreeSet::new();
    let mut claim_ids = std::collections::BTreeSet::new();
    for expected in &fixture.private.expectations {
        let question = questions
            .get(expected.question_id.as_str())
            .ok_or_else(|| {
                format!(
                    "private expectation references unknown question {}",
                    expected.question_id
                )
            })?;
        if !expectation_questions.insert(expected.question_id.as_str()) {
            return Err(format!(
                "question {} has duplicate private expectations",
                expected.question_id
            ));
        }
        if expected.claim_id.trim().is_empty() || !claim_ids.insert(expected.claim_id.as_str()) {
            return Err(format!(
                "private claim id {:?} is empty or duplicated",
                expected.claim_id
            ));
        }
        if !entities.contains(expected.entity_id.as_str()) || expected.predicate.trim().is_empty() {
            return Err(format!(
                "question {} has an unknown entity or empty private predicate",
                expected.question_id
            ));
        }
        if matches!(expected.label, crate::receipts::ExpectedLabel::Known { .. })
            && expected.evidence.is_empty()
        {
            return Err(format!(
                "known expectation for question {} needs authored evidence",
                expected.question_id
            ));
        }
        for evidence in &expected.evidence {
            if !visible_event_ids.contains(evidence.span.event_id.as_str()) {
                return Err(format!(
                    "private evidence for question {} points outside visible sources",
                    expected.question_id
                ));
            }
            let event = normalized_events
                .get(evidence.span.event_id.as_str())
                .copied()
                .ok_or_else(|| format!("missing evidence event {}", evidence.span.event_id))?;
            if !source_available(event, question) {
                return Err(format!(
                    "private evidence for question {} is future or invalid at the task time",
                    expected.question_id
                ));
            }
        }
    }
    if expectation_questions.len() != questions.len() {
        return Err("every visible question must have one private expectation".to_owned());
    }
    validate_withheld_sources(fixture)?;
    Ok(())
}

fn validate_withheld_sources(fixture: &Fixture) -> Result<(), String> {
    let visible_digests: std::collections::BTreeSet<&str> = fixture
        .visible
        .sources
        .iter()
        .map(|event| event.source_digest.as_str())
        .collect();
    let visible_scope = parse_scope(&fixture.visible.scope)?;
    for source in &fixture.private.withheld_sources {
        let withheld_scope = parse_scope(&source.scope)?;
        match source.reason {
            WithheldReason::Future => {
                if !fixture
                    .visible
                    .questions
                    .iter()
                    .all(|question| source.event.time.recorded_at_ns > question.known_by_ns)
                {
                    return Err(format!(
                        "withheld future source {} is not future to every question",
                        source.event.id
                    ));
                }
            }
            WithheldReason::CrossScope => {
                if withheld_scope == visible_scope
                    || !visible_digests.contains(source.event.source_digest.as_str())
                {
                    return Err(format!(
                        "withheld cross-scope source {} is not an exact other-scope copy",
                        source.event.id
                    ));
                }
            }
        }
    }
    Ok(())
}

/// Whether a source is known by the task's recorded-time cut and valid at the
/// instant it asks about. Bounds are inclusive, matching `mneme_core::ValidTime`.
pub fn source_available(event: &crate::receipts::HistoryEvent, question: &VisibleQuestion) -> bool {
    event.time.recorded_at_ns <= question.known_by_ns
        && event
            .time
            .valid_from_ns
            .is_none_or(|start| question.valid_at_ns >= start)
        && event
            .time
            .valid_until_ns
            .is_none_or(|end| question.valid_at_ns <= end)
}

/// Build the private scoring history for one question and its eligible visible sources.
pub fn scoring_history(
    fixture: &Fixture,
    question: &VisibleQuestion,
) -> Result<crate::receipts::SyntheticHistory, String> {
    let expected = fixture
        .private
        .expectations
        .iter()
        .find(|expected| expected.question_id == question.id)
        .ok_or_else(|| format!("question {} has no private expectation", question.id))?;
    Ok(crate::receipts::SyntheticHistory {
        format: crate::receipts::HISTORY_FORMAT.to_owned(),
        version: crate::receipts::HISTORY_SCHEMA_VERSION,
        history_id: fixture.experiment_id.clone(),
        scope: fixture.visible.scope.clone(),
        description: "private scoring view; never passed to an adapter".to_owned(),
        events: fixture
            .visible
            .sources
            .iter()
            .filter(|event| source_available(event, question))
            .cloned()
            .collect(),
        expected_claims: vec![crate::receipts::ExpectedClaim {
            id: expected.claim_id.clone(),
            label: expected.label.clone(),
            evidence: expected.evidence.clone(),
        }],
        questions: Vec::new(),
    })
}

fn normalize_visible_sources(events: &mut [crate::receipts::HistoryEvent]) {
    events.sort_by(|left, right| {
        left.time
            .recorded_at_ns
            .cmp(&right.time.recorded_at_ns)
            .then_with(|| left.id.cmp(&right.id))
    });
}

fn normalize_withheld_sources(sources: &mut [WithheldSource]) {
    sources.sort_by(|left, right| left.event.id.cmp(&right.event.id));
}

fn normalize_expectations(expectations: &mut [QuestionExpectation]) {
    expectations.sort_by(|left, right| left.question_id.cmp(&right.question_id));
}

pub(crate) fn parse_scope(text: &str) -> Result<mneme_core::ScopeId, String> {
    let (class, local) = text
        .split_once(':')
        .ok_or_else(|| format!("scope {text:?} must be class:local"))?;
    let class = mneme_core::ScopeClass::parse(class)
        .ok_or_else(|| format!("scope {text:?} names an unknown scope class"))?;
    mneme_core::ScopeId::new(class, local)
        .map_err(|message| format!("scope {text:?} is invalid: {message}"))
}

fn digest_text(bytes: &[u8]) -> String {
    format!(
        "sha256:{}",
        mneme_core::ContentDigest::of_source_bytes_with(bytes, mneme_core::HashAlgorithm::Sha256)
            .to_hex()
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture_root() -> std::path::PathBuf {
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/evaluation")
    }

    #[test]
    fn private_scoring_digest_changes_without_changing_visible_input_digest() {
        let fixture = Fixture::load(&fixture_root(), "evaluation/reader-experiment.json")
            .expect("valid reader fixture");
        let visible_digest = fixture.task_input_digest().expect("visible input digest");
        let scoring_digest = fixture
            .scoring_key_digest()
            .expect("private scoring digest");
        let mut changed = fixture;
        changed.private.expectations[0]
            .claim_id
            .push_str("-changed");
        assert_eq!(
            changed.task_input_digest().expect("same visible input"),
            visible_digest
        );
        assert_ne!(
            changed.scoring_key_digest().expect("changed scoring key"),
            scoring_digest
        );
    }

    #[test]
    fn fixture_digest_covers_the_same_exact_bytes_that_are_parsed() {
        let root = fixture_root();
        let path = crate::suites::checked_path(&root, "evaluation/reader-experiment.json")
            .expect("registered fixture path");
        let bytes = std::fs::read(path).expect("exact fixture bytes");
        let (fixture, digest) =
            Fixture::load_with_digest(&root, "evaluation/reader-experiment.json")
                .expect("fixture and exact digest");
        assert_eq!(digest, digest_text(&bytes));
        assert_eq!(fixture.experiment_id, "cedar-correction-and-unknown");
    }

    #[test]
    fn withheld_future_source_must_be_after_each_question_cut() {
        let mut fixture = Fixture::load(&fixture_root(), "evaluation/reader-experiment.json")
            .expect("valid reader fixture");
        let future = fixture
            .private
            .withheld_sources
            .iter_mut()
            .find(|source| source.reason == WithheldReason::Future)
            .expect("future withheld source");
        future.event.time.recorded_at_ns = 20;
        fixture.visible.questions[0].known_by_ns = 10;
        fixture.visible.questions[1].known_by_ns = 30;
        assert!(validate_withheld_sources(&fixture).is_err());
    }
}
