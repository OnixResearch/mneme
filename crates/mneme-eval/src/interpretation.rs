//! Staged extraction, retrieval, and reading evaluation.
//!
//! Each stage is scored independently against an authored synthetic history.
//! A retrieval miss blocks reading attribution rather than being reported as a
//! reader failure, while an oracle-evidence run exposes reader failures without
//! changing retrieval. Citations are checked byte-for-byte against exact event
//! spans; a plausible quote or unrelated span never counts as support.
// Octet structural exception: domain-qualified names and macro-only imports are intentional
use serde::Deserialize;
/// The result of one independently scored evaluation stage.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StageStatus {
    Passed,
    Failed,
    Unscored,
}

impl StageStatus {
    /// Stable report name.
    pub const fn name(self) -> &'static str {
        match self {
            StageStatus::Passed => "passed",
            StageStatus::Failed => "failed",
            StageStatus::Unscored => "unscored",
        }
    }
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
    /// Bytes of retrieval context the case allows. A context that exceeds it is
    /// a failed retrieval, not a larger-memory win.
    pub context_budget_bytes: Option<u64>,
}
/// Extraction quality over known labels.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExtractionEvaluation {
    pub stage: StageResult,
    pub missing: std::collections::BTreeSet<String>,
    pub invalid: Vec<String>,
    /// Known claims for which extraction emitted a value the label contradicts.
    pub contradicted: std::collections::BTreeSet<String>,
}
/// Retrieval coverage of required evidence.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RetrievalEvaluation {
    pub stage: StageResult,
    pub missed: std::collections::BTreeSet<String>,
    /// Bytes of context the retrieval supplied.
    pub context_bytes: u64,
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

/// The stage inputs one evaluation scores.
struct StageInputs<'a> {
    extraction: &'a [ExtractionCandidate],
    retrieval: &'a [EvidenceCitation],
    answer: &'a ReaderAnswer,
    oracle_answer: Option<&'a ReaderAnswer>,
    context_budget_bytes: Option<u64>,
}

/// Evaluate one staged case against its authored history.
pub fn evaluate_case(
    history: &crate::receipts::SyntheticHistory,
    case: &StageCase,
) -> Result<CaseEvaluation, String> {
    let bytes = history_event_bytes(history)?;
    let inputs = StageInputs {
        extraction: &case.extraction,
        retrieval: &case.retrieval,
        answer: &case.answer,
        oracle_answer: case.oracle_answer.as_ref(),
        context_budget_bytes: case.context_budget_bytes,
    };
    evaluate_stages(history, &bytes, &inputs)
}

fn evaluate_stages(
    history: &crate::receipts::SyntheticHistory,
    bytes: &std::collections::BTreeMap<String, Vec<u8>>,
    inputs: &StageInputs<'_>,
) -> Result<CaseEvaluation, String> {
    let extraction = evaluate_extraction(history, bytes, inputs.extraction);
    let retrieval = evaluate_retrieval(
        history,
        bytes,
        inputs.retrieval,
        inputs.context_budget_bytes,
    );
    let reading = evaluate_reading(history, bytes, inputs.answer, &retrieval.missed)?;
    let oracle_context = oracle_evidence(history, bytes)?;
    let oracle_reading = inputs
        .oracle_answer
        .map(|answer| evaluate_reading(history, bytes, answer, &std::collections::BTreeSet::new()))
        .transpose()?;
    Ok(CaseEvaluation {
        extraction,
        retrieval,
        reading,
        oracle_context,
        oracle_reading,
    })
}

/// The reading verdict of one measured question.
///
/// It reuses the scorer's stage attribution and adds one distinction the
/// fixture-authored stage cases do not need: an `unknown` label is a scored
/// requirement that the reader answers unknown, because an unanswerable
/// question is a correct outcome rather than an unscored one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MeasuredReading {
    pub stage: StageResult,
    pub scored: bool,
    pub answer_correct: bool,
    pub citations_valid: bool,
    /// The label is unknown and the correct answer is an explicit unknown.
    pub expects_unknown: bool,
}

