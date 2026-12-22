//! Read-only federated exploration commands (`mneme explore ...`).
//!
//! Provides strictly read-only multi-vault exploration primitives:
//! - [`atlas`]: Vault Atlas configuration loader and read-only multi-vault summary.
//! - [`resonance`]: Federated cross-vault resonance rail across peer vaults.
//! - [`frontier`]: Epistemic leverage frontier (tension hotspots, near-bridge
//!   sparks, and unbound gold).
//!
//! Every workspace handle opened by this module uses
//! [`mneme_store::Workspace::open_read_only`] with a deterministic clock and
//! never mutates any vault.

pub mod atlas;
pub mod atlas_note;
pub mod counterfactual;
pub mod eig;
pub mod frontier;
pub mod impact;
pub mod peek;
pub mod platonic;
mod platonic_indexed;
pub mod resonance;
pub mod sparks;
mod sparks_bridge;
pub mod timelapse;
pub mod trail;

/// Maximum committed documents read per vault during one exploration pass.
pub(crate) const MAX_DOCUMENTS_PER_VAULT: usize = 4096;
/// Maximum entities read per vault during one exploration pass.
pub(crate) const MAX_ENTITIES_PER_VAULT: usize = 8192;
/// Maximum relations read per vault during one exploration pass.
pub(crate) const MAX_RELATIONS_PER_VAULT: usize = 16384;
/// Maximum UTF-8 bytes decoded per document body.
pub(crate) const MAX_DOCUMENT_BYTES: usize = 256 * 1024;
/// Minimum character length for unlinked entity mention matching.
pub(crate) const MIN_MENTION_LEN: usize = 4;
/// Default number of ranked items returned per exploration surface.
pub const DEFAULT_LIMIT: u32 = 12;

/// Stop words excluded from salient keyword extraction and lexical matching.
/// Kept sorted alphabetically for binary search.
const STOP_WORDS: &[&str] = &[
    "about", "actually", "after", "again", "against", "all", "also", "and", "any", "are", "been",
    "before", "being", "below", "between", "both", "build", "built", "but", "can", "could", "did",
    "does", "doing", "down", "during", "each", "even", "every", "first", "for", "from", "get",
    "good", "had", "has", "have", "her", "here", "his", "how", "http", "https", "into", "its",
    "just", "know", "last", "let", "like", "link", "made", "make", "many", "may", "media", "more",
    "most", "much", "need", "new", "not", "now", "off", "old", "one", "only", "other", "our",
    "out", "over", "per", "photo", "put", "really", "same", "say", "see", "she", "should", "some",
    "status", "still", "such", "than", "that", "the", "their", "them", "then", "there", "these",
    "they", "think", "this", "those", "thread", "through", "time", "today", "too", "twitter",
    "two", "under", "use", "used", "using", "very", "via", "video", "want", "was", "way", "were",
    "what", "when", "where", "which", "while", "who", "will", "with", "work", "working", "works",
    "would", "year", "years", "you", "your",
];

const RESERVED_GITHUB_OWNERS: &[&str] = &[
    "about",
    "explore",
    "features",
    "login",
    "marketplace",
    "orgs",
    "pricing",
    "search",
    "settings",
    "signup",
    "sponsors",
    "topics",
    "users",
];

/// Top-level `mneme explore` subcommands owned by this module.
#[derive(Debug, clap::Subcommand)]
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub enum Command {
    /// Summarize all configured vaults in the Vault Atlas strictly read-only.
    Atlas(atlas::AtlasArgs),
    /// Discover cross-vault resonances for a document or query across peer vaults.
    Resonance(resonance::ResonanceArgs),
    /// Compute the Epistemic Leverage Frontier (tension hotspots, near-bridge sparks, unbound gold).
    Frontier(frontier::FrontierArgs),
    /// Compute the Expected Information Gain (EIG) Epistemic Frontier agenda across vaults, code graphs, and Aspen provenance.
    Eig(eig::EigArgs),
    /// Simulate retracting an assertion or evidence via non-mutating Hansson kernel contraction.
    Counterfactual(counterfactual::CounterfactualArgs),
    /// Explain why a Datalog ground atom was not derived (missing witnesses and undefeated defeaters).
    WhyNot(counterfactual::WhyNotArgs),
    /// Compute an epistemic belief weather map across a revision range.
    Timelapse(timelapse::TimelapseArgs),
    /// Compute counterfactual pre-edit impact: symbols, callers, cut-set files, Platonic siblings, and ATMS playbook witnesses.
    Impact(impact::ImpactArgs),
    /// Resolve a revision-pinned `mneme-passage:...` citation with HEAD drift and unified diff.
    Peek(peek::PeekArgs),
    /// Generate and optionally live-preview a portable AsciiDoc standing-query atlas note.
    AtlasNote(atlas_note::AtlasNoteArgs),
    /// Record, inspect, and crystallize Memex research trails into committed investigations.
    Trail {
        #[command(subcommand)]
        command: trail::TrailCommand,
    },
    /// Extract Platonic code forms, proof-transfer gaps, bug-contagion sparks, and theory<->code resonances from Vein + Mneme graphs.
    Platonic(platonic::PlatonicArgs),
    /// Automatic delta-only spark discovery, living AsciiDoc inbox, and accept/defer/dismiss triage.
    Sparks {
        #[command(subcommand)]
        command: sparks::SparksCommand,
    },
}

