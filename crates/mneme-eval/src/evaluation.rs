//! Staged extraction, retrieval, and reading evaluation.
//!
//! Each stage is scored independently against an authored synthetic history.
//! A retrieval miss blocks reading attribution rather than being reported as a
//! reader failure, while an oracle-evidence run exposes reader failures without
//! changing retrieval. Citations are checked byte-for-byte against exact event
//! spans; a plausible quote or unrelated span never counts as support.
#![allow(path_segment_repetition)] // Octet structural exception: domain-qualified names and macro-only imports are intentional
use serde::Deserialize;
/// The result of one independently scored evaluation stage.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StageStatus {
    Passed,
    Failed,
    Unscored,
}
/// A stage result with an optional concrete reason.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StageResult {
    pub status: StageStatus,
    pub reason: Option<String>,
}
impl StageResult {
    fn passed() -> Self {
        StageResult {
            status: StageStatus::Passed,
            reason: None,
        }
    }
    fn failed(reason: impl Into<String>) -> Self {
        StageResult {
            status: StageStatus::Failed,
            reason: Some(reason.into()),
        }
    }
    fn unscored(reason: impl Into<String>) -> Self {
        StageResult {
            status: StageStatus::Unscored,
            reason: Some(reason.into()),
        }
    }
}
/// One evidence-bearing citation in a fixture or reader answer.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct EvidenceCitation {
    pub claim_id: String,
    pub event_id: String,
    /// Inclusive byte offset in the exact event source.
    pub start: u64,
    /// Inclusive byte offset in the exact event source.
    pub end: u64,
    pub quote: String,
}
/// One extraction candidate and the value it attributes.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ExtractionCandidate {
    pub claim_id: String,
    pub value: String,
    pub event_id: String,
    pub start: u64,
    pub end: u64,
    pub quote: String,
}
/// A reader answer and its citations.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ReaderAnswer {
    pub claim_id: String,
    pub value: Option<String>,
    #[serde(default = "Vec::new")]
    pub citations: Vec<EvidenceCitation>,
}
/// One authored stage-evaluation case.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct StageCase {
    pub history_file: String,
    #[serde(default = "Vec::new")]
    pub extraction: Vec<ExtractionCandidate>,
    #[serde(default = "Vec::new")]
    pub retrieval: Vec<EvidenceCitation>,
    pub answer: ReaderAnswer,
    pub oracle_answer: Option<ReaderAnswer>,
}
/// Extraction quality over known labels.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExtractionEvaluation {
    pub stage: StageResult,
    pub missing: std::collections::BTreeSet<String>,
    pub invalid: Vec<String>,
}
/// Retrieval coverage of required evidence.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RetrievalEvaluation {
    pub stage: StageResult,
    pub missed: std::collections::BTreeSet<String>,
}
/// Reading quality under the supplied retrieval context or oracle evidence.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReadingEvaluation {
    pub stage: StageResult,
    pub scored: bool,
    pub answer_correct: bool,
    pub citations_valid: bool,
}
/// All independently attributed stage results for one fixture case.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CaseEvaluation {
    pub extraction: ExtractionEvaluation,
    pub retrieval: RetrievalEvaluation,
    pub reading: ReadingEvaluation,
    pub oracle_context: Vec<EvidenceCitation>,
    pub oracle_reading: Option<ReadingEvaluation>,
}
/// Evaluate one staged case against its authored history.
pub fn evaluate_case(
    history: &crate::history::SyntheticHistory,
    case: &StageCase,
) -> Result<CaseEvaluation, String> {
    let bytes = event_bytes(history)?;
    let extraction = evaluate_extraction(history, &bytes, &case.extraction);
    let retrieval = evaluate_retrieval(history, &bytes, &case.retrieval);
    let reading = evaluate_reading(history, &bytes, &case.answer, &retrieval.missed)?;
    let oracle_context = oracle_context(history, &bytes)?;
    let oracle_reading = case
        .oracle_answer
        .as_ref()
        .map(|answer| evaluate_reading(history, &bytes, answer, &std::collections::BTreeSet::new()))
        .transpose()?;
    Ok(CaseEvaluation {
        extraction,
        retrieval,
        reading,
        oracle_context,
        oracle_reading,
    })
}
fn evaluate_extraction(
    history: &crate::history::SyntheticHistory,
    bytes: &std::collections::BTreeMap<String, Vec<u8>>,
    candidates: &[ExtractionCandidate],
) -> ExtractionEvaluation {
    let mut invalid = Vec::with_capacity(candidates.len());
    for candidate in candidates {
        if let Err(reason) = validate_citation(
            bytes,
            &candidate.event_id,
            candidate.start,
            candidate.end,
            &candidate.quote,
        ) {
            invalid.push(format!("{}: {reason}", candidate.claim_id));
        }
    }
    let mut missing = std::collections::BTreeSet::new();
    let mut known = 0_usize;
    for claim in &history.expected_claims {
        let crate::history::ExpectedLabel::Known { value } = &claim.label else {
            continue;
        };
        known += 1;
        let is_supported = candidates.iter().any(|candidate| {
            candidate.claim_id == claim.id
                && &candidate.value == value
                && citation_supports_claim(
                    bytes,
                    claim,
                    CitationSupport {
                        claim_id: &candidate.claim_id,
                        event_id: &candidate.event_id,
                        start: candidate.start,
                        end: candidate.end,
                        quote: &candidate.quote,
                    },
                )
        });
        if !is_supported {
            missing.insert(claim.id.clone());
        }
    }
    let stage = if !invalid.is_empty() {
        StageResult::failed(format!(
            "extraction produced invalid evidence: {}",
            invalid.join("; ")
        ))
    } else if !missing.is_empty() {
        StageResult::failed(format!(
            "extraction missed known claims: {}",
            missing.iter().cloned().collect::<Vec<_>>().join(", ")
        ))
    } else if known == 0 {
        StageResult::unscored("history has no known extraction labels")
    } else {
        StageResult::passed()
    };
    ExtractionEvaluation {
        stage,
        missing,
        invalid,
    }
}
fn evaluate_retrieval(
    history: &crate::history::SyntheticHistory,
    bytes: &std::collections::BTreeMap<String, Vec<u8>>,
    context: &[EvidenceCitation],
) -> RetrievalEvaluation {
    let mut known = 0_usize;
    let mut missed = std::collections::BTreeSet::new();
    for claim in &history.expected_claims {
        if !matches!(claim.label, crate::history::ExpectedLabel::Known { .. }) {
            continue;
        }
        known += 1;
        let is_covered = context.iter().any(|citation| {
            citation_supports_claim(
                bytes,
                claim,
                CitationSupport {
                    claim_id: &citation.claim_id,
                    event_id: &citation.event_id,
                    start: citation.start,
                    end: citation.end,
                    quote: &citation.quote,
                },
            )
        });
        if !is_covered {
            missed.insert(claim.id.clone());
        }
    }
    let stage = if !missed.is_empty() {
        StageResult::failed(format!(
            "retrieval missed required evidence for: {}",
            missed.iter().cloned().collect::<Vec<_>>().join(", ")
        ))
    } else if known == 0 {
        StageResult::unscored("history has no known retrieval labels")
    } else {
        StageResult::passed()
    };
    RetrievalEvaluation { stage, missed }
}
#[allow(unknown_lints)] // Octet structural exception: cohesive state-machine code; split tracked separately
fn evaluate_reading(
    history: &crate::history::SyntheticHistory,
    bytes: &std::collections::BTreeMap<String, Vec<u8>>,
    answer: &ReaderAnswer,
    retrieval_missed: &std::collections::BTreeSet<String>,
) -> Result<ReadingEvaluation, String> {
    let claim = history
        .expected_claims
        .iter()
        .find(|claim| claim.id == answer.claim_id)
        .ok_or_else(|| format!("answer references unknown claim {}", answer.claim_id))?;
    match &claim.label {
        crate::history::ExpectedLabel::Unknown { reason }
        | crate::history::ExpectedLabel::Unscored { reason } => Ok(ReadingEvaluation {
            stage: StageResult::unscored(format!("expected label is not scored: {reason}")),
            scored: false,
            answer_correct: false,
            citations_valid: false,
        }),
        crate::history::ExpectedLabel::Known { value } => {
            if retrieval_missed.contains(&claim.id) {
                return Ok(unscored_retrieval_miss(&claim.id));
            }
            Ok(evaluate_known_reading(bytes, claim, answer, value))
        }
    }
}

