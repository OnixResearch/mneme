//! The headings of a note, for its outline and for heading links, and the
//! parts its rendered view edits one at a time.
//!
//! Markdown headings are ATX headings outside front matter and fenced code;
//! AsciiDoc headings are `=` titles outside listing, literal and comment
//! blocks. A heading's text is trimmed and, in Markdown, loses closing `#`s.
//! [`lists`] edits Markdown list items as an outline.

pub mod lists;

/// Headings one outline lists at most.
pub const HEADING_LIMIT: usize = 1_000;

/// Parts one note is split into at most; past the bound the last part runs to
/// the end of the note.
pub const PART_LIMIT: usize = 10_000;

/// One heading of a note.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Heading {
    /// One for a title, up to six.
    pub level: u8,
    pub text: String,
    /// The zero-based source line of the heading.
    pub line: usize,
}

/// The headings of a source in `format`, in source order.
pub fn headings(source: &str, format: crate::Format) -> Vec<Heading> {
    let lines = crate::lines::of(source);
    let mut found = Vec::with_capacity(lines.clone().count().min(HEADING_LIMIT));
    let mut state = crate::editing::highlight::LineState::of_source(format, source);
    for (line, text) in lines.map(crate::lines::without_ending).enumerate() {
        let (spans, next) = crate::editing::highlight::scan(state, text);
        state = next;
        let is_heading = spans.first().is_some_and(|span| {
            span.start == 0
                && span.end == text.len()
                && matches!(
                    span.category,
                    crate::editing::highlight::Category::Title
                        | crate::editing::highlight::Category::Heading
                )
        });
        if !is_heading {
            continue;
        }
        if let Some(heading) = heading_of(text, line, format) {
            found.push(heading);
            if found.len() >= HEADING_LIMIT {
                break;
            }
        }
    }
    found
}

/// The heading a highlighted heading line holds.
fn heading_of(text: &str, line: usize, format: crate::Format) -> Option<Heading> {
    let marker = match format {
        crate::Format::Markdown => '#',
        crate::Format::AsciiDoc => '=',
    };
    let trimmed = text.trim_start();
    let count = trimmed
        .chars()
        .take_while(|character| *character == marker)
        .count();
    let rest = trimmed[count..].trim();
    let rest = match format {
        crate::Format::Markdown => rest.trim_end_matches('#').trim_end(),
        crate::Format::AsciiDoc => rest,
    };
    let level = u8::try_from(count)
        .ok()
        .filter(|level| (1..=6).contains(level))?;
    (!rest.is_empty()).then(|| Heading {
        level,
        text: rest.to_owned(),
        line,
    })
}

/// The first heading whose text matches `wanted` after
/// [`normalize`](crate::linking::normalize), as a `[[note#heading]]` link
/// names it.
pub fn find(source: &str, format: crate::Format, wanted: &str) -> Option<Heading> {
    let wanted = crate::linking::normalize(wanted);
    headings(source, format)
        .into_iter()
        .find(|heading| crate::linking::normalize(&heading.text) == wanted)
}

/// The zero-based line ranges a note's rendered view edits one at a time, in
/// source order.
///
/// A part is a run of non-blank lines. A heading stands alone. Fenced code,
/// AsciiDoc delimited blocks, Markdown front matter, HTML comments and the
/// AsciiDoc document header stay whole across blank lines; a list stays whole
/// across blank lines between its items; AsciiDoc block attribute, anchor and
/// title lines stay with the block or section they precede. Blank lines
/// between parts belong to none.
#[allow(unknown_lints, usize_in_public_api)] // line indexes mirror the editor's line positions
pub fn parts(source: &str, format: crate::Format) -> Vec<std::ops::Range<usize>> {
    let lines: Vec<&str> = crate::lines::of(source)
        .map(crate::lines::without_ending)
        .collect();
    let mut found = Vec::with_capacity(lines.len().min(PART_LIMIT));
    let mut start = 0;
    while start < lines.len() {
        if is_blank(lines[start]) {
            start += 1;
            continue;
        }
        let end = if found.len() + 1 == PART_LIMIT {
            lines.len()
        } else {
            match format {
                crate::Format::Markdown => markdown_part_end(&lines, start),
                crate::Format::AsciiDoc => asciidoc_part_end(&lines, start),
            }
        };
        found.push(start..end);
        start = end;
    }
    found
}

pub(crate) fn is_blank(line: &str) -> bool {
    line.trim().is_empty()
}

