//! AsciiDoc and Markdown source highlighting, one line at a time.
//!
//! [`scan`] takes the state a line starts in, returns the highlighted byte
//! ranges of that line and the state the next line starts in, so an editor can
//! rehighlight from any changed line onward. The state carries the note's
//! [`Format`](crate::Format). In AsciiDoc, listing (`----`), literal (`....`)
//! and passthrough (`++++`) blocks are verbatim, and comment blocks (`////`)
//! are comments, until the same delimiter closes them. In Markdown, fenced code
//! is verbatim from the fence [`crate::fence::Scanner`] opens to the one that
//! closes it, and front matter, opened and closed by the delimiters
//! [`crate::frontmatter`] accepts, is an attribute block. Every marker the
//! scanner looks for is ASCII, so every range starts and ends on a character
//! boundary.

/// What a highlighted range is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Category {
    /// The document title: `= Title`.
    Title,
    /// A section heading: `== Section` through `====== Section`.
    Heading,
    /// An attribute entry, a block attribute line or an anchor.
    Attribute,
    /// A block title: `.Title`.
    BlockTitle,
    /// A list marker.
    ListMarker,
    /// A checklist box: `[ ]`, `[x]` or `[*]`.
    Task,
    /// A block delimiter line.
    Delimiter,
    /// Text inside a listing, literal or passthrough block.
    Verbatim,
    /// A comment line or comment-block text.
    Comment,
    /// An admonition label such as `NOTE:`.
    Admonition,
    /// A wiki link, cross reference, link macro or URL.
    Link,
    /// A block macro line such as `image::…[]`.
    Macro,
    Strong,
    Emphasis,
    Monospace,
    /// A word not found in the enabled dictionary or user word list.
    Misspelling,
}

impl LineState {
    /// The state the first line of a source in `format` starts in: outside
    /// every block, with a Markdown first line free to open front matter.
    pub fn start(format: crate::Format) -> LineState {
        LineState {
            format,
            open: None,
            markdown: crate::fence::Scanner::default(),
            is_first_line: true,
        }
    }

    /// The state the first line of a source in `format` starts in when the
    /// source has no front matter that closes: a `---` first line is then
    /// body, as every other reader of the note reads it.
    pub fn without_front_matter(format: crate::Format) -> LineState {
        LineState {
            is_first_line: false,
            ..LineState::start(format)
        }
    }

    /// The state the first line of `source` in `format` starts in, which
    /// opens front matter only when the header closes, as every other reader
    /// of the note requires.
    pub(crate) fn of_source(format: crate::Format, source: &str) -> LineState {
        match crate::frontmatter::end(source) {
            Some(_) => LineState::start(format),
            None => LineState::without_front_matter(format),
        }
    }

    /// The state after a line that leaves `open` open.
    fn after(self, open: Option<Fence>) -> LineState {
        LineState {
            open,
            is_first_line: false,
            ..self
        }
    }

    /// The state after a Markdown line outside front matter that leaves
    /// `markdown` as its fenced code state.
    fn after_markdown(self, markdown: crate::fence::Scanner) -> LineState {
        LineState {
            open: None,
            markdown,
            is_first_line: false,
            ..self
        }
    }
}

/// One highlighted byte range of a line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Span {
    pub start: usize,
    pub end: usize,
    pub category: Category,
}

/// The format of the source and the delimited block a line starts inside.
///
/// Cloning a state shares its Markdown containers, so an editor can keep the
/// state of every line.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct LineState {
    format: crate::Format,
    /// An open AsciiDoc delimited block or Markdown front matter.
    open: Option<Fence>,
    /// The containers and fenced code block of a Markdown line.
    markdown: crate::fence::Scanner,
    /// Only the first line of a Markdown source can open front matter.
    is_first_line: bool,
}

/// An open AsciiDoc verbatim or comment block, or Markdown front matter, and
/// the delimiter that closes it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct Fence {
    character: u8,
    length: usize,
    category: Category,
}

