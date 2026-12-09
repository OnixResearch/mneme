//! Pure deterministic relation-discovery core (zero I/O).
//!
//! Extracts proposed entities and typed relations from committed document text:
//! 1. Canonical headers & links (`:author:`, `github.com/<owner>/<repo>`, `arXiv:<id>`).
//! 2. Unlinked entity mentions with exact byte spans.
//! 3. Rarity-weighted TF-IDF lexical neighborhood pairs (`lexically_similar`).

use sha2::Digest as _;

const MAX_SHARED_TERMS: usize = 5;
const MIN_MENTION_LEN: usize = 4;

const STOP_WORDS: &[&str] = &[
    "about", "actually", "after", "again", "against", "also", "been", "before", "being", "below",
    "between", "both", "build", "built", "could", "does", "doing", "down", "during", "each",
    "even", "every", "first", "from", "good", "have", "here", "http", "https", "into", "just",
    "know", "last", "like", "link", "made", "make", "many", "media", "more", "most", "much",
    "need", "only", "other", "over", "photo", "really", "same", "should", "some", "status",
    "still", "such", "than", "that", "their", "them", "then", "there", "these", "they", "think",
    "this", "those", "thread", "through", "time", "today", "twitter", "under", "used", "using",
    "very", "video", "want", "were", "what", "when", "where", "which", "while", "will", "with",
    "work", "working", "works", "would", "year", "years", "your",
];

/// Configuration bounds for deterministic relation discovery.
#[derive(Debug, Clone)]
pub(crate) struct DiscoveryConfig {
    pub(crate) min_cosine: f64,
    pub(crate) top_k: usize,
    pub(crate) max_documents: usize,
}

impl Default for DiscoveryConfig {
    fn default() -> Self {
        Self {
            min_cosine: 0.25,
            top_k: 3,
            max_documents: 4096,
        }
    }
}

/// One committed document whose bytes are inspected.
#[derive(Debug, Clone)]
pub(crate) struct DocumentInput {
    pub(crate) entity_id: mneme_core::RecordId,
    pub(crate) document_id: mneme_core::RecordId,
    pub(crate) title: String,
    pub(crate) text: String,
}

/// One existing canonical entity in the scope.
#[derive(Debug, Clone)]
pub(crate) struct EntityInput {
    pub(crate) entity_id: mneme_core::RecordId,
    pub(crate) entity_type: String,
    pub(crate) label: String,
}

/// One newly discovered entity ready to commit if not yet present.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ProposedEntity {
    pub(crate) record_id: mneme_core::RecordId,
    pub(crate) revision_id: mneme_core::RevisionId,
    pub(crate) external_id: String,
    pub(crate) entity_type: String,
    pub(crate) label: String,
}

/// One newly discovered relation edge (always marked `status = proposed`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ProposedRelation {
    pub(crate) record_id: mneme_core::RecordId,
    pub(crate) revision_id: mneme_core::RevisionId,
    pub(crate) relation_type: String,
    pub(crate) from: mneme_core::RecordId,
    pub(crate) to: mneme_core::RecordId,
    pub(crate) properties: std::collections::BTreeMap<&'static str, String>,
}

/// Deterministic output of a relation-discovery pass.
#[derive(Debug, Clone, Default)]
pub(crate) struct DiscoveryPlan {
    pub(crate) entities: Vec<ProposedEntity>,
    pub(crate) relations: Vec<ProposedRelation>,
}

/// Deterministically derive a 16-byte `RecordId` from a domain-separated key.
#[must_use]
pub(crate) fn deterministic_record_id(tag: &str) -> mneme_core::RecordId {
    let digest = sha2::Sha256::digest(tag.as_bytes());
    let mut bytes = [0_u8; 16];
    bytes.copy_from_slice(&digest[..16]);
    mneme_core::RecordId::from_bytes(bytes)
}

/// Deterministically derive a 16-byte `RevisionId` from a domain-separated key.
#[must_use]
pub(crate) fn deterministic_revision_id(tag: &str) -> mneme_core::RevisionId {
    let digest = sha2::Sha256::digest(tag.as_bytes());
    let mut bytes = [0_u8; 16];
    bytes.copy_from_slice(&digest[..16]);
    mneme_core::RevisionId::from_bytes(bytes)
}

