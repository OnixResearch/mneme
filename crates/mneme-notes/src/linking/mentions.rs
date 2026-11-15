//! Bounded, source-faithful scans for note names that are not already links.

/// Occurrences one note returns at most.
pub const MENTION_LIMIT: usize = 100;

const EXCERPT_LIMIT: usize = 96;

/// One unlinked occurrence in another committed note.
#[allow(unknown_lints, usize_in_public_api)] // source byte offsets and line numbers
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Occurrence {
    pub note: crate::vault::NoteSummary,
    pub revision: mneme_core::WorkspaceRevisionId,
    pub start: usize,
    pub end: usize,
    pub line: usize,
    pub text: String,
    pub excerpt: String,
    pub source_digest: mneme_core::ContentDigest,
}

/// Unlinked occurrences and the coverage of their committed-source scan.
#[allow(unknown_lints, usize_in_public_api)] // counts mirror the bounded index
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScanReport {
    pub target: mneme_core::RecordId,
    pub occurrences: Vec<Occurrence>,
    pub scanned: usize,
    pub total_in_scope: usize,
    pub skipped: Vec<String>,
    pub truncated: bool,
    pub exhaustive: bool,
}

/// Inputs needed to scan one indexed note without retaining its source.
pub(crate) struct ScanInput<'a> {
    pub note: &'a crate::vault::NoteSummary,
    pub source: &'a str,
    pub format: crate::Format,
    pub terms: &'a [String],
    pub revision: mneme_core::WorkspaceRevisionId,
    pub source_digest: mneme_core::ContentDigest,
    pub limit: usize,
}

/// Find source occurrences in one indexed note, stopping at `limit`.
pub(crate) fn scan_source(input: ScanInput<'_>) -> Vec<Occurrence> {
    let ScanInput {
        note,
        source,
        format,
        terms,
        revision,
        source_digest,
        limit,
    } = input;
    let mut scan = MentionScan {
        note,
        patterns: patterns(terms),
        revision,
        source_digest,
        limit,
        found: Vec::with_capacity(limit.min(MENTION_LIMIT)),
    };
    let mut region = super::Region::Text;
    let mut offset = 0_usize;
    let mut line_number = 1_usize;
    for line in source.split_inclusive('\n') {
        let content = line.trim_end_matches(['\n', '\r']);
        let (next, is_text) = super::next_region(format, region, content.trim());
        region = next;
        if is_text {
            let excluded = exclusions(content, format);
            scan = scan.line(content, offset, line_number, &excluded);
        }
        if scan.found.len() >= limit {
            break;
        }
        offset = offset.saturating_add(line.len());
        line_number = line_number.saturating_add(1);
    }
    scan.found
}

/// Group lowercase spellings by their first character, longest first.
fn patterns(terms: &[String]) -> std::collections::BTreeMap<char, Vec<String>> {
    let mut patterns: std::collections::BTreeMap<char, Vec<String>> =
        std::collections::BTreeMap::new();
    for term in terms {
        let term = term.to_lowercase();
        if let Some(first) = term.chars().next() {
            patterns.entry(first).or_default().push(term);
        }
    }
    for terms in patterns.values_mut() {
        terms.sort_by(|left, right| right.len().cmp(&left.len()).then(left.cmp(right)));
        terms.dedup();
    }
    patterns
}

/// The fixed context and bounded results shared by each source line.
struct MentionScan<'a> {
    note: &'a crate::vault::NoteSummary,
    patterns: std::collections::BTreeMap<char, Vec<String>>,
    revision: mneme_core::WorkspaceRevisionId,
    source_digest: mneme_core::ContentDigest,
    limit: usize,
    found: Vec<Occurrence>,
}

impl MentionScan<'_> {
    /// Add the first non-overlapping whole-word match on each position.
    fn line(
        self,
        line: &str,
        line_start: usize,
        line_number: usize,
        excluded: &[std::ops::Range<usize>],
    ) -> Self {
        let MentionScan {
            note,
            patterns,
            revision,
            source_digest,
            limit,
            mut found,
        } = self;
        let mut position = 0_usize;
        let mut exclusion = 0_usize;
        while position < line.len() && found.len() < limit {
            while excluded
                .get(exclusion)
                .is_some_and(|range| range.end <= position)
            {
                exclusion = exclusion.saturating_add(1);
            }
            if let Some(range) = excluded.get(exclusion)
                && range.start <= position
            {
                position = range.end;
                continue;
            }
            let Some(character) = line.get(position..).and_then(|rest| rest.chars().next()) else {
                break;
            };
            let matched = match_at(line, position, &patterns, excluded);
            if let Some(end) = matched {
                let text = &line[position..end];
                found.push(Occurrence {
                    note: note.clone(),
                    revision,
                    start: line_start.saturating_add(position),
                    end: line_start.saturating_add(end),
                    line: line_number,
                    text: text.to_owned(),
                    excerpt: excerpt(line, position, end),
                    source_digest,
                });
                position = end;
            } else {
                position = position.saturating_add(character.len_utf8());
            }
        }
        MentionScan {
            note,
            patterns,
            revision,
            source_digest,
            limit,
            found,
        }
    }
}