/// Errors produced by `mneme explore` commands.
#[derive(Debug)]
pub enum ExploreError {
    /// Human-readable diagnostic message.
    Message(String),
    /// Structured validation diagnostics from `mneme-core` / `mneme-store`.
    Diagnostics(Vec<mneme_core::Diagnostic>),
}

impl std::fmt::Display for ExploreError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ExploreError::Message(message) => formatter.write_str(message),
            ExploreError::Diagnostics(diagnostics) => {
                formatter.write_str(&mneme_core::render_diagnostics(diagnostics))
            }
        }
    }
}

impl std::error::Error for ExploreError {}

/// Dispatch one `mneme explore` command and return its deterministic JSON payload.
pub fn run(command: Command) -> Result<serde_json::Value, ExploreError> {
    match command {
        Command::Atlas(args) => atlas::run_atlas(args),
        Command::Resonance(args) => resonance::run_resonance(args),
        Command::Frontier(args) => frontier::run_frontier(args),
        Command::Eig(args) => eig::run_eig(args),
        Command::Counterfactual(args) => {
            counterfactual::compute_counterfactual(&args).map_err(ExploreError::Message)
        }
        Command::WhyNot(args) => {
            counterfactual::compute_why_not(&args).map_err(ExploreError::Message)
        }
        Command::Timelapse(args) => {
            timelapse::compute_timelapse(&args).map_err(ExploreError::Message)
        }
        Command::Impact(args) => impact::run_impact(&args),
        Command::Peek(args) => peek::run_peek(&args).map_err(ExploreError::Message),
        Command::AtlasNote(args) => {
            atlas_note::run_atlas_note(&args).map_err(ExploreError::Message)
        }
        Command::Trail { command } => trail::run_trail(&command).map_err(ExploreError::Message),
        Command::Platonic(args) => {
            platonic::run_platonic_json(&args).map_err(ExploreError::Message)
        }
        Command::Sparks { command } => sparks::run_sparks(command),
    }
}

/// Deterministic read-only workspace configuration (no ambient clock, no faults).
pub(crate) fn read_only_workspace_config() -> mneme_store::WorkspaceConfig {
    mneme_store::WorkspaceConfig {
        clock: Box::new(mneme_store::FixedClock::new(
            mneme_core::Timestamp::from_nanos(0),
        )),
        faults: Box::new(mneme_store::NoFaults),
    }
}

/// Open a Mneme vault strictly read-only.
pub(crate) fn open_read_only(
    root: &std::path::Path,
) -> Result<mneme_store::Workspace, ExploreError> {
    mneme_store::Workspace::open_read_only(root, read_only_workspace_config()).map_err(store_error)
}

pub(crate) fn store_error(error: mneme_store::Failure) -> ExploreError {
    match error {
        mneme_store::Failure::Validation(diagnostics) => ExploreError::Diagnostics(diagnostics),
        other => ExploreError::Message(other.to_string()),
    }
}

pub(crate) fn memory_error(error: mneme_memory::EvidenceError) -> ExploreError {
    ExploreError::Message(error.to_string())
}