/// Run Tier 1 deterministic relation discovery over committed documents and entities.
#[must_use]
pub(crate) fn discover_relations(
    documents: &[DocumentInput],
    existing_entities: &[EntityInput],
    config: &DiscoveryConfig,
) -> DiscoveryPlan {
    let bounded_docs = if documents.len() > config.max_documents {
        &documents[..config.max_documents]
    } else {
        documents
    };

    let mut entities_by_id: std::collections::BTreeMap<mneme_core::RecordId, ProposedEntity> =
        std::collections::BTreeMap::new();
    let mut relations_by_id: std::collections::BTreeMap<mneme_core::RecordId, ProposedRelation> =
        std::collections::BTreeMap::new();

    // 1. Canonical headers & links (author, GitHub repo, arXiv ID)
    for doc in bounded_docs {
        author_relation(doc, &mut entities_by_id, &mut relations_by_id);
        canonical_links(doc, &mut entities_by_id, &mut relations_by_id);
    }

    // 2. Unlinked mentions of existing canonical entities (word-boundary, exact byte span)
    unlinked_mentions(bounded_docs, existing_entities, &mut relations_by_id);

    // 3. Rarity-weighted TF-IDF lexical neighborhoods
    lexical_neighbors(bounded_docs, config, &mut relations_by_id);

    debug_assert!(bounded_docs.len() <= config.max_documents);
    debug_assert!(relations_by_id.values().all(|relation| {
        relation
            .properties
            .get("status")
            .is_some_and(|status| status.as_str() == "proposed")
    }));
    DiscoveryPlan {
        entities: entities_by_id.into_values().collect(),
        relations: relations_by_id.into_values().collect(),
    }
}

/// Identity fields for an entity that `ensure_entity` may create.
#[derive(Clone, Copy)]
struct EntitySpec<'a> {
    external_id: &'a str,
    entity_type: &'a str,
    label: &'a str,
}

fn ensure_entity(
    entities: &mut std::collections::BTreeMap<mneme_core::RecordId, ProposedEntity>,
    spec: EntitySpec<'_>,
) -> mneme_core::RecordId {
    let EntitySpec {
        external_id,
        entity_type,
        label,
    } = spec;
    let record_id = deterministic_record_id(&format!("auto-entity:{external_id}"));
    entities.entry(record_id).or_insert_with(|| ProposedEntity {
        record_id,
        revision_id: deterministic_revision_id(&format!("auto-entity-rev:{external_id}:1")),
        external_id: external_id.to_owned(),
        entity_type: entity_type.to_owned(),
        label: truncate_label(label, 200),
    });
    record_id
}

fn insert_relation(
    relations: &mut std::collections::BTreeMap<mneme_core::RecordId, ProposedRelation>,
    relation_type: &str,
    from: mneme_core::RecordId,
    to: mneme_core::RecordId,
    mut properties: std::collections::BTreeMap<&'static str, String>,
) {
    if from == to {
        return;
    }
    let key = format!("auto-rel:{relation_type}:{}:{}", from.to_hex(), to.to_hex());
    let record_id = deterministic_record_id(&key);
    properties.insert("status", "proposed".to_owned());
    relations
        .entry(record_id)
        .or_insert_with(|| ProposedRelation {
            record_id,
            revision_id: deterministic_revision_id(&format!("{key}:1")),
            relation_type: relation_type.to_owned(),
            from,
            to,
            properties,
        });
}

fn author_relation(
    doc: &DocumentInput,
    entities: &mut std::collections::BTreeMap<mneme_core::RecordId, ProposedEntity>,
    relations: &mut std::collections::BTreeMap<mneme_core::RecordId, ProposedRelation>,
) {
    for line in doc.text.lines() {
        let Some(rest) = line.strip_prefix(":author:") else {
            continue;
        };
        let raw = rest.trim();
        if raw.is_empty() {
            continue;
        }
        let slug = handle(raw).unwrap_or_else(|| sanitize_slug(raw));
        if slug.is_empty() {
            continue;
        }
        debug_assert!(
            slug.chars()
                .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-'))
        );
        debug_assert_eq!(raw, raw.trim());
        let external_id = format!("author-{slug}");
        let target = ensure_entity(
            entities,
            EntitySpec {
                external_id: &external_id,
                entity_type: "author",
                label: raw,
            },
        );
        let mut props = std::collections::BTreeMap::new();
        props.insert("source-document", doc.document_id.to_hex());
        insert_relation(relations, "authored_by", doc.entity_id, target, props);
        break;
    }
}