const ADMONITIONS: [&str; 5] = ["NOTE: ", "TIP: ", "IMPORTANT: ", "WARNING: ", "CAUTION: "];
const BLOCK_MACROS: [&str; 5] = ["image::", "include::", "video::", "audio::", "toc::"];

/// Highlight one line that starts in `state`.
pub fn scan(state: LineState, line: &str) -> (Vec<Span>, LineState) {
    match state.format {
        crate::Format::AsciiDoc => asciidoc_scan(state, line),
        crate::Format::Markdown => markdown_scan(state, line),
    }
}

/// One span over the whole line, or none for an empty line.
fn whole_line(line: &str, category: Category) -> Vec<Span> {
    if line.is_empty() {
        return Vec::new();
    }
    vec![Span {
        start: 0,
        end: line.len(),
        category,
    }]
}

/// Highlight one AsciiDoc line that starts in `state`.
fn asciidoc_scan(state: LineState, line: &str) -> (Vec<Span>, LineState) {
    let whole = |category| whole_line(line, category);
    if let Some(fence) = state.open {
        if delimiter(line).is_some_and(|(character, length)| {
            character == fence.character && length == fence.length
        }) {
            return (whole(Category::Delimiter), state.after(None));
        }
        return (whole(fence.category), state.after(Some(fence)));
    }
    if let Some((character, length)) = delimiter(line) {
        let category = match character {
            b'-' | b'.' | b'+' if length >= 4 => Some(Category::Verbatim),
            b'/' => Some(Category::Comment),
            _ => None,
        };
        let open = category.map(|category| Fence {
            character,
            length,
            category,
        });
        return (whole(Category::Delimiter), state.after(open));
    }
    (block_line(line), state.after(None))
}

/// Highlight one Markdown line that starts in `state`.
fn markdown_scan(state: LineState, line: &str) -> (Vec<Span>, LineState) {
    if let Some(front_matter) = state.open {
        if crate::frontmatter::is_closer(line) {
            return (whole_line(line, Category::Delimiter), state.after(None));
        }
        return (
            whole_line(line, front_matter.category),
            state.after(Some(front_matter)),
        );
    }
    if state.is_first_line && crate::frontmatter::is_opener(line) {
        let front_matter = Fence {
            character: b'-',
            length: 3,
            category: Category::Attribute,
        };
        return (
            whole_line(line, Category::Delimiter),
            state.after(Some(front_matter)),
        );
    }
    let (markdown, kind) = state.markdown.clone().line(line);
    let spans = match kind {
        crate::fence::Line::Open { .. } | crate::fence::Line::Close => {
            whole_line(line, Category::Delimiter)
        }
        crate::fence::Line::Code { .. } => whole_line(line, Category::Verbatim),
        crate::fence::Line::Text => markdown_line(line),
    };
    (spans, state.after_markdown(markdown))
}

/// Highlight a Markdown line outside fenced code and front matter.
fn markdown_line(line: &str) -> Vec<Span> {
    let trimmed = line.trim_start();
    let level = trimmed.bytes().take_while(|byte| *byte == b'#').count();
    let after_hashes = &trimmed[level..];
    if (1..=6).contains(&level) && (after_hashes.is_empty() || after_hashes.starts_with(' ')) {
        let category = if level == 1 {
            Category::Title
        } else {
            Category::Heading
        };
        return whole_line(line, category);
    }
    if is_markdown_rule(trimmed) {
        return whole_line(line, Category::Delimiter);
    }
    if trimmed.starts_with("<!--") {
        return whole_line(line, Category::Comment);
    }
    let mut spans = Vec::new();
    let mut body = 0;
    let indent = line.len().saturating_sub(trimmed.len());
    if trimmed.starts_with('>') {
        spans.push(Span {
            start: indent,
            end: indent.saturating_add(1),
            category: Category::ListMarker,
        });
        body = indent.saturating_add(1);
    } else if let Some(marker_end) =
        markdown_list_marker(trimmed).map(|end| indent.saturating_add(end))
    {
        spans.push(Span {
            start: indent,
            end: marker_end,
            category: Category::ListMarker,
        });
        body = marker_end.saturating_add(1);
        if let Some(task_end) = task_box(line, body) {
            spans.push(Span {
                start: body,
                end: task_end,
                category: Category::Task,
            });
            body = task_end;
        }
    }
    spans.extend(markdown_inline(line, body));
    spans
}

