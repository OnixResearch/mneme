//! Independently authored synthetic histories for evaluation fixtures.
//!
//! A history binds stable event identities to exact source bytes, valid and
//! recorded time, a scope, and expected evidence. Unknown or unscored expected
//! labels carry an explicit reason; they are never converted into passing
//! answers. Loading is deterministic: events and expectations are normalized
//! by stable identity, not JSON array order.

// Octet structural exception: domain-qualified names and macro-only imports are intentional
use serde::{Deserialize, Serialize};

/// Synthetic-history document format.
pub const HISTORY_FORMAT: &str = "mneme.synthetic-history";
/// Synthetic-history schema version.
pub const HISTORY_SCHEMA_VERSION: u32 = 1;

/// A valid/recorded time interval in nanoseconds since the Unix epoch.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryTime {
    pub recorded_at_ns: i64,
    pub valid_from_ns: Option<i64>,
    pub valid_until_ns: Option<i64>,
}

/// One synthetic event with exact source bytes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryEvent {
    pub id: String,
    pub time: HistoryTime,
    /// Base64 of the exact source bytes.
    pub source_bytes_base64: String,
    /// Expected `sha256:<hex>` digest of the decoded bytes.
    pub source_digest: String,
    pub media_type: String,
}

/// A byte span in one event's exact source.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HistorySpan {
    pub event_id: String,
    pub start: u64,
    pub end: u64,
}

/// Explicit expected-answer availability.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum ExpectedLabel {
    Known { value: String },
    Unknown { reason: String },
    Unscored { reason: String },
}

/// Expected evidence for one synthetic claim.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExpectedEvidence {
    pub span: HistorySpan,
    /// Optional exact UTF-8 quote, checked byte-for-byte against the source.
    pub quote: Option<String>,
}

/// One expected claim and its evidence.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExpectedClaim {
    pub id: String,
    pub label: ExpectedLabel,
    pub evidence: Vec<ExpectedEvidence>,
}

/// One question the executed evaluation asks of the retained memory.
///
/// A question names the expected claim it is scored against, the subject label
/// and predicate the memory records for it, the query production recall
/// receives, and the exact value pattern the deterministic reader looks for in
/// the context it is given. It never carries the answer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HistoryQuestion {
    pub id: String,
    /// Expected claim this question is scored against.
    pub claim_id: String,
    /// Subject label retained for this question; also the memory entity.
    pub subject: String,
    pub predicate: String,
    /// Query text handed to production recall.
    pub query: String,
    /// Exact value pattern the reader accepts from a context item.
    pub pattern: String,
}

/// A versioned synthetic history.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyntheticHistory {
    pub format: String,
    pub version: u32,
    pub history_id: String,
    pub scope: String,
    pub description: String,
    pub events: Vec<HistoryEvent>,
    pub expected_claims: Vec<ExpectedClaim>,
    /// Questions an executed run asks; a history without questions is only
    /// usable by fixture-authored stage cases.
    #[serde(default = "Vec::new")]
    pub questions: Vec<HistoryQuestion>,
}

impl SyntheticHistory {
    /// Validate format, versions, identities, bytes, times, scopes, spans, and
    /// labels. On success, return a deterministically ordered copy.
    #[allow(unknown_lints)] // Octet structural exception: cohesive state-machine code; split tracked separately
    pub fn validate_and_normalize(mut self) -> Result<Self, String> {
        self.validate_header()?;
        let bytes_by_event = validate_history_events(&self.events)?;
        validate_history_claims(&self.expected_claims, &bytes_by_event)?;
        validate_history_questions(&self.questions, &self.expected_claims)?;
        self.events.sort_by(|left, right| {
            left.time
                .recorded_at_ns
                .cmp(&right.time.recorded_at_ns)
                .then_with(|| left.id.cmp(&right.id))
        });
        self.expected_claims
            .sort_by(|left, right| left.id.cmp(&right.id));
        self.questions.sort_by(|left, right| left.id.cmp(&right.id));
        Ok(self)
    }