fn canonical_links(
    doc: &DocumentInput,
    entities: &mut std::collections::BTreeMap<mneme_core::RecordId, ProposedEntity>,
    relations: &mut std::collections::BTreeMap<mneme_core::RecordId, ProposedRelation>,
) {
    let mut offset_bytes = 0;
    while let Some(pos) = find_http_start(&doc.text[offset_bytes..]) {
        let start = offset_bytes.saturating_add(pos);
        let tail = &doc.text[start..];
        let end_rel = tail
            .find(|ch: char| {
                ch.is_whitespace() || matches!(ch, '[' | ']' | '<' | '>' | '(' | ')' | '"' | '\'')
            })
            .unwrap_or(tail.len());
        let url = tail[..end_rel].trim_end_matches(['.', ',', ';', ':']);
        offset_bytes = start.saturating_add(end_rel.max(1));
        record_link(doc, entities, relations, start, url);
    }
}

fn record_link(
    doc: &DocumentInput,
    entities: &mut std::collections::BTreeMap<mneme_core::RecordId, ProposedEntity>,
    relations: &mut std::collections::BTreeMap<mneme_core::RecordId, ProposedRelation>,
    start: usize,
    url: &str,
) {
    debug_assert!(url.starts_with("http"));
    if let Some(repo) = parse_github_repo(url) {
        debug_assert!(!repo.is_empty());
        let ext = format!("repo-{}", repo.replace('/', "__"));
        let label = format!("github.com/{repo}");
        let target = ensure_entity(
            entities,
            EntitySpec {
                external_id: &ext,
                entity_type: "repo",
                label: &label,
            },
        );
        let props = link_properties(doc, start, url);
        insert_relation(relations, "links_repo", doc.entity_id, target, props);
    } else if let Some(arxiv_id) = parse_arxiv_id(url) {
        let ext = format!("arxiv-{arxiv_id}");
        let label = format!("arXiv:{arxiv_id}");
        let target = ensure_entity(
            entities,
            EntitySpec {
                external_id: &ext,
                entity_type: "paper",
                label: &label,
            },
        );
        let props = link_properties(doc, start, url);
        insert_relation(relations, "cites_arxiv", doc.entity_id, target, props);
    }
}

fn link_properties(
    doc: &DocumentInput,
    start: usize,
    url: &str,
) -> std::collections::BTreeMap<&'static str, String> {
    let mut props = std::collections::BTreeMap::new();
    props.insert("source-document", doc.document_id.to_hex());
    props.insert("span-start", start.to_string());
    props.insert("span-end", start.saturating_add(url.len()).to_string());
    props
}

fn mention_candidates(existing_entities: &[EntityInput]) -> Vec<(&EntityInput, String)> {
    existing_entities
        .iter()
        .filter(|entity| {
            !matches!(
                entity.entity_type.as_str(),
                "bookmark" | "author" | "repo" | "paper"
            )
        })
        .filter_map(|entity| {
            let trimmed = entity.label.trim();
            if trimmed.len() >= MIN_MENTION_LEN && trimmed.is_ascii() {
                Some((entity, trimmed.to_ascii_lowercase()))
            } else {
                None
            }
        })
        .collect()
}

fn mention_properties(
    doc: &DocumentInput,
    span: WordSpan,
) -> std::collections::BTreeMap<&'static str, String> {
    let mut props = std::collections::BTreeMap::new();
    props.insert("source-document", doc.document_id.to_hex());
    props.insert("span-start", span.start.to_string());
    props.insert("span-end", span.end.to_string());
    props
}

