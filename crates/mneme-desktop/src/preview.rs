//! A bounded, safe AsciiDoc-subset reading view.
//!
//! This is presentation state for the desktop shell, not a canonical document
//! parser. It recognizes the subset documented in the notes shell and skips
//! unsupported constructs without emitting raw markup or executing anything.
#![forbid(unsafe_code)]

/// Sources above this bound are not previewed; the editor still shows them.
pub const PREVIEW_SOURCE_LIMIT: usize = 512 * 1024;

/// One rendered reading block.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Block {
    Heading {
        level: u8,
        text: String,
    },
    Paragraph(Vec<Span>),
    List {
        kind: ListKind,
        items: Vec<ListItem>,
    },
    Code {
        language: Option<String>,
        lines: Vec<String>,
    },
    Quote(Vec<Vec<Span>>),
    Admonition {
        kind: AdmonitionKind,
        spans: Vec<Span>,
    },
    Rule,
}

/// A list family.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListKind {
    Bullets,
    Ordered,
}

/// One list item with its nesting depth.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ListItem {
    pub depth: usize,
    pub spans: Vec<Span>,
}

/// A recognized admonition.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AdmonitionKind {
    Note,
    Tip,
    Important,
    Warning,
    Caution,
}

impl AdmonitionKind {
    /// Stable label used by the view and tests.
    pub fn label(self) -> &'static str {
        match self {
            AdmonitionKind::Note => "NOTE",
            AdmonitionKind::Tip => "TIP",
            AdmonitionKind::Important => "IMPORTANT",
            AdmonitionKind::Warning => "WARNING",
            AdmonitionKind::Caution => "CAUTION",
        }
    }
}

/// One inline run inside a paragraph, list item, or admonition.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Span {
    Text(String),
    Strong(String),
    Emphasis(String),
    Code(String),
    Link {
        label: String,
        target: String,
        wiki: bool,
    },
    LineBreak,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Pending {
    None,
    Quote,
    Source(Option<String>),
    Admonition(AdmonitionKind),
}

/// Parse the documented subset into blocks. Unsupported lines are skipped.
#[allow(unknown_lints)] // Octet structural exception: cohesive state-machine code; split tracked separately
pub fn parse(source: &str) -> Vec<Block> {
    let mut parser = Parser::new();
    let line_count = source.lines().count();
    parser.blocks.reserve(line_count);
    parser.paragraph.reserve(line_count);
    for line in source.lines() {
        parser.parse_line(line);
    }
    parser.finish()
}

struct Parser {
    blocks: Vec<Block>,
    paragraph: Vec<String>,
    list: Option<(ListKind, Vec<ListItem>)>,
    code: Option<(Option<String>, Vec<String>)>,
    quote: Option<Vec<String>>,
    is_in_comment: bool,
    pending: Pending,
}

impl Parser {
    fn new() -> Self {
        Parser {
            blocks: Vec::new(),
            paragraph: Vec::new(),
            list: None,
            code: None,
            quote: None,
            is_in_comment: false,
            pending: Pending::None,
        }
    }

    fn parse_line(&mut self, line: &str) {
        let trimmed = line.trim();
        if self.parse_code_line(line, trimmed)
            || self.parse_quote_line(line, trimmed)
            || self.parse_comment_line(trimmed)
            || self.parse_directive_line(trimmed)
            || self.parse_heading_list_line(line, trimmed)
        {
            return;
        }
        self.parse_paragraph_line(trimmed);
    }

    fn parse_code_line(&mut self, line: &str, trimmed: &str) -> bool {
        if self.code.is_none() {
            return false;
        }
        if is_delimiter(trimmed, '-') || is_delimiter(trimmed, '.') {
            if let Some((language, lines)) = self.code.take() {
                self.blocks.push(Block::Code { language, lines });
            }
        } else if let Some((_, lines)) = self.code.as_mut() {
            lines.push(line.to_owned());
        }
        true
    }