/// Parse one `<class>:<local>` scope identifier.
pub(crate) fn parse_scope_id(text: &str) -> Result<mneme_core::ScopeId, ExploreError> {
    let trimmed = text.trim();
    let (class, local) = trimmed
        .split_once(':')
        .ok_or_else(|| ExploreError::Message("scope must be class:local".to_owned()))?;
    let class = mneme_core::ScopeClass::parse(class)
        .ok_or_else(|| ExploreError::Message(format!("unknown scope class {class}")))?;
    mneme_core::ScopeId::new(class, local)
        .map_err(|message| ExploreError::Message(message.to_owned()))
}

/// Parse one 32-hex-digit record identifier.
pub(crate) fn parse_record_id(text: &str) -> Result<mneme_core::RecordId, ExploreError> {
    mneme_core::RecordId::from_hex(text.trim())
        .map_err(|message| ExploreError::Message(message.to_owned()))
}

/// Convert a `usize` count into `u64` without fallback-unwrap helpers.
pub(crate) fn count_u64(value: usize) -> u64 {
    value as u64
}

/// Convert a `u32` CLI limit into `usize` without fallback-unwrap helpers.
pub(crate) fn limit_usize(value: u32) -> usize {
    value as usize
}

/// Round a finite score to 4 decimal places for stable JSON output.
pub(crate) fn round4(value: f64) -> f64 {
    if !value.is_finite() {
        return 0.0;
    }
    (value * 10_000.0).round() / 10_000.0
}

/// Canonicalize a path when possible, falling back to the original path if missing.
pub(crate) fn normalized_path(path: &std::path::Path) -> std::path::PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

/// Query up to `max_items` committed documents from a read-only workspace.
pub(crate) fn query_documents_bounded(
    workspace: &mneme_store::Workspace,
    scope: Option<&mneme_core::ScopeId>,
    max_items: usize,
) -> Result<Vec<mneme_store::DocumentMetadata>, ExploreError> {
    let mut rows = Vec::new();
    let mut query = mneme_store::DocumentQuery {
        scope: scope.cloned(),
        path: None,
        after: None,
        limit: Some(mneme_store::MAX_METADATA_PAGE_SIZE),
    };
    while rows.len() < max_items {
        let page = workspace.query_documents(&query).map_err(store_error)?;
        let remaining = max_items.saturating_sub(rows.len());
        rows.extend(page.items.into_iter().take(remaining));
        if !page.has_more || rows.len() >= max_items {
            break;
        }
        query.after = page.next_after;
    }
    Ok(rows)
}

/// Query up to `max_items` entities from a read-only workspace.
pub(crate) fn query_entities_bounded(
    workspace: &mneme_store::Workspace,
    scope: Option<&mneme_core::ScopeId>,
    max_items: usize,
) -> Result<Vec<mneme_store::EntityMetadata>, ExploreError> {
    let mut rows = Vec::new();
    let mut query = mneme_store::EntityQuery {
        scope: scope.cloned(),
        entity_type: None,
        external_id: None,
        after: None,
        limit: Some(mneme_store::MAX_METADATA_PAGE_SIZE),
    };
    while rows.len() < max_items {
        let page = workspace.query_entities(&query).map_err(store_error)?;
        let remaining = max_items.saturating_sub(rows.len());
        rows.extend(page.items.into_iter().take(remaining));
        if !page.has_more || rows.len() >= max_items {
            break;
        }
        query.after = page.next_after;
    }
    Ok(rows)
}

/// Query up to `max_items` relations from a read-only workspace.
pub(crate) fn query_relations_bounded(
    workspace: &mneme_store::Workspace,
    scope: Option<&mneme_core::ScopeId>,
    max_items: usize,
) -> Result<Vec<mneme_store::RelationMetadata>, ExploreError> {
    let mut rows = Vec::new();
    let mut query = mneme_store::RelationQuery {
        scope: scope.cloned(),
        relation_type: None,
        from_id: None,
        to_id: None,
        after: None,
        limit: Some(mneme_store::MAX_METADATA_PAGE_SIZE),
    };
    while rows.len() < max_items {
        let page = workspace.query_relations(&query).map_err(store_error)?;
        let remaining = max_items.saturating_sub(rows.len());
        rows.extend(page.items.into_iter().take(remaining));
        if !page.has_more || rows.len() >= max_items {
            break;
        }
        query.after = page.next_after;
    }
    Ok(rows)
}