fn match_at(
    line: &str,
    position: usize,
    patterns: &std::collections::BTreeMap<char, Vec<String>>,
    excluded: &[std::ops::Range<usize>],
) -> Option<usize> {
    let is_boundary_before = line[..position]
        .chars()
        .next_back()
        .is_none_or(|before| !is_word_character(before));
    if !is_boundary_before {
        return None;
    }
    let character = line.get(position..)?.chars().next()?;
    let first = character.to_lowercase().next().unwrap_or(character);
    patterns.get(&first)?.iter().find_map(|candidate| {
        let end = matching_end(line, position, candidate)?;
        let is_boundary_after = line[end..]
            .chars()
            .next()
            .is_none_or(|after| !is_word_character(after));
        (is_boundary_after && !overlaps(position..end, excluded)).then_some(end)
    })
}

/// Match an entire folded term without ending inside a multi-character lowercase form.
fn matching_end(line: &str, start: usize, term: &str) -> Option<usize> {
    let mut wanted = term.chars().peekable();
    for (relative, character) in line.get(start..)?.char_indices() {
        let end = start
            .saturating_add(relative)
            .saturating_add(character.len_utf8());
        for folded in character.to_lowercase() {
            if wanted.next() != Some(folded) {
                return None;
            }
        }
        if wanted.peek().is_none() {
            return Some(end);
        }
    }
    None
}

fn is_word_character(character: char) -> bool {
    character.is_alphanumeric() || character == '_'
}

/// Whether any excluded span intersects one candidate.
fn overlaps(candidate: std::ops::Range<usize>, excluded: &[std::ops::Range<usize>]) -> bool {
    excluded
        .iter()
        .take_while(|range| range.start < candidate.end)
        .any(|range| range.end > candidate.start)
}

/// Text around one match, with a fixed character budget.
fn excerpt(line: &str, start: usize, end: usize) -> String {
    let matched = line[start..end].chars().count();
    if matched >= EXCERPT_LIMIT {
        return line[start..]
            .chars()
            .take(EXCERPT_LIMIT.saturating_sub(1))
            .chain(['…'])
            .collect();
    }
    let context = EXCERPT_LIMIT.saturating_sub(matched);
    let left = context / 2;
    let right = context.saturating_sub(left);
    let before = &line[..start];
    let after = &line[end..];
    let before_start = before
        .char_indices()
        .rev()
        .nth(left.saturating_sub(1))
        .map_or(0, |(index, _)| index);
    let after_end = after
        .char_indices()
        .nth(right)
        .map_or(line.len(), |(index, _)| end.saturating_add(index));
    let mut excerpt = String::with_capacity(after_end.saturating_sub(before_start) + 2);
    if before_start > 0 {
        excerpt.push('…');
    }
    excerpt.push_str(&line[before_start..after_end]);
    if after_end < line.len() {
        excerpt.push('…');
    }
    excerpt
}

/// Source ranges that cannot contain unlinked prose occurrences.
fn exclusions(line: &str, format: crate::Format) -> Vec<std::ops::Range<usize>> {
    let mut spans = delimiter_spans(line, b'`');
    if format == crate::Format::AsciiDoc {
        spans.extend(delimiter_spans(line, b'+'));
    }
    for span in super::link_spans(line, format) {
        if super::parse_wiki_target(&line[span.clone()], format).is_some() {
            spans.push(span.start.saturating_sub(2)..span.end.saturating_add(2).min(line.len()));
        }
    }
    match format {
        crate::Format::Markdown => spans.extend(markdown_links(line)),
        crate::Format::AsciiDoc => spans.extend(asciidoc_links(line)),
    }
    spans.sort_by_key(|span| (span.start, span.end));
    merge_spans(spans)
}