    fn parse_quote_line(&mut self, line: &str, trimmed: &str) -> bool {
        if self.quote.is_none() {
            return false;
        }
        if is_delimiter(trimmed, '_') {
            if let Some(lines) = self.quote.take() {
                self.blocks.push(Block::Quote(quote_lines(&lines)));
            }
        } else if let Some(lines) = self.quote.as_mut() {
            lines.push(line.to_owned());
        }
        true
    }

    fn parse_comment_line(&mut self, trimmed: &str) -> bool {
        if !self.is_in_comment {
            return false;
        }
        if trimmed.starts_with("////") {
            self.is_in_comment = false;
        }
        true
    }

    fn parse_directive_line(&mut self, trimmed: &str) -> bool {
        if trimmed.is_empty() {
            flush_paragraph(&mut self.paragraph, &mut self.blocks);
            return true;
        }
        if trimmed.starts_with("////") {
            flush_paragraph(&mut self.paragraph, &mut self.blocks);
            flush_list(&mut self.list, &mut self.blocks);
            self.is_in_comment = true;
            return true;
        }
        if is_delimiter(trimmed, '-') || is_delimiter(trimmed, '.') {
            flush_paragraph(&mut self.paragraph, &mut self.blocks);
            flush_list(&mut self.list, &mut self.blocks);
            let language = match std::mem::replace(&mut self.pending, Pending::None) {
                Pending::Source(language) => language,
                Pending::None | Pending::Quote | Pending::Admonition(_) => None,
            };
            self.code = Some((language, Vec::new()));
            return true;
        }
        if is_delimiter(trimmed, '_') {
            flush_paragraph(&mut self.paragraph, &mut self.blocks);
            flush_list(&mut self.list, &mut self.blocks);
            self.pending = Pending::None;
            self.quote = Some(Vec::new());
            return true;
        }
        self.parse_directive_tail(trimmed)
    }

    fn parse_directive_tail(&mut self, trimmed: &str) -> bool {
        if is_delimiter(trimmed, '=') || is_delimiter(trimmed, '*') {
            flush_paragraph(&mut self.paragraph, &mut self.blocks);
            flush_list(&mut self.list, &mut self.blocks);
            self.pending = Pending::None;
            return true;
        }
        if trimmed == "'''" {
            flush_paragraph(&mut self.paragraph, &mut self.blocks);
            flush_list(&mut self.list, &mut self.blocks);
            self.blocks.push(Block::Rule);
            return true;
        }
        if let Some(attribute) = parse_attribute_line(trimmed) {
            flush_paragraph(&mut self.paragraph, &mut self.blocks);
            flush_list(&mut self.list, &mut self.blocks);
            self.pending = attribute;
            return true;
        }
        if is_document_attribute(trimmed) || is_block_macro(trimmed) {
            flush_paragraph(&mut self.paragraph, &mut self.blocks);
            flush_list(&mut self.list, &mut self.blocks);
            self.pending = Pending::None;
            return true;
        }
        false
    }

    fn parse_heading_list_line(&mut self, line: &str, trimmed: &str) -> bool {
        if let Some((level, text)) = parse_heading(trimmed) {
            flush_paragraph(&mut self.paragraph, &mut self.blocks);
            flush_list(&mut self.list, &mut self.blocks);
            self.pending = Pending::None;
            self.blocks.push(Block::Heading { level, text });
            return true;
        }
        if let Some((kind, depth, text)) = parse_list_item(line) {
            self.parse_list_item(kind, depth, text);
            return true;
        }
        if let Some((kind, text)) = parse_admonition(trimmed) {
            flush_paragraph(&mut self.paragraph, &mut self.blocks);
            flush_list(&mut self.list, &mut self.blocks);
            self.pending = Pending::None;
            self.blocks.push(Block::Admonition {
                kind,
                spans: parse_inline(text),
            });
            return true;
        }
        false
    }

    fn parse_list_item(&mut self, kind: ListKind, depth: usize, text: &str) {
        flush_paragraph(&mut self.paragraph, &mut self.blocks);
        match self.list.as_mut() {
            Some((current, items)) if *current == kind => {
                items.push(ListItem {
                    depth,
                    spans: parse_inline(text),
                });
            }
            _ => {
                flush_list(&mut self.list, &mut self.blocks);
                self.list = Some((
                    kind,
                    vec![ListItem {
                        depth,
                        spans: parse_inline(text),
                    }],
                ));
            }
        }
    }

