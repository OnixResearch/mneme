//! Case-insensitive search over one note index.
//!
//! Every indexed note is examined, so a report is exhaustive unless results
//! were cut at the requested limit, a source was skipped, or the index itself
//! was bounded. A bounded report never claims that a phrase is absent.

mod passages;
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
    /// Only the recognized text of a medium the note references matched.
    Recognized,
    Filter,
}

impl MatchKind {
    /// Stable label used by the shell.
    pub fn label(self) -> &'static str {
        match self {
            MatchKind::Title => "title",
            MatchKind::Path => "path",
            MatchKind::Source => "content",
            MatchKind::Recognized => "recognized",
            MatchKind::Filter => "filter",
        }
    }

    fn rank(self) -> u8 {
        match self {
            MatchKind::Title => 0,
            MatchKind::Path => 1,
            MatchKind::Source => 2,
            MatchKind::Recognized => 3,
            MatchKind::Filter => 4,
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
    /// The first page of matching passages of recognized media text.
    pub passages: Vec<PassageMatch>,
    pub passages_total: usize,
}

/// One matching passage of the recognized text of a medium a note references.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PassageMatch {
    /// The capture the passage was recognized from.
    pub media: mneme_core::SourcePin,
    /// The recognized text revision the passage belongs to.
    pub text: mneme_core::SourcePin,
    /// Where the passage lies in the media; absent when it is not aligned.
    pub location: Option<crate::ports::Location>,
    /// A person corrected the text.
    pub is_corrected: bool,
    /// A correction invalidated the text's alignment to its media.
    pub is_alignment_invalidated: bool,
    pub excerpt: String,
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
    passages: Vec<PassageMatch>,
    passages_total: usize,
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
        skipped.extend(unsearched_recognition(entry));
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
    candidates.sort_by(order);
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
            passages: found.passages,
            passages_total: found.passages_total,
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

/// Hits by their matching field, then title, path and identity.
fn order(left: &Candidate<'_>, right: &Candidate<'_>) -> std::cmp::Ordering {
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
    let (passages, passages_total, work) =
        passages::hits(entry, parsed, (0, SEARCH_LINE_PAGE_SIZE), work)?;
    let kind = if query::title_matches(entry, parsed) {
        MatchKind::Title
    } else if query::path_matches(entry, parsed) {
        MatchKind::Path
    } else if lines_total > 0 {
        MatchKind::Source
    } else if passages_total > 0 {
        MatchKind::Recognized
    } else {
        MatchKind::Filter
    };
    Ok((
        Some(Candidate {
            entry,
            kind,
            matches: lines_total.saturating_add(passages_total).max(1),
            lines,
            lines_total,
            passages,
            passages_total,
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

/// Why each of a note's recognized texts that cannot be searched is left out.
fn unsearched_recognition(entry: &crate::vault::Entry) -> impl Iterator<Item = String> + '_ {
    entry.recognized.iter().filter_map(|recognized| {
        recognized
            .lower
            .as_ref()
            .err()
            .map(|reason| format!("{}: recognized text: {reason}", entry.summary.title))
    })
}

/// Read another page of matching passages of one note's recognized media text.
#[allow(unknown_lints, usize_in_public_api)] // passage paging mirrors source line paging
pub fn passages_for(
    index: &crate::vault::NoteIndex,
    document: mneme_core::RecordId,
    query: &str,
    offset: usize,
    limit: usize,
) -> Result<Vec<PassageMatch>, Refusal> {
    let query = validated_query(query)?;
    let parsed = query::parse(&query)?;
    let entry = index
        .entries()
        .iter()
        .find(|entry| entry.summary.document == document)
        .ok_or_else(|| Refusal::Syntax("the note is no longer in this index".to_owned()))?;
    let limit = limit.min(SEARCH_LINE_PAGE_SIZE);
    let (passages, _, _) =
        passages::hits(entry, &parsed, (offset, limit), 0).map_err(|(error, _)| match error {
            query::MatchError::Source(reason) => Refusal::Syntax(reason),
            query::MatchError::RegexWork => Refusal::Syntax(format!(
                "regular-expression work bound of {} checks was reached",
                regex::WORK_LIMIT
            )),
        })?;
    Ok(passages)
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

    fn pin(byte: u8) -> mneme_core::SourcePin {
        mneme_core::SourcePin::new(
            mneme_core::RecordId::from_bytes([byte; 16]),
            mneme_core::RevisionId::from_bytes([byte; 16]),
        )
    }

    fn audio(start_tick: u64, end_tick: u64) -> crate::ports::Location {
        crate::ports::Location::new(&mneme_core::MediaLocation::Audio {
            start_tick,
            end_tick,
            time_base: mneme_core::TimeBase::new(1, 1000).expect("time base"),
            channel: 0,
        })
    }

    /// Recognized text of medium `byte` with segments `(span start, span end,
    /// start tick, end tick)`.
    fn transcript(
        byte: u8,
        content: &str,
        segments: &[(u64, u64, u64, u64)],
    ) -> crate::ports::RecognizedText {
        crate::ports::RecognizedText {
            media: pin(byte),
            text: pin(byte.wrapping_add(1)),
            content: crate::ports::NoteText::Text(content.to_owned()),
            is_corrected: false,
            is_alignment_invalidated: false,
            segments: segments
                .iter()
                .map(|(start, end, from, to)| crate::ports::Segment {
                    span: mneme_core::SourceSpan::new(*start, *end).expect("span"),
                    location: audio(*from, *to),
                })
                .collect(),
        }
    }

    #[test]
    fn a_recognized_passage_is_found_with_its_media_location() {
        let mut memo = note(4, "Memo", "Recorded at the standup.");
        memo.recognized = vec![transcript(
            9,
            "we chose sqlite\nfor the cache\nthen lunch",
            &[(0, 14, 100, 200), (16, 28, 200, 300)],
        )];
        let index = index(vec![memo, note(5, "Other", "nothing here")]);

        let report = run(&index, "sqlite", 10).expect("search");
        assert_eq!(report.hits.len(), 1);
        let hit = &report.hits[0];
        assert_eq!(hit.kind, MatchKind::Recognized);
        assert_eq!(hit.lines_total, 0);
        assert_eq!(hit.passages_total, 1);
        let passage = &hit.passages[0];
        assert_eq!(passage.media, pin(9));
        assert_eq!(passage.text, pin(10));
        assert_eq!(passage.location, Some(audio(100, 200)));
        assert_eq!(passage.excerpt, "we chose sqlite");

        // A phrase outside every segment is found but has no location.
        let report = run(&index, "lunch", 10).expect("search");
        assert_eq!(report.hits[0].passages[0].location, None);
        assert_eq!(report.hits[0].passages[0].excerpt, "then lunch");
    }

    #[test]
    fn terms_of_one_clause_may_match_the_note_and_its_recognized_text() {
        let mut memo = note(4, "Memo", "Recorded at the standup.");
        memo.recognized = vec![transcript(9, "we chose sqlite", &[(0, 14, 100, 200)])];
        let report = run(&index(vec![memo]), "standup sqlite", 10).expect("search");
        assert_eq!(report.hits.len(), 1);
        assert_eq!(report.hits[0].kind, MatchKind::Source);
        assert_eq!(report.hits[0].passages_total, 1);
    }

    #[test]
    fn an_invalidated_alignment_yields_passages_without_locations() {
        let mut memo = note(4, "Memo", "");
        let mut corrected = transcript(9, "we chose Postgres", &[]);
        corrected.is_corrected = true;
        corrected.is_alignment_invalidated = true;
        memo.recognized = vec![corrected];
        let report = run(&index(vec![memo]), "postgres", 10).expect("search");
        let passage = &report.hits[0].passages[0];
        assert!(passage.is_corrected);
        assert!(passage.is_alignment_invalidated);
        assert_eq!(passage.location, None);
    }

    #[test]
    fn a_line_anchored_pattern_matches_an_unaligned_line() {
        let mut memo = note(4, "Memo", "");
        memo.recognized = vec![transcript(9, "we chose lunch\nthen coffee", &[])];
        let report = run(&index(vec![memo]), "/lunch$/", 10).expect("search");
        let hit = &report.hits[0];
        assert_eq!((hit.kind, hit.passages_total), (MatchKind::Recognized, 1));
        assert_eq!(hit.passages[0].excerpt, "we chose lunch");
    }

    #[test]
    fn a_line_query_across_segments_yields_the_line() {
        let mut memo = note(4, "Memo", "");
        memo.recognized = vec![transcript(
            9,
            "sqlite then cache\nlunch",
            &[(0, 5, 0, 100), (12, 16, 200, 300)],
        )];
        let report = run(&index(vec![memo]), "line:sqlite cache", 10).expect("search");
        let hit = &report.hits[0];
        assert_eq!((hit.kind, hit.passages_total), (MatchKind::Recognized, 1));
        assert_eq!(hit.passages[0].excerpt, "sqlite then cache");
        assert_eq!(
            hit.passages[0].location, None,
            "the line spans two segments"
        );
    }

    #[test]
    fn unavailable_recognized_text_makes_a_report_incomplete() {
        let mut memo = note(4, "Memo", "Recorded at the standup.");
        let mut pruned = transcript(9, "", &[]);
        pruned.content = crate::ports::NoteText::Unavailable("the text was pruned".to_owned());
        memo.recognized = vec![pruned];
        let report = run(&index(vec![memo]), "anything", 10).expect("search");
        assert!(report.hits.is_empty());
        assert!(!report.exhaustive);
        assert_eq!(
            report.skipped,
            vec!["Memo: recognized text: the text was pruned".to_owned()]
        );
    }

    #[test]
    fn every_line_that_matches_counts_even_beside_a_matching_segment() {
        let mut memo = note(4, "Memo", "");
        memo.recognized = vec![transcript(
            9,
            "sqlite and cache\nsqlite then cache",
            &[(0, 15, 0, 100), (17, 22, 100, 200), (29, 33, 200, 300)],
        )];
        let report = run(&index(vec![memo]), "line:sqlite cache", 10).expect("search");
        assert_eq!(
            report.hits[0].passages_total, 2,
            "{:?}",
            report.hits[0].passages
        );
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