/// `source` with `text` added as a part of its own right after the part that
/// holds line `line` (after `line` itself when it is blank or past the last
/// part), with blank lines around it where needed; and the zero-based line
/// `text` starts on. Lines are those [`crate::lines`] splits, and the line
/// breaks added are the source's own, the first line's ending or `\n`. Every
/// other byte of `source` is kept.
#[allow(unknown_lints, usize_in_public_api)] // line indexes mirror the editor's line positions
pub fn insert_part(
    source: &str,
    format: crate::Format,
    line: usize,
    text: &str,
) -> (String, usize) {
    let after = parts(source, format)
        .into_iter()
        .find(|part| part.contains(&line))
        .map_or(line.saturating_add(1), |part| part.end);
    let ending = crate::lines::of(source)
        .next()
        .map(crate::lines::ending)
        .filter(|ending| !ending.is_empty())
        .unwrap_or("\n");
    // The byte offset where line `after` starts, or the end of the source.
    let at = crate::lines::of(source)
        .take(after)
        .map(str::len)
        .fold(0_usize, usize::saturating_add)
        .min(source.len());
    let (before, rest) = source.split_at(at);
    let last = crate::lines::of(before).last();
    let is_after_content = last.is_some_and(|last| !is_blank(last));
    let is_before_content = crate::lines::of(rest)
        .next()
        .is_some_and(|next| !is_blank(next));
    let mut inserted = String::with_capacity(source.len() + text.len() + 4);
    inserted.push_str(before);
    if last.is_some_and(|last| crate::lines::ending(last).is_empty()) {
        inserted.push_str(ending);
    }
    if is_after_content {
        inserted.push_str(ending);
    }
    let start = crate::lines::of(&inserted).count();
    inserted.push_str(text);
    inserted.push_str(ending);
    if is_before_content {
        inserted.push_str(ending);
    }
    inserted.push_str(rest);
    (inserted, start)
}

/// The first index at or after `from` whose line satisfies `is_close`, plus
/// one, or the line count when none does.
fn closing(lines: &[&str], from: usize, mut is_close: impl FnMut(&str) -> bool) -> usize {
    lines
        .iter()
        .enumerate()
        .skip(from)
        .find(|(_, line)| is_close(line))
        .map_or(lines.len(), |(index, _)| index + 1)
}

/// The next non-blank line at or after `from`.
fn next_content<'a>(lines: &[&'a str], from: usize) -> Option<(usize, &'a str)> {
    lines
        .iter()
        .enumerate()
        .skip(from)
        .find(|(_, line)| !is_blank(line))
        .map(|(index, line)| (index, *line))
}

/// Whether `line` is an ATX heading: one to six `#`, then a space, a tab or
/// nothing.
pub(crate) fn is_markdown_heading(line: &str) -> bool {
    let trimmed = line.trim_start();
    let level = trimmed.bytes().take_while(|byte| *byte == b'#').count();
    let rest = &trimmed[level..];
    (1..=6).contains(&level) && (rest.is_empty() || rest.starts_with([' ', '\t']))
}

/// Whether `line` starts with a list item marker: `-`, `*` or `+`, or digits
/// and `.` or `)`, then a space or a tab.
pub(crate) fn is_markdown_list_item(line: &str) -> bool {
    let trimmed = line.trim_start();
    let digits = trimmed.bytes().take_while(u8::is_ascii_digit).count();
    let marker = match trimmed.as_bytes().first() {
        Some(b'-' | b'*' | b'+') => 1,
        _ if digits > 0 && matches!(trimmed.as_bytes().get(digits), Some(b'.' | b')')) => {
            digits + 1
        }
        _ => return false,
    };
    matches!(trimmed.as_bytes().get(marker), Some(b' ' | b'\t'))
}

fn is_indented(line: &str) -> bool {
    line.starts_with("  ") || line.starts_with('\t')
}

