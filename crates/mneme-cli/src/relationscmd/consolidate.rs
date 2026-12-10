//! Tier 3 neighborhood-pair relation consolidation (`OnixResearch/mneme#82`, `#71`).
//!
//! Classifies candidate document pairs surfaced by Tier 1/2 using a strictly closed
//! 6-relation vocabulary (`extends`, `contradicts`, `supports`, `supersedes`,
//! `implements`, `same_concept`), pinning every emitted quote verbatim against the
//! committed source document bytes through `mneme_consolidation::spanpin`.
//! Every emitted proposal carries `status = proposed`; nothing here auto-promotes.

use sha2::Digest as _;

use super::extract::{
    DocumentInput, ProposedRelation, deterministic_record_id, deterministic_revision_id,
};

/// Default maximum candidate pairs evaluated in one bounded Tier 3 pass.
pub(crate) const DEFAULT_MAX_PAIRS: usize = 16;
/// Hard ceiling on candidate pairs per run to prevent quadratic blowups.
pub(crate) const HARD_MAX_PAIRS: usize = 256;

/// Strictly closed Tier 3 semantic relation vocabulary.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
// Tier 3 relation consolidation only permits these six semantic edge types.
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub(crate) enum SemanticRelationKind {
    Extends,
    Contradicts,
    Supports,
    Supersedes,
    Implements,
    SameConcept,
}

impl SemanticRelationKind {
    /// Canonical snake_case relation-type symbol.
    #[must_use]
    pub(crate) const fn name(self) -> &'static str {
        match self {
            Self::Extends => "extends",
            Self::Contradicts => "contradicts",
            Self::Supports => "supports",
            Self::Supersedes => "supersedes",
            Self::Implements => "implements",
            Self::SameConcept => "same_concept",
        }
    }

    /// Parse a strict closed-vocabulary relation name, rejecting anything outside the 6 kinds.
    #[must_use]
    pub(crate) fn parse(raw: &str) -> Option<Self> {
        match raw.trim() {
            "extends" => Some(Self::Extends),
            "contradicts" => Some(Self::Contradicts),
            "supports" => Some(Self::Supports),
            "supersedes" => Some(Self::Supersedes),
            "implements" => Some(Self::Implements),
            "same_concept" => Some(Self::SameConcept),
            _ => None,
        }
    }
}

/// One candidate pair of committed documents surfaced by Tier 1/2.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct CandidatePair {
    pub(crate) left_index: usize,
    pub(crate) right_index: usize,
}

/// One verbatim-grounded Tier 3 relation proposal (strictly `proposed`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct PairProposal {
    pub(crate) kind: SemanticRelationKind,
    pub(crate) from_entity: mneme_core::RecordId,
    pub(crate) to_entity: mneme_core::RecordId,
    pub(crate) source_document: mneme_core::RecordId,
    pub(crate) source_revision_id: Option<mneme_core::RecordId>,
    pub(crate) source_revision_rev: Option<mneme_core::RevisionId>,
    pub(crate) source_span: mneme_core::SourceSpan,
    pub(crate) pinned_start: usize,
    pub(crate) pinned_end: usize,
    pub(crate) quote: String,
    pub(crate) relation: ProposedRelation,
}

/// Content-free diagnostic explaining why a candidate Tier 3 model/pair item was rejected.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct PairRejection {
    pub(crate) pair_index: usize,
    pub(crate) code: String,
    pub(crate) detail: String,
}

/// Result of one bounded Tier 3 neighborhood-pair consolidation pass.
#[derive(Clone, Debug, Default)]
pub(crate) struct PairConsolidationOutcome {
    pub(crate) mode: &'static str,
    pub(crate) pairs_considered: usize,
    pub(crate) proposals: Vec<PairProposal>,
    pub(crate) rejections: Vec<PairRejection>,
}