/// What one measured question hands the scorer.
///
/// `ingestion` is the record the runner committed, not a contestant: it lets a
/// run prove it committed what the history declares. `retrieval` holds only
/// citations derived from what production recall returned, and the answers are
/// the deterministic reader's own outputs.
pub struct MeasuredInputs<'a> {
    pub ingestion: &'a [ExtractionCandidate],
    pub retrieval: &'a [EvidenceCitation],
    pub answer: &'a ReaderAnswer,
    pub oracle_answer: &'a ReaderAnswer,
    pub context_budget_bytes: Option<u64>,
}

/// Stage verdicts of one measured question.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MeasuredEvaluation {
    pub ingestion: ExtractionEvaluation,
    pub retrieval: RetrievalEvaluation,
    pub reading: MeasuredReading,
    pub oracle_reading: MeasuredReading,
    pub oracle_context: Vec<EvidenceCitation>,
}

/// Evaluate one question whose stage inputs were produced, not authored.
pub fn evaluate_measured(
    history: &crate::receipts::SyntheticHistory,
    inputs: &MeasuredInputs<'_>,
) -> Result<MeasuredEvaluation, String> {
    let bytes = history_event_bytes(history)?;
    let stages = evaluate_stages(
        history,
        &bytes,
        &StageInputs {
            extraction: inputs.ingestion,
            retrieval: inputs.retrieval,
            answer: inputs.answer,
            oracle_answer: Some(inputs.oracle_answer),
            context_budget_bytes: inputs.context_budget_bytes,
        },
    )?;
    let reading = measured_reading(history, &bytes, inputs.answer, &stages.retrieval.missed)?;
    let oracle_reading = measured_reading(
        history,
        &bytes,
        inputs.oracle_answer,
        &std::collections::BTreeSet::new(),
    )?;
    Ok(MeasuredEvaluation {
        ingestion: stages.extraction,
        retrieval: stages.retrieval,
        reading,
        oracle_reading,
        oracle_context: stages.oracle_context,
    })
}

/// Read result scored independently from whether retrieval supplied evidence.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReaderAnswerEvaluation {
    pub reading: MeasuredReading,
}

/// Score one executed reader answer against a private expected claim.
///
/// This API does not construct the answer or pass any label to the reader. It
/// is called only after the adapter has returned and its citations have been
/// resolved against the exact visible context.
pub fn evaluate_reader_answer(
    history: &crate::receipts::SyntheticHistory,
    answer: &ReaderAnswer,
) -> Result<ReaderAnswerEvaluation, String> {
    let bytes = history_event_bytes(history)?;
    let reading = measured_reading(history, &bytes, answer, &std::collections::BTreeSet::new())?;
    Ok(ReaderAnswerEvaluation { reading })
}

/// Score the evidence actually retrieved, independently from the reader's
/// answer. This is the boundary used to distinguish retrieval misses from
/// reader failures in model experiments.
pub fn evaluate_reader_retrieval(
    history: &crate::receipts::SyntheticHistory,
    citations: &[EvidenceCitation],
    budget_bytes: Option<u64>,
) -> Result<RetrievalEvaluation, String> {
    let bytes = history_event_bytes(history)?;
    Ok(evaluate_retrieval(history, &bytes, citations, budget_bytes))
}

fn measured_reading(
    history: &crate::receipts::SyntheticHistory,
    bytes: &std::collections::BTreeMap<String, Vec<u8>>,
    answer: &ReaderAnswer,
    retrieval_missed: &std::collections::BTreeSet<String>,
) -> Result<MeasuredReading, String> {
    let claim = history
        .expected_claims
        .iter()
        .find(|claim| claim.id == answer.claim_id)
        .ok_or_else(|| format!("answer references unknown claim {}", answer.claim_id))?;
    match &claim.label {
        crate::receipts::ExpectedLabel::Unknown { .. } => Ok(unknown_reading(answer)),
        crate::receipts::ExpectedLabel::Unscored { reason } => Ok(MeasuredReading {
            stage: StageResult::unscored(format!("expected label is not scored: {reason}")),
            scored: false,
            answer_correct: false,
            citations_valid: false,
            expects_unknown: false,
        }),
        crate::receipts::ExpectedLabel::Known { value } => {
            if retrieval_missed.contains(&claim.id) {
                let miss = unscored_retrieval_miss(&claim.id);
                return Ok(MeasuredReading {
                    stage: miss.stage,
                    scored: miss.scored,
                    answer_correct: miss.answer_correct,
                    citations_valid: miss.citations_valid,
                    expects_unknown: false,
                });
            }
            Ok(measured_known_reading(bytes, claim, answer, value))
        }
    }
}