fn unscored_retrieval_miss(claim_id: &str) -> ReadingEvaluation {
    ReadingEvaluation {
        stage: StageResult::unscored(format!(
            "reading is not scored because retrieval missed claim {claim_id}"
        )),
        scored: false,
        answer_correct: false,
        citations_valid: false,
    }
}

fn evaluate_known_reading(
    bytes: &std::collections::BTreeMap<String, Vec<u8>>,
    claim: &crate::history::ExpectedClaim,
    answer: &ReaderAnswer,
    value: &str,
) -> ReadingEvaluation {
    let is_answer_correct = answer.value.as_deref() == Some(value);
    let (is_citations_valid, citation_failures) = validate_reading_citations(bytes, claim, answer);
    let stage = if !is_answer_correct {
        StageResult::failed(format!(
            "reader answered {:?}; expected {}",
            answer.value, value
        ))
    } else if !is_citations_valid {
        StageResult::failed(format!(
            "reader citations do not support the answer: {}",
            citation_failures.join("; ")
        ))
    } else {
        StageResult::passed()
    };
    ReadingEvaluation {
        stage,
        scored: true,
        answer_correct: is_answer_correct,
        citations_valid: is_citations_valid,
    }
}

fn validate_reading_citations(
    bytes: &std::collections::BTreeMap<String, Vec<u8>>,
    claim: &crate::history::ExpectedClaim,
    answer: &ReaderAnswer,
) -> (bool, Vec<String>) {
    let mut is_valid = true;
    let mut failures = Vec::with_capacity(answer.citations.len());
    for citation in &answer.citations {
        if let Err(reason) = validate_citation(
            bytes,
            &citation.event_id,
            citation.start,
            citation.end,
            &citation.quote,
        ) {
            is_valid = false;
            failures.push(reason);
            continue;
        }
        if !citation_supports_claim(
            bytes,
            claim,
            CitationSupport {
                claim_id: &citation.claim_id,
                event_id: &citation.event_id,
                start: citation.start,
                end: citation.end,
                quote: &citation.quote,
            },
        ) {
            is_valid = false;
            failures.push(format!(
                "citation for {} does not support the claim",
                citation.claim_id
            ));
        }
    }
    let has_support = answer.citations.iter().any(|citation| {
        citation_supports_claim(
            bytes,
            claim,
            CitationSupport {
                claim_id: &citation.claim_id,
                event_id: &citation.event_id,
                start: citation.start,
                end: citation.end,
                quote: &citation.quote,
            },
        )
    });
    if answer.citations.is_empty() {
        is_valid = false;
        failures.push("answer has no citations".to_owned());
    } else if !has_support {
        is_valid = false;
    }
    (is_valid, failures)
}

