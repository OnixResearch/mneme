//! Case-insensitive search over one note index.
//!
//! Every indexed note is examined, so a report is exhaustive unless results
//! were cut at the requested limit, a source was skipped, or the index itself
//! was bounded. A bounded report never claims that a phrase is absent.

mod query;
mod regex;

/// Longest accepted query, in characters.
pub const SEARCH_QUERY_LIMIT: usize = 200;
/// Most notes one report returns.
#[allow(unknown_lints, usize_in_public_api)] // bounded by the index note limit
pub const SEARCH_RESULT_LIMIT: usize = crate::vault::INDEX_NOTE_LIMIT;
/// Matching source lines returned for one note at a time.
#[allow(unknown_lints, usize_in_public_api)] // page size for matching source lines
pub const SEARCH_LINE_PAGE_SIZE: usize = 10;
const SEARCH_LINE_TEXT_LIMIT: usize = 240;

/// Which field produced a search match.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MatchKind {
    Title,
    Path,
    Source,
    Filter,
}

impl MatchKind {
    /// Stable label used by the shell.
    pub fn label(self) -> &'static str {
        match self {
            MatchKind::Title => "title",
            MatchKind::Path => "path",
            MatchKind::Source => "content",
            MatchKind::Filter => "filter",
        }
    }

    fn rank(self) -> u8 {
        match self {
            MatchKind::Title => 0,
            MatchKind::Path => 1,
            MatchKind::Source => 2,
            MatchKind::Filter => 3,
        }
    }
}

/// One search hit and its first page of relevant source lines.
#[allow(unknown_lints, usize_in_public_api)] // public search result line numbers mirror the editor
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hit {
    pub note: crate::vault::NoteSummary,
    pub kind: MatchKind,
    pub matches: usize,
    pub lines: Vec<LineMatch>,
    pub lines_total: usize,
}

/// One matching source line. Its line number starts at one.
#[allow(unknown_lints, usize_in_public_api)] // one-based source line numbers
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LineMatch {
    pub line: usize,
    pub text: String,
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
    /// Set when hits were cut at the limit, the index was bounded, or regex
    /// work stopped before every in-scope note could be checked.
    pub truncated: bool,
    /// Set when every note in the scope was searched and every hit returned.
    pub exhaustive: bool,
}

/// Why a query was refused before searching.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// The query is empty after trimming.
    Empty,
    /// The query exceeds [`SEARCH_QUERY_LIMIT`] characters.
    TooLong,
    /// The query uses malformed syntax or a refused regular-expression feature.
    Syntax(String),
}