/// A thematic break: three or more `-`, `*` or `_`, optionally spaced.
/// A Markdown thematic break: three or more `-`, `*` or `_`, optionally spaced.
pub fn is_markdown_rule(trimmed: &str) -> bool {
    let mut marks = trimmed.bytes().filter(|byte| *byte != b' ');
    let Some(first) = marks
        .next()
        .filter(|first| matches!(first, b'-' | b'*' | b'_'))
    else {
        return false;
    };
    let mut count: u32 = 1;
    for mark in marks {
        if mark != first {
            return false;
        }
        count = count.saturating_add(1);
    }
    count >= 3
}

/// The end of a Markdown list marker followed by a space: `-`, `*`, `+`, or
/// digits and `.` or `)`.
fn markdown_list_marker(trimmed: &str) -> Option<usize> {
    let bytes = trimmed.as_bytes();
    let length = match bytes.first()? {
        b'-' | b'*' | b'+' => 1,
        b'0'..=b'9' => {
            let digits = bytes
                .iter()
                .take_while(|byte| byte.is_ascii_digit())
                .count();
            matches!(bytes.get(digits), Some(b'.' | b')')).then_some(digits.saturating_add(1))?
        }
        _ => return None,
    };
    (bytes.get(length) == Some(&b' ')).then_some(length)
}

/// The inline Markdown spans in `line[from..]`.
fn markdown_inline(line: &str, from: usize) -> Vec<Span> {
    // A construct is at least two bytes long, which bounds the span count.
    let mut spans = Vec::with_capacity(line.len().saturating_sub(from) / 2);
    let mut resume_at = from;
    for (index, _) in line.char_indices() {
        if index < resume_at {
            continue;
        }
        if let Some((end, category)) = markdown_inline_at(line, index) {
            spans.push(Span {
                start: index,
                end,
                category,
            });
            resume_at = end;
        }
    }
    spans
}

/// The inline Markdown construct that starts at `index`: its end and category.
fn markdown_inline_at(line: &str, index: usize) -> Option<(usize, Category)> {
    let rest = &line[index..];
    let is_word_start = index == 0 || !line.as_bytes()[index - 1].is_ascii_alphanumeric();
    if rest.starts_with("[[") {
        return Some((index + rest.find("]]")? + 2, Category::Link));
    }
    if rest.starts_with('[') || rest.starts_with("![") {
        let label_end = rest.find("](")?;
        let close = label_end + rest[label_end..].find(')')? + 1;
        let category = if rest.starts_with('!') {
            Category::Macro
        } else {
            Category::Link
        };
        return Some((index + close, category));
    }
    if is_word_start && (rest.starts_with("https://") || rest.starts_with("http://")) {
        let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
        return Some((index + end, Category::Link));
    }
    if is_word_start && rest.starts_with('#') {
        let name = rest[1..]
            .find(|character: char| {
                !(character.is_alphanumeric() || matches!(character, '-' | '_' | '/'))
            })
            .unwrap_or(rest.len() - 1);
        return (name > 0).then_some((index + 1 + name, Category::Attribute));
    }
    if let Some(inner) = rest.strip_prefix('`') {
        let close = inner.find('`')?;
        return (close > 0).then_some((index + close + 2, Category::Monospace));
    }
    markdown_emphasis_at(line, index)
}