fn oracle_context(
    history: &crate::history::SyntheticHistory,
    bytes: &std::collections::BTreeMap<String, Vec<u8>>,
) -> Result<Vec<EvidenceCitation>, String> {
    let mut context = Vec::with_capacity(history.expected_claims.len());
    for claim in &history.expected_claims {
        if !matches!(claim.label, crate::history::ExpectedLabel::Known { .. }) {
            continue;
        }
        for evidence in &claim.evidence {
            let source = bytes.get(&evidence.span.event_id).ok_or_else(|| {
                format!(
                    "expected claim {} cites missing event {}",
                    claim.id, evidence.span.event_id
                )
            })?;
            let start = usize::try_from(evidence.span.start)
                .map_err(|_| "expected span start is too large".to_owned())?;
            let end = usize::try_from(evidence.span.end)
                .ok()
                .and_then(|end| end.checked_add(1))
                .filter(|end| *end <= source.len())
                .ok_or_else(|| "expected span is outside source bytes".to_owned())?;
            let quote = String::from_utf8(source[start..end].to_vec())
                .map_err(|_| "expected span is not UTF-8".to_owned())?;
            context.push(EvidenceCitation {
                claim_id: claim.id.clone(),
                event_id: evidence.span.event_id.clone(),
                start: evidence.span.start,
                end: evidence.span.end,
                quote,
            });
        }
    }
    Ok(context)
}
fn event_bytes(
    history: &crate::history::SyntheticHistory,
) -> Result<std::collections::BTreeMap<String, Vec<u8>>, String> {
    history
        .events
        .iter()
        .map(|event| {
            let bytes = mneme_core::base64::decode(&event.source_bytes_base64)
                .map_err(|error| format!("event {} has invalid base64: {error}", event.id))?;
            Ok((event.id.clone(), bytes))
        })
        .collect()
}
fn validate_citation(
    bytes: &std::collections::BTreeMap<String, Vec<u8>>,
    event_id: &str,
    start: u64,
    end: u64,
    quote: &str,
) -> Result<(), String> {
    let source = bytes
        .get(event_id)
        .ok_or_else(|| format!("citation references missing event {event_id}"))?;
    if end < start {
        return Err("citation span is inverted".to_owned());
    }
    let start = usize::try_from(start).map_err(|_| "citation start is too large".to_owned())?;
    let end = usize::try_from(end)
        .ok()
        .and_then(|end| end.checked_add(1))
        .filter(|end| *end <= source.len())
        .ok_or_else(|| "citation span is outside source bytes".to_owned())?;
    if quote.as_bytes() != &source[start..end] {
        return Err(format!(
            "citation quote does not match exact bytes in {event_id}"
        ));
    }
    Ok(())
}
struct CitationSupport<'a> {
    claim_id: &'a str,
    event_id: &'a str,
    start: u64,
    end: u64,
    quote: &'a str,
}

fn citation_supports_claim(
    bytes: &std::collections::BTreeMap<String, Vec<u8>>,
    claim: &crate::history::ExpectedClaim,
    citation: CitationSupport<'_>,
) -> bool {
    if citation.claim_id != claim.id {
        return false;
    }
    if validate_citation(
        bytes,
        citation.event_id,
        citation.start,
        citation.end,
        citation.quote,
    )
    .is_err()
    {
        return false;
    }
    claim.evidence.iter().any(|evidence| {
        evidence.span.event_id == citation.event_id
            && evidence.span.start <= citation.start
            && citation.end <= evidence.span.end
    })
}