    fn parse_paragraph_line(&mut self, trimmed: &str) {
        let admonition = match std::mem::replace(&mut self.pending, Pending::None) {
            Pending::Admonition(kind) => Some(kind),
            other => {
                self.pending = other;
                None
            }
        };
        flush_list(&mut self.list, &mut self.blocks);
        if let Some(kind) = admonition {
            flush_paragraph(&mut self.paragraph, &mut self.blocks);
            self.blocks.push(Block::Admonition {
                kind,
                spans: parse_inline(trimmed),
            });
        } else {
            self.paragraph.push(trimmed.to_owned());
        }
    }

    fn finish(mut self) -> Vec<Block> {
        flush_paragraph(&mut self.paragraph, &mut self.blocks);
        flush_list(&mut self.list, &mut self.blocks);
        if let Some((_, lines)) = self.code {
            self.blocks.push(Block::Code {
                language: None,
                lines,
            });
        }
        if let Some(lines) = self.quote {
            self.blocks.push(Block::Quote(quote_lines(&lines)));
        }
        self.blocks
    }
}

fn quote_lines(lines: &[String]) -> Vec<Vec<Span>> {
    lines
        .iter()
        .map(|line| parse_inline(line))
        .filter(|spans| !spans.is_empty())
        .collect()
}

fn flush_paragraph(paragraph: &mut Vec<String>, blocks: &mut Vec<Block>) {
    if paragraph.is_empty() {
        return;
    }
    let lines = std::mem::take(paragraph);
    let mut spans = Vec::with_capacity(lines.len());
    let mut buffer = String::new();
    for line in &lines {
        let is_hard_break = line.ends_with(" +");
        let text = if is_hard_break {
            line.trim_end_matches(" +")
        } else {
            line.as_str()
        };
        if !buffer.is_empty() {
            buffer.push(' ');
        }
        buffer.push_str(text);
        if is_hard_break {
            spans.extend(parse_inline(&buffer));
            spans.push(Span::LineBreak);
            buffer.clear();
        }
    }
    if !buffer.is_empty() {
        spans.extend(parse_inline(&buffer));
    }
    if !spans.is_empty() {
        blocks.push(Block::Paragraph(spans));
    }
}

fn flush_list(list: &mut Option<(ListKind, Vec<ListItem>)>, blocks: &mut Vec<Block>) {
    if let Some((kind, items)) = list.take()
        && !items.is_empty()
    {
        blocks.push(Block::List { kind, items });
    }
}

fn is_delimiter(line: &str, character: char) -> bool {
    line.len() >= 4 && line.chars().all(|candidate| candidate == character)
}

fn parse_heading(line: &str) -> Option<(u8, String)> {
    let level = line
        .chars()
        .take_while(|character| *character == '=')
        .count();
    if level == 0 || level > 6 {
        return None;
    }
    let rest = line.get(level..)?;
    let text = rest.trim();
    if text.is_empty() || !rest.starts_with(' ') {
        return None;
    }
    Some((u8::try_from(level).ok()?, text.to_owned()))
}

fn parse_list_item(line: &str) -> Option<(ListKind, usize, &str)> {
    let trimmed = line.trim_start();
    let indent = line.len() - trimmed.len();
    let depth = (indent / 2).min(4);
    let marker = trimmed.chars().next()?;
    let count = trimmed
        .chars()
        .take_while(|character| *character == marker)
        .count();
    let rest = trimmed.get(count..)?;
    if !rest.starts_with(' ') {
        return None;
    }
    let text = rest.trim_start();
    if text.is_empty() {
        return None;
    }
    match marker {
        '*' if count <= 5 => Some((ListKind::Bullets, depth + count - 1, text)),
        '.' if count <= 5 => Some((ListKind::Ordered, depth + count - 1, text)),
        _ => None,
    }
}

