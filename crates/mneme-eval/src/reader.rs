//! The known-pattern contract reader used by authored-ingestion evaluation.
//!
//! This is intentionally not an extraction-quality reader: it receives the
//! expected pattern as part of its contract and checks whether retrieval
//! supplied that pattern. Model experiments use [`experiment`] and receive a
//! visible question with context but no expected label or answer.
//!
//! 1. Take the best-ranked claim candidate whose subject is the asked entity,
//!    whose predicate is the asked predicate, whose lifecycle is `accepted`,
//!    whose stance is `affirm`, and whose rendered text contains the exact
//!    value pattern the question declares. The answer is that pattern and the
//!    citation is the claim's first attributed evidence span.
//! 2. Otherwise take the best-ranked source excerpt whose exact text contains
//!    the same pattern. The citation is the pattern's own span inside that
//!    excerpt.
//! 3. Otherwise answer an explicit unknown with no value and no citation.
//!
//! Each rule is deterministic: the only ordering used is the order recall
//! returned, and the only comparison is an exact byte substring.

/// Stable identity written into every authored-ingestion run manifest.
pub const IDENTITY: &str = "mneme-known-pattern-contract";
/// Reader rule revision. Bump it whenever a rule above changes.
pub const REVISION: &str = "1";
/// The rules above, digested into every authored-ingestion manifest.
pub const INSTRUCTIONS: &str = "answer rule 1: best-ranked accepted affirm claim about the asked \
subject and predicate whose text contains the question's exact pattern; cite its first \
attributed evidence span. answer rule 2: otherwise the best-ranked source excerpt whose exact \
text contains the pattern; cite the pattern span inside it. answer rule 3: otherwise unknown, \
with no value and no citation. This known-pattern contract receives the fixture-authored \
expected pattern; it is not a reader-quality experiment.";

/// Bounded model-backed reader and source-only extractor experiments.
pub mod experiment;

/// Where one context item came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A retained claim with its lifecycle and evidence attribution.
    Claim,
    /// An exact excerpt of one retained source revision.
    Excerpt,
    /// Anything else recall returned, such as a typed field or structured row.
    Other,
}

/// The exact source bytes an item may cite.
#[derive(Clone, Copy, Debug)]
pub struct Attribution<'a> {
    /// History event the span belongs to.
    pub event_id: &'a str,
    /// Inclusive byte span inside `bytes`.
    pub span: mneme_core::SourceSpan,
    /// Exact retained bytes of the whole event.
    pub bytes: &'a [u8],
}

/// One retrieved context item with its attribution.
#[derive(Clone, Debug)]
pub struct ContextItem<'a> {
    pub kind: Kind,
    pub text: &'a str,
    /// Retained subject entity, for a claim.
    pub entity: Option<mneme_core::RecordId>,
    /// Retained predicate, for a claim.
    pub predicate: Option<&'a str>,
    pub lifecycle: Option<&'a str>,
    pub stance: Option<&'a str>,
    /// Where the item can be cited, when recall retained exact bytes for it.
    pub attribution: Option<Attribution<'a>>,
}

/// One question put to the reader.
#[derive(Clone, Copy, Debug)]
pub struct Question<'a> {
    /// The expected claim the question is scored against.
    pub claim_id: &'a str,
    /// Retained subject entity the question asks about.
    pub subject: mneme_core::RecordId,
    pub predicate: &'a str,
    /// Exact value pattern the question declares.
    pub pattern: &'a str,
}

/// The reader's manifest identity, including the digest of its instructions.
#[allow(unknown_lints, usize_in_public_api)] // mirrors ReaderDescriptor::context_budget_bytes, the manifest field this constructor fills
pub fn descriptor(context_budget_bytes: usize) -> crate::runmanifest::ReaderDescriptor {
    crate::runmanifest::ReaderDescriptor {
        identity: IDENTITY.to_owned(),
        source_revision: REVISION.to_owned(),
        instructions_digest: format!(
            "sha256:{}",
            mneme_core::ContentDigest::of_source_bytes_with(
                INSTRUCTIONS.as_bytes(),
                mneme_core::HashAlgorithm::Sha256,
            )
            .to_hex()
        ),
        model_configuration_digest: None,
        context_budget_bytes,
        temperature: "0".to_owned(),
    }
}