    fn validate_header(&self) -> Result<(), String> {
        if self.format != HISTORY_FORMAT {
            return Err(format!("unsupported history format {:?}", self.format));
        }
        if self.version != HISTORY_SCHEMA_VERSION {
            return Err(format!(
                "unsupported history version {}; this build reads {HISTORY_SCHEMA_VERSION}",
                self.version
            ));
        }
        if self.history_id.trim().is_empty() {
            return Err("history id must not be empty".to_owned());
        }
        parse_scope(&self.scope)?;
        Ok(())
    }
}

fn validate_history_events(
    events: &[HistoryEvent],
) -> Result<std::collections::BTreeMap<String, Vec<u8>>, String> {
    let mut event_ids = std::collections::BTreeSet::new();
    let mut bytes_by_event = std::collections::BTreeMap::new();
    let max_events = events.len();
    for event in events {
        if event.id.trim().is_empty() {
            return Err("event id must not be empty".to_owned());
        }
        if !event_ids.insert(event.id.clone()) {
            return Err(format!("duplicate event id {}", event.id));
        }
        if bytes_by_event.len() >= max_events {
            return Err("history event index exceeds its input count bound".to_owned());
        }
        bytes_by_event.insert(event.id.clone(), validate_history_event(event)?);
    }
    Ok(bytes_by_event)
}

fn validate_history_event(event: &HistoryEvent) -> Result<Vec<u8>, String> {
    require_valid_time(event)?;
    require_media_type(event)?;
    let bytes = decode_event_bytes(event)?;
    require_source_digest(event, &bytes)?;
    Ok(bytes)
}

fn require_valid_time(event: &HistoryEvent) -> Result<(), String> {
    if let (Some(start), Some(end)) = (event.time.valid_from_ns, event.time.valid_until_ns)
        && end < start
    {
        return Err(format!(
            "event {} has an inverted valid-time bound",
            event.id
        ));
    }
    Ok(())
}

fn require_media_type(event: &HistoryEvent) -> Result<(), String> {
    if event.media_type.trim().is_empty() {
        return Err(format!("event {} has an empty media type", event.id));
    }
    Ok(())
}

fn decode_event_bytes(event: &HistoryEvent) -> Result<Vec<u8>, String> {
    mneme_core::base64::decode(&event.source_bytes_base64)
        .map_err(|error| format!("event {} has invalid base64: {error}", event.id))
}

fn require_source_digest(event: &HistoryEvent, bytes: &[u8]) -> Result<(), String> {
    let digest = format!(
        "sha256:{}",
        mneme_core::ContentDigest::of_source_bytes_with(bytes, mneme_core::HashAlgorithm::Sha256)
            .to_hex()
    );
    if digest != event.source_digest {
        return Err(format!(
            "event {} source digest does not match bytes",
            event.id
        ));
    }
    Ok(())
}

fn validate_history_claims(
    claims: &[ExpectedClaim],
    bytes_by_event: &std::collections::BTreeMap<String, Vec<u8>>,
) -> Result<(), String> {
    let mut claim_ids = std::collections::BTreeSet::new();
    for claim in claims {
        if claim.id.trim().is_empty() {
            return Err("expected claim id must not be empty".to_owned());
        }
        if !claim_ids.insert(claim.id.clone()) {
            return Err(format!("duplicate expected claim id {}", claim.id));
        }
        validate_history_claim_label(claim)?;
        for evidence in &claim.evidence {
            validate_history_evidence(claim, evidence, bytes_by_event)?;
        }
    }
    Ok(())
}

fn validate_history_claim_label(claim: &ExpectedClaim) -> Result<(), String> {
    match &claim.label {
        ExpectedLabel::Known { .. } => Ok(()),
        ExpectedLabel::Unknown { reason } | ExpectedLabel::Unscored { reason }
            if reason.trim().is_empty() =>
        {
            Err(format!(
                "expected claim {} has an empty {:?} reason",
                claim.id, claim.label
            ))
        }
        ExpectedLabel::Unknown { .. } | ExpectedLabel::Unscored { .. } => Ok(()),
    }
}