/// Look up a current record envelope, treating retention-suppressed records as absent.
pub(crate) fn lookup_current_record(
    workspace: &mneme_store::Workspace,
    record_id: mneme_core::RecordId,
) -> Option<mneme_core::RecordEnvelope> {
    workspace.current_record(record_id).ok().flatten()
}

/// Read bounded UTF-8 source text for a committed document, strictly read-only.
pub(crate) fn read_document_text(
    workspace: &mneme_store::Workspace,
    doc: &mneme_store::DocumentMetadata,
) -> Option<String> {
    let source_id = doc.source_revision_id?;
    let source_record = lookup_current_record(workspace, source_id)?;
    let content_value = source_record.payload.get("content")?;
    let mneme_core::SourceContent::Retained(retained) =
        mneme_core::SourceContent::from_value(content_value, &mneme_core::Path::root()).ok()?
    else {
        return None;
    };
    let bytes = mneme_store::payload::read(workspace.root(), retained.digest()).ok()?;
    let slice = if bytes.len() > MAX_DOCUMENT_BYTES {
        &bytes[..MAX_DOCUMENT_BYTES]
    } else {
        &bytes
    };
    match std::str::from_utf8(slice) {
        Ok(text) => Some(text.to_owned()),
        Err(error) => {
            let valid = error.valid_up_to();
            if valid == 0 {
                None
            } else {
                std::str::from_utf8(&slice[..valid]).ok().map(str::to_owned)
            }
        }
    }
}

/// Extract a local record reference (`<local-ref <record-id "...">>`) from a payload field.
pub(crate) fn extract_local_ref(
    record: &mneme_core::RecordEnvelope,
    field: &str,
) -> Option<mneme_core::RecordId> {
    let value = record.payload.get(field)?;
    let outer = value.as_record()?;
    if outer.label().as_symbol()?.as_str() != "local-ref" {
        return None;
    }
    let id_rec = outer.fields().first()?.as_record()?;
    if id_rec.label().as_symbol()?.as_str() != "record-id" {
        return None;
    }
    let hex = id_rec.fields().first()?.as_string()?;
    mneme_core::RecordId::from_hex(hex).ok()
}

/// Extract an explicit `:entity-id:` attribute value from AsciiDoc/note header lines.
pub(crate) fn extract_header_entity_id(text: &str) -> Option<mneme_core::RecordId> {
    for line in text.lines().take(32) {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix(":entity-id:") {
            let candidate = rest.trim();
            if let Ok(id) = mneme_core::RecordId::from_hex(candidate) {
                return Some(id);
            }
        }
    }
    None
}

/// Whether a document has an explicit entity binding via record ref, `:entity-id:` header,
/// or matching entity `external-id`.
pub(crate) fn resolve_document_binding(
    doc: &mneme_store::DocumentMetadata,
    record: Option<&mneme_core::RecordEnvelope>,
    text: &str,
    entities_by_external_id: &std::collections::BTreeMap<String, mneme_core::RecordId>,
) -> Option<mneme_core::RecordId> {
    if let Some(env) = record
        && let Some(entity_id) = extract_local_ref(env, "entity")
    {
        return Some(entity_id);
    }
    if let Some(entity_id) = extract_header_entity_id(text) {
        return Some(entity_id);
    }
    if let Some(path) = doc.path.as_deref() {
        let key = format!("document:{path}");
        if let Some(&entity_id) = entities_by_external_id.get(&key) {
            return Some(entity_id);
        }
    }
    let hex = doc.record_id.to_hex();
    entities_by_external_id.get(&hex).copied()
}

/// Normalize one candidate label for deterministic case-insensitive matching.
pub(crate) fn normalize_label(label: &str) -> String {
    label
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_ascii_lowercase()
}

/// Whether a normalized term is a stop word.
pub(crate) fn is_stop_word(term: &str) -> bool {
    STOP_WORDS.binary_search(&term).is_ok()
}

/// Tokenize text into normalized salient terms (lowercase ASCII, length >= 3, non-stopword).
pub(crate) fn term_frequencies(text: &str) -> std::collections::BTreeMap<String, u32> {
    let mut counts = std::collections::BTreeMap::<String, u32>::new();
    for raw in text.split(|ch: char| !ch.is_ascii_alphanumeric() && !matches!(ch, '_' | '-')) {
        let trimmed = raw.trim_matches(['-', '_']);
        if trimmed.len() < 3
            || !trimmed
                .as_bytes()
                .first()
                .is_some_and(u8::is_ascii_alphabetic)
        {
            continue;
        }
        let lowered = trimmed.to_ascii_lowercase();
        if is_stop_word(&lowered) {
            continue;
        }
        let entry = counts.entry(lowered).or_insert(0);
        *entry = entry.saturating_add(1);
    }
    counts
}