/// Collect bounded, canonically ordered document candidate pairs from Tier 1 relations
/// and optional Tier 2 shared-endpoint entity pairs.
#[must_use]
pub(crate) fn collect_candidate_pairs(
    documents: &[DocumentInput],
    tier1_relations: &[ProposedRelation],
    extra_entity_pairs: &[(mneme_core::RecordId, mneme_core::RecordId)],
    max_pairs: usize,
) -> Vec<CandidatePair> {
    let bound = max_pairs.min(HARD_MAX_PAIRS);
    if bound == 0 || documents.len() < 2 {
        return Vec::new();
    }

    let mut index_by_entity = std::collections::BTreeMap::new();
    for (idx, doc) in documents.iter().enumerate() {
        index_by_entity.entry(doc.entity_id).or_insert(idx);
    }

    let mut pairs = std::collections::BTreeSet::new();
    let mut by_shared_target: std::collections::BTreeMap<mneme_core::RecordId, Vec<usize>> =
        std::collections::BTreeMap::new();

    for rel in tier1_relations {
        if let (Some(&left), Some(&right)) =
            (index_by_entity.get(&rel.from), index_by_entity.get(&rel.to))
            && left != right
        {
            pairs.insert(canonical_pair(left, right));
        } else if let Some(&doc_idx) = index_by_entity.get(&rel.from)
            && matches!(
                rel.relation_type.as_str(),
                "links_repo" | "cites_arxiv" | "cites_doi" | "authored_by" | "mentions"
            )
        {
            by_shared_target.entry(rel.to).or_default().push(doc_idx);
        }
    }

    for mut members in by_shared_target.into_values() {
        members.sort_unstable();
        members.dedup();
        for (offset, &left) in members.iter().enumerate() {
            for &right in members.iter().skip(offset.saturating_add(1)) {
                pairs.insert(canonical_pair(left, right));
                if pairs.len() >= bound.saturating_mul(4) {
                    break;
                }
            }
        }
    }

    for &(from, to) in extra_entity_pairs {
        if let (Some(&left), Some(&right)) = (index_by_entity.get(&from), index_by_entity.get(&to))
            && left != right
        {
            pairs.insert(canonical_pair(left, right));
        }
    }

    let collected: Vec<CandidatePair> = pairs.into_iter().take(bound).collect();
    debug_assert!(collected.len() <= bound);
    collected
}

fn canonical_pair(a: usize, b: usize) -> CandidatePair {
    if a <= b {
        CandidatePair {
            left_index: a,
            right_index: b,
        }
    } else {
        CandidatePair {
            left_index: b,
            right_index: a,
        }
    }
}

#[derive(Default)]
struct PairAccumulator {
    proposals: std::collections::BTreeMap<mneme_core::RecordId, PairProposal>,
    rejections: Vec<PairRejection>,
}

/// Run deterministic (zero-LLM) Tier 3 neighborhood-pair consolidation over candidate pairs.
///
/// Every emitted edge is grounded by a verbatim quote pinned through
/// `mneme_consolidation::spanpin::pin_quote_to_source` and marked `status = proposed`.
#[must_use]
pub(crate) fn consolidate_pairs_deterministic(
    documents: &[DocumentInput],
    pairs: &[CandidatePair],
) -> PairConsolidationOutcome {
    let mut acc = PairAccumulator::default();

    for (pair_index, pair) in pairs.iter().enumerate() {
        let (Some(left), Some(right)) = (
            documents.get(pair.left_index),
            documents.get(pair.right_index),
        ) else {
            continue;
        };
        classify_directed_deterministic(pair_index, left, right, &mut acc);
        classify_directed_deterministic(pair_index, right, left, &mut acc);
    }

    let proposals: Vec<PairProposal> = acc.proposals.into_values().collect();
    debug_assert!(proposals.iter().all(|proposal| {
        proposal
            .relation
            .properties
            .get("status")
            .is_some_and(|status| status == "proposed")
    }));
    PairConsolidationOutcome {
        mode: "deterministic",
        pairs_considered: pairs.len(),
        proposals,
        rejections: acc.rejections,
    }
}