/// Strong (`**`, `__`) or emphasis (`*`, `_`) text that starts at `index`.
/// Underscores only open at the start of a word, as in `snake_case`.
fn markdown_emphasis_at(line: &str, index: usize) -> Option<(usize, Category)> {
    let rest = &line[index..];
    let (marker, category) = [
        ("**", Category::Strong),
        ("__", Category::Strong),
        ("*", Category::Emphasis),
        ("_", Category::Emphasis),
    ]
    .into_iter()
    .find(|(marker, _)| rest.starts_with(marker))?;
    let is_word_start = index == 0 || !line.as_bytes()[index - 1].is_ascii_alphanumeric();
    if marker.starts_with('_') && !is_word_start {
        return None;
    }
    let inner = &rest[marker.len()..];
    if inner.is_empty() || inner.starts_with(' ') {
        return None;
    }
    let close = inner.find(marker)?;
    (close > 0 && !inner[..close].ends_with(' '))
        .then_some((index + close + marker.len() * 2, category))
}

/// A delimiter line: four or more of one block character, `--`, or `|===`.
fn delimiter(line: &str) -> Option<(u8, usize)> {
    let trimmed = line.trim_end().as_bytes();
    if trimmed.len() >= 4
        && trimmed.starts_with(b"|=")
        && trimmed[1..].iter().all(|byte| *byte == b'=')
    {
        return Some((b'|', trimmed.len()));
    }
    let first = *trimmed.first()?;
    let is_block_character = matches!(first, b'-' | b'.' | b'+' | b'/' | b'=' | b'*' | b'_');
    let is_uniform = trimmed.iter().all(|byte| *byte == first);
    let is_long_enough = trimmed.len() >= 4 || (first == b'-' && trimmed.len() == 2);
    (is_block_character && is_uniform && is_long_enough).then_some((first, trimmed.len()))
}

/// Highlight a line outside any delimited block.
fn block_line(line: &str) -> Vec<Span> {
    let whole = |category| {
        vec![Span {
            start: 0,
            end: line.len(),
            category,
        }]
    };
    if line.starts_with("//") {
        return whole(Category::Comment);
    }
    if let Some(level) = heading_level(line) {
        return whole(if level == 1 {
            Category::Title
        } else {
            Category::Heading
        });
    }
    if is_attribute_entry(line) || is_block_attribute(line) {
        return whole(Category::Attribute);
    }
    if is_block_title(line) {
        return whole(Category::BlockTitle);
    }
    if BLOCK_MACROS.iter().any(|name| line.starts_with(name)) {
        return whole(Category::Macro);
    }
    let mut spans = Vec::new();
    let mut body = 0;
    if let Some(label) = ADMONITIONS.iter().find(|label| line.starts_with(**label)) {
        let end = label.len().saturating_sub(1);
        spans.push(Span {
            start: 0,
            end,
            category: Category::Admonition,
        });
        body = label.len();
    } else if let Some((marker_start, marker_end)) = list_marker(line) {
        spans.push(Span {
            start: marker_start,
            end: marker_end,
            category: Category::ListMarker,
        });
        body = marker_end.saturating_add(1);
        if let Some(task_end) = task_box(line, body) {
            spans.push(Span {
                start: body,
                end: task_end,
                category: Category::Task,
            });
            body = task_end;
        }
    }
    spans.extend(inline(line, body));
    spans
}

/// `=` through `======` followed by a space and text.
fn heading_level(line: &str) -> Option<usize> {
    let level = line.bytes().take_while(|byte| *byte == b'=').count();
    let rest = &line[level..];
    ((1..=6).contains(&level) && rest.starts_with(' ') && !rest.trim().is_empty()).then_some(level)
}

/// `:name:` or `:name!:` at the start of a line, then a space or the end.
fn is_attribute_entry(line: &str) -> bool {
    let Some(rest) = line.strip_prefix(':') else {
        return false;
    };
    let Some(close) = rest.find(':') else {
        return false;
    };
    let name = &rest[..close];
    let after = &rest[close + 1..];
    !name.is_empty()
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'!'))
        && (after.is_empty() || after.starts_with(' '))
}