fn unlinked_mentions(
    documents: &[DocumentInput],
    existing_entities: &[EntityInput],
    relations: &mut std::collections::BTreeMap<mneme_core::RecordId, ProposedRelation>,
) {
    let candidates = mention_candidates(existing_entities);
    debug_assert!(
        candidates
            .iter()
            .all(|(_, needle)| needle.len() >= MIN_MENTION_LEN)
    );

    for doc in documents {
        let lower = doc.text.to_ascii_lowercase();
        debug_assert_eq!(lower.len(), doc.text.len());
        for (entity, needle) in &candidates {
            if entity.entity_id == doc.entity_id {
                continue;
            }
            let needle = WordBoundary {
                haystack: &lower,
                needle,
            };
            if let Some(span) = find_word_boundary_match(needle) {
                insert_relation(
                    relations,
                    "mentions",
                    doc.entity_id,
                    entity.entity_id,
                    mention_properties(doc, span),
                );
            }
        }
    }
}

fn document_term_frequencies(
    documents: &[DocumentInput],
) -> (
    Vec<std::collections::BTreeMap<String, usize>>,
    std::collections::BTreeMap<String, usize>,
) {
    let mut term_freqs = Vec::with_capacity(documents.len());
    let mut doc_freq = std::collections::BTreeMap::new();
    for doc in documents {
        let tf = token_frequencies(doc);
        for term in tf.keys() {
            super::accumulate_term(&mut doc_freq, term);
        }
        term_freqs.push(tf);
    }
    debug_assert_eq!(term_freqs.len(), documents.len());
    debug_assert!(doc_freq.values().all(|&count| count <= documents.len()));
    (term_freqs, doc_freq)
}

fn token_frequencies(doc: &DocumentInput) -> std::collections::BTreeMap<String, usize> {
    let mut frequencies = std::collections::BTreeMap::new();
    for token in tokenize(&doc.title).into_iter().chain(tokenize(&doc.text)) {
        let count = frequencies.entry(token).or_insert(0_usize);
        *count = count.saturating_add(1);
    }
    frequencies
}

#[derive(Clone, Copy)]
struct TfidfBounds {
    doc_count: usize,
    max_df: usize,
    n_f64: f64,
}

fn tfidf_vector(
    tf: &std::collections::BTreeMap<String, usize>,
    doc_freq: &std::collections::BTreeMap<String, usize>,
    bounds: TfidfBounds,
) -> (std::collections::BTreeMap<String, f64>, f64) {
    let max_terms = tf.len();
    let mut vec_map = std::collections::BTreeMap::new();
    vec_map.extend(
        tf.iter()
            .filter_map(|(term, &count)| tfidf_weight(term, count, doc_freq, bounds)),
    );
    debug_assert!(vec_map.len() <= max_terms);
    let norm = vec_map
        .values()
        .map(|weight| weight * weight)
        .sum::<f64>()
        .sqrt();
    (vec_map, norm)
}

fn tfidf_weight(
    term: &str,
    count: usize,
    doc_freq: &std::collections::BTreeMap<String, usize>,
    bounds: TfidfBounds,
) -> Option<(String, f64)> {
    let df = doc_freq.get(term).copied().unwrap_or(0);
    if df < 2 || (bounds.doc_count > 4 && df > bounds.max_df) {
        return None;
    }
    let idf = 1.0 + ((bounds.n_f64 + 1.0) / (df as f64 + 1.0)).ln();
    let weight = (1.0 + (count as f64).ln()) * idf;
    if weight > 0.0 {
        Some((term.to_owned(), weight))
    } else {
        None
    }
}

fn tfidf_vectors(
    term_freqs: &[std::collections::BTreeMap<String, usize>],
    doc_freq: &std::collections::BTreeMap<String, usize>,
    doc_count: usize,
) -> (Vec<std::collections::BTreeMap<String, f64>>, Vec<f64>) {
    let bounds = TfidfBounds {
        doc_count,
        max_df: ((doc_count as f64) * 0.50).ceil() as usize,
        n_f64: doc_count as f64,
    };
    let mut vectors = Vec::with_capacity(doc_count);
    let mut norms = Vec::with_capacity(doc_count);
    for tf in term_freqs {
        let (vec_map, norm) = tfidf_vector(tf, doc_freq, bounds);
        vectors.push(vec_map);
        norms.push(norm);
    }
    (vectors, norms)
}