/// Run model-backed Tier 3 neighborhood-pair consolidation using `ModelExtractor`
/// (`mneme.extraction-contract.v1`), strictly verifying both the closed 6-relation
/// vocabulary and verbatim quote pinning against committed source document bytes.
pub(crate) fn consolidate_pairs_with_model(
    documents: &[DocumentInput],
    pairs: &[CandidatePair],
    extractor: &mneme_consolidation::model_extractor::ModelExtractor,
    control: &mneme_recall::inference::InvocationControl,
) -> PairConsolidationOutcome {
    let mut acc = PairAccumulator::default();

    for (pair_index, pair) in pairs.iter().enumerate() {
        if control.is_cancelled() {
            acc.rejections.push(PairRejection {
                pair_index,
                code: "cancelled".to_owned(),
                detail: "pair consolidation cancelled before invocation".to_owned(),
            });
            break;
        }
        let (Some(left), Some(right)) = (
            documents.get(pair.left_index),
            documents.get(pair.right_index),
        ) else {
            continue;
        };
        run_model_pair(pair_index, (left, right), extractor, control, &mut acc);
    }

    let proposals: Vec<PairProposal> = acc.proposals.into_values().collect();
    debug_assert!(proposals.iter().all(|proposal| {
        proposal
            .relation
            .properties
            .get("status")
            .is_some_and(|status| status == "proposed")
    }));
    PairConsolidationOutcome {
        mode: "model",
        pairs_considered: pairs.len(),
        proposals,
        rejections: acc.rejections,
    }
}

fn run_model_pair(
    pair_index: usize,
    docs: (&DocumentInput, &DocumentInput),
    extractor: &mneme_consolidation::model_extractor::ModelExtractor,
    control: &mneme_recall::inference::InvocationControl,
    acc: &mut PairAccumulator,
) {
    let (left, right) = docs;
    let pair_text = format!(
        "[NOTE doc_a: {}]\n{}\n\n[NOTE doc_b: {}]\n{}",
        left.title, left.text, right.title, right.text
    );
    let key = mneme_consolidation::InputKey {
        record_id: left.document_id,
        revision_id: left
            .source_revision_rev
            .unwrap_or_else(|| deterministic_revision_id(&left.document_id.to_hex())),
    };
    let gen_input = mneme_consolidation::proposals::GeneratorInput {
        key,
        text: pair_text,
        span: None,
        authority: mneme_consolidation::ProposalAuthority::Authored,
        derivation: None,
        ancestry_roots: std::collections::BTreeSet::from([key]),
    };
    let handles = [
        mneme_consolidation::proposals::EntityHandle {
            handle: "doc_a".to_owned(),
            label: left.title.clone(),
            record_id: left.entity_id,
        },
        mneme_consolidation::proposals::EntityHandle {
            handle: "doc_b".to_owned(),
            label: right.title.clone(),
            record_id: right.entity_id,
        },
    ];

    let prepared = match extractor.prepare_request(&gen_input, &handles) {
        Ok(request) => request,
        Err(detail) => {
            acc.rejections.push(PairRejection {
                pair_index,
                code: "prepare_failed".to_owned(),
                detail,
            });
            return;
        }
    };
    let attempt = extractor.invoke_prepared(prepared, &gen_input, &handles, control);
    for diag in &attempt.diagnostics {
        acc.rejections.push(PairRejection {
            pair_index,
            code: diag.diagnostic.code().to_owned(),
            detail: diag.diagnostic.to_string(),
        });
    }
    if attempt.status != mneme_recall::inference::InvocationStatus::Complete {
        acc.rejections.push(PairRejection {
            pair_index,
            code: invocation_status_code(attempt.status).to_owned(),
            detail: attempt
                .detail
                .unwrap_or_else(|| "model invocation did not complete".to_owned()),
        });
        return;
    }

    let contract_version = attempt
        .contract_version
        .as_deref()
        .unwrap_or(mneme_consolidation::contract::EXTRACTION_CONTRACT_VERSION);
    for claim in &attempt.claims {
        accept_model_claim(pair_index, docs, claim, contract_version, acc);
    }
}