/// Where the Markdown part starting at `start` ends.
///
/// Fenced code is found as [`crate::fence::Scanner`] finds it, from the top
/// level at `start`: a top-level fence opening there is its own part, one
/// opening after a paragraph's line ends the paragraph, and the lines of a
/// fence inside a list item or block quote stay in that part whatever they
/// hold.
fn markdown_part_end(lines: &[&str], start: usize) -> usize {
    let line = lines[start];
    if start == 0
        && let Some(header) = crate::frontmatter::line_count(lines)
    {
        return header;
    }
    let is_list = is_markdown_list_item(line);
    let mut scanner = crate::fence::Scanner::default();
    let (next, kind) = scanner.line(line);
    scanner = next;
    let is_open = matches!(kind, crate::fence::Line::Open { .. });
    if is_open && !is_list && !is_quoted(line) {
        return closing(lines, start + 1, |line| {
            let (next, kind) = std::mem::take(&mut scanner).line(line);
            scanner = next;
            kind == crate::fence::Line::Close
        });
    }
    if line.trim_start().starts_with("<!--") && !line.contains("-->") {
        return closing(lines, start + 1, |line| line.contains("-->"));
    }
    if is_markdown_heading(line) {
        return start + 1;
    }
    let mut index = start + 1;
    while index < lines.len() {
        let line = lines[index];
        let is_in_fence = scanner.is_in_fence();
        let (next, kind) = scanner.line(line);
        scanner = next;
        // A line that ends the fence's container is no longer its code: it
        // is text or opens a fence of its own, and is read below as such.
        if is_in_fence
            && matches!(
                kind,
                crate::fence::Line::Code { .. } | crate::fence::Line::Close
            )
        {
            index += 1;
            continue;
        }
        if is_blank(line) {
            let is_continued = is_list
                && next_content(lines, index)
                    .is_some_and(|(_, next)| is_markdown_list_item(next) || is_indented(next));
            if !is_continued {
                return index;
            }
            index = next_content(lines, index).map_or(lines.len(), |(next, _)| next);
            continue;
        }
        let is_new_fence = matches!(kind, crate::fence::Line::Open { .. })
            && !is_quoted(line)
            && (!is_list || !is_indented(line));
        if is_markdown_heading(line) || is_new_fence || line.trim_start().starts_with("<!--") {
            return index;
        }
        index += 1;
    }
    lines.len()
}

/// Whether a Markdown line starts in a block quote.
fn is_quoted(line: &str) -> bool {
    line.trim_start_matches([' ', '\t']).starts_with('>')
}

/// An AsciiDoc block delimiter: four or more of one delimiter character, `--`
/// for an open block or `|===` for a table.
pub(crate) fn is_asciidoc_delimiter(line: &str) -> bool {
    let trimmed = line.trim_end();
    if trimmed == "--" || trimmed == "|===" {
        return true;
    }
    let bytes = trimmed.as_bytes();
    bytes.len() >= 4
        && matches!(bytes[0], b'-' | b'.' | b'=' | b'*' | b'_' | b'+' | b'/')
        && bytes.iter().all(|byte| *byte == bytes[0])
}

pub(crate) fn is_asciidoc_title(line: &str) -> bool {
    let level = line.bytes().take_while(|byte| *byte == b'=').count();
    (1..=6).contains(&level) && line[level..].starts_with(' ')
}

/// A line that belongs to the block after it: a block attribute list, an
/// anchor or a block title.
pub(crate) fn is_asciidoc_lead(line: &str) -> bool {
    let trimmed = line.trim_end();
    let is_attribute = trimmed.starts_with('[') && trimmed.ends_with(']');
    let is_title = trimmed
        .strip_prefix('.')
        .and_then(|rest| rest.chars().next())
        .is_some_and(|first| !first.is_whitespace() && first != '.');
    is_attribute || is_title
}

pub(crate) fn is_asciidoc_list_item(line: &str) -> bool {
    let trimmed = line.trim_start();
    let markers = trimmed
        .bytes()
        .take_while(|byte| matches!(byte, b'*' | b'.' | b'-'))
        .count();
    let digits = trimmed.bytes().take_while(u8::is_ascii_digit).count();
    let is_marked = markers > 0 && trimmed[markers..].starts_with(' ');
    let is_numbered = digits > 0 && trimmed[digits..].starts_with(". ");
    let is_term = trimmed.contains(":: ") || trimmed.trim_end().ends_with("::");
    is_marked || is_numbered || is_term
}

/// Where the AsciiDoc part starting at `start` ends.
fn asciidoc_part_end(lines: &[&str], start: usize) -> usize {
    let line = lines[start];
    if start == 0 && line.starts_with("= ") {
        return lines
            .iter()
            .enumerate()
            .skip(1)
            .find(|(_, line)| is_blank(line))
            .map_or(lines.len(), |(index, _)| index);
    }
    let leads = lines[start..]
        .iter()
        .take_while(|line| is_asciidoc_lead(line))
        .count();
    let head = start + leads;
    match lines.get(head) {
        Some(line) if is_asciidoc_delimiter(line) => {
            let delimiter = line.trim_end();
            return closing(lines, head + 1, |line| line.trim_end() == delimiter);
        }
        Some(line) if is_asciidoc_title(line) => return head + 1,
        Some(_) | None => {}
    }
    asciidoc_run_end(lines, start, head)
}

