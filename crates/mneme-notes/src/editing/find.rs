//! Find and replace in one source.
//!
//! Matching compares characters one to one, optionally ignoring case, and
//! never across a line break. Matches do not overlap: the scan resumes after
//! each match. At most [`MATCH_LIMIT`] matches are returned, and a cut result
//! says so.

/// Matches one search returns.
pub const MATCH_LIMIT: usize = 10_000;

/// Characters a query may hold.
pub const QUERY_LIMIT: usize = 1_000;

/// Whether letter case matters.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Case {
    #[default]
    Ignored,
    Matched,
}

/// One match: where it starts and ends in the source.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Found {
    pub start: crate::editing::Caret,
    pub end: crate::editing::Caret,
}

/// Every match of one query, in source order.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Matches {
    pub found: Vec<Found>,
    /// Set when the scan stopped at [`MATCH_LIMIT`].
    pub is_truncated: bool,
}

impl Matches {
    /// No matches: the result of an empty or refused search.
    pub fn none() -> Matches {
        Matches {
            found: Vec::new(),
            is_truncated: false,
        }
    }

    /// The first match that starts at or after `caret`, wrapping to the first.
    #[allow(unknown_lints, usize_in_public_api)] // positions index the match list
    pub fn next_from(&self, caret: crate::editing::Caret) -> Option<usize> {
        self.found
            .iter()
            .position(|found| found.start >= caret)
            .or_else(|| (!self.found.is_empty()).then_some(0))
    }

    /// The last match that starts before `caret`, wrapping to the last.
    #[allow(unknown_lints, usize_in_public_api)] // positions index the match list
    pub fn previous_from(&self, caret: crate::editing::Caret) -> Option<usize> {
        self.found
            .iter()
            .rposition(|found| found.start < caret)
            .or_else(|| self.found.len().checked_sub(1))
    }
}

/// Why a query cannot be searched.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    Empty,
    TooLong,
    /// The query spans a line break.
    Multiline,
}

impl Refusal {
    /// The reason the shell reports.
    pub fn reason(self) -> String {
        match self {
            Refusal::Empty => "type text to find".to_owned(),
            Refusal::TooLong => format!("a search holds at most {QUERY_LIMIT} characters"),
            Refusal::Multiline => "a search cannot span lines".to_owned(),
        }
    }
}

/// Every match of `query` in `source`.
pub fn matches(source: &str, query: &str, case: Case) -> Result<Matches, Refusal> {
    let needle = needle(query, case)?;
    let mut result = Matches::none();
    for (line_index, line) in super::lines(source).enumerate() {
        for (start, end) in line_matches(line, &needle, case) {
            if result.found.len() >= MATCH_LIMIT {
                result.is_truncated = true;
                return Ok(result);
            }
            result.found.push(Found {
                start: crate::editing::Caret {
                    line: line_index,
                    column: start,
                },
                end: crate::editing::Caret {
                    line: line_index,
                    column: end,
                },
            });
        }
    }
    Ok(result)
}

/// `source` with every match of `query` replaced, and how many were replaced.
///
/// Line endings, including `\r\n`, are kept exactly.
#[allow(unknown_lints, usize_in_public_api)] // a count of replaced matches
pub fn replace_all(
    source: &str,
    query: &str,
    replacement: &str,
    case: Case,
) -> Result<(String, usize), Refusal> {
    let needle = needle(query, case)?;
    let mut replaced = String::with_capacity(source.len());
    let mut count = 0_usize;
    for (index, raw) in source.split('\n').enumerate() {
        if index > 0 {
            replaced.push('\n');
        }
        let (line, ending) = match raw.strip_suffix('\r') {
            Some(line) => (line, "\r"),
            None => (raw, ""),
        };
        let mut copied = 0;
        for (start, end) in line_matches(line, &needle, case) {
            replaced.push_str(&line[copied..start]);
            replaced.push_str(replacement);
            copied = end;
            count = count.saturating_add(1);
        }
        replaced.push_str(&line[copied..]);
        replaced.push_str(ending);
    }
    Ok((replaced, count))
}