/// Merge overlapping or adjacent excluded spans.
fn merge_spans(spans: Vec<std::ops::Range<usize>>) -> Vec<std::ops::Range<usize>> {
    let mut merged: Vec<std::ops::Range<usize>> = Vec::with_capacity(spans.len());
    for span in spans {
        if let Some(last) = merged.last_mut()
            && span.start <= last.end
        {
            last.end = last.end.max(span.end);
        } else {
            merged.push(span);
        }
    }
    merged
}

/// Inline code delimited by equal-length runs of one marker.
fn delimiter_spans(line: &str, marker: u8) -> Vec<std::ops::Range<usize>> {
    let bytes = line.as_bytes();
    let mut spans = Vec::with_capacity(bytes.iter().filter(|byte| **byte == marker).count() / 2);
    let mut position = 0_usize;
    while position < bytes.len() {
        if bytes[position] != marker {
            position = position.saturating_add(1);
            continue;
        }
        let opening_end = run_end(bytes, position, marker);
        let run = opening_end.saturating_sub(position);
        let Some(closing) = matching_run(bytes, opening_end, marker, run) else {
            position = opening_end;
            continue;
        };
        let end = run_end(bytes, closing, marker);
        spans.push(position..end);
        position = end;
    }
    spans
}

fn run_end(bytes: &[u8], start: usize, marker: u8) -> usize {
    let mut end = start;
    while bytes.get(end) == Some(&marker) {
        end = end.saturating_add(1);
    }
    end
}

fn matching_run(bytes: &[u8], start: usize, marker: u8, length: usize) -> Option<usize> {
    let mut position = start;
    while position < bytes.len() {
        if bytes[position] != marker {
            position = position.saturating_add(1);
            continue;
        }
        let end = run_end(bytes, position, marker);
        if end.saturating_sub(position) >= length {
            return Some(position);
        }
        position = end;
    }
    None
}

/// Markdown inline links, images, reference links and link definitions.
fn markdown_links(line: &str) -> Vec<std::ops::Range<usize>> {
    let bytes = line.as_bytes();
    let mut spans = Vec::with_capacity(line.len());
    if line.trim_start().starts_with('[')
        && matching_delimiter(line, line.find('[').unwrap_or(0), b'[', b']')
            .is_some_and(|close| bytes.get(close.saturating_add(1)) == Some(&b':'))
    {
        spans.push(0..line.len());
        return spans;
    }
    let mut position = 0_usize;
    while position < bytes.len() {
        if bytes[position] != b'[' || position > 0 && bytes[position - 1] == b'\\' {
            position = position.saturating_add(1);
            continue;
        }
        let start = if position > 0 && bytes[position - 1] == b'!' {
            position.saturating_sub(1)
        } else {
            position
        };
        let Some(close) = matching_delimiter(line, position, b'[', b']') else {
            position = position.saturating_add(1);
            continue;
        };
        let after = close.saturating_add(1);
        let end = match bytes.get(after) {
            Some(b'(') => matching_delimiter(line, after, b'(', b')').map(|close| close + 1),
            Some(b'[') => matching_delimiter(line, after, b'[', b']').map(|close| close + 1),
            _ => None,
        };
        if let Some(end) = end {
            spans.push(start..end);
            position = end;
        } else {
            position = after;
        }
    }
    spans.extend(url_spans(line, false));
    spans
}

/// Find a matching same-line delimiter, respecting nesting and escapes.
fn matching_delimiter(line: &str, start: usize, opening: u8, closing: u8) -> Option<usize> {
    let bytes = line.as_bytes();
    if bytes.get(start) != Some(&opening) {
        return None;
    }
    let mut depth = 0_usize;
    let mut is_escaped = false;
    for (position, byte) in bytes.iter().enumerate().skip(start) {
        if is_escaped {
            is_escaped = false;
        } else if *byte == b'\\' {
            is_escaped = true;
        } else if *byte == opening {
            depth = depth.saturating_add(1);
        } else if *byte == closing {
            depth = depth.saturating_sub(1);
            if depth == 0 {
                return Some(position);
            }
        }
    }
    None
}

