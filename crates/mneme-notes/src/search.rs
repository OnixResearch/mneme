//! Case-insensitive search over one note index.
//!
//! Every indexed note is examined, so a report is exhaustive unless results
//! were cut at the requested limit, a source was skipped, or the index itself
//! was bounded. A bounded report never claims that a phrase is absent.

/// Longest accepted query, in characters.
pub const SEARCH_QUERY_LIMIT: usize = 200;
/// Most hits one report returns.
pub const SEARCH_RESULT_LIMIT: usize = 20;
/// Characters of context in one snippet.
pub const SEARCH_SNIPPET_CHARS: usize = 160;

/// Which field produced a search match.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MatchKind {
    Title,
    Path,
    Source,
}

impl MatchKind {
    /// Stable label used by the shell.
    pub fn label(self) -> &'static str {
        match self {
            MatchKind::Title => "title",
            MatchKind::Path => "path",
            MatchKind::Source => "content",
        }
    }

    fn rank(self) -> u8 {
        match self {
            MatchKind::Title => 0,
            MatchKind::Path => 1,
            MatchKind::Source => 2,
        }
    }
}

/// One search hit: the note, its strongest matching field and a snippet for a
/// source match.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hit {
    pub note: crate::vault::NoteSummary,
    pub kind: MatchKind,
    pub matches: usize,
    pub snippet: Option<String>,
}

/// One search over one index.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Report {
    pub query: String,
    pub hits: Vec<Hit>,
    /// Notes examined, whether decided by title, path or source text.
    pub scanned: usize,
    /// Notes whose source was not searched, with the reason.
    pub skipped: Vec<String>,
    /// Set when hits were cut at the limit or the index itself was bounded.
    pub truncated: bool,
    /// Set when every note in the scope was searched and every hit returned.
    pub exhaustive: bool,
}

/// Why a query was refused before searching.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// The query is empty after trimming.
    Empty,
    /// The query exceeds [`SEARCH_QUERY_LIMIT`] characters.
    TooLong,
}

impl Refusal {
    /// The reason the shell reports.
    pub fn reason(self) -> String {
        match self {
            Refusal::Empty => "search query is required".to_owned(),
            Refusal::TooLong => format!("search query exceeds {SEARCH_QUERY_LIMIT} characters"),
        }
    }
}

/// Trim and check a query.
pub fn validated_query(query: &str) -> Result<String, Refusal> {
    let query = query.trim();
    if query.is_empty() {
        return Err(Refusal::Empty);
    }
    if query.chars().count() > SEARCH_QUERY_LIMIT {
        return Err(Refusal::TooLong);
    }
    Ok(query.to_owned())
}

/// A hit before its snippet is cut: the entry it came from is kept so the
/// snippet is only computed for hits the report returns.
struct Candidate<'a> {
    entry: &'a crate::vault::Entry,
    kind: MatchKind,
    matches: usize,
}

/// Search titles, paths and committed sources of every indexed note.
///
/// Hits are one per note with its strongest field (title, then path, then
/// source), ordered by that field, normalized title, path and identity, and cut
/// at `limit` (clamped to `1..=SEARCH_RESULT_LIMIT`).
#[allow(unknown_lints, usize_in_public_api)] // result limits mirror collection lengths
pub fn run(index: &crate::vault::NoteIndex, query: &str, limit: usize) -> Result<Report, Refusal> {
    let query = validated_query(query)?;
    let limit = limit.clamp(1, SEARCH_RESULT_LIMIT);
    let needle = query.to_lowercase();
    let mut candidates = Vec::with_capacity(index.entries().len());
    let mut skipped = Vec::with_capacity(index.entries().len());
    let mut scanned = 0_usize;
    for entry in index.entries() {
        if crate::vault::templates::is_path(&entry.summary.path) {
            continue;
        }
        scanned = scanned.saturating_add(1);
        match candidate(entry, &needle) {
            Ok(Some(found)) => candidates.push(found),
            Ok(None) => {}
            Err(reason) => skipped.push(format!("{}: {reason}", entry.summary.title)),
        }
    }
    candidates.sort_by(|left, right| {
        left.kind
            .rank()
            .cmp(&right.kind.rank())
            .then_with(|| left.entry.title_key.cmp(&right.entry.title_key))
            .then_with(|| left.entry.summary.path.cmp(&right.entry.summary.path))
            .then_with(|| {
                left.entry
                    .summary
                    .document
                    .to_hex()
                    .cmp(&right.entry.summary.document.to_hex())
            })
    });
    let is_truncated = candidates.len() > limit || index.is_truncated();
    candidates.truncate(limit);
    let hits = candidates
        .into_iter()
        .map(|found| Hit {
            note: found.entry.summary.clone(),
            kind: found.kind,
            matches: found.matches,
            snippet: match (found.kind, &found.entry.body) {
                (MatchKind::Source, crate::vault::Body::Indexed { text, .. }) => {
                    snippet_for(text, &needle, &query)
                }
                _ => None,
            },
        })
        .collect();
    Ok(Report {
        query,
        hits,
        scanned,
        exhaustive: !is_truncated && skipped.is_empty(),
        skipped,
        truncated: is_truncated,
    })
}