/// Answer one question from the context recall returned.
///
/// The claim rule is tried over the whole ranked context before the excerpt
/// rule, so a retained accepted claim outranks an excerpt of its own source.
pub fn answer(
    question: &Question<'_>,
    context: &[ContextItem<'_>],
) -> Result<crate::interpretation::ReaderAnswer, String> {
    if question.pattern.is_empty() {
        return Err("the reader needs a non-empty value pattern".to_owned());
    }
    for item in context {
        if let Some(answer) = claim_answer(question, item)? {
            return Ok(answer);
        }
    }
    for item in context {
        if let Some(answer) = excerpt_answer(question, item)? {
            return Ok(answer);
        }
    }
    Ok(crate::interpretation::ReaderAnswer {
        claim_id: question.claim_id.to_owned(),
        value: None,
        citations: Vec::new(),
    })
}

/// Rule 1: a retained accepted claim about the asked subject and predicate.
fn claim_answer(
    question: &Question<'_>,
    item: &ContextItem<'_>,
) -> Result<Option<crate::interpretation::ReaderAnswer>, String> {
    if item.kind != Kind::Claim
        || item.entity != Some(question.subject)
        || item.predicate != Some(question.predicate)
        || item.lifecycle != Some("accepted")
        || item.stance != Some("affirm")
        || !item.text.contains(question.pattern)
    {
        return Ok(None);
    }
    let Some(attribution) = item.attribution else {
        // A claim without attributed bytes cannot ground a citation, so it is
        // not an answer the excerpt rule may not already support.
        return Ok(None);
    };
    Ok(Some(cited_answer(question, attribution.span, attribution)?))
}

/// Rule 2: an exact excerpt containing the pattern.
fn excerpt_answer(
    question: &Question<'_>,
    item: &ContextItem<'_>,
) -> Result<Option<crate::interpretation::ReaderAnswer>, String> {
    if item.kind != Kind::Excerpt {
        return Ok(None);
    }
    let Some(attribution) = item.attribution else {
        return Ok(None);
    };
    let Some(offset) = item.text.find(question.pattern) else {
        return Ok(None);
    };
    require_exact_excerpt(attribution, item.text)?;
    let length = u64::try_from(question.pattern.len())
        .map_err(|_| "the value pattern is too long".to_owned())?;
    let offset = u64::try_from(offset).map_err(|_| "the excerpt offset is too large".to_owned())?;
    let start = attribution
        .span
        .start()
        .checked_add(offset)
        .ok_or_else(|| "the pattern span overflows the excerpt".to_owned())?;
    let end = start
        .checked_add(length)
        .and_then(|end| end.checked_sub(1))
        .ok_or_else(|| "the pattern span overflows the excerpt".to_owned())?;
    let span = mneme_core::SourceSpan::new(start, end)
        .map_err(|error| format!("the pattern span is invalid: {error}"))?;
    Ok(Some(cited_answer(question, span, attribution)?))
}

/// Whether an excerpt item's text is exactly the bytes its span covers.
///
/// A truncated or re-rendered item would shift every offset, so the reader
/// refuses it instead of citing bytes it never saw.
fn require_exact_excerpt(attribution: Attribution<'_>, text: &str) -> Result<(), String> {
    let start = usize::try_from(attribution.span.start())
        .map_err(|_| "the excerpt span is too large".to_owned())?;
    let end = usize::try_from(attribution.span.end())
        .ok()
        .and_then(|end| end.checked_add(1))
        .filter(|end| *end <= attribution.bytes.len());
    let Some(end) = end else {
        return Err("the excerpt span is outside its source bytes".to_owned());
    };
    let Some(covered) = attribution.bytes.get(start..end) else {
        return Err("the excerpt span is outside its source bytes".to_owned());
    };
    if covered != text.as_bytes() {
        return Err("the excerpt text is not the exact bytes of its span".to_owned());
    }
    Ok(())
}

/// The answer value is the question's pattern, cited at `span`.
fn cited_answer(
    question: &Question<'_>,
    span: mneme_core::SourceSpan,
    attribution: Attribution<'_>,
) -> Result<crate::interpretation::ReaderAnswer, String> {
    let quote = exact_quote(attribution.bytes, span)?;
    Ok(crate::interpretation::ReaderAnswer {
        claim_id: question.claim_id.to_owned(),
        value: Some(question.pattern.to_owned()),
        citations: vec![crate::interpretation::EvidenceCitation {
            claim_id: question.claim_id.to_owned(),
            event_id: attribution.event_id.to_owned(),
            start: span.start(),
            end: span.end(),
            quote,
        }],
    })
}

/// The exact UTF-8 bytes of one span.
fn exact_quote(bytes: &[u8], span: mneme_core::SourceSpan) -> Result<String, String> {
    let start =
        usize::try_from(span.start()).map_err(|_| "the span start is too large".to_owned())?;
    let end = usize::try_from(span.end())
        .ok()
        .and_then(|end| end.checked_add(1))
        .filter(|end| *end <= bytes.len() && *end > start);
    let Some(end) = end else {
        return Err("the span is outside its source bytes".to_owned());
    };
    let Some(covered) = bytes.get(start..end) else {
        return Err("the span is outside its source bytes".to_owned());
    };
    String::from_utf8(covered.to_vec()).map_err(|_| "the cited bytes are not UTF-8".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    const BYTES: &[u8] = b"The Cedar project uses SQLite.";

    fn question() -> Question<'static> {
        Question {
            claim_id: "claim-storage",
            subject: mneme_core::RecordId::from_bytes([0x10; 16]),
            predicate: "storage",
            pattern: "SQLite",
        }
    }

    fn excerpt(text: &'static str, start: u64, end: u64) -> ContextItem<'static> {
        ContextItem {
            kind: Kind::Excerpt,
            text,
            entity: None,
            predicate: None,
            lifecycle: None,
            stance: None,
            attribution: Some(Attribution {
                event_id: "event-01",
                span: mneme_core::SourceSpan::new(start, end).expect("span"),
                bytes: BYTES,
            }),
        }
    }

    #[test]
    fn an_excerpt_answers_with_the_pattern_span() {
        let item = excerpt("SQLite.", 23, 29);
        let answer = answer(&question(), &[item]).expect("answer");
        assert_eq!(answer.value.as_deref(), Some("SQLite"));
        assert_eq!(answer.citations.len(), 1);
        assert_eq!(answer.citations[0].start, 23);
        assert_eq!(answer.citations[0].end, 28);
        assert_eq!(answer.citations[0].quote, "SQLite");
    }

    #[test]
    fn an_accepted_claim_outranks_an_excerpt() {
        let claim = ContextItem {
            kind: Kind::Claim,
            text: "storage SQLite Cedar evaluation-runner",
            entity: Some(mneme_core::RecordId::from_bytes([0x10; 16])),
            predicate: Some("storage"),
            lifecycle: Some("accepted"),
            stance: Some("affirm"),
            attribution: Some(Attribution {
                event_id: "event-01",
                span: mneme_core::SourceSpan::new(23, 28).expect("span"),
                bytes: BYTES,
            }),
        };
        let answer = answer(&question(), &[excerpt("SQLite.", 23, 29), claim]).expect("answer");
        assert_eq!(answer.value.as_deref(), Some("SQLite"));
        assert_eq!(answer.citations[0].start, 23);
    }

    #[test]
    fn unsupported_or_mismatched_context_answers_unknown() {
        let proposal = ContextItem {
            kind: Kind::Claim,
            text: "storage SQLite Cedar evaluation-runner",
            entity: Some(mneme_core::RecordId::from_bytes([0x10; 16])),
            predicate: Some("storage"),
            lifecycle: Some("proposed"),
            stance: Some("affirm"),
            attribution: None,
        };
        assert!(answer(&question(), &[]).expect("empty").value.is_none());
        assert!(
            answer(&question(), &[proposal])
                .expect("proposal")
                .value
                .is_none()
        );
        assert!(
            answer(&question(), &[excerpt("The Cedar project uses.", 0, 22)])
                .expect("other")
                .value
                .is_none()
        );
    }

    #[test]
    fn a_re_rendered_excerpt_is_refused() {
        let item = excerpt("SQLite", 0, 6);
        assert!(answer(&question(), &[item]).is_err());
    }
}