pub(super) fn invert_vectors(
    vectors: &[std::collections::BTreeMap<String, f64>],
) -> std::collections::BTreeMap<&str, Vec<(usize, f64)>> {
    let mut inverted = std::collections::BTreeMap::<&str, Vec<(usize, f64)>>::new();
    for (idx, vec_map) in vectors.iter().enumerate() {
        for (term, &weight) in vec_map {
            inverted
                .entry(term.as_str())
                .or_default()
                .push((idx, weight));
        }
    }
    inverted
}

fn neighbor_dots(
    idx: usize,
    vec_map: &std::collections::BTreeMap<String, f64>,
    inverted: &std::collections::BTreeMap<&str, Vec<(usize, f64)>>,
) -> std::collections::BTreeMap<usize, f64> {
    let mut dots = std::collections::BTreeMap::new();
    for (term, &weight) in vec_map {
        if let Some(postings) = inverted.get(term.as_str()) {
            for &(other, other_weight) in postings {
                if other != idx {
                    *dots.entry(other).or_insert(0.0) += weight * other_weight;
                }
            }
        }
    }
    dots
}

fn ranked_neighbors(
    idx: usize,
    dots: std::collections::BTreeMap<usize, f64>,
    norms: &[f64],
    min_cosine: f64,
) -> Vec<(f64, usize)> {
    let mut scored: Vec<(f64, usize)> = dots
        .into_iter()
        .filter_map(|(other, dot)| {
            let denom = norms[idx] * norms[other];
            if denom <= 0.0 {
                return None;
            }
            let cosine = dot / denom;
            (cosine >= min_cosine).then_some((cosine, other))
        })
        .collect();
    scored.sort_by(cosine_order);
    scored
}

fn cosine_order(left: &(f64, usize), right: &(f64, usize)) -> std::cmp::Ordering {
    right
        .0
        .total_cmp(&left.0)
        .then_with(|| left.1.cmp(&right.1))
}

fn lexical_neighbors(
    documents: &[DocumentInput],
    config: &DiscoveryConfig,
    relations: &mut std::collections::BTreeMap<mneme_core::RecordId, ProposedRelation>,
) {
    let doc_count = documents.len();
    if doc_count < 2 || config.top_k == 0 {
        return;
    }

    let (term_freqs, doc_freq) = document_term_frequencies(documents);
    let (vectors, norms) = tfidf_vectors(&term_freqs, &doc_freq, doc_count);
    debug_assert_eq!(vectors.len(), doc_count);
    debug_assert_eq!(norms.len(), doc_count);
    let inverted = invert_vectors(&vectors);

    for (idx, vec_map) in vectors.iter().enumerate() {
        if norms[idx] == 0.0 {
            continue;
        }
        let dots = neighbor_dots(idx, vec_map, &inverted);
        let ranked = ranked_neighbors(idx, dots, &norms, config.min_cosine);

        for (cosine, other) in ranked.into_iter().take(config.top_k) {
            let left_id = documents[idx].entity_id;
            let right_id = documents[other].entity_id;
            let (from, to) = if left_id.to_hex() <= right_id.to_hex() {
                (left_id, right_id)
            } else {
                (right_id, left_id)
            };
            let shared = top_shared_terms(&vectors[idx], &vectors[other]);
            let mut props = std::collections::BTreeMap::new();
            props.insert("cosine", format!("{cosine:.3}"));
            props.insert("shared-terms", shared.join(", "));
            insert_relation(relations, "lexically_similar", from, to, props);
        }
    }
}

fn top_shared_terms(
    left: &std::collections::BTreeMap<String, f64>,
    right: &std::collections::BTreeMap<String, f64>,
) -> Vec<String> {
    let mut pairs: Vec<(f64, String)> = left
        .iter()
        .filter_map(|(term, &lw)| right.get(term).map(|&rw| (lw * rw, term.clone())))
        .collect();
    pairs.sort_by(|a, b| b.0.total_cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    pairs
        .into_iter()
        .take(MAX_SHARED_TERMS)
        .map(|(_, term)| term)
        .collect()
}

fn tokenize(text: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    for ch in text.chars() {
        let lower = ch.to_ascii_lowercase();
        if lower.is_ascii_alphanumeric() || matches!(lower, '_' | '-') {
            current.push(lower);
        } else {
            push_token(&mut current, &mut tokens);
        }
    }
    push_token(&mut current, &mut tokens);
    tokens
}

fn push_token(current: &mut String, tokens: &mut Vec<String>) {
    if current.is_empty() {
        return;
    }
    let trimmed = current.trim_matches(['-', '_']);
    if trimmed.len() >= 3
        && trimmed
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_alphabetic())
        && STOP_WORDS.binary_search(&trimmed).is_err()
    {
        tokens.push(trimmed.to_owned());
    }
    current.clear();
}