/// Match one note: its strongest field, no match, or why its source was not
/// searched.
fn candidate<'a>(
    entry: &'a crate::vault::Entry,
    needle: &str,
) -> Result<Option<Candidate<'a>>, String> {
    let title_matches = entry.lower_title.match_indices(needle).count();
    if title_matches > 0 {
        return Ok(Some(Candidate {
            entry,
            kind: MatchKind::Title,
            matches: title_matches,
        }));
    }
    let path_matches = entry.lower_path.match_indices(needle).count();
    if path_matches > 0 {
        return Ok(Some(Candidate {
            entry,
            kind: MatchKind::Path,
            matches: path_matches,
        }));
    }
    match &entry.body {
        crate::vault::Body::Indexed { lower, .. } => {
            let source_matches = lower.match_indices(needle).count();
            Ok((source_matches > 0).then_some(Candidate {
                entry,
                kind: MatchKind::Source,
                matches: source_matches,
            }))
        }
        crate::vault::Body::Skipped(reason) => Err(reason.clone()),
    }
}

/// Lowercase text and the source character index of each lowercase character.
fn lowercase_with_map(text: &str) -> (String, Vec<usize>) {
    let mut lower = String::with_capacity(text.len());
    let mut map = Vec::with_capacity(text.len());
    for (index, character) in text.chars().enumerate() {
        for lower_character in character.to_lowercase() {
            lower.push(lower_character);
            map.push(index);
        }
    }
    (lower, map)
}

/// The first match with its surrounding context, whitespace collapsed.
fn snippet_for(text: &str, needle: &str, query: &str) -> Option<String> {
    let (lower, map) = lowercase_with_map(text);
    let byte = lower.find(needle)?;
    let lowered_char = lower.get(..byte)?.chars().count();
    let original = *map.get(lowered_char)?;
    let characters: Vec<char> = text.chars().collect();
    let context = SEARCH_SNIPPET_CHARS / 2;
    let start = original.saturating_sub(context);
    let end = original
        .saturating_add(query.chars().count())
        .saturating_add(context)
        .min(characters.len());
    let snippet: String = characters.get(start..end)?.iter().collect();
    let mut snippet = snippet.split_whitespace().collect::<Vec<_>>().join(" ");
    if start > 0 {
        snippet = format!("… {snippet}");
    }
    if end < characters.len() {
        snippet.push_str(" …");
    }
    Some(snippet)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn note(byte: u8, title: &str, text: &str) -> crate::ports::CatalogNote {
        crate::vault::tests::note(byte, title, text)
    }

    fn index(notes: Vec<crate::ports::CatalogNote>) -> crate::vault::NoteIndex {
        crate::vault::tests::index(notes)
    }

    #[test]
    fn title_beats_path_beats_source_and_snippets_cover_source_hits() {
        let mut by_path = note(2, "Second", "nothing here");
        by_path.path = Some("quick/second.adoc".to_owned());
        let index = index(vec![
            note(3, "Third", "= Third\n\nThe Quick brown fox.\n"),
            by_path,
            note(1, "Quick start", "body"),
        ]);
        let report = run(&index, "  quick ", SEARCH_RESULT_LIMIT).expect("search");
        let kinds: Vec<MatchKind> = report.hits.iter().map(|hit| hit.kind).collect();
        assert_eq!(
            kinds,
            vec![MatchKind::Title, MatchKind::Path, MatchKind::Source]
        );
        assert_eq!(report.query, "quick");
        assert_eq!(report.hits[0].snippet, None);
        let snippet = report.hits[2].snippet.as_deref().expect("snippet");
        assert!(snippet.contains("Quick brown fox"), "{snippet}");
        assert_eq!(report.scanned, 3);
        assert!(report.exhaustive);
        assert!(!report.truncated);
    }

    #[test]
    fn a_cut_result_set_or_skipped_source_is_never_exhaustive() {
        let notes: Vec<_> = (1..=5)
            .map(|byte| note(byte, &format!("Note {byte}"), "quick match"))
            .collect();
        let full = index(notes);
        let report = run(&full, "quick", 3).expect("search");
        assert_eq!(report.hits.len(), 3);
        assert!(report.truncated);
        assert!(!report.exhaustive);

        let mut broken = note(9, "Broken", "");
        broken.text = crate::ports::NoteText::Unavailable("source is erased".to_owned());
        let partial = index(vec![note(1, "Alpha", "quick"), broken]);
        let report = run(&partial, "quick", SEARCH_RESULT_LIMIT).expect("search");
        assert_eq!(report.hits.len(), 1);
        assert_eq!(report.skipped, vec!["Broken: source is erased".to_owned()]);
        assert!(!report.exhaustive);
        assert!(!report.truncated);
    }

    #[test]
    fn a_title_match_does_not_need_a_readable_source() {
        let mut broken = note(1, "Quick facts", "");
        broken.text = crate::ports::NoteText::Unavailable("pruned".to_owned());
        let index = index(vec![broken]);
        let report = run(&index, "quick", SEARCH_RESULT_LIMIT).expect("search");
        assert_eq!(report.hits[0].note.document, crate::vault::tests::id(1));
        assert!(report.skipped.is_empty());
        assert!(report.exhaustive);
    }

    #[test]
    fn empty_and_overlong_queries_are_refused() {
        let index = index(vec![]);
        assert_eq!(run(&index, "   ", 5), Err(Refusal::Empty));
        assert_eq!(
            run(&index, &"q".repeat(SEARCH_QUERY_LIMIT + 1), 5),
            Err(Refusal::TooLong)
        );
        assert_eq!(
            Refusal::TooLong.reason(),
            "search query exceeds 200 characters"
        );
    }

    #[test]
    fn snippets_map_case_folded_positions_back_to_the_source() {
        let text = format!("{} İstanbul quick tail", "word ".repeat(40));
        let snippet = snippet_for(&text, "quick", "quick").expect("snippet");
        assert!(snippet.starts_with("… "));
        assert!(snippet.contains("İstanbul quick tail"), "{snippet}");
    }
}