/// Where an AsciiDoc paragraph or list run that starts at `start` ends; its
/// lead lines end at `head`.
fn asciidoc_run_end(lines: &[&str], start: usize, head: usize) -> usize {
    let is_list = lines
        .get(head)
        .is_some_and(|line| is_asciidoc_list_item(line));
    let mut index = head + 1;
    while index < lines.len() {
        let line = lines[index];
        if is_blank(line) {
            let is_continued = is_list
                && next_content(lines, index).is_some_and(|(_, next)| is_asciidoc_list_item(next));
            if !is_continued {
                return index;
            }
            index = next_content(lines, index).map_or(lines.len(), |(next, _)| next);
            continue;
        }
        if is_asciidoc_delimiter(line) && lines[index - 1].trim_end() == "+" {
            // A list continuation attaches the delimited block to the item.
            let delimiter = line.trim_end();
            index = closing(lines, index + 1, |line| line.trim_end() == delimiter);
            continue;
        }
        if is_asciidoc_delimiter(line) || is_asciidoc_title(line) {
            // Lead lines just above the block or section go with it.
            let leads = lines[start..index]
                .iter()
                .rev()
                .take_while(|line| is_asciidoc_lead(line))
                .count();
            return (index - leads).max(start + 1);
        }
        index += 1;
    }
    lines.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn named(found: &[Heading]) -> Vec<(u8, &str, usize)> {
        found
            .iter()
            .map(|heading| (heading.level, heading.text.as_str(), heading.line))
            .collect()
    }

    #[test]
    fn markdown_headings_skip_front_matter_and_code() {
        let source = "---\ntitle: T\n---\n# Plan\ntext\n## Beds ##\n```\n# not a heading\n```\n#tag\n### Late\n";
        assert_eq!(
            named(&headings(source, crate::Format::Markdown)),
            vec![(1, "Plan", 3), (2, "Beds", 5), (3, "Late", 10)]
        );
        let line = |wanted: &str| {
            find(source, crate::Format::Markdown, wanted).map(|heading| heading.line)
        };
        assert_eq!(line("  beds "), Some(5));
        assert_eq!(line("Missing"), None);
    }

    #[test]
    fn asciidoc_headings_skip_listing_blocks() {
        let source = "= Title\n\n== Section\n----\n== not a heading\n----\n=== Sub\n====\n";
        assert_eq!(
            named(&headings(source, crate::Format::AsciiDoc)),
            vec![(1, "Title", 0), (2, "Section", 2), (3, "Sub", 6)]
        );
    }

    /// Each part's lines joined, for readable assertions.
    fn split(source: &str, format: crate::Format) -> Vec<String> {
        let lines: Vec<&str> = source.lines().collect();
        parts(source, format)
            .into_iter()
            .map(|range| lines[range].join("|"))
            .collect()
    }

    #[test]
    fn markdown_parts_keep_fences_front_matter_and_lists_whole() {
        let source = "---\ntitle: T\n\nstatus: todo\n---\n# Plan\nFirst line\nsecond line\n\n```\ncode\n\nmore\n```\n- one\n\n- two\n  indented\n\nAfter list\n## Next\n<!-- a\n\nb -->\n";
        assert_eq!(
            split(source, crate::Format::Markdown),
            vec![
                "---|title: T||status: todo|---",
                "# Plan",
                "First line|second line",
                "```|code||more|```",
                "- one||- two|  indented",
                "After list",
                "## Next",
                "<!-- a||b -->",
            ]
        );
        assert_eq!(split("\n\n", crate::Format::Markdown), Vec::<String>::new());
        assert_eq!(
            split(
                "Text\n```\nopen fence\n\nnever closed",
                crate::Format::Markdown
            ),
            vec!["Text", "```|open fence||never closed"]
        );
    }

    #[test]
    fn markdown_parts_find_fences_by_column_and_container() {
        let markdown = crate::Format::Markdown;
        assert_eq!(
            split("Text\n   ```\n# code\n   ```\n", markdown),
            vec!["Text", "   ```|# code|   ```"]
        );
        assert_eq!(
            split("Text\n\t```\nmore\n", markdown),
            vec!["Text|\t```|more"]
        );
        assert_eq!(
            split(
                "- item\n  ```\n  # not a heading\n\n  ```\n\nafter\n",
                markdown
            ),
            vec!["- item|  ```|  # not a heading||  ```", "after"]
        );
        assert_eq!(
            split("> quote\n> ```\n> # code\n>\n> ```\n", markdown),
            vec!["> quote|> ```|> # code|>|> ```"]
        );
        // A blank line without `>` ends the quote and the fence inside it,
        // so the next quoted run opens a part of its own.
        assert_eq!(
            split("> quote\n> ```\n> # code\n\n> ```\n", markdown),
            vec!["> quote|> ```|> # code", "> ```"]
        );
    }

    #[test]
    fn asciidoc_parts_keep_headers_blocks_and_their_leads_whole() {
        let source = "= Title\n:toc:\n\nIntro text\n[source,rust]\n----\nfn a() {}\n\nfn b() {}\n----\n\n[[beds]]\n== Beds\n* one\n\n* two\n+\n----\nlisting\n----\n\n.Example\n====\ninside\n\nstill\n====\nLast\n";
        assert_eq!(
            split(source, crate::Format::AsciiDoc),
            vec![
                "= Title|:toc:",
                "Intro text",
                "[source,rust]|----|fn a() {}||fn b() {}|----",
                "[[beds]]|== Beds",
                "* one||* two|+|----|listing|----",
                ".Example|====|inside||still|====",
                "Last",
            ]
        );
    }

    #[test]
    fn a_part_is_inserted_after_the_part_holding_the_line() {
        let insert =
            |source: &str, line: usize| insert_part(source, crate::Format::Markdown, line, "NEW");
        assert_eq!(
            insert("# T\n\nOne\ntwo\n\nLast.\n", 3),
            ("# T\n\nOne\ntwo\n\nNEW\n\nLast.\n".to_owned(), 5),
            "after the whole paragraph, not inside it"
        );
        assert_eq!(
            insert("A\n\nB\n", 1),
            ("A\n\nNEW\n\nB\n".to_owned(), 2),
            "a blank line between parts"
        );
        assert_eq!(insert("Para.", 0), ("Para.\n\nNEW\n".to_owned(), 2));
        assert_eq!(insert("A\n", 7), ("A\n\nNEW\n".to_owned(), 2));
        assert_eq!(insert("", 0), ("NEW\n".to_owned(), 0));
        assert_eq!(
            insert("```\na\n\nb\n```\nafter\n", 1),
            ("```\na\n\nb\n```\n\nNEW\n\nafter\n".to_owned(), 6),
            "never inside fenced code"
        );
    }

    #[test]
    fn bare_carriage_returns_end_lines_for_headings_and_parts() {
        let source = "---\ra: b\r---\r# Real\rtext\r";
        assert_eq!(
            named(&headings(source, crate::Format::Markdown)),
            vec![(1, "Real", 3)]
        );
        assert_eq!(
            parts(source, crate::Format::Markdown),
            vec![0..3, 3..4, 4..5]
        );
        let insert =
            |source: &str, line: usize| insert_part(source, crate::Format::Markdown, line, "NEW");
        assert_eq!(
            insert(source, 1),
            ("---\ra: b\r---\r\rNEW\r\r# Real\rtext\r".to_owned(), 4),
            "right after the front matter, not at the end"
        );
        assert_eq!(
            insert("---\ra: b\r---\r# Real", 3),
            ("---\ra: b\r---\r# Real\r\rNEW\r".to_owned(), 5)
        );
        assert_eq!(
            insert("A\r\n\r\nB\r\n", 0),
            ("A\r\n\r\nNEW\r\n\r\nB\r\n".to_owned(), 2)
        );
    }

    #[test]
    fn a_line_that_ends_a_fence_container_starts_its_own_part() {
        assert_eq!(
            split("> ~~~\n> code\n# Real\nafter\n", crate::Format::Markdown),
            vec!["> ~~~|> code", "# Real", "after"]
        );
        assert_eq!(
            split("- ~~~\n  code\n```\nfenced\n```\n", crate::Format::Markdown),
            vec!["- ~~~|  code", "```|fenced|```"]
        );
        assert_eq!(
            split("-\t~~~\n\tcode\n# Real\nafter\n", crate::Format::Markdown),
            vec!["-\t~~~|\tcode", "# Real", "after"],
            "a tab after the marker makes a list item too"
        );
        assert_eq!(
            split("-\t~~~\n\tcode\n#\tReal\nafter\n", crate::Format::Markdown),
            vec!["-\t~~~|\tcode", "#\tReal", "after"],
            "a tab after `#` makes a heading too"
        );
    }
}