fn parse_admonition(line: &str) -> Option<(AdmonitionKind, &str)> {
    for (prefix, kind) in [
        ("NOTE:", AdmonitionKind::Note),
        ("TIP:", AdmonitionKind::Tip),
        ("IMPORTANT:", AdmonitionKind::Important),
        ("WARNING:", AdmonitionKind::Warning),
        ("CAUTION:", AdmonitionKind::Caution),
    ] {
        if let Some(text) = line.strip_prefix(prefix) {
            let text = text.trim();
            if !text.is_empty() {
                return Some((kind, text));
            }
        }
    }
    None
}

fn parse_attribute_line(line: &str) -> Option<Pending> {
    if !line.starts_with('[') || !line.ends_with(']') {
        return None;
    }
    let inner = line.get(1..line.len() - 1)?.trim();
    if inner.eq_ignore_ascii_case("quote") {
        return Some(Pending::Quote);
    }
    if inner.eq_ignore_ascii_case("note") {
        return Some(Pending::Admonition(AdmonitionKind::Note));
    }
    if inner.eq_ignore_ascii_case("tip") {
        return Some(Pending::Admonition(AdmonitionKind::Tip));
    }
    if inner.eq_ignore_ascii_case("important") {
        return Some(Pending::Admonition(AdmonitionKind::Important));
    }
    if inner.eq_ignore_ascii_case("warning") {
        return Some(Pending::Admonition(AdmonitionKind::Warning));
    }
    if inner.eq_ignore_ascii_case("caution") {
        return Some(Pending::Admonition(AdmonitionKind::Caution));
    }
    if let Some(rest) = inner.strip_prefix("source") {
        let language = rest
            .split(',')
            .nth(1)
            .map(str::trim)
            .filter(|language| !language.is_empty())
            .map(str::to_owned);
        return Some(Pending::Source(language));
    }
    Some(Pending::None)
}

fn is_document_attribute(line: &str) -> bool {
    line.starts_with(':') && (line.ends_with(':') || line.contains(": "))
}

fn is_block_macro(line: &str) -> bool {
    ["include::", "image::", "ifdef::", "ifndef::", "endif::"]
        .iter()
        .any(|prefix| line.starts_with(prefix))
}

/// Parse inline spans. Unknown or unterminated markup stays literal text.
#[allow(unknown_lints)] // Octet structural exception: cohesive state-machine code; split tracked separately
pub fn parse_inline(text: &str) -> Vec<Span> {
    let character_count = text.chars().count();
    let mut characters = Vec::with_capacity(character_count);
    characters.extend(text.chars());
    let mut spans = Vec::with_capacity(characters.len());
    let mut text_run = String::with_capacity(text.len());
    let mut index = 0;
    while index < characters.len() {
        if characters[index] == '\\'
            && let Some(next) = characters.get(index + 1)
        {
            text_run.push(*next);
            index += 2;
            continue;
        }
        if let Some(next) = parse_inline_markup(&characters, index, &mut text_run, &mut spans) {
            index = next;
            continue;
        }
        if let Some((target, next)) = parse_url(&characters, index) {
            flush_text(&mut text_run, &mut spans);
            spans.push(Span::Link {
                label: target.clone(),
                target,
                wiki: false,
            });
            index = next;
            continue;
        }
        text_run.push(characters[index]);
        index += 1;
    }
    flush_text(&mut text_run, &mut spans);
    spans
}

fn parse_inline_markup(
    characters: &[char],
    index: usize,
    text_run: &mut String,
    spans: &mut Vec<Span>,
) -> Option<usize> {
    let character = characters[index];
    if character == '`'
        && let Some(end) = find_unescaped(characters, index + 1, '`')
    {
        flush_text(text_run, spans);
        spans.push(Span::Code(characters[index + 1..end].iter().collect()));
        return Some(end + 1);
    }
    if character == '*'
        && characters.get(index + 1) != Some(&'*')
        && let Some(end) = find_unescaped(characters, index + 1, '*')
    {
        flush_text(text_run, spans);
        spans.push(Span::Strong(characters[index + 1..end].iter().collect()));
        return Some(end + 1);
    }
    if character == '_'
        && let Some(end) = find_unescaped(characters, index + 1, '_')
    {
        flush_text(text_run, spans);
        spans.push(Span::Emphasis(characters[index + 1..end].iter().collect()));
        return Some(end + 1);
    }
    parse_inline_link(characters, index, text_run, spans)
}