fn accept_model_claim(
    pair_index: usize,
    docs: (&DocumentInput, &DocumentInput),
    claim: &mneme_consolidation::proposals::ExtractedClaim,
    contract_version: &str,
    acc: &mut PairAccumulator,
) {
    let (left, right) = docs;
    let Some(raw_rel) = claim.predicate.strip_prefix("relation:") else {
        return;
    };
    let Some(kind) = SemanticRelationKind::parse(raw_rel) else {
        acc.rejections.push(PairRejection {
            pair_index,
            code: "unknown_relation_vocabulary".to_owned(),
            detail: format!("relation predicate {raw_rel:?} outside closed Tier 3 vocabulary"),
        });
        return;
    };

    let Some((from_doc, to_doc)) = resolve_pair_endpoints(left, right, claim) else {
        acc.rejections.push(PairRejection {
            pair_index,
            code: "unresolved_pair_endpoints".to_owned(),
            detail: "extracted relation did not connect the two pair documents".to_owned(),
        });
        return;
    };

    let candidate_sources = [from_doc, to_doc];
    let pinned_in_source = candidate_sources.into_iter().find_map(|source_doc| {
        pin_verified_quote(&source_doc.text, &claim.quote, None)
            .ok()
            .map(|pinned| (source_doc, pinned))
    });
    let Some((source_doc, pinned)) = pinned_in_source else {
        acc.rejections.push(PairRejection {
            pair_index,
            code: "quote_not_pinned_to_source".to_owned(),
            detail: "model quote did not pin verbatim inside either committed document".to_owned(),
        });
        return;
    };

    if let Ok(proposal) = build_pair_proposal(PairProposalInput {
        kind,
        from_entity: from_doc.entity_id,
        to_entity: to_doc.entity_id,
        source_doc,
        pinned,
        quote: &claim.quote,
        mode: "model",
        contract_version: Some(contract_version),
    }) {
        acc.proposals
            .entry(proposal.relation.record_id)
            .or_insert(proposal);
    }
}

fn resolve_pair_endpoints<'a>(
    left: &'a DocumentInput,
    right: &'a DocumentInput,
    claim: &mneme_consolidation::proposals::ExtractedClaim,
) -> Option<(&'a DocumentInput, &'a DocumentInput)> {
    let (from_doc, other_doc) = if claim.subject == left.entity_id {
        (left, right)
    } else if claim.subject == right.entity_id {
        (right, left)
    } else {
        return None;
    };
    let object_text = claim.value.as_string()?.trim();
    let other_handle = if std::ptr::eq(other_doc, left) {
        "doc_a"
    } else {
        "doc_b"
    };
    let matches_other = object_text.eq_ignore_ascii_case(other_handle)
        || object_text.eq_ignore_ascii_case(&other_doc.title)
        || object_text.eq_ignore_ascii_case(&other_doc.entity_id.to_hex())
        || other_doc
            .path
            .as_deref()
            .is_some_and(|p| object_text.eq_ignore_ascii_case(p));
    if matches_other {
        Some((from_doc, other_doc))
    } else {
        None
    }
}

fn classify_directed_deterministic(
    pair_index: usize,
    source_doc: &DocumentInput,
    target_doc: &DocumentInput,
    acc: &mut PairAccumulator,
) {
    let target_markers = target_reference_markers(target_doc);
    for sentence in split_candidate_sentences(&source_doc.text) {
        let lower = sentence.to_ascii_lowercase();
        if !mentions_target(&lower, &target_markers) {
            continue;
        }
        let Some(kind) = detect_semantic_cue(&lower) else {
            continue;
        };
        match pin_verified_quote(&source_doc.text, sentence, None) {
            Ok(pinned) => {
                if let Ok(proposal) = build_pair_proposal(PairProposalInput {
                    kind,
                    from_entity: source_doc.entity_id,
                    to_entity: target_doc.entity_id,
                    source_doc,
                    pinned,
                    quote: sentence,
                    mode: "deterministic",
                    contract_version: None,
                }) {
                    acc.proposals
                        .entry(proposal.relation.record_id)
                        .or_insert(proposal);
                }
            }
            Err(diag) => {
                acc.rejections.push(PairRejection {
                    pair_index,
                    code: diag.code().to_owned(),
                    detail: diag.to_string(),
                });
            }
        }
    }
}