/// `[…]` alone on a line: a block attribute list or an anchor, never a wiki
/// link (which has no comma, or has an alias pipe).
fn is_block_attribute(line: &str) -> bool {
    let trimmed = line.trim_end();
    if !(trimmed.starts_with('[') && trimmed.ends_with(']')) || trimmed.len() < 2 {
        return false;
    }
    match trimmed
        .strip_prefix("[[")
        .and_then(|rest| rest.strip_suffix("]]"))
    {
        Some(inner) => inner.contains(',') && !inner.contains('|'),
        None => true,
    }
}

/// `.Title`: a dot, then a character that is neither a space nor a dot.
fn is_block_title(line: &str) -> bool {
    let mut bytes = line.bytes();
    bytes.next() == Some(b'.')
        && bytes
            .next()
            .is_some_and(|byte| byte != b' ' && byte != b'.')
}

/// The byte range of a list marker followed by a space.
fn list_marker(line: &str) -> Option<(usize, usize)> {
    let start = line.len() - line.trim_start().len();
    let rest = &line.as_bytes()[start..];
    let first = *rest.first()?;
    let length = match first {
        b'*' | b'.' => rest.iter().take_while(|byte| **byte == first).count(),
        b'-' => 1,
        b'0'..=b'9' => {
            let digits = rest.iter().take_while(|byte| byte.is_ascii_digit()).count();
            if rest.get(digits) == Some(&b'.') {
                digits + 1
            } else {
                return None;
            }
        }
        _ => return None,
    };
    let end = start + length;
    (line.as_bytes().get(end) == Some(&b' ')).then_some((start, end))
}

/// The end of a `[ ]`, `[x]`, `[X]` or `[*]` box at `start` followed by a space.
fn task_box(line: &str, start: usize) -> Option<usize> {
    let rest = line.get(start..)?;
    let is_box = ["[ ] ", "[x] ", "[X] ", "[*] "]
        .iter()
        .any(|form| rest.starts_with(form));
    is_box.then_some(start + 3)
}

/// The inline markup spans in `line[from..]`.
fn inline(line: &str, from: usize) -> Vec<Span> {
    let bytes = line.as_bytes();
    // A construct is at least two bytes long, which bounds the span count.
    let mut spans = Vec::with_capacity(bytes.len().saturating_sub(from) / 2);
    let mut index = from;
    while index < bytes.len() {
        if let Some((end, category)) = inline_at(line, index) {
            spans.push(Span {
                start: index,
                end,
                category,
            });
            index = end;
        } else {
            index += line[index..].chars().next().map_or(1, char::len_utf8);
        }
    }
    spans
}

/// The inline construct that starts at `index`, if any: its end and category.
fn inline_at(line: &str, index: usize) -> Option<(usize, Category)> {
    let rest = &line[index..];
    if rest.starts_with("[[") {
        let end = rest.find("]]")? + 2;
        let inner = &rest[2..end - 2];
        let category = if inner.contains(',') && !inner.contains('|') {
            Category::Attribute
        } else {
            Category::Link
        };
        return Some((index + end, category));
    }
    if rest.starts_with("<<") {
        return Some((index + rest.find(">>")? + 2, Category::Link));
    }
    let is_word_start = index == 0 || !line.as_bytes()[index - 1].is_ascii_alphanumeric();
    for prefix in ["xref:", "link:", "https://", "http://"] {
        if is_word_start && rest.starts_with(prefix) {
            let target_end = rest
                .find(|character: char| character.is_whitespace() || character == '[')
                .unwrap_or(rest.len());
            let end = if rest[target_end..].starts_with('[') {
                rest[target_end..]
                    .find(']')
                    .map_or(target_end, |close| target_end + close + 1)
            } else {
                target_end
            };
            return (end > prefix.len()).then_some((index + end, Category::Link));
        }
    }
    let marker = rest.as_bytes()[0];
    let category = match marker {
        b'`' => Category::Monospace,
        b'*' => Category::Strong,
        b'_' => Category::Emphasis,
        _ => return None,
    };
    if !is_word_start {
        return None;
    }
    let inner = &rest[1..];
    if inner.starts_with(' ') || inner.is_empty() {
        return None;
    }
    let close = inner.find(char::from(marker))?;
    let after = inner.as_bytes().get(close + 1);
    let is_word_end = after.is_none_or(|byte| !byte.is_ascii_alphanumeric());
    (close > 0 && is_word_end && !inner[..close].ends_with(' '))
        .then_some((index + close + 2, category))
}