/// An unknown label is correct only when the reader answers unknown.
fn unknown_reading(answer: &ReaderAnswer) -> MeasuredReading {
    let is_unknown = answer.value.is_none();
    let is_unquoted = answer.citations.is_empty();
    let stage = if is_unknown && is_unquoted {
        StageResult::passed()
    } else {
        StageResult::failed(format!(
            "reader answered {:?} with {} citations for an unknown label; expected an explicit \
             unknown with no citations",
            answer.value,
            answer.citations.len()
        ))
    };
    MeasuredReading {
        stage,
        scored: true,
        answer_correct: is_unknown,
        citations_valid: is_unquoted,
        expects_unknown: true,
    }
}

fn measured_known_reading(
    bytes: &std::collections::BTreeMap<String, Vec<u8>>,
    claim: &crate::receipts::ExpectedClaim,
    answer: &ReaderAnswer,
    value: &str,
) -> MeasuredReading {
    let evaluated = evaluate_known_reading(bytes, claim, answer, value);
    MeasuredReading {
        stage: evaluated.stage,
        scored: evaluated.scored,
        answer_correct: evaluated.answer_correct,
        citations_valid: evaluated.citations_valid,
        expects_unknown: false,
    }
}
fn evaluate_extraction(
    history: &crate::receipts::SyntheticHistory,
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
    let findings = check_known_claims(history, bytes, candidates, &mut invalid);
    let stage = extraction_stage(&findings, &invalid);
    ExtractionEvaluation {
        stage,
        missing: findings.missing,
        invalid,
        contradicted: findings.contradicted,
    }
}

/// What extraction did against the history's known labels.
struct KnownClaimFindings {
    /// How many claims the history labels as known.
    known: usize,
    /// Known claims extraction did not support.
    missing: std::collections::BTreeSet<String>,
    /// Known claims extraction assigned a value the label contradicts.
    contradicted: std::collections::BTreeSet<String>,
}

/// Precision and support checks for extraction over the history's known labels.
///
/// A claim whose extracted value the label contradicts is appended to `invalid`
/// with the reason the caller reports.
fn check_known_claims(
    history: &crate::receipts::SyntheticHistory,
    bytes: &std::collections::BTreeMap<String, Vec<u8>>,
    candidates: &[ExtractionCandidate],
    invalid: &mut Vec<String>,
) -> KnownClaimFindings {
    let mut findings = KnownClaimFindings {
        known: 0,
        missing: std::collections::BTreeSet::new(),
        contradicted: std::collections::BTreeSet::new(),
    };
    for claim in &history.expected_claims {
        let crate::receipts::ExpectedLabel::Known { value } = &claim.label else {
            continue;
        };
        findings.known += 1;
        // An extractor that emits every possible value for a claim, or a value
        // the label contradicts, is a precision failure even when the right
        // candidate is present.
        let claim_values: std::collections::BTreeSet<&str> = candidates
            .iter()
            .filter(|candidate| candidate.claim_id == claim.id)
            .map(|candidate| candidate.value.as_str())
            .collect();
        if claim_values
            .iter()
            .any(|candidate| *candidate != value.as_str())
        {
            findings.contradicted.insert(claim.id.clone());
            invalid.push(format!(
                "{}: extraction assigned a value the expected label contradicts",
                claim.id
            ));
        }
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
            findings.missing.insert(claim.id.clone());
        }
    }
    findings
}