/// Pin a verbatim quote against committed source text via `mneme_consolidation::spanpin`.
pub(crate) fn pin_verified_quote(
    source_text: &str,
    quote: &str,
    context: Option<mneme_consolidation::spanpin::QuoteContext<'_>>,
) -> Result<mneme_consolidation::spanpin::PinnedSpan, mneme_consolidation::spanpin::SpanPinDiagnostic>
{
    let budget = mneme_consolidation::spanpin::SpanPinBudget::default_v1();
    let pinned = mneme_consolidation::spanpin::pin_quote_to_source(
        source_text,
        quote,
        context.unwrap_or_else(mneme_consolidation::spanpin::QuoteContext::none),
        budget,
    )?;
    if !pinned.verify_against(source_text, quote) {
        return Err(
            mneme_consolidation::spanpin::SpanPinDiagnostic::InvalidSourceExtent {
                reason: "pinned span failed verbatim verification".to_owned(),
            },
        );
    }
    Ok(pinned)
}

struct PairProposalInput<'a> {
    kind: SemanticRelationKind,
    from_entity: mneme_core::RecordId,
    to_entity: mneme_core::RecordId,
    source_doc: &'a DocumentInput,
    pinned: mneme_consolidation::spanpin::PinnedSpan,
    quote: &'a str,
    mode: &'static str,
    contract_version: Option<&'a str>,
}

fn build_pair_proposal(
    input: PairProposalInput<'_>,
) -> Result<PairProposal, mneme_consolidation::spanpin::SpanPinDiagnostic> {
    let PairProposalInput {
        kind,
        from_entity,
        to_entity,
        source_doc,
        pinned,
        quote,
        mode,
        contract_version,
    } = input;
    let source_span = pinned.to_source_span()?;
    let pinned_start = usize::try_from(pinned.start).map_err(|_| {
        mneme_consolidation::spanpin::SpanPinDiagnostic::InvalidSourceExtent {
            reason: "span start exceeds usize".to_owned(),
        }
    })?;
    let pinned_end = usize::try_from(pinned.end).map_err(|_| {
        mneme_consolidation::spanpin::SpanPinDiagnostic::InvalidSourceExtent {
            reason: "span end exceeds usize".to_owned(),
        }
    })?;

    let rel_name = kind.name();
    let key = format!(
        "auto-rel:{rel_name}:{}:{}",
        from_entity.to_hex(),
        to_entity.to_hex()
    );
    let record_id = deterministic_record_id(&key);
    let revision_id = deterministic_revision_id(&format!("{key}:1"));
    let quote_digest = hex_sha256(quote.as_bytes());

    let mut properties = std::collections::BTreeMap::new();
    properties.insert("status", "proposed".to_owned());
    properties.insert("source-document", source_doc.document_id.to_hex());
    properties.insert("span-start", pinned_start.to_string());
    properties.insert("span-end", pinned_end.to_string());
    properties.insert("quote-digest", quote_digest);
    properties.insert("consolidation-mode", mode.to_owned());
    if let Some(version) = contract_version {
        properties.insert("extraction-contract", version.to_owned());
    }

    let relation = ProposedRelation {
        record_id,
        revision_id,
        relation_type: rel_name.to_owned(),
        from: from_entity,
        to: to_entity,
        properties,
    };

    Ok(PairProposal {
        kind,
        from_entity,
        to_entity,
        source_document: source_doc.document_id,
        source_revision_id: source_doc.source_revision_id,
        source_revision_rev: source_doc.source_revision_rev,
        source_span,
        pinned_start,
        pinned_end,
        quote: quote.to_owned(),
        relation,
    })
}

fn target_reference_markers(doc: &DocumentInput) -> Vec<String> {
    let mut markers = Vec::new();
    let title = doc.title.trim().to_ascii_lowercase();
    if title.len() >= 4 {
        markers.push(title);
    }
    if let Some(path) = doc.path.as_deref() {
        let lower_path = path.trim().to_ascii_lowercase();
        if !lower_path.is_empty() {
            markers.push(lower_path.clone());
        }
        if let Some(base) = lower_path.rsplit('/').next() {
            let stem = base
                .strip_suffix(".adoc")
                .or_else(|| base.strip_suffix(".md"))
                .unwrap_or(base);
            if stem.len() >= 4 {
                markers.push(stem.to_owned());
                markers.push(stem.replace(['-', '_'], " "));
            }
        }
    }
    markers.sort();
    markers.dedup();
    markers
}