#[cfg(test)]
mod tests {
    use super::*;

    type Named = Vec<(String, Category)>;

    /// The highlighted text and category of every span of every line.
    fn lines(source: &str) -> Vec<Named> {
        lines_in(crate::Format::AsciiDoc, source)
    }

    /// `lines` for a source in `format`.
    fn lines_in(format: crate::Format, source: &str) -> Vec<Named> {
        let mut state = LineState::start(format);
        source
            .lines()
            .map(|line| {
                let (spans, next) = scan(state.clone(), line);
                state = next;
                spans
                    .iter()
                    .map(|span| (line[span.start..span.end].to_owned(), span.category))
                    .collect()
            })
            .collect()
    }

    fn named(expected: &[(&str, Category)]) -> Named {
        expected
            .iter()
            .map(|(text, category)| ((*text).to_owned(), *category))
            .collect()
    }

    #[test]
    fn headings_attributes_titles_and_macros_take_the_whole_line() {
        let highlighted = lines(
            "= Title\n== Section\n:toc: left\n[source,rust]\n.Example\nimage::a.png[]\n// note\n=nope",
        );
        let first: Vec<Category> = highlighted[..7].iter().map(|spans| spans[0].1).collect();
        assert_eq!(
            first,
            [
                Category::Title,
                Category::Heading,
                Category::Attribute,
                Category::Attribute,
                Category::BlockTitle,
                Category::Macro,
                Category::Comment,
            ]
        );
        assert!(highlighted[7].is_empty());
    }

    #[test]
    fn verbatim_and_comment_blocks_last_until_their_own_delimiter() {
        let highlighted =
            lines("----\n*not strong* [[Not Link]]\n------\n----\n////\nhidden\n////\nafter");
        assert_eq!(highlighted[0], named(&[("----", Category::Delimiter)]));
        assert_eq!(
            highlighted[1],
            named(&[("*not strong* [[Not Link]]", Category::Verbatim)])
        );
        assert_eq!(highlighted[2], named(&[("------", Category::Verbatim)]));
        assert_eq!(highlighted[3], named(&[("----", Category::Delimiter)]));
        assert_eq!(highlighted[5], named(&[("hidden", Category::Comment)]));
        assert_eq!(highlighted[6], named(&[("////", Category::Delimiter)]));
        assert!(highlighted[7].is_empty());
    }

    #[test]
    fn list_markers_tasks_and_admonitions_precede_inline_markup() {
        let highlighted = lines(
            "* [x] ship *it* now\n  ** nested\n12. twelve\nNOTE: see [[Plan|the plan]]\n-not a list",
        );
        assert_eq!(
            highlighted[0],
            named(&[
                ("*", Category::ListMarker),
                ("[x]", Category::Task),
                ("*it*", Category::Strong),
            ])
        );
        assert_eq!(highlighted[1], named(&[("**", Category::ListMarker)]));
        assert_eq!(highlighted[2], named(&[("12.", Category::ListMarker)]));
        assert_eq!(
            highlighted[3],
            named(&[
                ("NOTE:", Category::Admonition),
                ("[[Plan|the plan]]", Category::Link),
            ])
        );
        assert!(highlighted[4].is_empty());
    }