/// Merge weighted term frequencies from `source` into `target`.
pub(crate) fn merge_weighted_terms(
    target: &mut std::collections::BTreeMap<String, u32>,
    source: &std::collections::BTreeMap<String, u32>,
    weight: u32,
) {
    for (term, &count) in source {
        let entry = target.entry(term.clone()).or_insert(0);
        *entry = entry.saturating_add(count.saturating_mul(weight));
    }
}

/// Check whether `needle` (already lowercase) occurs in `haystack` (already lowercase)
/// at ASCII alphanumeric word boundaries, returning the first match byte offset.
pub(crate) fn find_word_boundary_match(haystack: &str, needle: &str) -> Option<usize> {
    if needle.len() < MIN_MENTION_LEN || haystack.len() < needle.len() {
        return None;
    }
    let bytes = haystack.as_bytes();
    let mut search_from = 0usize;
    while let Some(rel) = haystack[search_from..].find(needle) {
        let start = search_from.saturating_add(rel);
        let end = start.saturating_add(needle.len());
        let left_ok = start == 0 || !bytes[start.saturating_sub(1)].is_ascii_alphanumeric();
        let right_ok = end == bytes.len() || !bytes[end].is_ascii_alphanumeric();
        if left_ok && right_ok {
            return Some(start);
        }
        search_from = start.saturating_add(1);
        if search_from >= haystack.len() {
            break;
        }
    }
    None
}

/// Extract canonical external identifiers (`arXiv:...`, `doi:...`, `github.com/<owner>/<repo>`)
/// from free text.
pub(crate) fn extract_external_identifiers(text: &str) -> std::collections::BTreeSet<String> {
    let lower = text.to_ascii_lowercase();
    let mut out = std::collections::BTreeSet::new();
    extract_arxiv_ids(&lower, &mut out);
    extract_doi_ids(&lower, &mut out);
    extract_github_repos(&lower, &mut out);
    out
}

fn follows_ascii_boundary(head: &str) -> bool {
    head.as_bytes()
        .last()
        .is_none_or(|byte| !byte.is_ascii_alphanumeric())
}

fn extract_arxiv_ids(lower: &str, out: &mut std::collections::BTreeSet<String>) {
    let url_prefixes = [
        "arxiv.org/abs/",
        "arxiv.org/pdf/",
        "alphaxiv.org/abs/",
        "alphaxiv.org/pdf/",
        "arxivb.org/abs/",
        "arxivb.org/pdf/",
    ];
    for prefix in url_prefixes {
        for (start, matched) in lower.match_indices(prefix) {
            let tail = &lower[start.saturating_add(matched.len())..];
            if let Some(id) = parse_arxiv_digits(tail) {
                out.insert(format!("arXiv:{id}"));
            }
        }
    }
    for prefix in ["arxiv:", "arxiv-"] {
        for (start, matched) in lower.match_indices(prefix) {
            let head = &lower[..start];
            if !follows_ascii_boundary(head) {
                continue;
            }
            let tail = lower[start.saturating_add(matched.len())..].trim_start_matches(' ');
            if let Some(id) = parse_arxiv_digits(tail) {
                out.insert(format!("arXiv:{id}"));
            }
        }
    }
}

fn parse_arxiv_digits(tail: &str) -> Option<String> {
    let bytes = tail.as_bytes();
    if bytes.len() < 9 || bytes[4] != b'.' || !bytes[..4].iter().all(u8::is_ascii_digit) {
        return None;
    }
    let suffix_len = bytes[5..]
        .iter()
        .take_while(|byte| byte.is_ascii_digit())
        .count();
    if !(4..=5).contains(&suffix_len) {
        return None;
    }
    let total = 5usize.saturating_add(suffix_len);
    Some(tail[..total].to_owned())
}