fn find_http_start(text: &str) -> Option<usize> {
    let https = text.find("https://");
    let http = text.find("http://");
    match (https, http) {
        (Some(a), Some(b)) => Some(a.min(b)),
        (Some(a), None) => Some(a),
        (None, Some(b)) => Some(b),
        (None, None) => None,
    }
}

fn parse_github_repo(url: &str) -> Option<String> {
    let stripped = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))?;
    let rest = stripped
        .strip_prefix("github.com/")
        .or_else(|| stripped.strip_prefix("www.github.com/"))?;
    let mut parts = rest.split('/').filter(|seg| !seg.is_empty());
    let owner = parts.next()?.to_ascii_lowercase();
    let repo = parts.next()?.trim_end_matches(".git").to_ascii_lowercase();
    if owner.is_empty() || repo.is_empty() {
        return None;
    }
    Some(format!("{owner}/{repo}"))
}

fn parse_arxiv_id(url: &str) -> Option<String> {
    let path = arxiv_path(url)?;
    let (prefix, suffix) = path.split_once('.')?;
    let suffix_digits: String = suffix.chars().take_while(char::is_ascii_digit).collect();
    let is_valid_prefix = prefix.len() == 4 && prefix.chars().all(|c| c.is_ascii_digit());
    let is_valid_suffix = (4..=5).contains(&suffix_digits.len());
    if is_valid_prefix && is_valid_suffix {
        Some(format!("{prefix}.{suffix_digits}"))
    } else {
        None
    }
}

fn arxiv_path(url: &str) -> Option<&str> {
    let stripped = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))?;
    let rest = stripped
        .strip_prefix("arxiv.org/")
        .or_else(|| stripped.strip_prefix("www.arxiv.org/"))
        .or_else(|| stripped.strip_prefix("alphaxiv.org/"))
        .or_else(|| stripped.strip_prefix("arxivb.org/"))?;
    let path = rest
        .strip_prefix("abs/")
        .or_else(|| rest.strip_prefix("pdf/"))?;
    let id = path.trim_end_matches(".pdf").split(['?', '#']).next()?;
    Some(id)
}

fn handle(raw: &str) -> Option<String> {
    let at = raw.find('@')?;
    let handle: String = raw[at.saturating_add(1)..]
        .chars()
        .take_while(|ch| ch.is_ascii_alphanumeric() || *ch == '_')
        .map(|ch| ch.to_ascii_lowercase())
        .collect();
    if handle.is_empty() {
        None
    } else {
        Some(handle)
    }
}

fn sanitize_slug(raw: &str) -> String {
    let mut slug = String::new();
    let mut is_last_dash = true;
    for ch in raw.chars() {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch.to_ascii_lowercase());
            is_last_dash = false;
        } else if !is_last_dash {
            slug.push('-');
            is_last_dash = true;
        }
    }
    slug.trim_matches('-').to_owned()
}

fn truncate_label(label: &str, max_chars: usize) -> String {
    label.chars().take(max_chars).collect()
}

/// A single-word search request: the lowercase haystack and the needle to find.
#[derive(Clone, Copy)]
struct WordBoundary<'a> {
    haystack: &'a str,
    needle: &'a str,
}

/// Byte range of the first standalone occurrence of a word.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct WordSpan {
    start: usize,
    end: usize,
}