    #[test]
    fn inline_markup_is_constrained_to_word_boundaries() {
        let highlighted = lines(
            "a *b* c_d_e `code` _em_ see https://example.com[site] or xref:x.adoc[X] and <<id,Here>> [[anchor,Label]]",
        );
        assert_eq!(
            highlighted[0],
            named(&[
                ("*b*", Category::Strong),
                ("`code`", Category::Monospace),
                ("_em_", Category::Emphasis),
                ("https://example.com[site]", Category::Link),
                ("xref:x.adoc[X]", Category::Link),
                ("<<id,Here>>", Category::Link),
                ("[[anchor,Label]]", Category::Attribute),
            ])
        );
    }

    #[test]
    fn every_range_lies_on_character_boundaries_in_order() {
        for format in crate::Format::ALL {
            let line = "* [ ] café *très* `naïve` [[Été]] — https://ex.fr/é";
            let (spans, _) = scan(LineState::start(format), line);
            let mut previous_end = 0;
            for span in &spans {
                assert!(line.is_char_boundary(span.start));
                assert!(line.is_char_boundary(span.end));
                assert!(span.start >= previous_end);
                assert!(span.start < span.end);
                previous_end = span.end;
            }
            assert_eq!(spans.len(), 6, "{}", format.label());
        }
    }

    #[test]
    fn markdown_lines_follow_markdown_syntax() {
        let highlighted = lines_in(
            crate::Format::Markdown,
            "---\ntitle: Plan\n---\n# Plan\n## Steps\n- [ ] ship **it** now #urgent\n> quoted [[Note]]\n1. see [site](https://example.com) and ![chart](c.png)\n```rust\nlet x = *y*;\n```\n***\n<!-- hidden -->\nsnake_case and _em_ `code`\n---",
        );
        assert_eq!(highlighted[0], named(&[("---", Category::Delimiter)]));
        assert_eq!(
            highlighted[1],
            named(&[("title: Plan", Category::Attribute)])
        );
        assert_eq!(highlighted[2], named(&[("---", Category::Delimiter)]));
        assert_eq!(highlighted[3], named(&[("# Plan", Category::Title)]));
        assert_eq!(highlighted[4], named(&[("## Steps", Category::Heading)]));
        assert_eq!(
            highlighted[5],
            named(&[
                ("-", Category::ListMarker),
                ("[ ]", Category::Task),
                ("**it**", Category::Strong),
                ("#urgent", Category::Attribute),
            ])
        );
        assert_eq!(
            highlighted[6],
            named(&[(">", Category::ListMarker), ("[[Note]]", Category::Link)])
        );
        assert_eq!(
            highlighted[7],
            named(&[
                ("1.", Category::ListMarker),
                ("[site](https://example.com)", Category::Link),
                ("![chart](c.png)", Category::Macro),
            ])
        );
        assert_eq!(highlighted[8], named(&[("```rust", Category::Delimiter)]));
        assert_eq!(
            highlighted[9],
            named(&[("let x = *y*;", Category::Verbatim)])
        );
        assert_eq!(highlighted[10], named(&[("```", Category::Delimiter)]));
        assert_eq!(highlighted[11], named(&[("***", Category::Delimiter)]));
        assert_eq!(
            highlighted[12],
            named(&[("<!-- hidden -->", Category::Comment)])
        );
        assert_eq!(
            highlighted[13],
            named(&[
                ("_em_", Category::Emphasis),
                ("`code`", Category::Monospace)
            ])
        );
        assert_eq!(
            highlighted[14],
            named(&[("---", Category::Delimiter)]),
            "a later --- is a rule, not front matter"
        );
    }

    #[test]
    fn a_markdown_fence_closes_only_with_its_own_character_at_least_as_long() {
        let highlighted = lines_in(crate::Format::Markdown, "````\n```\n~~~~\n`````\nafter *x*");
        assert_eq!(highlighted[1], named(&[("```", Category::Verbatim)]));
        assert_eq!(highlighted[2], named(&[("~~~~", Category::Verbatim)]));
        assert_eq!(highlighted[3], named(&[("`````", Category::Delimiter)]));
        assert_eq!(highlighted[4], named(&[("*x*", Category::Emphasis)]));
    }
}