fn extract_doi_ids(lower: &str, out: &mut std::collections::BTreeSet<String>) {
    for prefix in ["doi.org/10.", "doi:10.", "doi: 10."] {
        for (start, matched) in lower.match_indices(prefix) {
            let head = &lower[..start];
            if !prefix.starts_with("doi.org/") && !follows_ascii_boundary(head) {
                continue;
            }
            let tail = &lower[start.saturating_add(matched.len())..];
            let token_len = tail
                .bytes()
                .take_while(|byte| {
                    byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'/' | b'-' | b'_')
                })
                .count();
            let candidate = tail[..token_len].trim_end_matches(['.', ',', ';', ')', ']']);
            if candidate.contains('/') && candidate.len() >= 5 {
                out.insert(format!("doi:10.{candidate}"));
            }
        }
    }
}

fn extract_github_repos(lower: &str, out: &mut std::collections::BTreeSet<String>) {
    let prefix = "github.com/";
    for (start, matched) in lower.match_indices(prefix) {
        let tail = &lower[start.saturating_add(matched.len())..];
        let mut parts = tail.split('/');
        let Some(owner) = parts.next() else {
            continue;
        };
        let Some(repo_raw) = parts.next() else {
            continue;
        };
        let repo_len = repo_raw
            .bytes()
            .take_while(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'))
            .count();
        let trimmed_repo = repo_raw[..repo_len].trim_end_matches(['.', ',', ';']);
        let repo = trimmed_repo
            .strip_suffix(".git")
            .unwrap_or(trimmed_repo)
            .trim_end_matches(['.', ',', ';']);
        let owner_valid = !owner.is_empty()
            && owner.len() <= 39
            && owner
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
            && RESERVED_GITHUB_OWNERS.binary_search(&owner).is_err();
        if owner_valid && !repo.is_empty() && repo.len() <= 100 {
            out.insert(format!("github.com/{owner}/{repo}"));
        }
    }
}

/// Extract a bounded single-line snippet centered near `focus_byte` (or the start of content).
pub(crate) fn extract_snippet(text: &str, focus_byte: Option<usize>, max_chars: usize) -> String {
    let cleaned_body = strip_leading_doc_headers(text);
    if cleaned_body.is_empty() {
        return String::new();
    }
    let slice = match focus_byte {
        Some(offset) if offset < text.len() => {
            let start = floor_char_boundary(text, offset.saturating_sub(60));
            let end = ceil_char_boundary(text, offset.saturating_add(max_chars.saturating_mul(2)));
            &text[start..end]
        }
        _ => cleaned_body,
    };
    let collapsed = slice.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut result: String = collapsed.chars().take(max_chars).collect();
    if collapsed.chars().count() > max_chars {
        result.push_str("...");
    }
    result
}

fn strip_leading_doc_headers(text: &str) -> &str {
    let mut offset = 0usize;
    for line in text.split_inclusive('\n') {
        let trimmed = line.trim();
        let is_header = trimmed.is_empty()
            || trimmed.starts_with("= ")
            || trimmed.starts_with("# ")
            || (trimmed.starts_with(':') && trimmed[1..].contains(':'));
        if is_header {
            offset = offset.saturating_add(line.len());
        } else {
            break;
        }
    }
    if offset < text.len() {
        &text[offset..]
    } else {
        text.trim()
    }
}

fn floor_char_boundary(text: &str, index: usize) -> usize {
    let mut idx = index.min(text.len());
    while idx > 0 && !text.is_char_boundary(idx) {
        idx = idx.saturating_sub(1);
    }
    idx
}

fn ceil_char_boundary(text: &str, index: usize) -> usize {
    let mut idx = index.min(text.len());
    while idx < text.len() && !text.is_char_boundary(idx) {
        idx = idx.saturating_add(1);
    }
    idx
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn binary_search_tables_are_strictly_sorted() {
        assert!(STOP_WORDS.windows(2).all(|pair| pair[0] < pair[1]));
        assert!(
            RESERVED_GITHUB_OWNERS
                .windows(2)
                .all(|pair| pair[0] < pair[1])
        );
    }

    #[test]
    fn external_identifier_extraction_normalizes_arxiv_doi_and_github() {
        let ids = extract_external_identifiers(
            "See https://arxiv.org/abs/2610.38981, https://doi.org/10.1145/1234567, and https://github.com/OnixResearch/mneme.git.",
        );
        assert!(ids.contains("arXiv:2610.38981"));
        assert!(ids.contains("doi:10.1145/1234567"));
        assert!(ids.contains("github.com/onixresearch/mneme"));
    }
}