fn find_word_boundary_match(search: WordBoundary<'_>) -> Option<WordSpan> {
    let WordBoundary { haystack, needle } = search;
    debug_assert!(!needle.is_empty());
    let mut offset_bytes = 0;
    let bytes = haystack.as_bytes();
    while let Some(pos) = haystack.get(offset_bytes..)?.find(needle) {
        let start = offset_bytes.checked_add(pos)?;
        let end = start.checked_add(needle.len())?;
        let previous = start.checked_sub(1).and_then(|i| bytes.get(i));
        let is_before_ok = previous.is_none_or(|byte| !byte.is_ascii_alphanumeric());
        let is_after_ok = bytes
            .get(end)
            .is_none_or(|byte| !byte.is_ascii_alphanumeric());
        if is_before_ok && is_after_ok {
            let span = WordSpan { start, end };
            debug_assert_eq!(haystack.get(span.start..span.end), Some(needle));
            return Some(span);
        }
        let width = haystack.get(start..)?.chars().next()?.len_utf8();
        offset_bytes = start.checked_add(width)?;
    }
    None
}

/// Ensure the stop-word list stays sorted for binary search.
#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn stop_words_are_sorted() {
        let mut sorted = STOP_WORDS.to_vec();
        sorted.sort_unstable();
        assert_eq!(STOP_WORDS, sorted.as_slice());
    }

    #[test]
    fn word_search_returns_the_standalone_accented_mention() {
        let sentence = "miniéclair, puis éclair.";
        let prefix_bytes = "miniéclair, puis ".len();
        let bounds = find_word_boundary_match(WordBoundary {
            haystack: sentence,
            needle: "éclair",
        });
        assert_eq!(bounds.map(|span| span.start), Some(prefix_bytes));
        assert_eq!(
            bounds.and_then(|span| sentence.get(span.start..span.end)),
            Some("éclair")
        );
    }

    #[test]
    fn extracts_canonical_links_mentions_and_lexical_neighbors() {
        let doc_a = DocumentInput {
            entity_id: deterministic_record_id("doc-a"),
            document_id: deterministic_record_id("doc-rec-a"),
            title: "RLX RDMA Tensor Parallelism".to_owned(),
            text: "= RLX RDMA\n:author: Alice (@alice)\n\nUses https://github.com/regymm/pci_eerie and https://arxiv.org/abs/2610.38981 for sparse MoE speculative decoding over RDMA.\n".to_owned(),
        };
        let doc_b = DocumentInput {
            entity_id: deterministic_record_id("doc-b"),
            document_id: deterministic_record_id("doc-rec-b"),
            title: "Sparse MoE Speculative Decoding".to_owned(),
            text: "= Sparse MoE\n:author: Bob (@bob)\n\nEvaluates https://github.com/regymm/pci_eerie and sparse MoE speculative decoding on DGX Spark.\n".to_owned(),
        };
        let dgx_entity = EntityInput {
            entity_id: deterministic_record_id("entity-dgx"),
            entity_type: "topic".to_owned(),
            label: "DGX Spark".to_owned(),
        };

        let plan = discover_relations(
            &[doc_a.clone(), doc_b.clone()],
            std::slice::from_ref(&dgx_entity),
            &DiscoveryConfig {
                min_cosine: 0.15,
                top_k: 3,
                max_documents: 64,
            },
        );

        let rel_types: std::collections::BTreeSet<&str> = plan
            .relations
            .iter()
            .map(|r| r.relation_type.as_str())
            .collect();
        assert!(rel_types.contains("authored_by"));
        assert!(rel_types.contains("links_repo"));
        assert!(rel_types.contains("cites_arxiv"));
        assert!(rel_types.contains("mentions"));
        assert!(rel_types.contains("lexically_similar"));

        // Every relation must be explicitly marked proposed
        for rel in &plan.relations {
            assert_eq!(
                rel.properties.get("status").map(String::as_str),
                Some("proposed")
            );
        }

        // Exact byte span for unlinked mention of "DGX Spark"
        let mention = plan
            .relations
            .iter()
            .find(|r| r.relation_type == "mentions")
            .expect("mention edge");
        assert_eq!(mention.from, doc_b.entity_id);
        assert_eq!(mention.to, dgx_entity.entity_id);
        let start: usize = mention.properties["span-start"].parse().expect("start");
        let end: usize = mention.properties["span-end"].parse().expect("end");
        assert_eq!(&doc_b.text[start..end], "DGX Spark");
    }
}