/// Every question must name a declared claim and carry a usable query,
/// subject, predicate and pattern; ids are unique so a question cannot be
/// reported twice.
fn validate_history_questions(
    questions: &[HistoryQuestion],
    claims: &[ExpectedClaim],
) -> Result<(), String> {
    let claim_ids: std::collections::BTreeSet<&str> =
        claims.iter().map(|claim| claim.id.as_str()).collect();
    let mut question_ids = std::collections::BTreeSet::new();
    for question in questions {
        if question.id.trim().is_empty() {
            return Err("question id must not be empty".to_owned());
        }
        if !question_ids.insert(question.id.as_str()) {
            return Err(format!("duplicate question id {}", question.id));
        }
        if !claim_ids.contains(question.claim_id.as_str()) {
            return Err(format!(
                "question {} references unknown claim {}",
                question.id, question.claim_id
            ));
        }
        let fields = [
            ("subject", question.subject.as_str()),
            ("predicate", question.predicate.as_str()),
            ("query", question.query.as_str()),
            ("pattern", question.pattern.as_str()),
        ];
        for (name, text) in fields {
            if text.trim().is_empty() {
                return Err(format!("question {} has an empty {name}", question.id));
            }
        }
    }
    Ok(())
}

fn validate_history_evidence(
    claim: &ExpectedClaim,
    evidence: &ExpectedEvidence,
    bytes_by_event: &std::collections::BTreeMap<String, Vec<u8>>,
) -> Result<(), String> {
    let bytes = bytes_by_event.get(&evidence.span.event_id).ok_or_else(|| {
        format!(
            "expected claim {} references missing event {}",
            claim.id, evidence.span.event_id
        )
    })?;
    if evidence.span.end < evidence.span.start {
        return Err(format!("expected claim {} has an inverted span", claim.id));
    }
    let end = usize::try_from(evidence.span.end)
        .ok()
        .and_then(|end| end.checked_add(1))
        .filter(|end| *end <= bytes.len())
        .ok_or_else(|| {
            format!(
                "expected claim {} span is outside event {} bytes",
                claim.id, evidence.span.event_id
            )
        })?;
    let start = usize::try_from(evidence.span.start)
        .map_err(|_| format!("expected claim {} span start is too large", claim.id))?;
    if let Some(quote) = &evidence.quote
        && quote.as_bytes() != &bytes[start..end]
    {
        return Err(format!(
            "expected claim {} quote does not match exact source bytes",
            claim.id
        ));
    }
    Ok(())
}

/// Load and validate one synthetic-history JSON document.
pub fn load_history(path: &std::path::Path) -> Result<SyntheticHistory, crate::HarnessError> {
    let text = std::fs::read_to_string(path).map_err(|error| crate::HarnessError::Io {
        path: path.to_path_buf(),
        message: error.to_string(),
    })?;
    let history: SyntheticHistory =
        serde_json::from_str(&text).map_err(|error| crate::HarnessError::Json {
            path: path.to_path_buf(),
            message: error.to_string(),
        })?;
    history
        .validate_and_normalize()
        .map_err(|message| crate::HarnessError::Fixture {
            path: path.to_path_buf(),
            message,
        })
}