fn mentions_target(lower_sentence: &str, markers: &[String]) -> bool {
    markers
        .iter()
        .any(|marker| !marker.is_empty() && lower_sentence.contains(marker.as_str()))
}

fn detect_semantic_cue(lower_sentence: &str) -> Option<SemanticRelationKind> {
    const CUES: &[(SemanticRelationKind, &[&str])] = &[
        (
            SemanticRelationKind::Supersedes,
            &[
                "supersedes",
                "superseded by",
                "replaces ",
                "deprecated in favor of",
                "obsoletes ",
            ],
        ),
        (
            SemanticRelationKind::Contradicts,
            &[
                "contradicts",
                "conflicts with",
                "incompatible with",
                "refutes ",
                "disagrees with",
            ],
        ),
        (
            SemanticRelationKind::Implements,
            &[
                "implements ",
                "implementation of",
                "realizes the spec",
                "concrete implementation of",
            ],
        ),
        (
            SemanticRelationKind::Extends,
            &[
                "extends ",
                "builds on ",
                "builds upon ",
                "generalizes ",
                "expands upon ",
            ],
        ),
        (
            SemanticRelationKind::Supports,
            &[
                "supports ",
                "corroborates ",
                "confirms ",
                "validates ",
                "provides evidence for",
            ],
        ),
        (
            SemanticRelationKind::SameConcept,
            &[
                "same concept as",
                "equivalent to ",
                "synonymous with",
                "alias for ",
                "identical concept to",
            ],
        ),
    ];

    for &(kind, patterns) in CUES {
        if patterns
            .iter()
            .any(|pattern| lower_sentence.contains(pattern))
        {
            return Some(kind);
        }
    }
    None
}

fn split_candidate_sentences(text: &str) -> Vec<&str> {
    let mut sentences = Vec::new();
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('=') || trimmed.starts_with(':') {
            continue;
        }
        let mut start = 0_usize;
        for (idx, ch) in trimmed.char_indices() {
            if matches!(ch, '.' | '!' | '?') {
                let end = idx.saturating_add(ch.len_utf8());
                let next_is_boundary = trimmed
                    .get(end..)
                    .and_then(|rest| rest.chars().next())
                    .is_none_or(char::is_whitespace);
                if next_is_boundary {
                    if let Some(chunk) = trimmed.get(start..end).map(str::trim)
                        && !chunk.is_empty()
                    {
                        sentences.push(chunk);
                    }
                    start = end;
                }
            }
        }
        if let Some(tail) = trimmed.get(start..).map(str::trim)
            && !tail.is_empty()
        {
            sentences.push(tail);
        }
    }
    sentences
}

fn invocation_status_code(status: mneme_recall::inference::InvocationStatus) -> &'static str {
    match status {
        mneme_recall::inference::InvocationStatus::Complete => "complete",
        mneme_recall::inference::InvocationStatus::Timeout => "timeout",
        mneme_recall::inference::InvocationStatus::Cancelled => "cancelled",
        mneme_recall::inference::InvocationStatus::Unavailable => "unavailable",
        mneme_recall::inference::InvocationStatus::Failed => "failed",
        mneme_recall::inference::InvocationStatus::Oversized => "oversized",
        mneme_recall::inference::InvocationStatus::Malformed => "malformed",
    }
}