/// The stage result extraction's own findings imply.
fn extraction_stage(findings: &KnownClaimFindings, invalid: &[String]) -> StageResult {
    if !invalid.is_empty() {
        StageResult::failed(format!(
            "extraction produced invalid evidence: {}",
            invalid.join("; ")
        ))
    } else if !findings.missing.is_empty() {
        StageResult::failed(format!(
            "extraction missed known claims: {}",
            findings
                .missing
                .iter()
                .cloned()
                .collect::<Vec<_>>()
                .join(", ")
        ))
    } else if findings.known == 0 {
        StageResult::unscored("history has no known extraction labels")
    } else {
        StageResult::passed()
    }
}
fn evaluate_retrieval(
    history: &crate::receipts::SyntheticHistory,
    bytes: &std::collections::BTreeMap<String, Vec<u8>>,
    context: &[EvidenceCitation],
    budget_bytes: Option<u64>,
) -> RetrievalEvaluation {
    let mut known = 0_usize;
    let mut missed = std::collections::BTreeSet::new();
    let context_bytes = context.iter().fold(0_u64, |total, citation| {
        let span = citation
            .end
            .saturating_sub(citation.start)
            .saturating_add(1);
        total.saturating_add(span)
    });
    for claim in &history.expected_claims {
        if !matches!(claim.label, crate::receipts::ExpectedLabel::Known { .. }) {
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
    let over_budget = budget_bytes.filter(|limit| context_bytes > *limit);
    let stage = match over_budget {
        Some(limit) => StageResult::failed(format!(
            "retrieval context is {context_bytes} bytes, above the declared cap of {limit}"
        )),
        None if !missed.is_empty() => StageResult::failed(format!(
            "retrieval missed required evidence for: {}",
            missed.iter().cloned().collect::<Vec<_>>().join(", ")
        )),
        None if known == 0 => StageResult::unscored("history has no known retrieval labels"),
        None => StageResult::passed(),
    };
    RetrievalEvaluation {
        stage,
        missed,
        context_bytes,
    }
}
#[allow(unknown_lints)] // Octet structural exception: cohesive state-machine code; split tracked separately
fn evaluate_reading(
    history: &crate::receipts::SyntheticHistory,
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
        crate::receipts::ExpectedLabel::Unknown { reason }
        | crate::receipts::ExpectedLabel::Unscored { reason } => Ok(ReadingEvaluation {
            stage: StageResult::unscored(format!("expected label is not scored: {reason}")),
            scored: false,
            answer_correct: false,
            citations_valid: false,
        }),
        crate::receipts::ExpectedLabel::Known { value } => {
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
    claim: &crate::receipts::ExpectedClaim,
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
    claim: &crate::receipts::ExpectedClaim,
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

/// The authored evidence of every known claim, ready for an oracle replay.
///
/// The reader is run again with exactly these citations as its context, so an
/// oracle reading replays the deterministic reader rather than restating a
/// fixture answer.
pub fn oracle_evidence(
    history: &crate::receipts::SyntheticHistory,
    bytes: &std::collections::BTreeMap<String, Vec<u8>>,
) -> Result<Vec<EvidenceCitation>, String> {
    let mut context = Vec::with_capacity(history.expected_claims.len());
    for claim in &history.expected_claims {
        if !matches!(claim.label, crate::receipts::ExpectedLabel::Known { .. }) {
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
/// The exact decoded bytes of every history event, keyed by event id.
pub fn history_event_bytes(
    history: &crate::receipts::SyntheticHistory,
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

/// Whether one citation's span and quote are the exact bytes of its event.
///
/// This is the citation check the executed run reports as "every cited span
/// lies inside its source bytes"; a citation that fails it can never ground an
/// answer.
pub fn citation_is_exact(
    bytes: &std::collections::BTreeMap<String, Vec<u8>>,
    citation: &EvidenceCitation,
) -> bool {
    validate_citation(
        bytes,
        &citation.event_id,
        citation.start,
        citation.end,
        &citation.quote,
    )
    .is_ok()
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
    claim: &crate::receipts::ExpectedClaim,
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
    claim
        .evidence
        .iter()
        .any(|evidence| evidence_supports_citation(claim, evidence, &citation))
}

/// Whether one authored evidence span grounds a citation.
///
/// Lying inside the authored span is not enough: a one-byte fragment inside a
/// sentence-wide span would otherwise count as support. The citation must
/// either cover the authored span or carry the authored quote (or the expected
/// value) verbatim.
fn evidence_supports_citation(
    claim: &crate::receipts::ExpectedClaim,
    evidence: &crate::receipts::ExpectedEvidence,
    citation: &CitationSupport<'_>,
) -> bool {
    if evidence.span.event_id != citation.event_id {
        return false;
    }
    let is_covering = citation.start <= evidence.span.start && citation.end >= evidence.span.end;
    if is_covering {
        return true;
    }
    let is_within = evidence.span.start <= citation.start && citation.end <= evidence.span.end;
    if !is_within {
        return false;
    }
    match support_needle(claim, evidence) {
        Some(needle) => citation.quote.contains(needle),
        None => false,
    }
}

/// The authored bytes a citation must carry: the exact evidence quote, or the
/// expected value when the evidence span has no quote.
fn support_needle<'a>(
    claim: &'a crate::receipts::ExpectedClaim,
    evidence: &'a crate::receipts::ExpectedEvidence,
) -> Option<&'a str> {
    if let Some(quote) = evidence.quote.as_deref()
        && !quote.is_empty()
    {
        return Some(quote);
    }
    match &claim.label {
        crate::receipts::ExpectedLabel::Known { value } if !value.is_empty() => {
            Some(value.as_str())
        }
        crate::receipts::ExpectedLabel::Known { .. }
        | crate::receipts::ExpectedLabel::Unknown { .. }
        | crate::receipts::ExpectedLabel::Unscored { .. } => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn history() -> crate::receipts::SyntheticHistory {
        crate::receipts::SyntheticHistory {
            format: crate::receipts::HISTORY_FORMAT.to_owned(),
            version: crate::receipts::HISTORY_SCHEMA_VERSION,
            history_id: "history".to_owned(),
            scope: "project:cedar".to_owned(),
            description: "measured scoring".to_owned(),
            events: Vec::new(),
            expected_claims: vec![
                crate::receipts::ExpectedClaim {
                    id: "claim-known".to_owned(),
                    label: crate::receipts::ExpectedLabel::Known {
                        value: "SQLite".to_owned(),
                    },
                    evidence: Vec::new(),
                },
                crate::receipts::ExpectedClaim {
                    id: "claim-unknown".to_owned(),
                    label: crate::receipts::ExpectedLabel::Unknown {
                        reason: "no authored value".to_owned(),
                    },
                    evidence: Vec::new(),
                },
                crate::receipts::ExpectedClaim {
                    id: "claim-unscored".to_owned(),
                    label: crate::receipts::ExpectedLabel::Unscored {
                        reason: "outside deterministic scoring".to_owned(),
                    },
                    evidence: Vec::new(),
                },
            ],
            questions: Vec::new(),
        }
    }

    fn measured(claim_id: &str, value: Option<&str>) -> MeasuredReading {
        let history = history();
        let bytes = history_event_bytes(&history).expect("event bytes");
        let answer = ReaderAnswer {
            claim_id: claim_id.to_owned(),
            value: value.map(str::to_owned),
            citations: Vec::new(),
        };
        measured_reading(
            &history,
            &bytes,
            &answer,
            &std::collections::BTreeSet::new(),
        )
        .expect("reading")
    }

    #[test]
    fn an_unknown_label_is_correct_only_as_an_explicit_unknown() {
        let correct = measured("claim-unknown", None);
        assert!(correct.scored);
        assert!(correct.expects_unknown);
        assert_eq!(correct.stage.status, StageStatus::Passed);
        let wrong = measured("claim-unknown", Some("Dana"));
        assert_eq!(wrong.stage.status, StageStatus::Failed);
        assert!(!wrong.answer_correct);
    }

    #[test]
    fn unscored_labels_never_score() {
        let reading = measured("claim-unscored", None);
        assert!(!reading.scored);
        assert_eq!(reading.stage.status, StageStatus::Unscored);
    }

    #[test]
    fn a_known_label_needs_the_value_and_a_supporting_citation() {
        let wrong = measured("claim-known", Some("WAL"));
        assert_eq!(wrong.stage.status, StageStatus::Failed);
        assert!(!wrong.answer_correct);
        let uncited = measured("claim-known", Some("SQLite"));
        assert_eq!(uncited.stage.status, StageStatus::Failed);
        assert!(uncited.answer_correct);
        assert!(!uncited.citations_valid);
    }
}