fn parse_scope(text: &str) -> Result<mneme_core::ScopeId, String> {
    let (class, local) = text
        .split_once(':')
        .ok_or_else(|| "history scope must be class:local".to_owned())?;
    let class = mneme_core::ScopeClass::parse(class)
        .ok_or_else(|| "unknown history scope class".to_owned())?;
    mneme_core::ScopeId::new(class, local).map_err(|message| message.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn event(id: &str, at: i64, bytes: &[u8]) -> HistoryEvent {
        HistoryEvent {
            id: id.to_owned(),
            time: HistoryTime {
                recorded_at_ns: at,
                valid_from_ns: Some(at),
                valid_until_ns: None,
            },
            source_bytes_base64: mneme_core::base64::encode(bytes),
            source_digest: format!(
                "sha256:{}",
                mneme_core::ContentDigest::of_source_bytes_with(
                    bytes,
                    mneme_core::HashAlgorithm::Sha256,
                )
                .to_hex()
            ),
            media_type: "text/plain".to_owned(),
        }
    }

    fn history() -> SyntheticHistory {
        SyntheticHistory {
            format: HISTORY_FORMAT.to_owned(),
            version: HISTORY_SCHEMA_VERSION,
            history_id: "history-1".to_owned(),
            scope: "project:cedar".to_owned(),
            description: "synthetic".to_owned(),
            events: vec![event("b", 20, b"beta"), event("a", 10, b"alpha")],
            expected_claims: vec![
                ExpectedClaim {
                    id: "claim-b".to_owned(),
                    label: ExpectedLabel::Unknown {
                        reason: "no complete label".to_owned(),
                    },
                    evidence: vec![ExpectedEvidence {
                        span: HistorySpan {
                            event_id: "a".to_owned(),
                            start: 0,
                            end: 4,
                        },
                        quote: Some("alpha".to_owned()),
                    }],
                },
                ExpectedClaim {
                    id: "claim-a".to_owned(),
                    label: ExpectedLabel::Known {
                        value: "alpha".to_owned(),
                    },
                    evidence: vec![],
                },
            ],
            questions: Vec::new(),
        }
    }

    #[test]
    fn valid_history_is_normalized_by_stable_identity() {
        let loaded = history().validate_and_normalize().expect("history");
        assert_eq!(loaded.events[0].id, "a");
        assert_eq!(loaded.events[1].id, "b");
        assert_eq!(loaded.expected_claims[0].id, "claim-a");
        assert_eq!(loaded.expected_claims[1].id, "claim-b");
    }

    #[test]
    fn unknown_and_unscored_labels_require_reasons() {
        let mut invalid = history();
        invalid.expected_claims[0].label = ExpectedLabel::Unknown {
            reason: " ".to_owned(),
        };
        assert!(invalid.validate_and_normalize().is_err());
        let mut invalid = history();
        invalid.expected_claims[0].label = ExpectedLabel::Unscored {
            reason: String::new(),
        };
        assert!(invalid.validate_and_normalize().is_err());
    }

    #[test]
    fn bad_bytes_digest_span_and_duplicate_ids_are_refused() {
        let mut bad_digest = history();
        bad_digest.events[0].source_digest = "sha256:bad".to_owned();
        assert!(bad_digest.validate_and_normalize().is_err());

        let mut bad_span = history();
        bad_span.expected_claims[0].evidence[0].span.end = 99;
        assert!(bad_span.validate_and_normalize().is_err());

        let mut duplicate = history();
        duplicate.events[1].id = "b".to_owned();
        assert!(duplicate.validate_and_normalize().is_err());

        let mut bad_scope = history();
        bad_scope.scope = "not-a-scope".to_owned();
        assert!(bad_scope.validate_and_normalize().is_err());
    }

    #[test]
    fn questions_require_a_declared_claim_and_a_usable_query() {
        let question = |id: &str, claim: &str| HistoryQuestion {
            id: id.to_owned(),
            claim_id: claim.to_owned(),
            subject: "alpha".to_owned(),
            predicate: "state".to_owned(),
            query: "alpha state".to_owned(),
            pattern: "alpha".to_owned(),
        };
        let mut valid = history();
        valid.questions = vec![
            question("question-b", "claim-a"),
            question("question-a", "claim-b"),
        ];
        let loaded = valid.validate_and_normalize().expect("history");
        assert_eq!(loaded.questions[0].id, "question-a");
        assert_eq!(loaded.questions[1].id, "question-b");

        let mut unknown_claim = history();
        unknown_claim.questions = vec![question("question-a", "claim-missing")];
        assert!(unknown_claim.validate_and_normalize().is_err());

        let mut duplicate = history();
        duplicate.questions = vec![
            question("question-a", "claim-a"),
            question("question-a", "claim-b"),
        ];
        assert!(duplicate.validate_and_normalize().is_err());

        let mut empty_pattern = history();
        let mut blank = question("question-a", "claim-a");
        blank.pattern = " ".to_owned();
        empty_pattern.questions = vec![blank];
        assert!(empty_pattern.validate_and_normalize().is_err());
    }
}