fn hex_sha256(bytes: &[u8]) -> String {
    let digest = sha2::Sha256::digest(bytes);
    let mut out = String::with_capacity(64);
    for byte in digest {
        use std::fmt::Write as _;
        let _ = write!(out, "{byte:02x}");
    }
    out
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use super::*;

    fn sample_doc(id: &str, path: &str, title: &str, text: &str) -> DocumentInput {
        DocumentInput {
            entity_id: deterministic_record_id(&format!("ent:{id}")),
            document_id: deterministic_record_id(&format!("doc:{id}")),
            path: Some(path.to_owned()),
            source_revision_id: Some(deterministic_record_id(&format!("src:{id}"))),
            source_revision_rev: Some(deterministic_revision_id(&format!("rev:{id}"))),
            title: title.to_owned(),
            text: text.to_owned(),
        }
    }

    #[test]
    fn closed_vocabulary_accepts_only_six_semantic_relations() {
        for valid in [
            "extends",
            "contradicts",
            "supports",
            "supersedes",
            "implements",
            "same_concept",
        ] {
            let parsed = SemanticRelationKind::parse(valid).expect("valid relation");
            assert_eq!(parsed.name(), valid);
        }
        assert!(SemanticRelationKind::parse("mentions").is_none());
        assert!(SemanticRelationKind::parse("invented_edge").is_none());
        assert!(SemanticRelationKind::parse("").is_none());
    }

    #[test]
    fn deterministic_pair_consolidation_grounds_all_six_relations_verbatim() {
        let base = sample_doc(
            "base",
            "notes/spec-v1.adoc",
            "Ledger Spec V1",
            "= Ledger Spec V1\n\nBaseline design for immutable storage.\n",
        );
        let ext = sample_doc(
            "ext",
            "notes/spec-v2.adoc",
            "Ledger Spec V2",
            "= Ledger Spec V2\n\nThis architecture extends Ledger Spec V1 with Merkle proofs. It also supersedes Ledger Spec V1 for production deployments.\n",
        );
        let impl_doc = sample_doc(
            "impl",
            "notes/rust-store.adoc",
            "Rust Store",
            "= Rust Store\n\nThe crate implements Ledger Spec V1 using SQLite WAL.\n",
        );
        let contra = sample_doc(
            "contra",
            "notes/audit.adoc",
            "Latency Audit",
            "= Latency Audit\n\nEmpirical measurements contradicts Ledger Spec V1 under heavy write contention.\n",
        );
        let supp = sample_doc(
            "supp",
            "notes/bench.adoc",
            "Durability Bench",
            "= Durability Bench\n\nCrash-recovery traces supports Ledger Spec V1 durability guarantees.\n",
        );
        let same = sample_doc(
            "same",
            "notes/alias.adoc",
            "Append Log Concept",
            "= Append Log Concept\n\nAppend Log Concept is the same concept as Ledger Spec V1 in external literature.\n",
        );

        let docs = vec![base, ext, impl_doc, contra, supp, same];
        let pairs: Vec<CandidatePair> = (1..docs.len())
            .map(|idx| CandidatePair {
                left_index: 0,
                right_index: idx,
            })
            .collect();

        let outcome = consolidate_pairs_deterministic(&docs, &pairs);
        assert_eq!(outcome.mode, "deterministic");
        assert!(outcome.rejections.is_empty());

        let found_kinds: std::collections::BTreeSet<&str> =
            outcome.proposals.iter().map(|p| p.kind.name()).collect();
        for expected in [
            "extends",
            "contradicts",
            "supports",
            "supersedes",
            "implements",
            "same_concept",
        ] {
            assert!(
                found_kinds.contains(expected),
                "missing expected Tier 3 relation {expected}; got {found_kinds:?}"
            );
        }

        for proposal in &outcome.proposals {
            assert_eq!(proposal.relation.properties["status"], "proposed");
            let source_doc = docs
                .iter()
                .find(|d| d.document_id == proposal.source_document)
                .expect("source doc");
            assert_eq!(
                &source_doc.text[proposal.pinned_start..proposal.pinned_end],
                proposal.quote
            );
        }
    }

    #[test]
    fn verbatim_quote_gate_rejects_hallucinated_quotes() {
        let source = "The storage engine commits records atomically with SHA-256 digests.";
        let ok = pin_verified_quote(source, "commits records atomically", None);
        assert!(ok.is_ok());

        let hallucinated = pin_verified_quote(source, "commits records asynchronously", None);
        assert!(hallucinated.is_err());
    }
}