/// AsciiDoc link macros, cross references and linked bare URLs.
fn asciidoc_links(line: &str) -> Vec<std::ops::Range<usize>> {
    let mut spans = url_spans(line, true);
    for prefix in ["link:", "xref:"] {
        let mut search_from = 0_usize;
        while let Some(relative) = line[search_from..].find(prefix) {
            let start = search_from.saturating_add(relative);
            let after_prefix = start.saturating_add(prefix.len());
            let Some(relative_open) = line[after_prefix..].find('[') else {
                break;
            };
            let open = after_prefix.saturating_add(relative_open);
            let Some(close) = matching_delimiter(line, open, b'[', b']') else {
                search_from = open.saturating_add(1);
                continue;
            };
            spans.push(start..close.saturating_add(1));
            search_from = close.saturating_add(1);
        }
    }
    let mut search_from = 0_usize;
    while let Some(relative) = line[search_from..].find("<<") {
        let start = search_from.saturating_add(relative);
        let Some(close) = line[start.saturating_add(2)..].find(">>") else {
            break;
        };
        let end = start
            .saturating_add(2)
            .saturating_add(close)
            .saturating_add(2);
        spans.push(start..end);
        search_from = end;
    }
    spans
}

/// Bare URLs; in AsciiDoc a following bracket label is part of the link.
fn url_spans(line: &str, with_labels: bool) -> Vec<std::ops::Range<usize>> {
    let mut spans = Vec::with_capacity(line.len());
    for prefix in ["https://", "http://", "www."] {
        let mut search_from = 0_usize;
        while let Some(relative) = line[search_from..].find(prefix) {
            let start = search_from.saturating_add(relative);
            let has_boundary = line[..start]
                .chars()
                .next_back()
                .is_none_or(|before| !is_word_character(before));
            let mut end = start;
            for (relative, character) in line[start..].char_indices() {
                if character.is_whitespace() || matches!(character, '<' | '>' | '[' | ']') {
                    break;
                }
                end = start
                    .saturating_add(relative)
                    .saturating_add(character.len_utf8());
            }
            while end > start && line[..end].ends_with(['.', ',', ';', ':', '!', '?', ')']) {
                end = end.saturating_sub(1);
            }
            if has_boundary && end > start {
                if with_labels
                    && line.as_bytes().get(end) == Some(&b'[')
                    && let Some(close) = matching_delimiter(line, end, b'[', b']')
                {
                    end = close.saturating_add(1);
                }
                spans.push(start..end);
            }
            search_from = end.max(start.saturating_add(prefix.len()));
        }
    }
    spans
}

#[cfg(test)]
mod tests {
    use super::*;

    fn note() -> crate::vault::NoteSummary {
        crate::vault::NoteSummary {
            document: mneme_core::RecordId::from_bytes([1; 16]),
            title: "Source".to_owned(),
            path: "source.md".to_owned(),
            pending_draft: false,
        }
    }

    fn occurrences(source: &str, format: crate::Format, terms: &[String]) -> Vec<Occurrence> {
        scan_source(ScanInput {
            note: &note(),
            source,
            format,
            terms,
            revision: mneme_core::WorkspaceRevisionId::from_bytes([2; 16]),
            source_digest: mneme_core::ContentDigest::of_source_bytes(source.as_bytes()),
            limit: MENTION_LIMIT.saturating_add(1),
        })
    }

    #[test]
    fn markdown_scans_skip_code_links_and_longer_words() {
        let source = "Garden Plan here.\n`Garden Plan` [Garden Plan](doc.md) [[Garden Plan]]\nXGarden Plan Garden Planner Garden PlanX\n~~~\nGarden Plan\n~~~\n";
        let found = occurrences(source, crate::Format::Markdown, &["Garden Plan".to_owned()]);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].text, "Garden Plan");
        assert_eq!(found[0].line, 1);
        assert_eq!(found[0].excerpt, "Garden Plan here.");
    }

    #[test]
    fn asciidoc_scans_skip_link_macros_code_and_cross_references() {
        let source = "Garden Plan in text. link:page.adoc[Garden Plan] https://site.test[Garden Plan]\n`Garden Plan` +Garden Plan+ <<target,Garden Plan>>\n----\nGarden Plan\n----\n";
        let found = occurrences(source, crate::Format::AsciiDoc, &["Garden Plan".to_owned()]);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].line, 1);
        assert_eq!(found[0].text, "Garden Plan");
    }

    #[test]
    fn scan_stops_at_the_requested_result_limit() {
        let source = (0..=MENTION_LIMIT)
            .map(|_| "Garden Plan")
            .collect::<Vec<_>>()
            .join(" ");
        let found = scan_source(ScanInput {
            note: &note(),
            source: &source,
            format: crate::Format::Markdown,
            terms: &["Garden Plan".to_owned()],
            revision: mneme_core::WorkspaceRevisionId::from_bytes([2; 16]),
            source_digest: mneme_core::ContentDigest::of_source_bytes(source.as_bytes()),
            limit: MENTION_LIMIT,
        });
        assert_eq!(found.len(), MENTION_LIMIT);
    }
}