/// The query's characters as the scan compares them.
fn needle(query: &str, case: Case) -> Result<Vec<char>, Refusal> {
    if query.is_empty() {
        return Err(Refusal::Empty);
    }
    if query.contains(['\n', '\r']) {
        return Err(Refusal::Multiline);
    }
    if query.chars().count() > QUERY_LIMIT {
        return Err(Refusal::TooLong);
    }
    Ok(query
        .chars()
        .map(|character| fold(character, case))
        .collect())
}

/// The byte ranges of the non-overlapping matches in one line.
fn line_matches(line: &str, needle: &[char], case: Case) -> Vec<(usize, usize)> {
    let characters: Vec<(usize, char)> = line.char_indices().collect();
    // Matches do not overlap, so a line holds at most this many.
    let mut ranges = Vec::with_capacity(characters.len().checked_div(needle.len()).unwrap_or(0));
    let mut start = 0;
    while start + needle.len() <= characters.len() {
        let is_match = needle
            .iter()
            .enumerate()
            .all(|(offset, wanted)| fold(characters[start + offset].1, case) == *wanted);
        if is_match {
            let end = start + needle.len();
            let end_byte = characters.get(end).map_or(line.len(), |(byte, _)| *byte);
            ranges.push((characters[start].0, end_byte));
            start = end;
        } else {
            start += 1;
        }
    }
    ranges
}

/// One character as compared: lowercased when case is ignored and the
/// lowercase form is a single character.
fn fold(character: char, case: Case) -> char {
    match case {
        Case::Matched => character,
        Case::Ignored => {
            let mut lower = character.to_lowercase();
            match (lower.next(), lower.next()) {
                (Some(single), None) => single,
                _ => character,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(line: usize, column: usize) -> crate::editing::Caret {
        crate::editing::Caret { line, column }
    }

    #[test]
    fn matches_report_line_and_byte_columns_and_respect_case() {
        let source = "Alpha beta\nalpha ALPHA\n";
        let ignored = matches(source, "alpha", Case::Ignored).expect("matches");
        let starts: Vec<crate::editing::Caret> =
            ignored.found.iter().map(|found| found.start).collect();
        assert_eq!(starts, vec![at(0, 0), at(1, 0), at(1, 6)]);
        assert_eq!(ignored.found[2].end, at(1, 11));
        let matched = matches(source, "alpha", Case::Matched).expect("matches");
        assert_eq!(matched.found.len(), 1);
        assert_eq!(matched.found[0].start, at(1, 0));
        let unicode = matches("naïve — Naïve", "NAÏVE", Case::Ignored).expect("matches");
        assert_eq!(unicode.found[1].start, at(0, 11));
        assert_eq!(unicode.found[1].end, at(0, 17));
    }

    #[test]
    fn matches_do_not_overlap_and_the_navigation_wraps() {
        let found = matches("aaaa", "aa", Case::Matched).expect("matches");
        assert_eq!(found.found.len(), 2);
        assert_eq!(found.next_from(at(0, 1)), Some(1));
        assert_eq!(found.next_from(at(0, 3)), Some(0));
        assert_eq!(found.previous_from(at(0, 2)), Some(0));
        assert_eq!(found.previous_from(at(0, 0)), Some(1));
        assert_eq!(Matches::none().next_from(at(0, 0)), None);
    }

    #[test]
    fn replace_all_counts_and_keeps_line_endings() {
        let (replaced, count) =
            replace_all("one\r\nOne two\none", "one", "1", Case::Ignored).expect("replace");
        assert_eq!(replaced, "1\r\n1 two\n1");
        assert_eq!(count, 3);
        let (unchanged, none) = replace_all("abc", "x", "y", Case::Matched).expect("replace");
        assert_eq!((unchanged.as_str(), none), ("abc", 0));
    }

    #[test]
    fn empty_multiline_and_overlong_queries_are_refused() {
        assert_eq!(matches("a", "", Case::Ignored), Err(Refusal::Empty));
        assert_eq!(matches("a", "a\nb", Case::Ignored), Err(Refusal::Multiline));
        let long = "q".repeat(QUERY_LIMIT + 1);
        assert_eq!(matches("a", &long, Case::Ignored), Err(Refusal::TooLong));
    }

    #[test]
    fn a_scan_past_the_limit_is_labelled() {
        let source = "x".repeat(MATCH_LIMIT + 5);
        let found = matches(&source, "x", Case::Matched).expect("matches");
        assert_eq!(found.found.len(), MATCH_LIMIT);
        assert!(found.is_truncated);
    }
}