fn parse_inline_link(
    characters: &[char],
    index: usize,
    text_run: &mut String,
    spans: &mut Vec<Span>,
) -> Option<usize> {
    if characters[index] == '['
        && characters.get(index + 1) == Some(&'[')
        && let Some(end) = find_wiki_end(characters, index + 2)
    {
        let raw: String = characters[index + 2..end].iter().collect();
        if let Some((target, label)) = split_wiki_target(&raw) {
            flush_text(text_run, spans);
            spans.push(Span::Link {
                label,
                target,
                wiki: true,
            });
            return Some(end + 2);
        }
    }
    if characters[index] == 'l' && starts_with(characters, index, "link:") {
        let rest_index = index + "link:".chars().count();
        if let Some((target, label, next)) = parse_link_macro(characters, rest_index) {
            flush_text(text_run, spans);
            spans.push(Span::Link {
                label,
                target,
                wiki: false,
            });
            return Some(next);
        }
    }
    None
}

fn parse_url(characters: &[char], start: usize) -> Option<(String, usize)> {
    if characters[start] != 'h'
        || !(starts_with(characters, start, "http://")
            || starts_with(characters, start, "https://"))
    {
        return None;
    }
    let mut end = start;
    while end < characters.len()
        && !characters[end].is_whitespace()
        && characters[end] != ']'
        && characters[end] != ')'
    {
        end += 1;
    }
    let target: String = characters[start..end].iter().collect();
    (!target.is_empty()).then_some((target, end))
}

fn starts_with(characters: &[char], start: usize, prefix: &str) -> bool {
    for (index, expected) in (start..).zip(prefix.chars()) {
        if characters.get(index) != Some(&expected) {
            return false;
        }
    }
    true
}

fn flush_text(text: &mut String, spans: &mut Vec<Span>) {
    if !text.is_empty() {
        spans.push(Span::Text(std::mem::take(text)));
    }
}

fn find_unescaped(characters: &[char], start: usize, needle: char) -> Option<usize> {
    let mut index = start;
    while index < characters.len() {
        if characters[index] == '\\' {
            index += 2;
            continue;
        }
        if characters[index] == needle {
            return if index == start { None } else { Some(index) };
        }
        index += 1;
    }
    None
}

fn find_wiki_end(characters: &[char], start: usize) -> Option<usize> {
    let mut index = start;
    while index + 1 < characters.len() {
        if characters[index] == ']' && characters[index + 1] == ']' {
            return if index == start { None } else { Some(index) };
        }
        if characters[index] == '[' {
            return None;
        }
        index += 1;
    }
    None
}

fn split_wiki_target(raw: &str) -> Option<(String, String)> {
    let raw = raw.trim();
    if raw.is_empty() {
        return None;
    }
    // An AsciiDoc inline anchor is `[[id,text]]`; only a pipe introduces an
    // alias in this subset, so a comma without an alias stays an anchor.
    if raw.contains(',') && !raw.contains('|') {
        return None;
    }
    let (target, label) = match raw.split_once('|') {
        Some((target, label)) => (target.trim(), label.trim()),
        None => (raw, raw),
    };
    let target = target.split('#').next().unwrap_or(target).trim();
    if target.is_empty() {
        return None;
    }
    let label = if label.is_empty() { target } else { label };
    Some((target.to_owned(), label.to_owned()))
}