impl Refusal {
    /// The reason the shell reports.
    pub fn reason(self) -> String {
        match self {
            Refusal::Empty => "search query is required".to_owned(),
            Refusal::TooLong => format!("search query exceeds {SEARCH_QUERY_LIMIT} characters"),
            Refusal::Syntax(reason) => format!("search query syntax: {reason}"),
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

/// A hit with its source index entry, kept until the report is ordered.
struct Candidate<'a> {
    entry: &'a crate::vault::Entry,
    kind: MatchKind,
    matches: usize,
    lines: Vec<LineMatch>,
    lines_total: usize,
}

/// Search every indexed note using the bounded query language.
///
/// Note hits are ordered by their matching field, title, path and identity;
/// each hit includes its first page of matching source lines.
#[allow(unknown_lints, usize_in_public_api)] // result limits mirror collection lengths
pub fn run(index: &crate::vault::NoteIndex, query: &str, limit: usize) -> Result<Report, Refusal> {
    let query = validated_query(query)?;
    let parsed = query::parse(&query)?;
    let limit = limit.clamp(1, SEARCH_RESULT_LIMIT);
    let mut candidates = Vec::with_capacity(index.entries().len());
    let mut skipped = Vec::with_capacity(index.entries().len());
    let mut scanned = 0_usize;
    let mut work = 0_usize;
    for entry in index.entries() {
        if crate::vault::templates::is_path(&entry.summary.path) {
            continue;
        }
        scanned = scanned.saturating_add(1);
        match candidate(entry, &parsed, work) {
            Ok((found, next_work)) => {
                work = next_work;
                if let Some(found) = found {
                    candidates.push(found);
                }
            }
            Err((query::MatchError::Source(reason), next_work)) => {
                work = next_work;
                skipped.push(format!("{}: {reason}", entry.summary.title));
            }
            Err((query::MatchError::RegexWork, _)) => {
                skipped.push(format!(
                    "search stopped: regular-expression work bound of {} checks was reached",
                    regex::WORK_LIMIT
                ));
                break;
            }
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
                    .cmp(&right.entry.summary.document)
            })
    });
    let is_work_limited = skipped
        .iter()
        .any(|reason| reason.starts_with("search stopped:"));
    let is_truncated = candidates.len() > limit || index.is_truncated() || is_work_limited;
    candidates.truncate(limit);
    let hits = candidates
        .into_iter()
        .map(|found| Hit {
            note: found.entry.summary.clone(),
            kind: found.kind,
            matches: found.matches,
            lines: found.lines,
            lines_total: found.lines_total,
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
    parsed: &query::Parsed,
    work: usize,
) -> Result<(Option<Candidate<'a>>, usize), (query::MatchError, usize)> {
    let (is_match, work) = query::matches_entry(entry, parsed, work)?;
    if !is_match {
        return Ok((None, work));
    }
    let (lines, lines_total, work) = line_hits(entry, parsed, 0, SEARCH_LINE_PAGE_SIZE, work)?;
    let kind = if query::title_matches(entry, parsed) {
        MatchKind::Title
    } else if query::path_matches(entry, parsed) {
        MatchKind::Path
    } else if lines_total > 0 {
        MatchKind::Source
    } else {
        MatchKind::Filter
    };
    Ok((
        Some(Candidate {
            entry,
            kind,
            matches: lines_total.max(1),
            lines,
            lines_total,
        }),
        work,
    ))
}

/// Matching lines in one source, with a count used by later line pages.
fn line_hits(
    entry: &crate::vault::Entry,
    parsed: &query::Parsed,
    offset: usize,
    limit: usize,
    mut work: usize,
) -> Result<(Vec<LineMatch>, usize, usize), (query::MatchError, usize)> {
    let (text, lower) = match &entry.body {
        crate::vault::Body::Indexed { text, lower, .. } => (text, lower),
        crate::vault::Body::Skipped(_) => return Ok((Vec::new(), 0, work)),
    };
    let end = offset.saturating_add(limit);
    let eligible = query::line_filters(entry, parsed);
    let mut lines = Vec::with_capacity(limit.min(SEARCH_LINE_PAGE_SIZE));
    let mut total = 0_usize;
    for (position, (line, lowercase)) in text.lines().zip(lower.lines()).enumerate() {
        let (is_relevant, next_work) =
            query::relevant_line(lowercase, line, parsed, &eligible, work)?;
        work = next_work;
        if !is_relevant {
            continue;
        }
        if offset <= total && total < end {
            lines.push(LineMatch {
                line: position.saturating_add(1),
                text: line_excerpt(line),
            });
        }
        total = total.saturating_add(1);
    }
    Ok((lines, total, work))
}

fn line_excerpt(line: &str) -> String {
    let mut excerpt = String::with_capacity(line.len().min(SEARCH_LINE_TEXT_LIMIT));
    let mut characters = line.chars();
    for character in characters.by_ref().take(SEARCH_LINE_TEXT_LIMIT) {
        excerpt.push(character);
    }
    if characters.next().is_some() {
        excerpt.push('…');
    }
    excerpt
}

/// Read another page of matching source lines for one indexed note.
#[allow(unknown_lints, usize_in_public_api)] // source line paging mirrors the index
pub fn lines_for(
    index: &crate::vault::NoteIndex,
    document: mneme_core::RecordId,
    query: &str,
    offset: usize,
    limit: usize,
) -> Result<Vec<LineMatch>, Refusal> {
    let query = validated_query(query)?;
    let parsed = query::parse(&query)?;
    let entry = index
        .entries()
        .iter()
        .find(|entry| entry.summary.document == document)
        .ok_or_else(|| Refusal::Syntax("the note is no longer in this index".to_owned()))?;
    let limit = limit.min(SEARCH_LINE_PAGE_SIZE);
    let (lines, _, _) =
        line_hits(entry, &parsed, offset, limit, 0).map_err(|(error, _)| match error {
            query::MatchError::Source(reason) => Refusal::Syntax(reason),
            query::MatchError::RegexWork => Refusal::Syntax(format!(
                "regular-expression work bound of {} checks was reached",
                regex::WORK_LIMIT
            )),
        })?;
    Ok(lines)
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
    fn title_beats_path_beats_source_and_returns_matching_lines() {
        let mut by_path = note(2, "Second", "nothing here");
        by_path.path = Some("quick/second.adoc".to_owned());
        let index = index(vec![
            note(
                3,
                "Third",
                "= Third\n\nThe Quick brown fox.\nAnother quick line.\n",
            ),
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
        assert_eq!(report.hits[2].lines_total, 2);
        assert!(report.hits[2].lines[0].text.contains("Quick brown fox"));
        assert_eq!(report.scanned, 3);
        assert!(report.exhaustive);
        assert!(!report.truncated);
    }

    #[test]
    fn note_results_and_source_lines_page_past_the_first_page() {
        let notes: Vec<_> = (1..=23)
            .map(|byte| note(byte, &format!("Note {byte}"), "quick"))
            .collect();
        let note_index = index(notes);
        let report = run(&note_index, "quick", SEARCH_RESULT_LIMIT).expect("search");
        assert_eq!(report.hits.len(), 23);
        assert!(report.exhaustive);

        let source = (0..12)
            .map(|number| format!("quick line {number}"))
            .collect::<Vec<_>>()
            .join("\n");
        let note_index = index(vec![note(30, "Many lines", &source)]);
        let report = run(&note_index, "quick", SEARCH_RESULT_LIMIT).expect("search");
        let hit = report.hits.first().expect("line hit");
        assert_eq!(hit.lines.len(), SEARCH_LINE_PAGE_SIZE);
        assert_eq!(hit.lines_total, 12);
        let next = lines_for(
            &note_index,
            hit.note.document,
            "quick",
            hit.lines.len(),
            SEARCH_LINE_PAGE_SIZE,
        )
        .expect("next lines");
        assert_eq!(next.len(), 2);
        assert_eq!(next[0].line, 11);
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
    fn syntax_errors_are_refusals_not_panics() {
        let index = index(vec![note(1, "Alpha", "body")]);
        for query in ["OR quick", "quick OR", "tag:", "task:later", "/(x)/"] {
            assert!(
                run(&index, query, SEARCH_RESULT_LIMIT).is_err(),
                "{query:?}"
            );
        }
    }

    #[test]
    fn regex_work_bound_is_reported_incomplete() {
        let source = "x".repeat(crate::vault::INDEX_SOURCE_LIMIT);
        let index = index(vec![note(1, "Large", &source)]);
        let report = run(&index, "/^aaaaaaaaaaaaaaaa$/", SEARCH_RESULT_LIMIT)
            .expect("bounded search report");
        assert!(report.truncated);
        assert!(!report.exhaustive);
        assert!(report.hits.is_empty());
        assert!(report.skipped.iter().any(|reason| {
            reason.contains("regular-expression work bound")
                && reason.contains(&regex::WORK_LIMIT.to_string())
        }));
    }
}