fn parse_link_macro(characters: &[char], start: usize) -> Option<(String, String, usize)> {
    let mut index = start;
    while index < characters.len() && characters[index] != '[' {
        if characters[index].is_whitespace() {
            return None;
        }
        index += 1;
    }
    if index >= characters.len() {
        return None;
    }
    let target: String = characters[start..index].iter().collect();
    let label_start = index + 1;
    let mut end = label_start;
    while end < characters.len() && characters[end] != ']' {
        end += 1;
    }
    if end >= characters.len() {
        return None;
    }
    let label: String = characters[label_start..end].iter().collect();
    let label = if label.trim().is_empty() {
        target.clone()
    } else {
        label
    };
    Some((target, label, end + 1))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::expect_used)]

    use super::*;

    #[test]
    fn parses_headings_paragraphs_lists_and_code() {
        let source = "\
= Kickoff
:toc:

Intro line
wrapped over two lines.

== Section

* first
** nested
. ordered

[source,rust]
----
let x = 1;
* not emphasis
----
";
        let blocks = parse(source);
        assert!(matches!(
            &blocks[0],
            Block::Heading { level: 1, text } if text == "Kickoff"
        ));
        assert!(
            matches!(&blocks[1], Block::Paragraph(spans) if matches!(&spans[0], Span::Text(text) if text == "Intro line wrapped over two lines."))
        );
        assert!(matches!(
            &blocks[2],
            Block::Heading { level: 2, text } if text == "Section"
        ));
        match &blocks[3] {
            Block::List { kind, items } => {
                assert_eq!(*kind, ListKind::Bullets);
                assert_eq!(items.len(), 2);
                assert_eq!(items[0].depth, 0);
                assert_eq!(items[1].depth, 1);
            }
            other => panic!("expected bullet list, got {other:?}"),
        }
        match &blocks[4] {
            Block::List { kind, items } => {
                assert_eq!(*kind, ListKind::Ordered);
                assert_eq!(items.len(), 1);
            }
            other => panic!("expected ordered list, got {other:?}"),
        }
        match &blocks[5] {
            Block::Code { language, lines } => {
                assert_eq!(language.as_deref(), Some("rust"));
                assert_eq!(
                    lines,
                    &vec!["let x = 1;".to_owned(), "* not emphasis".to_owned()]
                );
            }
            other => panic!("expected code block, got {other:?}"),
        }
    }

    #[test]
    fn parses_quotes_admonitions_and_rules() {
        let source = "\
NOTE: read this first

[quote]
____
quoted words
____

'''
";
        let blocks = parse(source);
        assert!(matches!(
            &blocks[0],
            Block::Admonition { kind: AdmonitionKind::Note, spans }
                if matches!(&spans[0], Span::Text(text) if text == "read this first")
        ));
        match &blocks[1] {
            Block::Quote(lines) => assert_eq!(lines.len(), 1),
            other => panic!("expected quote, got {other:?}"),
        }
        assert_eq!(blocks[2], Block::Rule);
    }

    #[test]
    fn parses_inline_spans_and_wiki_links() {
        let spans = parse_inline(
            "a *strong* _soft_ `code` [[Note|alias]] link:https://x.test[site] https://y.test",
        );
        assert_eq!(
            spans,
            vec![
                Span::Text("a ".to_owned()),
                Span::Strong("strong".to_owned()),
                Span::Text(" ".to_owned()),
                Span::Emphasis("soft".to_owned()),
                Span::Text(" ".to_owned()),
                Span::Code("code".to_owned()),
                Span::Text(" ".to_owned()),
                Span::Link {
                    label: "alias".to_owned(),
                    target: "Note".to_owned(),
                    wiki: true
                },
                Span::Text(" ".to_owned()),
                Span::Link {
                    label: "site".to_owned(),
                    target: "https://x.test".to_owned(),
                    wiki: false
                },
                Span::Text(" ".to_owned()),
                Span::Link {
                    label: "https://y.test".to_owned(),
                    target: "https://y.test".to_owned(),
                    wiki: false
                }
            ]
        );
    }

    #[test]
    fn comment_blocks_and_unsupported_macros_do_not_leak_content() {
        let source = "\
////
hidden comment
////
image::photo.png[]

Visible
";
        let blocks = parse(source);
        assert_eq!(blocks.len(), 1);
        assert!(
            matches!(&blocks[0], Block::Paragraph(spans) if matches!(&spans[0], Span::Text(text) if text == "Visible"))
        );
    }
}
